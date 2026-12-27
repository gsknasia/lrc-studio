use std::fs;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, State};

use crate::commands::{
    broadcast_library_and_song, broadcast_song_only, load_target_song, mark_internal_write,
    reload_after_edit, safe_child_folder, AppState,
};
use crate::model::{AppSettings, LoadedSong, SongMeta};
use crate::storage::{
    create_no_lyrics_song, load_local_recording, list_local_songs, load_song_from_folder,
    save_settings, search_log_path, update_song_no_lyrics, update_song_offset, LYRIC_FILE,
    ROMA_FILE, RUBY_FILE, TRANS_FILE,
};

/// Inspect a saved song in the Main Window for viewing/editing WITHOUT changing
/// what the Desktop Overlay is currently playing.
#[tauri::command]
pub fn inspect_local_song(
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    load_song_from_folder(&folder)
}

#[tauri::command]
pub fn load_local_song(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_name: String,
) -> Result<LoadedSong, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    let folder = safe_child_folder(&lyrics_dir, &folder_name)?;
    let loaded = load_song_from_folder(&folder)?;
    broadcast_song_only(&app, &state, Some(loaded.clone()));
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
    state: State<'_, AppState>,
    lyrics_dir: String,
) -> Result<crate::storage::OffsetReset, String> {
    let current = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
    if current != lyrics_dir { return Err("Lyrics directory changed".into()); }
    let root = PathBuf::from(current);
    let dir = root.clone();
    mark_internal_write(&state);
    let report = tokio::task::spawn_blocking(move || crate::storage::reset_library_offsets(&dir))
        .await.map_err(|e| e.to_string())??;
    mark_internal_write(&state);
    let mut active = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(song) = active.as_mut() {
        if let Some(offset) = report.changed.get(&song.meta.folder_name) {
            if crate::commands::paths_same_dir(Path::new(&song.folder_path), &root.join(&song.meta.folder_name)) {
                song.meta.offset_ms = offset.unwrap_or_default();
                song.meta.embedded_offset_ms = *offset;
                let _ = app.emit("song-loaded", Some(song.clone()));
            }
        }
    }
    Ok(report)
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

fn matches_track(title: &str, artist: &str, other_title: &str, other_artist: &str) -> bool {
    !title.trim().is_empty()
        && title.trim().eq_ignore_ascii_case(other_title.trim())
        && (artist.trim().is_empty()
            || other_artist.trim().is_empty()
            || artist.trim().eq_ignore_ascii_case(other_artist.trim()))
}


/// Reset `current_song` back to the locally stored song matching the current SMTC playing track
/// (or `None` if the playing track has no local lyrics yet). Used when returning from a manually
/// loaded library song without waiting for a new track change.
#[tauri::command]
pub fn reset_to_playing_track(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<LoadedSong>, String> {
    let snap = state.player.snapshot_light();
    if !snap.connected || snap.title.trim().is_empty() {
        *state
            .fetch_status
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = "idle".to_string();
        let _ = app.emit("song-status", "idle");
        broadcast_song_only(&app, &state, None);
        return Ok(None);
    }

    let lyrics_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    if let Some(loaded) = load_local_recording(&lyrics_dir, &snap.artist, &snap.title, &snap.album, snap.duration_ms)? {
        *state
            .fetch_status
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = "ready".to_string();
        let _ = app.emit("song-status", "ready");
        broadcast_song_only(&app, &state, Some(loaded.clone()));
        return Ok(Some(loaded));
    }

    *state
        .fetch_status
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = "not_found".to_string();
    let _ = app.emit("song-status", "not_found");
    broadcast_song_only(&app, &state, None);
    Ok(None)
}

/// Mark or unmark a song as having no lyrics (e.g. instrumental tracks).
/// Works on already-loaded/library songs, explicit title/artist from the import form,
/// and currently playing tracks not yet in the library.
#[tauri::command]
pub fn set_song_no_lyrics(
    app: AppHandle,
    state: State<'_, AppState>,
    no_lyrics: bool,
    folder_path: Option<String>,
    title: Option<String>,
    artist: Option<String>,
) -> Result<LoadedSong, String> {
    let explicit_folder = folder_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let explicit_title = title.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(target_folder) = explicit_folder {
        let (_, folder) = load_target_song(&state, Some(target_folder))?;
        mark_internal_write(&state);
        update_song_no_lyrics(&folder, no_lyrics)?;
        let reloaded = reload_after_edit(&app, &state, &folder)?;
        let lyrics_dir = PathBuf::from(
            &state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir,
        );
        let lib = list_local_songs(&lyrics_dir);
        let _ = app.emit_to("main", "library-updated", &lib);
        return Ok(reloaded);
    }

    if let Some(raw_title) = explicit_title {
        if !no_lyrics {
            return Err("当前未加载任何歌曲".to_string());
        }
        let raw_artist = artist.as_deref().map(str::trim).unwrap_or("");
        let snap = state.player.snapshot_light();
        let matches_player = matches_track(&snap.title, &snap.artist, raw_title, raw_artist);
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
        if matches_player {
            *state
                .fetch_status
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = "ready".to_string();
            let _ = app.emit("song-status", "ready");
            broadcast_library_and_song(&app, &state, Some(loaded.clone()));
        } else {
            let lib = list_local_songs(&lyrics_dir);
            let _ = app.emit_to("main", "library-updated", &lib);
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
        let reloaded = reload_after_edit(&app, &state, &folder)?;
        let lyrics_dir = PathBuf::from(
            &state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir,
        );
        let lib = list_local_songs(&lyrics_dir);
        let _ = app.emit_to("main", "library-updated", &lib);
        return Ok(reloaded);
    }

    if !no_lyrics {
        return Err("当前未加载任何歌曲".to_string());
    }

    let snap = state.player.snapshot_light();
    if snap.title.trim().is_empty() {
        return Err("当前没有正在播放或编辑的歌曲".to_string());
    }

    let lyrics_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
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
    *state
        .fetch_status
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = "ready".to_string();
    let _ = app.emit("song-status", "ready");
    broadcast_library_and_song(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

#[tauri::command]
pub fn set_player_global_offset(
    app: AppHandle,
    state: State<'_, AppState>,
    player_key: String,
    offset_ms: i64,
) -> Result<AppSettings, String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        next.set_player_offset(&player_key, offset_ms);
        save_settings(&state.data_root, &next)?;
        *guard = next.clone();
        next
    };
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
    Ok(crate::storage::read_optional(&path)?.unwrap_or_default())
}

#[tauri::command]
pub fn save_raw_companion_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_kind: String,
    content: String,
    original: String,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    let path = resolve_companion_path(&folder.to_string_lossy(), &file_kind)?;
    mark_internal_write(&state);
    crate::storage::save_checked(&path, &original, &content)?;
    reload_after_edit(&app, &state, &folder)
}

#[cfg(test)]
mod playback_tests {
    use super::*;

    #[test]
    fn identity_checks_both_fields_when_available() {
        assert!(matches_track(" Echo ", "ALPHA", "echo", " Alpha "));
        assert!(matches_track("Echo", "", "Echo", "Alpha"));
        assert!(matches_track("Echo", "Alpha", "Echo", ""));
        assert!(!matches_track("", "Alpha", "", "Alpha"));
        assert!(!matches_track("Echo", "Alpha", "Echo", "Gamma"));
        assert!(!matches_track("Echo", "Alpha", "Echo", "Alpha Duo"));
        assert!(!matches_track("Echo", "Alpha", "Other", "Alpha"));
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
