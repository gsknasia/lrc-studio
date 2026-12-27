use std::fs;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Emitter, State};

use crate::commands::{
    broadcast_library_and_song, broadcast_song_only, load_target_song, mark_internal_write,
    reload_after_edit, safe_child_folder, AppState,
};
use crate::model::{AppSettings, LoadedSong, SongMeta};
use crate::storage::{
    create_no_lyrics_song, list_local_songs, load_song_from_folder, save_settings,
    search_log_path, update_song_no_lyrics, update_song_offset, LYRIC_FILE, ROMA_FILE, RUBY_FILE,
    TRANS_FILE,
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
pub fn list_local_library(state: State<'_, AppState>) -> Vec<SongMeta> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    list_local_songs(&lyrics_dir)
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

/// Mark or unmark a song as having no lyrics (e.g. instrumental tracks).
/// Works both on already-loaded/library songs and on currently playing tracks not yet in the library.
#[tauri::command]
pub fn set_song_no_lyrics(
    app: AppHandle,
    state: State<'_, AppState>,
    no_lyrics: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let has_target = folder_path
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        || state
            .current_song
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some();

    if has_target {
        let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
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
