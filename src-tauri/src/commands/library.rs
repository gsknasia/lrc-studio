use std::fs;
use std::sync::atomic::Ordering::SeqCst;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};
use serde::Serialize;

use crate::commands::{
    publish_selection, refresh_library, load_target_song, mark_internal_write,
    reload_after_edit, resolve_target_folder, safe_child_folder, AppState,
};
use crate::model::{AppSettings, LoadedSong, LyricType, RawFilesPresent, SongMeta};
use crate::storage::{
    create_no_lyrics_song, load_local_recording, list_local_songs, load_song_from_folder,
    save_settings, search_log_path, update_song_no_lyrics, update_song_offset, LYRIC_FILE,
    ROMA_FILE, RUBY_FILE, TRANS_FILE, META_FILE,
};

/// Inspect a saved song in the Main Window for viewing/editing WITHOUT changing
/// what the Desktop Overlay is currently playing.
#[tauri::command(async)]
pub fn inspect_local_song(
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    inspect_song_folder(&folder)
}

/// Inspection is an editor operation, not playback publication. Recover a
/// readable but unparseable local lyric as a raw-only editor view so it can be
/// repaired even after the application restarts. Do not weaken strict playback.
fn inspect_song_folder(folder: &Path) -> Result<LoadedSong, String> {
    let _guard = crate::storage::transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    crate::storage::transaction::recover(folder).map_err(|e| e.to_string())?;
    let failure = match crate::storage::load_song_locked(folder) {
        Ok(song) => return Ok(song),
        Err(err) => err,
    };
    if !crate::storage::transaction::safe_dir(folder) {
        return Err(failure);
    }
    // Enforce the same size/encoding/regular-file limits as raw editing.
    let raw = crate::storage::read_optional(&folder.join(LYRIC_FILE))?
        .ok_or_else(|| failure.clone())?;
    let folder_name = folder.file_name().ok_or("Invalid song folder")?.to_string_lossy().into_owned();
    let parsed_num = crate::storage::parse_folder_number(&folder_name);
    let mut warnings = vec![format!("歌词暂时无法解析，可在原始文件编辑器中修复 lyric.lrc: {failure}")];
    let mut meta = match crate::storage::read_optional(&folder.join(META_FILE))? {
        Some(text) => match serde_json::from_str::<SongMeta>(crate::storage::strip_bom(&text)) {
            Ok(meta) => meta,
            Err(err) => {
                warnings.push(format!("meta.json 无法解析，暂显示目录名: {err}"));
                raw_only_meta(&folder_name, parsed_num, &raw)
            }
        },
        None => raw_only_meta(&folder_name, parsed_num, &raw),
    };
    meta.folder_name = folder_name;
    meta.song_number = parsed_num.or(meta.song_number);
    meta.cover_url = meta.cover_url.as_deref().and_then(crate::sources::safe_cover_url);
    let present = |name: &str| {
        let path = folder.join(name);
        path.is_file() && crate::storage::ensure_regular(&path).is_ok()
    };
    Ok(LoadedSong {
        read_warnings: warnings,
        meta,
        folder_path: folder.to_string_lossy().into_owned(),
        lines: Vec::new(),
        has_ruby_warnings: false,
        raw_files_present: RawFilesPresent {
            lyric: true, trans: present(TRANS_FILE), ruby: present(RUBY_FILE), roma: present(ROMA_FILE),
        },
    })
}

fn raw_only_meta(folder_name: &str, song_number: Option<u32>, raw: &str) -> SongMeta {
    let embedded_offset_ms = crate::model::lrc::extract_lrc_offset_ms(raw);
    SongMeta {
        title: folder_name.to_owned(), artist: String::new(), album: String::new(),
        duration_ms: 0, source: "local".to_owned(), source_id: None,
        offset_ms: embedded_offset_ms.unwrap_or_default(), embedded_offset_ms,
        lyric_type: LyricType::Line, folder_name: folder_name.to_owned(), song_number,
        updated_at: String::new(), cover_url: None, no_lyrics: false,
    }
}

#[tauri::command(async)]
pub fn load_local_song(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let generation = state.track_generation.load(SeqCst);
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    let loaded = load_song_from_folder(&folder)?;
    publish_selection(&app, &state, generation, "ready", Some(loaded.clone()), true)?;
    Ok(loaded)
}

#[tauri::command]
pub async fn list_local_library(state: State<'_, AppState>) -> Result<Vec<SongMeta>, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    tauri::async_runtime::spawn_blocking(move || list_local_songs(&lyrics_dir))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn clear_library_calibration(
    app: AppHandle,
    lyrics_dir: String,
) -> Result<crate::storage::OffsetReset, String> {
    tokio::task::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
        if current != lyrics_dir {
            return Err("Lyrics directory changed".into());
        }
        let root = PathBuf::from(&current);
        let _serial = state.calibration.lock().unwrap_or_else(|e| e.into_inner());
        mark_internal_write(&state);
        let mut report = crate::storage::reset_library_offsets(&root)?;
        mark_internal_write(&state);

        let live_dir = PathBuf::from(
            &state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir,
        );
        if live_dir == root {
            let path = state.current_song.lock().unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .filter(|song| report.changed.contains_key(&song.meta.folder_name))
                .map(|song| PathBuf::from(&song.folder_path));
            let mut refreshed = false;
            if let Some(path) = path {
                let reload = super::verify_folder_within_library(&live_dir, &path)
                    .and_then(|path| reload_after_edit(&app, &state, &path));
                match reload {
                    Ok(_) => refreshed = true,
                    Err(err) => {
                        // Offsets are already durable. Preserve the complete report
                        // rather than misreport a failed write because refresh failed.
                        report.skipped.push(format!("当前歌词已重置，重新加载失败: {err}"));
                    }
                }
            }
            if !refreshed && !report.changed.is_empty() {
                refresh_library(&app);
            }
        }
        Ok(report)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn set_song_offset(
    app: AppHandle,
    state: State<'_, AppState>,
    offset_ms: i64,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    mark_internal_write(&state);
    let _serial = state.calibration.lock().unwrap_or_else(|e| e.into_inner());
    update_song_offset(&folder, offset_ms)?;
    reload_after_edit(&app, &state, &folder)
}

fn matches_track(title: &str, artist: &str, other_title: &str, other_artist: &str) -> bool {
    !title.trim().is_empty()
        && title.trim().eq_ignore_ascii_case(other_title.trim())
        && artist.trim().eq_ignore_ascii_case(other_artist.trim())
}


/// Reset `current_song` back to the locally stored song matching the current SMTC playing track
/// (or `None` if the playing track has no local lyrics yet). Used when returning from a manually
/// loaded library song without waiting for a new track change.
#[tauri::command(async)]
pub fn reset_to_playing_track(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<LoadedSong>, String> {
    let generation = state.track_generation.load(SeqCst);
    let snap = state.player.snapshot_light();
    if !snap.connected || snap.title.trim().is_empty() {
        publish_selection(&app, &state, generation, "idle", None, true)?;
        return Ok(None);
    }
    let root = PathBuf::from(state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone());
    let result = load_local_recording(&root, &snap.artist, &snap.title, &snap.album, snap.duration_ms);
    if state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir != root.to_string_lossy()
        || !state.player.still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album) {
        return Err("Track or library changed".into());
    }
    let loaded = result?;
    publish_selection(&app, &state, generation, if loaded.is_some() { "ready" } else { "not_found" }, loaded.clone(), true)?;
    if loaded.is_none() {
        // Playback's auto-load updates this same lock and generation together.
        // Don't erase a newer track's bookkeeping if it won the race.
        let mut last = state.last_loaded_track_key.lock().unwrap_or_else(|e| e.into_inner());
        if state.track_generation.load(SeqCst) == generation.wrapping_add(1) {
            *last = Default::default();
        }
    }
    Ok(loaded)
}

/// Mark or unmark a song as having no lyrics (e.g. instrumental tracks).
/// Works on already-loaded/library songs, explicit title/artist from the import form,
/// and currently playing tracks not yet in the library.
#[tauri::command(async)]
pub fn set_song_no_lyrics(
    app: AppHandle,
    state: State<'_, AppState>,
    no_lyrics: bool,
    folder_path: Option<String>,
    title: Option<String>,
    artist: Option<String>,
) -> Result<LoadedSong, String> {
    let generation = state.track_generation.load(SeqCst);
    let explicit_folder = folder_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let explicit_title = title.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(target_folder) = explicit_folder {
        let (_, folder) = load_target_song(&state, Some(target_folder))?;
        mark_internal_write(&state);
        update_song_no_lyrics(&folder, no_lyrics)?;
        return reload_after_edit(&app, &state, &folder);
    }

    if let Some(raw_title) = explicit_title {
        if !no_lyrics {
            return Err("当前未加载任何歌曲".to_string());
        }
        let raw_artist = artist.as_deref().map(str::trim).unwrap_or("");
        let snap = state.player.snapshot_light();
        let matches_player = snap.connected && matches_track(&snap.title, &snap.artist, raw_title, raw_artist);
        let (album, duration_ms) = if matches_player {
            (snap.album.as_str(), snap.duration_ms)
        } else {
            ("", 0)
        };
        let lyrics_dir = PathBuf::from(
            &state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir,
        );
        mark_internal_write(&state);
        let folder = create_no_lyrics_song(&lyrics_dir, raw_title, raw_artist, album, duration_ms)?;
        mark_internal_write(&state);
        let loaded = load_song_from_folder(&folder)?;
        refresh_library(&app);
        if matches_player && state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir == lyrics_dir.to_string_lossy()
            && state.player.still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album) {
            let _ = publish_selection(&app, &state, generation, "ready", Some(loaded.clone()), true);
        }
        return Ok(loaded);
    }

    let has_current = state
        .current_song
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some();

    if has_current {
        let (_, folder) = load_target_song(&state, None)?;
        mark_internal_write(&state);
        update_song_no_lyrics(&folder, no_lyrics)?;
        return reload_after_edit(&app, &state, &folder);
    }

    if !no_lyrics {
        return Err("当前未加载任何歌曲".to_string());
    }

    let snap = state.player.snapshot_light();
    if !snap.connected || snap.title.trim().is_empty() {
        return Err("当前没有正在播放或编辑的歌曲".to_string());
    }

    let lyrics_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    if state.track_generation.load(SeqCst) != generation
        || !state
            .player
            .still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album)
    {
        return Err("Track changed".into());
    }
    mark_internal_write(&state);
    let folder = create_no_lyrics_song(
        &lyrics_dir,
        &snap.title,
        &snap.artist,
        &snap.album,
        snap.duration_ms,
    )?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    refresh_library(&app);
    if state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir == lyrics_dir.to_string_lossy()
        && state.player.still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album) {
        let _ = publish_selection(&app, &state, generation, "ready", Some(loaded.clone()), true);
    }
    Ok(loaded)
}

#[tauri::command(async)]
pub fn set_player_global_offset(
    _app: AppHandle,
    state: State<'_, AppState>,
    player_key: String,
    offset_ms: i64,
) -> Result<AppSettings, String> {
    let next = {
        let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        next.set_player_offset(&player_key, offset_ms);
        save_settings(&state.data_root, &next)?;
        super::commit_settings_revision(
            &state,
            &mut next,
            super::PendingSettingsEffects {
                emit_ui: true,
                ..Default::default()
            },
        );
        next
    };
    super::notify_settings_applier(&state);
    Ok(next)
}

#[tauri::command]
pub fn manual_sync_position(state: State<'_, AppState>, position_ms: u64) {
    state.player.manual_sync_position(position_ms);
}

#[tauri::command(async)]
pub fn open_path_in_explorer(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let root = PathBuf::from(state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone());
    let p = explorer_folder(&root, Path::new(&path))?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&p)
            .spawn()
            .map_err(|e| format!("打开资源管理器失败: {e}"))?;
    }
    Ok(())
}

#[tauri::command(async)]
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

fn resolve_companion_path(folder: &Path, file_kind: &str) -> Result<PathBuf, String> {
    let name = match file_kind {
        "lyric" => LYRIC_FILE,
        "trans" => TRANS_FILE,
        "ruby" => RUBY_FILE,
        "roma" => ROMA_FILE,
        other => return Err(format!("不支持的文件类型: {other}")),
    };
    Ok(folder.join(name))
}

#[tauri::command(async)]
pub fn read_raw_companion_file(
    state: State<'_, AppState>,
    file_kind: String,
    folder_path: Option<String>,
) -> Result<String, String> {
    let folder = resolve_target_folder(&state, folder_path.as_deref())?;
    let path = resolve_companion_path(&folder, &file_kind)?;
    let _guard = crate::storage::transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    crate::storage::transaction::recover(&folder).map_err(|e| e.to_string())?;
    Ok(crate::storage::read_optional(&path)?.unwrap_or_default())
}

#[derive(Serialize)]
pub struct RawCompanionSaveResult {
    pub song: Option<LoadedSong>,
    pub reload_warning: Option<String>,
}

#[tauri::command(async)]
pub fn save_raw_companion_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_kind: String,
    content: String,
    original: String,
    folder_path: Option<String>,
) -> Result<RawCompanionSaveResult, String> {
    let folder = resolve_target_folder(&state, folder_path.as_deref())?;
    let path = resolve_companion_path(&folder, &file_kind)?;
    mark_internal_write(&state);
    crate::storage::save_checked(&path, &original, &content)?;
    match reload_after_edit(&app, &state, &folder) {
        Ok(song) => Ok(RawCompanionSaveResult { song: Some(song), reload_warning: None }),
        Err(err) => {
            refresh_library(&app);
            Ok(RawCompanionSaveResult { song: None, reload_warning: Some(err) })
        }
    }
}

#[cfg(test)]
mod playback_tests {
    use super::*;

    #[test]
    fn identity_does_not_treat_missing_artist_as_wildcard() {
        assert!(matches_track(" Echo ", "ALPHA", "echo", " Alpha "));
        assert!(!matches_track("Echo", "", "Echo", "Alpha"));
        assert!(!matches_track("Echo", "Alpha", "Echo", ""));
        assert!(matches_track("Echo", "", "Echo", ""));
        assert!(!matches_track("", "Alpha", "", "Alpha"));
        assert!(!matches_track("Echo", "Alpha", "Echo", "Gamma"));
        assert!(!matches_track("Echo", "Alpha", "Echo", "Alpha Duo"));
        assert!(!matches_track("Echo", "Alpha", "Other", "Alpha"));
    }

    #[test]
    fn malformed_lyric_is_inspectable_and_repairable_without_playback() {
        let root = std::env::temp_dir().join(format!(
            "lrc-raw-repair-{}-{}", std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        let folder = create_no_lyrics_song(&root, "Example", "Artist", "", 0).unwrap();
        let path = folder.join(LYRIC_FILE);
        let malformed = format!("[00:01]{}", "x".repeat(64*1024));
        fs::write(&path, &malformed).unwrap();
        assert!(load_song_from_folder(&folder).is_err());
        let inspected = inspect_song_folder(&folder).unwrap();
        assert_eq!(inspected.meta.title, "Example");
        assert!(inspected.lines.is_empty() && inspected.raw_files_present.lyric);
        assert!(!inspected.read_warnings.is_empty());
        assert_eq!(crate::storage::read_optional(&path).unwrap().as_deref(), Some(malformed.as_str()));
        crate::storage::save_checked(&path, &malformed, "[00:01]Fixed").unwrap();
        assert_eq!(load_song_from_folder(&folder).unwrap().lines[0].text, "Fixed");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_distinguishes_missing_unreadable_and_repaired_lyrics() {
        let root = std::env::temp_dir().join(format!(
            "lrc-restore-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        assert!(load_local_recording(&root, "Alpha", "Echo", "", 0).unwrap().is_none());
        let folder = create_no_lyrics_song(&root, "Echo", "Alpha Duo", "", 0).unwrap();
        assert!(load_local_recording(&root, "Alpha", "Echo", "", 0).unwrap().is_none());
        let path = folder.join(LYRIC_FILE);
        let original = fs::read(&path).unwrap();
        fs::write(&path, [255]).unwrap();
        assert!(load_local_recording(&root, "Alpha Duo", "Echo", "", 0).is_err());
        fs::write(&path, original).unwrap();
        let restored = load_local_recording(&root, "Alpha Duo", "Echo", "", 0).unwrap().unwrap();
        assert!(restored.meta.no_lyrics);
        fs::remove_dir_all(root).unwrap();
    }
}

fn explorer_folder(root: &Path, input: &Path) -> Result<PathBuf, String> {
    if !input.is_absolute() || input.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err("Invalid folder".into());
    }
    #[cfg(windows)]
    for path in [root, input] {
        use std::path::Prefix::{Disk, UNC, VerbatimDisk, VerbatimUNC};
        if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
            if matches!(p.kind(), Disk(_) | VerbatimDisk(_) | UNC(_, _) | VerbatimUNC(_, _))) {
            return Err("Only disk and UNC folders are supported".into());
        }
    }
    let canonical = fs::canonicalize(input).map_err(|e| e.to_string())?;
    let base = fs::canonicalize(root).map_err(|e| e.to_string())?;
    if !canonical.is_dir() || (canonical != base && canonical.parent() != Some(&base)) {
        return Err("Not a library folder".into());
    }
    #[cfg(windows)]
    { return explorer_windows_path(&canonical); }
    #[cfg(not(windows))]
    Ok(canonical)
}

#[cfg(windows)]
fn explorer_windows_path(canonical: &Path) -> Result<PathBuf, String> {
    use std::path::{Component, Prefix};
    let path = canonical.to_str().ok_or("Invalid path")?;
    match canonical.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::VerbatimUNC(_, _) => {
                let rest = path.get(8..).ok_or("Invalid UNC path")?;
                Ok(PathBuf::from(format!(r"\\{rest}")))
            }
            Prefix::VerbatimDisk(_) => Ok(PathBuf::from(path.get(4..).ok_or("Invalid drive")?)),
            Prefix::Disk(_) | Prefix::UNC(_, _) => Ok(canonical.to_owned()),
            _ => Err("Invalid drive or UNC prefix".into()),
        },
        _ => Err("Invalid path".into()),
    }
}

#[cfg(windows)]
#[test]
fn explorer_accepts_canonical_disk_and_unc_paths_not_device_paths() {
    assert_eq!(explorer_windows_path(Path::new(r"\\?\C:\Lyrics\Song")).unwrap(),
        PathBuf::from(r"C:\Lyrics\Song"));
    assert_eq!(explorer_windows_path(Path::new(r"\\?\UNC\server\share\Lyrics")).unwrap(),
        PathBuf::from(r"\\server\share\Lyrics"));
    assert!(explorer_windows_path(Path::new(r"\\.\COM1")).is_err());
}

#[test]
fn explorer_only_opens_existing_library_directories() {
    let root = std::env::temp_dir().join(format!("explorer-{}", std::process::id()));
    fs::create_dir_all(root.join("song/sub")).unwrap();
    fs::write(root.join("file"), b"").unwrap();
    assert!(explorer_folder(&root, &root).is_ok());
    assert!(explorer_folder(&root, &root.join("song")).is_ok());
    for path in ["file", "missing", "..", "song/sub"] {
        assert!(explorer_folder(&root, &root.join(path)).is_err());
        assert!(super::verify_folder_within_library(&root, &root.join(path)).is_err());
    }
    assert!(super::verify_folder_within_library(&root, &root).is_err());
    fs::remove_dir_all(root).unwrap();
}
