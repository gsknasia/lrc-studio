use std::path::Path;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{
    apply_auto_start, apply_global_shortcut, apply_main_window_title, apply_main_window_zoom,
    apply_overlay_window_state, apply_pinned_position, capture_overlay_geometry,
    restore_overlay_geometry, save_window_settings, AppState, InitialStatePayload, OverlayInitialStatePayload,
};
use crate::gpu::GpuAdapterInfo;
use crate::model::{AppSettings, PlayerSnapshot};
use crate::storage::{list_local_songs, save_settings};

#[tauri::command]
pub fn get_overlay_initial_state(state: State<'_, AppState>) -> OverlayInitialStatePayload {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let snap = state.player.snapshot_light();
    let current_song = state.current_song.lock().unwrap_or_else(|e| e.into_inner()).clone();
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
pub fn list_gpu_adapters() -> Vec<GpuAdapterInfo> {
    crate::gpu::list_gpu_adapters()
}

#[tauri::command]
pub fn restart_app(
    app: AppHandle,
    state: State<'_, AppState>,
    gpu_preference: String,
) -> Result<(), String> {
    save_window_settings(&app, &state, |live| {
        if live.gpu_preference != gpu_preference {
            return Err("GPU selection has not been saved yet".into());
        }
        Ok(())
    })?;
    app.restart()
}

#[tauri::command]
pub fn get_initial_state(state: State<'_, AppState>) -> InitialStatePayload {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut player = state.player.snapshot();
    let current_song = state.current_song.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if player.connected && player.duration_ms == 0 {
        if let Some(ref song) = current_song {
            if song.meta.duration_ms > 0
                && crate::matching::gate::local_match(
                    &player.title, &player.artist, &player.album, 0, &song.meta,
                )
            {
                player.duration_ms = song.meta.duration_ms;
            }
        }
    }
    let fetch_status = state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()).clone();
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
    let previous = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let directory_changed = previous.lyrics_dir != new_settings.lyrics_dir;
    if directory_changed {
        let dir = Path::new(&new_settings.lyrics_dir);
        if !dir.is_absolute() || dir.parent().is_none() {
            return Err("Choose an absolute lyrics directory, not a drive root".into());
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::read_dir(dir).map_err(|e| e.to_string())?;
        if !crate::storage::dir_is_writable(dir) {
            return Err(format!("Cannot write to {}", dir.display()));
        }
    }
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
    let startup_changed = previous.auto_start != new_settings.auto_start;
    let shortcut_changed = previous.global_shortcut_enabled != new_settings.global_shortcut_enabled;
    if shortcut_changed {
        apply_global_shortcut(&app, new_settings.global_shortcut_enabled)?;
    }
    // A player offset update may have completed during directory validation.
    let mut live = state.settings.lock().unwrap_or_else(|e| e.into_inner());
    new_settings.player_offsets = live.player_offsets.clone();
    new_settings.global_offset_ms = live.global_offset_ms;
    let persist = || -> Result<(), String> {
        if startup_changed {
            apply_auto_start(new_settings.auto_start)?;
        }
        if let Err(err) = save_settings(&state.data_root, &new_settings) {
            if startup_changed {
                apply_auto_start(previous.auto_start)?;
            }
            return Err(err);
        }
        Ok(())
    };
    if let Err(err) = persist() {
        drop(live);
        if shortcut_changed {
            apply_global_shortcut(&app, previous.global_shortcut_enabled)?;
        }
        return Err(err);
    }
    *live = new_settings.clone();
    drop(live);
    state
        .player
        .set_preferences(new_settings.preferred_player.clone(), new_settings.force_smtc_seek);
    apply_main_window_zoom(&app, &new_settings);
    apply_main_window_title(&app, &new_settings);
    apply_overlay_window_state(&app, &new_settings);
    if directory_changed {
        state.track_generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "idle".into();
        let _ = app.emit("song-status", "idle");
        crate::commands::broadcast_library_and_song(&app, &state, None);
        *state.last_loaded_track_key.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
    }
    let _ = app.emit("settings-updated", &new_settings);
    Ok(())
}

#[tauri::command]
pub fn toggle_overlay_lock(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let updated = save_window_settings(&app, &state, |next| {
        next.overlay.locked = !next.overlay.locked;
        Ok(())
    })?;
    apply_overlay_window_state(&app, &updated);
    let _ = app.emit("settings-updated", &updated);
    Ok(updated.overlay.locked)
}

#[tauri::command]
pub fn toggle_overlay_visible(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    set_overlay_visibility(app, state, None)
}

pub fn set_overlay_visibility(app: AppHandle, state: State<'_, AppState>, visible: Option<bool>) -> Result<bool, String> {
    let updated = save_window_settings(&app, &state, |next| {
        next.overlay.visible = visible.unwrap_or(!next.overlay.visible);
        Ok(())
    })?;
    apply_overlay_window_state(&app, &updated);
    if updated.overlay.visible {
        restore_overlay_geometry(&app, &updated);
    }
    let _ = app.emit("settings-updated", &updated);
    Ok(updated.overlay.visible)
}
