use std::path::Path;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{
    apply_auto_start, apply_global_shortcut, apply_main_window_title, apply_main_window_zoom,
    apply_overlay_window_state, apply_pinned_position, capture_overlay_geometry,
    restore_overlay_geometry, AppState, InitialStatePayload, OverlayInitialStatePayload,
};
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
pub fn get_initial_state(state: State<'_, AppState>) -> InitialStatePayload {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let player = state.player.snapshot();
    let current_song = state.current_song.lock().unwrap_or_else(|e| e.into_inner()).clone();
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
    apply_global_shortcut(&app, new_settings.global_shortcut_enabled);
    apply_auto_start(new_settings.auto_start)?;
    apply_overlay_window_state(&app, &new_settings);
    *state.settings.lock().unwrap_or_else(|e| e.into_inner()) = new_settings.clone();
    let _ = app.emit("settings-updated", &new_settings);
    Ok(())
}

#[tauri::command]
pub fn toggle_overlay_lock(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let updated = {
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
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
        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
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
