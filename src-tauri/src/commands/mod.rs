mod lifecycle;
pub use lifecycle::*;
pub mod annotate;
pub mod cover;
pub mod fonts;
pub mod library;
pub mod search;
pub mod settings;
pub mod window;

pub use annotate::*;
pub use cover::*;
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
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager};

pub struct TrayMenuState {
    pub show_main: MenuItem<tauri::Wry>,
    pub toggle_overlay: MenuItem<tauri::Wry>,
    pub toggle_lock: MenuItem<tauri::Wry>,
    pub open_dir: MenuItem<tauri::Wry>,
    pub quit: MenuItem<tauri::Wry>,
}

pub fn tray_labels(
    lang: &str,
) -> (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str) {
    match resolve_effective_locale(lang) {
        "zh-Hans" => (
            "显示主窗口",
            "显示 / 隐藏桌面歌词",
            "锁定 / 解锁桌面歌词 (Ctrl+Shift+L)",
            "打开本地歌词目录",
            "退出 LrcStudio",
            "LrcStudio",
        ),
        "zh-Hant" => (
            "顯示主視窗",
            "顯示 / 隱藏桌面歌詞",
            "鎖定 / 解鎖桌面歌詞 (Ctrl+Shift+L)",
            "開啟本機歌詞目錄",
            "結束 LrcStudio",
            "LrcStudio",
        ),
        "ja" => (
            "メイン画面を表示",
            "デスクトップ歌詞の表示 / 非表示",
            "クリックスルー切替 (Ctrl+Shift+L)",
            "歌詞フォルダを開く",
            "LrcStudio を終了",
            "LrcStudio",
        ),
        _ => (
            "Show Main Window",
            "Show / Hide Desktop Lyrics",
            "Toggle Click-Through Lock (Ctrl+Shift+L)",
            "Open Lyrics Folder",
            "Quit LrcStudio",
            "LrcStudio",
        ),
    }
}

pub fn update_tray_menu_language(app: &AppHandle, lang: &str) {
    let Some(tray) = app.try_state::<TrayMenuState>() else {
        return;
    };
    let (lbl_show, lbl_overlay, lbl_lock, lbl_dir, lbl_quit, _) = tray_labels(lang);
    let _ = tray.show_main.set_text(lbl_show);
    let _ = tray.toggle_overlay.set_text(lbl_overlay);
    let _ = tray.toggle_lock.set_text(lbl_lock);
    let _ = tray.open_dir.set_text(lbl_dir);
    let _ = tray.quit.set_text(lbl_quit);
}

use crate::model::{AppSettings, LoadedSong, PlayerSnapshot, SongMeta};
use crate::player::PlayerMonitor;
use crate::storage::load_song_from_folder;

pub struct AppState {
    pub data_root: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub player: Arc<PlayerMonitor>,
    pub http: Client,
    pub current_song: Mutex<Option<LoadedSong>>,
    pub last_loaded_track_key: Mutex<crate::player::RecordingKey>,
    pub fetch_status: Mutex<String>,
    pub settings_update: Mutex<()>,
    pub calibration: Mutex<()>,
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
        (Some(Component::Normal(_)), None) => verify_folder_within_library(lyrics_dir, &lyrics_dir.join(folder_name)),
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
    let root = fs::canonicalize(lyrics_dir).map_err(|e| e.to_string())?;
    let target = fs::canonicalize(folder_path).map_err(|e| format!("歌曲目录不存在: {e}"))?;
    if !target.is_dir() || target.parent() != Some(root.as_path()) {
        return Err("拒绝访问非歌词库直属目录".into());
    }
    Ok(lyrics_dir.join(target.file_name().ok_or("Invalid song path")?))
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
    let p = verify_folder_within_library(&lyrics_dir, Path::new(&song.folder_path))?;
    Ok((load_song_from_folder(&p)?, p))
}

pub(crate) fn reload_after_edit(
    app: &AppHandle,
    state: &AppState,
    folder: &Path,
) -> Result<LoadedSong, String> {
    mark_internal_write(state);
    let reloaded = load_song_from_folder(folder)?;
    let changed = {
        let mut live = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        if live.as_ref().is_some_and(|s| s.folder_path == reloaded.folder_path) {
            *live = Some(reloaded.clone());
            true
        } else { false }
    };
    if changed { emit_ui(app, "song-loaded", Some(&reloaded)); }
    refresh_library(app);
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
    broadcast_song_only(app, state, song);
    refresh_library(app);
}

/// Emit only `song-loaded` when switching to an already-existing local song
/// (avoids re-scanning 300+ lyric folders on disk on every track change!).
pub fn broadcast_song_only(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    *state.current_song.lock().unwrap_or_else(|e| e.into_inner()) = song.clone();
    emit_ui(app, "song-loaded", &song);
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

pub(crate) fn emit_main(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    if !app.state::<WindowLifecycle>().hidden() {
        let _ = app.emit_to("main", event, payload);
    }
}

pub(crate) fn emit_ui(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    let _ = app.emit_to("overlay", event, &payload);
    emit_main(app, event, payload);
}

pub(crate) fn refresh_library(app: &AppHandle) {
    emit_main(app, "library-refresh-requested", ());
}

// Publish status and song together; never scan the library between checking
// the generation and updating the selection.
pub(crate) fn publish_selection(
    app: &AppHandle, state: &AppState, generation: u64, status: &str,
    song: Option<LoadedSong>, manual: bool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    {
        let mut current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        if manual {
            state.track_generation.compare_exchange(generation, generation.wrapping_add(1), SeqCst, SeqCst)
                .map_err(|_| "Track changed")?;
        } else if state.track_generation.load(SeqCst) != generation {
            return Err("Track changed".into());
        }
        current.clone_from(&song);
        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = status.into();
    }
    emit_ui(app, "song-status", status);
    emit_ui(app, "song-loaded", song);
    Ok(())
}
