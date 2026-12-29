mod lifecycle;
pub use lifecycle::*;
pub mod annotate;
pub mod fonts;
pub mod library;
pub mod search;
pub mod settings;
pub mod window;

pub use annotate::*;
pub use fonts::*;
pub use library::*;
pub use search::*;
pub use settings::*;
pub use window::*;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use reqwest::Client;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::model::{AppSettings, LoadedSong, PlayerSnapshot, SongMeta};
use crate::player::PlayerMonitor;
use crate::storage::{list_local_songs, load_song_from_folder, write_library_index};

pub struct AppState {
    pub data_root: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub player: Arc<PlayerMonitor>,
    pub http: Client,
    pub current_song: Mutex<Option<LoadedSong>>,
    pub last_loaded_track_key: Mutex<crate::player::RecordingKey>,
    pub fetch_status: Mutex<String>,
    pub track_generation: AtomicU64,
    pub last_internal_write_at: Mutex<Instant>,
    pub main_zoom_override: Mutex<Option<f64>>,
}

pub fn mark_internal_write(state: &AppState) {
    if let Ok(mut g) = state.last_internal_write_at.lock() {
        *g = Instant::now();
    }
}

/// Validate a single folder name (rejects `..`, absolute paths, or nested path separators).
pub(crate) fn safe_child_folder(lyrics_dir: &Path, folder_name: &str) -> Result<PathBuf, String> {
    let mut comps = Path::new(folder_name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(lyrics_dir.join(folder_name)),
        _ => Err("非法的歌词目录名称".to_string()),
    }
}

/// Verify that `folder_path` stays inside `lyrics_dir` (guards against arbitrary filesystem reads/writes).
/// Returns the original clean `folder_path` (without Windows `\\?\` extended-length prefix from
/// `fs::canonicalize`) so path comparisons with `current_song.folder_path` stay consistent!
pub(crate) fn verify_folder_within_library(
    lyrics_dir: &Path,
    folder_path: &Path,
) -> Result<PathBuf, String> {
    let canon_root = fs::canonicalize(lyrics_dir).unwrap_or_else(|_| lyrics_dir.to_path_buf());
    let canon_target = fs::canonicalize(folder_path)
        .map_err(|e| format!("歌曲目录不存在: {e}"))?;
    if !canon_target.starts_with(&canon_root) {
        return Err("拒绝访问歌词库目录之外的路径".to_string());
    }
    Ok(folder_path.to_path_buf())
}

pub(crate) fn paths_same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

pub(crate) fn load_target_song(
    state: &AppState,
    folder_path: Option<&str>,
) -> Result<(LoadedSong, PathBuf), String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    if let Some(fp) = folder_path.filter(|s| !s.trim().is_empty()) {
        let p = verify_folder_within_library(&lyrics_dir, Path::new(fp))?;
        let song = load_song_from_folder(&p)?;
        return Ok((song, p));
    }
    let song = state
        .current_song
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| "当前未加载任何歌曲".to_string())?;
    let p = PathBuf::from(&song.folder_path);
    Ok((song, p))
}

pub(crate) fn reload_after_edit(
    app: &AppHandle,
    state: &AppState,
    folder: &Path,
) -> Result<LoadedSong, String> {
    mark_internal_write(state);
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    write_library_index(&lyrics_dir);
    mark_internal_write(state);
    let reloaded = load_song_from_folder(folder)?;
    let is_playing_song = state
        .current_song
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| paths_same_dir(Path::new(&s.folder_path), folder))
        .unwrap_or(false);

    if is_playing_song {
        broadcast_song_only(app, state, Some(reloaded.clone()));
    }
    Ok(reloaded)
}

#[derive(Debug, Clone, Serialize)]
pub struct InitialStatePayload {
    pub settings: AppSettings,
    pub player: PlayerSnapshot,
    pub current_song: Option<LoadedSong>,
    pub fetch_status: String,
    pub local_songs: Vec<SongMeta>,
}

/// Lightweight initial state for the Desktop Overlay window: omits `local_songs` (300+ items)
/// and `thumbnail_data_url` (multi-hundred-KB base64 cover) so the overlay renderer stays tiny!
#[derive(Debug, Clone, Serialize)]
pub struct OverlayInitialStatePayload {
    pub settings: AppSettings,
    pub connected: bool,
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub current_song: Option<LoadedSong>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerTickPayload {
    pub connected: bool,
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub has_timeline: bool,
    pub seek_id: Option<u32>,
    pub active_player_key: String,
    pub player_global_offset_ms: i64,
    pub effective_offset_ms: i64,
}

pub fn broadcast_library_and_song(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    let lib = list_local_songs(&lyrics_dir);
    *state.current_song.lock().unwrap_or_else(|e| e.into_inner()) = song.clone();
    let _ = app.emit("song-loaded", &song);
    let _ = app.emit_to("main", "library-updated", &lib);
}

/// Emit only `song-loaded` when switching to an already-existing local song
/// (avoids re-scanning 300+ lyric folders on disk on every track change!).
pub fn broadcast_song_only(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    *state.current_song.lock().unwrap_or_else(|e| e.into_inner()) = song.clone();
    let _ = app.emit("song-loaded", &song);
}

#[tauri::command]
pub async fn control_playback(
    state: tauri::State<'_, AppState>,
    app_id: String,
    action: crate::player::TransportAction,
) -> Result<bool, String> {
    let monitor = Arc::clone(&state.player);
    tauri::async_runtime::spawn_blocking(move || monitor.control(&app_id, action))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn seek_playback(
    state: tauri::State<'_, AppState>,
    seek_id: u32,
    position_ms: u64,
) -> Result<bool, String> {
    let monitor = Arc::clone(&state.player);
    tauri::async_runtime::spawn_blocking(move || monitor.seek(seek_id, position_ms))
        .await
        .map_err(|err| err.to_string())
}
