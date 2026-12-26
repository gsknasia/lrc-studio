pub mod fonts;
pub mod window;

pub use fonts::*;
pub use window::*;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Utc;
use reqwest::Client;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::annotator::korean::{contains_hangul, hangul_to_romaji};
use crate::annotator::{
    annotate_line, annotate_song_lines, annotate_song_lines_with_options, detect_song_language,
    generate_line_romaji, DetectedLanguage,
};
use crate::model::lrc::{classify_lyric_quality, parse_lrc, LyricQualityIssue};
use crate::model::{
    AppSettings, LoadedSong, LyricType, PlayerSnapshot, RubySpan, RubyValidationStatus,
    SearchCandidate, SongMeta,
};
use crate::player::PlayerMonitor;
use crate::sources;
use crate::sources::qqmusic::{
    extract_qrc_lyric_content, extract_qrc_meta_tags, looks_like_qrc, parse_qrc_content,
};
use crate::sources::qrc_decrypt::{decrypt_qrc_bytes, decrypt_qrc_hex};
use crate::storage::{
    append_search_log, export_ai_translation_template, find_local_song_folder, list_local_songs,
    load_custom_readings, load_song_from_folder, sanitize_folder_name, save_roma_file,
    save_ruby_file, save_settings, save_song_bundle, search_log_path, update_song_offset,
    upsert_custom_reading, write_library_index, LYRIC_FILE, ROMA_FILE, RUBY_FILE, TRANS_FILE,
};

pub struct AppState {
    pub data_root: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub player: Arc<PlayerMonitor>,
    pub http: Client,
    pub current_song: Mutex<Option<LoadedSong>>,
    pub last_loaded_track_key: Mutex<String>,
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
fn safe_child_folder(lyrics_dir: &Path, folder_name: &str) -> Result<PathBuf, String> {
    let mut comps = Path::new(folder_name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(lyrics_dir.join(folder_name)),
        _ => Err("非法的歌词目录名称".to_string()),
    }
}

/// Verify that `folder_path` stays inside `lyrics_dir` (guards against arbitrary filesystem reads/writes).
/// Returns the original clean `folder_path` (without Windows `\\?\` extended-length prefix from
/// `fs::canonicalize`) so path comparisons with `current_song.folder_path` stay consistent!
fn verify_folder_within_library(lyrics_dir: &Path, folder_path: &Path) -> Result<PathBuf, String> {
    let canon_root = fs::canonicalize(lyrics_dir).unwrap_or_else(|_| lyrics_dir.to_path_buf());
    let canon_target = fs::canonicalize(folder_path)
        .map_err(|e| format!("歌曲目录不存在: {e}"))?;
    if !canon_target.starts_with(&canon_root) {
        return Err("拒绝访问歌词库目录之外的路径".to_string());
    }
    Ok(folder_path.to_path_buf())
}

fn paths_same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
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
    pub active_player_key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub has_timeline: bool,
    pub player_global_offset_ms: i64,
    pub effective_offset_ms: i64,
}

pub fn broadcast_library_and_song(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    let lib = list_local_songs(&lyrics_dir);
    *state.current_song.lock().unwrap() = song.clone();
    let _ = app.emit("song-loaded", &song);
    let _ = app.emit_to("main", "library-updated", &lib);
}

/// Emit only `song-loaded` when switching to an already-existing local song
/// (avoids re-scanning hundreds of folders and re-sending the entire library list!).
pub fn broadcast_song_only(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    *state.current_song.lock().unwrap() = song.clone();
    let _ = app.emit("song-loaded", &song);
}

#[tauri::command]
pub fn get_overlay_initial_state(state: State<'_, AppState>) -> OverlayInitialStatePayload {
    let settings = state.settings.lock().unwrap().clone();
    let snap = state.player.snapshot_light();
    let current_song = state.current_song.lock().unwrap().clone();
    OverlayInitialStatePayload {
        settings,
        connected: snap.connected,
        app_id: snap.app_id,
        title: snap.title,
        artist: snap.artist,
        is_playing: snap.is_playing,
        position_ms: snap.position_ms,
        duration_ms: snap.duration_ms,
        current_song,
    }
}

#[tauri::command]
pub fn get_initial_state(state: State<'_, AppState>) -> InitialStatePayload {
    let settings = state.settings.lock().unwrap().clone();
    let player = state.player.snapshot();
    let current_song = state.current_song.lock().unwrap().clone();
    let fetch_status = state.fetch_status.lock().unwrap().clone();
    let local_songs = list_local_songs(Path::new(&settings.lyrics_dir));
    InitialStatePayload {
        settings,
        player,
        current_song,
        fetch_status,
        local_songs,
    }
}

#[tauri::command]
pub fn get_player_snapshot(state: State<'_, AppState>) -> PlayerSnapshot {
    state.player.snapshot()
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut new_settings: AppSettings,
) -> Result<(), String> {
    // Always preserve live overlay geometry first
    capture_overlay_geometry(&app, &mut new_settings);
    // If user selected bottom_center / top_center (or changed bottom_margin), snap immediately
    if matches!(
        new_settings.overlay.position_mode.as_str(),
        "bottom_center" | "top_center"
    ) {
        if let Some(overlay) = app.get_webview_window("overlay") {
            apply_pinned_position(
                &overlay,
                &new_settings.overlay.position_mode,
                new_settings.overlay.bottom_margin,
            );
            capture_overlay_geometry(&app, &mut new_settings);
        }
    }
    new_settings.ui_scale = new_settings.ui_scale.clamp(0.85, 1.8);
    save_settings(&state.data_root, &new_settings)?;
    state
        .player
        .set_preferred_filter(new_settings.preferred_player.clone());
    apply_main_window_zoom(&app, &new_settings);
    apply_main_window_title(&app, &new_settings);
    apply_overlay_window_state(&app, &new_settings);
    *state.settings.lock().unwrap() = new_settings.clone();
    let _ = app.emit("settings-updated", &new_settings);
    Ok(())
}

#[tauri::command]
pub fn toggle_overlay_lock(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap();
        capture_overlay_geometry(&app, &mut guard);
        guard.overlay.locked = !guard.overlay.locked;
        guard.clone()
    };
    save_settings(&state.data_root, &updated)?;
    apply_overlay_window_state(&app, &updated);
    let _ = app.emit("settings-updated", &updated);
    Ok(updated.overlay.locked)
}

#[tauri::command]
pub fn toggle_overlay_visible(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap();
        capture_overlay_geometry(&app, &mut guard);
        guard.overlay.visible = !guard.overlay.visible;
        guard.clone()
    };
    save_settings(&state.data_root, &updated)?;
    apply_overlay_window_state(&app, &updated);
    if updated.overlay.visible {
        restore_overlay_geometry(&app, &updated);
    }
    let _ = app.emit("settings-updated", &updated);
    Ok(updated.overlay.visible)
}

#[tauri::command]
pub async fn search_lyrics_online(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SearchCandidate>, String> {
    let snap = state.player.snapshot_light();
    let expected_title = if !snap.title.is_empty() {
        snap.title
    } else {
        query.clone()
    };
    let expected_artist = snap.artist;
    let expected_album = snap.album;
    let candidates = sources::search_all(
        &state.http,
        &query,
        &expected_title,
        &expected_artist,
        &expected_album,
        snap.duration_ms,
    )
    .await;
    Ok(candidates)
}

#[derive(Debug, Clone, Serialize)]
pub struct LyricPreviewLine {
    pub start_ms: u64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LyricPreviewPayload {
    pub source: String,
    pub lyric_type: LyricType,
    pub quality_issue: String,
    pub has_translation: bool,
    pub line_count: usize,
    pub lines: Vec<LyricPreviewLine>,
}

#[tauri::command]
pub async fn preview_search_candidate(
    state: State<'_, AppState>,
    candidate: SearchCandidate,
) -> Result<LyricPreviewPayload, String> {
    let fetched = sources::fetch_candidate(&state.http, &candidate).await?;
    let issue = classify_lyric_quality(&fetched.lines, fetched.lyric_type.clone());
    let has_translation = fetched
        .lines
        .iter()
        .filter(|l| {
            l.translation
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .count()
        >= 2;
    let lines: Vec<LyricPreviewLine> = fetched
        .lines
        .iter()
        .map(|l| LyricPreviewLine {
            start_ms: l.start_ms,
            text: l.text.clone(),
            translation: l.translation.clone(),
        })
        .collect();
    Ok(LyricPreviewPayload {
        source: fetched.source,
        lyric_type: fetched.lyric_type,
        quality_issue: issue.as_str().to_string(),
        has_translation,
        line_count: lines.len(),
        lines,
    })
}

#[tauri::command]
pub async fn apply_search_candidate(
    app: AppHandle,
    state: State<'_, AppState>,
    candidate: SearchCandidate,
    bind_to_current_track: bool,
) -> Result<LoadedSong, String> {
    let mut fetched = sources::fetch_candidate(&state.http, &candidate).await?;
    if classify_lyric_quality(&fetched.lines, fetched.lyric_type.clone()) == LyricQualityIssue::Empty
    {
        return Err("该歌词源仅包含无效元数据或为空，无法导入".to_string());
    }
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let snap = state.player.snapshot_light();

    let (target_title, target_artist, target_album, target_dur) =
        if bind_to_current_track && !snap.title.is_empty() {
            (
                snap.title.clone(),
                snap.artist.clone(),
                if snap.album.is_empty() {
                    fetched.album.clone()
                } else {
                    snap.album.clone()
                },
                if snap.duration_ms > 0 {
                    snap.duration_ms
                } else {
                    fetched.duration_ms
                },
            )
        } else {
            (
                fetched.title.clone(),
                fetched.artist.clone(),
                fetched.album.clone(),
                fetched.duration_ms,
            )
        };

    if settings.auto_generate_ruby
        && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
    {
        crate::annotator::init_annotator_async().await;
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    let _ = annotate_song_lines(
        &mut fetched.lines,
        &custom_readings,
        false,
        settings.auto_generate_ruby,
        settings.auto_generate_romaji,
        false,
    );

    let folder_name = sanitize_folder_name(&target_artist, &target_title);
    let mut meta = SongMeta {
        title: target_title,
        artist: target_artist,
        album: target_album,
        duration_ms: target_dur,
        source: fetched.source,
        source_id: Some(fetched.source_id),
        offset_ms: 0,
        lyric_type: fetched.lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: fetched.cover_url,
    };

    // Overwrite companions since user explicitly selected a new lyric source
    mark_internal_write(&state);
    let folder = save_song_bundle(&lyrics_dir, &mut meta, &fetched.lines, true)?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    broadcast_library_and_song(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

#[derive(Debug, Clone, Serialize)]
pub struct DecryptedQrcPayload {
    pub content: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub line_count: usize,
    pub is_verbatim: bool,
}

/// Decrypt a local `.qrc` file (supports QQ Music PC local cache QMC1 + 11B header + 3DES + Zlib,
/// raw 3DES + Zlib, hex-encoded QRC, or plaintext QRC/XML) and extract clean QRC text & metadata.
#[tauri::command]
pub fn decrypt_local_qrc(bytes: Vec<u8>) -> Result<DecryptedQrcPayload, String> {
    let decrypted = decrypt_qrc_bytes(&bytes)?;
    let content = extract_qrc_lyric_content(&decrypted);
    let (title, artist, album) = extract_qrc_meta_tags(&content);
    let (line_count, is_verbatim) = if looks_like_qrc(&content) {
        let lines = parse_qrc_content(&content);
        let has_words = lines.iter().any(|l| !l.words.is_empty());
        (lines.len(), has_words)
    } else {
        let parsed = parse_lrc(&content);
        let is_v = matches!(parsed.lyric_type, Some(LyricType::Verbatim));
        (parsed.lines.len(), is_v)
    };
    if line_count == 0 {
        return Err("QRC 解密后未发现有效歌词行，请确认该文件为有效的 QQ 音乐 QRC 歌词".to_string());
    }
    Ok(DecryptedQrcPayload {
        content,
        title,
        artist,
        album,
        line_count,
        is_verbatim,
    })
}

#[tauri::command]
pub async fn import_local_lrc(
    app: AppHandle,
    state: State<'_, AppState>,
    raw_content: String,
    title: String,
    artist: String,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let snap = state.player.snapshot_light();

    // Auto-decrypt hex-encoded QRC and unwrap `<QrcInfos ... LyricContent="..."/>` XML if pasted directly
    let trimmed_raw = raw_content.trim();
    let unwrapped = if trimmed_raw.len() >= 32
        && trimmed_raw.len() % 2 == 0
        && trimmed_raw.bytes().all(|b| b.is_ascii_hexdigit())
    {
        match decrypt_qrc_hex(trimmed_raw) {
            Ok(dec) => extract_qrc_lyric_content(&dec),
            Err(_) => raw_content.clone(),
        }
    } else if trimmed_raw.contains("LyricContent=") {
        extract_qrc_lyric_content(trimmed_raw)
    } else {
        raw_content.clone()
    };

    let (mut lines, lyric_type, source_name) = if looks_like_qrc(&unwrapped) {
        let parsed_qrc = parse_qrc_content(&unwrapped);
        let is_verbatim = parsed_qrc.iter().any(|l| !l.words.is_empty());
        (
            parsed_qrc,
            if is_verbatim {
                LyricType::Verbatim
            } else {
                LyricType::Line
            },
            "local-qrc".to_string(),
        )
    } else {
        let parsed = parse_lrc(&unwrapped);
        (
            parsed.lines,
            parsed.lyric_type.unwrap_or(LyricType::Line),
            "local-import".to_string(),
        )
    };

    if lines.is_empty() {
        return Err("未能从导入内容中解析出任何歌词行".to_string());
    }

    if settings.auto_generate_ruby && detect_song_language(&lines) == DetectedLanguage::Japanese {
        crate::annotator::init_annotator_async().await;
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    let _ = annotate_song_lines(
        &mut lines,
        &custom_readings,
        false,
        settings.auto_generate_ruby,
        settings.auto_generate_romaji,
        false,
    );

    let final_title = if title.trim().is_empty() {
        snap.title.clone()
    } else {
        title.trim().to_string()
    };
    let final_artist = if artist.trim().is_empty() {
        snap.artist.clone()
    } else {
        artist.trim().to_string()
    };

    let folder_name = sanitize_folder_name(&final_artist, &final_title);
    let mut meta = SongMeta {
        title: final_title,
        artist: final_artist,
        album: snap.album,
        duration_ms: snap.duration_ms,
        source: source_name,
        source_id: None,
        offset_ms: 0,
        lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: None,
    };

    mark_internal_write(&state);
    let folder = save_song_bundle(&lyrics_dir, &mut meta, &lines, true)?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    broadcast_library_and_song(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

fn load_target_song(
    state: &AppState,
    folder_path: Option<&str>,
) -> Result<(LoadedSong, PathBuf), String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    if let Some(fp) = folder_path.filter(|s| !s.trim().is_empty()) {
        let p = verify_folder_within_library(&lyrics_dir, Path::new(fp))?;
        let song = load_song_from_folder(&p)?;
        return Ok((song, p));
    }
    let song = state
        .current_song
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "当前未加载任何歌曲".to_string())?;
    let p = PathBuf::from(&song.folder_path);
    Ok((song, p))
}

fn reload_after_edit(
    app: &AppHandle,
    state: &AppState,
    folder: &Path,
) -> Result<LoadedSong, String> {
    mark_internal_write(state);
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    write_library_index(&lyrics_dir);
    mark_internal_write(state);
    let reloaded = load_song_from_folder(folder)?;
    let is_playing_song = state
        .current_song
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| paths_same_dir(Path::new(&s.folder_path), folder))
        .unwrap_or(false);

    if is_playing_song {
        broadcast_song_only(app, state, Some(reloaded.clone()));
    }
    Ok(reloaded)
}

/// Inspect a saved song in the Main Window for viewing/editing WITHOUT changing
/// what the Desktop Overlay is currently playing.
#[tauri::command]
pub fn inspect_local_song(
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    load_song_from_folder(&folder)
}

#[tauri::command]
pub fn load_local_song(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    let loaded = load_song_from_folder(&folder)?;
    broadcast_song_only(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

#[tauri::command]
pub fn list_local_library(state: State<'_, AppState>) -> Vec<SongMeta> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap().lyrics_dir);
    list_local_songs(&lyrics_dir)
}

#[tauri::command]
pub async fn regenerate_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    force_japanese: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let detected = detect_song_language(&song.lines);
    if !force_japanese && matches!(detected, DetectedLanguage::Chinese | DetectedLanguage::Other) {
        return Err("当前歌曲识别为中文或非日语歌曲，已跳过注音以防误标".to_string());
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    if !force_japanese && detected == DetectedLanguage::Korean {
        // Korean songs only generate clean romaji (no top ruby)
        annotate_song_lines_with_options(
            &mut song.lines,
            &custom_readings,
            false,
            false,
            false,
            true,
            true,
        )?;
        save_roma_file(&folder, &song.lines)?;
        return reload_after_edit(&app, &state, &folder);
    }

    crate::annotator::init_annotator_async().await;

    let sync_roma = settings.auto_generate_romaji
        || song.lines.iter().any(|l| {
            l.romaji
                .as_deref()
                .map(crate::annotator::romaji::contains_kanji)
                .unwrap_or(false)
        });

    // Explicit user refresh/calibration overwrites ruby with latest dictionary & custom readings
    annotate_song_lines_with_options(
        &mut song.lines,
        &custom_readings,
        force_japanese,
        true,
        true,
        sync_roma,
        sync_roma,
    )?;

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    if sync_roma {
        save_roma_file(&folder, &song.lines)?;
    }
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub async fn regenerate_single_line_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    line_index: usize,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    crate::annotator::init_annotator_async().await;

    let custom_readings = load_custom_readings(&lyrics_dir);
    let line = song
        .lines
        .get_mut(line_index)
        .ok_or_else(|| "行号越界".to_string())?;
    let rubies = annotate_line(&line.text, &custom_readings)?;
    line.rubies = rubies;
    line.ruby_status = if line.rubies.is_empty() {
        RubyValidationStatus::None
    } else {
        RubyValidationStatus::Verified
    };

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub fn regenerate_romaji(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let lang = detect_song_language(&song.lines);
    let has_ruby = song.lines.iter().any(|l| !l.rubies.is_empty());

    match lang {
        DetectedLanguage::Korean => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() && contains_hangul(&line.text) {
                    line.romaji = Some(hangul_to_romaji(&line.text));
                }
            }
        }
        DetectedLanguage::Japanese => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() {
                    line.romaji = Some(generate_line_romaji(&line.text, &line.rubies));
                }
            }
        }
        _ if has_ruby => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() {
                    line.romaji = Some(generate_line_romaji(&line.text, &line.rubies));
                }
            }
        }
        _ => {
            return Err("当前歌曲识别为中文或非日/韩语歌曲，无需生成罗马音".to_string());
        }
    }

    mark_internal_write(&state);
    save_roma_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub fn update_ruby_span(
    app: AppHandle,
    state: State<'_, AppState>,
    line_index: usize,
    char_start: usize,
    char_end: usize,
    new_reading: String,
    save_to_global_dict: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let line = song
        .lines
        .get_mut(line_index)
        .ok_or_else(|| "行号越界".to_string())?;

    let chars: Vec<char> = line.text.chars().collect();
    if char_start >= char_end || char_end > chars.len() {
        return Err("注音字符索引越界".to_string());
    }
    let base: String = chars[char_start..char_end].iter().collect();

    // Remove overlapping spans in this range
    line.rubies
        .retain(|r| r.char_end <= char_start || r.char_start >= char_end);

    if !new_reading.trim().is_empty() {
        line.rubies.push(RubySpan {
            char_start,
            char_end,
            base: base.clone(),
            reading: new_reading.trim().to_string(),
        });
        line.rubies.sort_by_key(|r| r.char_start);
        if save_to_global_dict {
            upsert_custom_reading(&lyrics_dir, &base, new_reading.trim())?;
        }
    }

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportTemplateResult {
    pub path: String,
    pub content: String,
    pub song: Option<LoadedSong>,
}

#[tauri::command]
pub fn export_translation_template(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_path: Option<String>,
) -> Result<ExportTemplateResult, String> {
    let (song, folder) = load_target_song(&state, folder_path.as_deref())?;
    mark_internal_write(&state);
    let (path, content) = export_ai_translation_template(&folder, &song.meta, &song.lines)?;
    let reloaded = reload_after_edit(&app, &state, &folder).ok();
    Ok(ExportTemplateResult {
        path: path.to_string_lossy().to_string(),
        content,
        song: reloaded,
    })
}

#[tauri::command]
pub fn set_song_offset(
    app: AppHandle,
    state: State<'_, AppState>,
    offset_ms: i64,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    mark_internal_write(&state);
    update_song_offset(&folder, offset_ms)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub fn set_player_global_offset(
    app: AppHandle,
    state: State<'_, AppState>,
    player_key: String,
    offset_ms: i64,
) -> Result<AppSettings, String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap();
        guard.set_player_offset(&player_key, offset_ms);
        guard.clone()
    };
    save_settings(&state.data_root, &updated)?;
    let _ = app.emit("settings-updated", &updated);
    Ok(updated)
}

#[tauri::command]
pub fn manual_sync_position(state: State<'_, AppState>, position_ms: u64) {
    state.player.manual_sync_position(position_ms);
}

#[tauri::command]
pub fn open_path_in_explorer(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        let _ = fs::create_dir_all(&p);
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&p)
            .spawn()
            .map_err(|e| format!("打开资源管理器失败: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn open_search_log(state: State<'_, AppState>) -> Result<String, String> {
    let path = search_log_path(&state.data_root);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if !path.exists() {
        let _ = fs::write(&path, "# LrcStudio 搜索匹配诊断日志\n");
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(path.parent().unwrap_or(&state.data_root))
            .spawn()
            .map_err(|e| format!("打开日志目录失败: {e}"))?;
    }
    Ok(path.to_string_lossy().to_string())
}

fn resolve_companion_path(folder: &str, file_kind: &str) -> Result<PathBuf, String> {
    let name = match file_kind {
        "lyric" => LYRIC_FILE,
        "trans" => TRANS_FILE,
        "ruby" => RUBY_FILE,
        "roma" => ROMA_FILE,
        other => return Err(format!("不支持的文件类型: {other}")),
    };
    Ok(Path::new(folder).join(name))
}

#[tauri::command]
pub fn read_raw_companion_file(
    state: State<'_, AppState>,
    file_kind: String,
    folder_path: Option<String>,
) -> Result<String, String> {
    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    let path = resolve_companion_path(&folder.to_string_lossy(), &file_kind)?;
    Ok(fs::read_to_string(path).unwrap_or_default())
}

#[tauri::command]
pub fn save_raw_companion_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_kind: String,
    content: String,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    let path = resolve_companion_path(&folder.to_string_lossy(), &file_kind)?;
    mark_internal_write(&state);
    fs::write(&path, content).map_err(|e| format!("写入文件失败: {e}"))?;
    reload_after_edit(&app, &state, &folder)
}

/// Auto-load or auto-fetch lyrics when the monitored player switches to a new track.
/// Guarded by `generation` so slow in-flight network fetches from a previously skipped song
/// can NEVER overwrite the currently playing song!
pub async fn handle_track_changed(
    app: &AppHandle,
    generation: u64,
    source_app_id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
) {
    let state = app.state::<AppState>();
    let is_current = || state.track_generation.load(Ordering::SeqCst) == generation;
    let settings = state.settings.lock().unwrap().clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);

    // 1. Always check local library first (user/AI edits take highest priority!)
    if let Some(folder) = find_local_song_folder(&lyrics_dir, &artist, &title) {
        if let Ok(loaded) = load_song_from_folder(&folder) {
            if !is_current() {
                return;
            }
            *state.fetch_status.lock().unwrap() = "ready".to_string();
            let _ = app.emit("song-status", "ready");
            broadcast_song_only(app, &state, Some(loaded));
            return;
        }
    }

    if !is_current() {
        return;
    }

    // 2. Clear previous song's lyrics immediately so old lyrics NEVER keep playing on the new track!
    *state.current_song.lock().unwrap() = None;
    let _ = app.emit("song-loaded", &Option::<LoadedSong>::None);
    *state.fetch_status.lock().unwrap() = "loading".to_string();
    let _ = app.emit("song-status", "loading");

    let outcome = sources::auto_fetch_best_with_options(
        &state.http,
        &title,
        &artist,
        &album,
        duration_ms,
        &source_app_id,
        &settings.preferred_lyric_source,
    )
    .await;
    append_search_log(&state.data_root, &outcome.diagnostic_log);

    if !is_current() {
        return;
    }

    match outcome.result {
        Ok(mut fetched) => {
            if settings.auto_generate_ruby
                && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
            {
                crate::annotator::init_annotator_async().await;
            }
            let custom_readings = load_custom_readings(&lyrics_dir);
            // Run CPU-bound Lindera/JMdict annotation off the async worker thread
            let lines_in = std::mem::take(&mut fetched.lines);
            let auto_ruby = settings.auto_generate_ruby;
            let auto_roma = settings.auto_generate_romaji;
            let annotated_lines = tokio::task::spawn_blocking(move || {
                let mut l = lines_in;
                let _ = annotate_song_lines(&mut l, &custom_readings, false, auto_ruby, auto_roma, false);
                l
            })
            .await
            .unwrap_or_default();
            fetched.lines = annotated_lines;

            let folder_name = sanitize_folder_name(&artist, &title);
            let mut meta = SongMeta {
                title: title.clone(),
                artist: artist.clone(),
                album: if album.is_empty() {
                    fetched.album
                } else {
                    album
                },
                duration_ms: if duration_ms > 0 {
                    duration_ms
                } else {
                    fetched.duration_ms
                },
                source: fetched.source,
                source_id: Some(fetched.source_id),
                offset_ms: 0,
                lyric_type: fetched.lyric_type,
                folder_name,
                song_number: None,
                updated_at: Utc::now().to_rfc3339(),
                cover_url: fetched.cover_url,
            };

            mark_internal_write(&state);
            let saved = save_song_bundle(&lyrics_dir, &mut meta, &fetched.lines, false)
                .and_then(|folder| load_song_from_folder(&folder));
            mark_internal_write(&state);

            if !is_current() {
                return;
            }

            match saved {
                Ok(loaded) => {
                    *state.fetch_status.lock().unwrap() = "ready".to_string();
                    let _ = app.emit("song-status", "ready");
                    broadcast_library_and_song(app, &state, Some(loaded));
                }
                Err(err) => {
                    let msg = format!("error: {err}");
                    *state.fetch_status.lock().unwrap() = msg.clone();
                    let _ = app.emit("song-status", msg);
                    broadcast_song_only(app, &state, None);
                }
            }
        }
        Err(_) => {
            *state.fetch_status.lock().unwrap() = "not_found".to_string();
            let _ = app.emit("song-status", "not_found");
            broadcast_song_only(app, &state, None);
        }
    }
}
