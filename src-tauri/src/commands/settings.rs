use std::path::{Component, Path};

use tauri::{AppHandle, State};

use crate::commands::{
    apply_auto_start, apply_global_shortcut, commit_settings_revision, notify_settings_applier,
    read_geometry, save_window_settings, AppState, InitialStatePayload, OverlayInitialStatePayload,
    PendingSettingsEffects,
};
use crate::gpu::GpuAdapterInfo;
use crate::model::{AppSettings, PlayerSnapshot};
use crate::storage::{list_local_songs, save_settings};

fn fallback_duration_ms(
    connected: bool,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    current_song: Option<&crate::model::LoadedSong>,
) -> u64 {
    if !connected || duration_ms > 0 {
        return duration_ms;
    }
    if let Some(song) = current_song {
        if song.meta.duration_ms > 0
            && crate::matching::gate::local_match(title, artist, album, 0, &song.meta)
        {
            return song.meta.duration_ms;
        }
    }
    0
}

fn sanitize_settings(next: &mut AppSettings, fallback: &AppSettings) {
    next.ui_scale = if next.ui_scale.is_finite() {
        next.ui_scale.clamp(0.85, 1.8)
    } else {
        fallback.ui_scale.clamp(0.85, 1.8)
    };
    next.overlay.bg_opacity = if next.overlay.bg_opacity.is_finite() {
        next.overlay.bg_opacity.clamp(0.0, 1.0)
    } else {
        fallback.overlay.bg_opacity.clamp(0.0, 1.0)
    };
    next.animation_fps_limit = crate::model::normalize_animation_fps_limit(next.animation_fps_limit);
}

/// Three-way merge between `base` and `incoming` onto `live`, always preserving
/// independently managed offsets and live overlay window geometry.
pub(crate) fn merge_settings_patch(
    live: &AppSettings,
    base: Option<&AppSettings>,
    incoming: &AppSettings,
) -> AppSettings {
    let mut merged = if let Some(base) = base {
        let try_merge = || -> Option<AppSettings> {
            let mut live_v = serde_json::to_value(live).ok()?;
            let base_v = serde_json::to_value(base).ok()?;
            let inc_v = serde_json::to_value(incoming).ok()?;
            let live_obj = live_v.as_object_mut()?;
            let base_obj = base_v.as_object()?;
            let inc_obj = inc_v.as_object()?;

            for (key, inc_val) in inc_obj {
                if matches!(key.as_str(), "revision" | "player_offsets" | "global_offset_ms") {
                    continue;
                }
                if key == "overlay" {
                    if let (Some(live_ov), Some(base_ov), Some(inc_ov)) = (
                        live_obj.get_mut("overlay").and_then(|v| v.as_object_mut()),
                        base_obj.get("overlay").and_then(|v| v.as_object()),
                        inc_val.as_object(),
                    ) {
                        for (ok, ov_val) in inc_ov {
                            if matches!(
                                ok.as_str(),
                                "window_x" | "window_y" | "window_width" | "window_height"
                            ) {
                                continue;
                            }
                            if base_ov.get(ok) != Some(ov_val) {
                                live_ov.insert(ok.clone(), ov_val.clone());
                            }
                        }
                    }
                    continue;
                }
                if base_obj.get(key) != Some(inc_val) {
                    live_obj.insert(key.clone(), inc_val.clone());
                }
            }
            serde_json::from_value(live_v).ok()
        };
        try_merge().unwrap_or_else(|| incoming.clone())
    } else {
        incoming.clone()
    };
    merged.revision = live.revision;
    merged.player_offsets = live.player_offsets.clone();
    merged.global_offset_ms = live.global_offset_ms;
    merged.overlay.window_x = live.overlay.window_x;
    merged.overlay.window_y = live.overlay.window_y;
    merged.overlay.window_width = live.overlay.window_width;
    merged.overlay.window_height = live.overlay.window_height;
    sanitize_settings(&mut merged, live);
    merged
}

fn validate_lyrics_dir(raw: &str) -> Result<(), String> {
    let dir = Path::new(raw);
    if !dir.is_absolute()
        || dir.parent().is_none()
        || dir.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err("Choose an absolute lyrics directory, not a drive root".into());
    }
    if dir.exists() && !crate::storage::transaction::safe_dir(dir) {
        return Err("Lyrics directory cannot be a symlink or junction".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if !crate::storage::transaction::safe_dir(dir) {
        return Err("Lyrics directory cannot be a symlink or junction".into());
    }
    let canon = std::fs::canonicalize(dir).map_err(|e| e.to_string())?;
    if canon.parent().is_none() {
        return Err("Choose an absolute lyrics directory, not a drive root".into());
    }
    std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    if !crate::storage::dir_is_writable(dir) {
        return Err(format!("Cannot write to {}", dir.display()));
    }
    Ok(())
}

#[tauri::command]
pub fn get_overlay_initial_state(state: State<'_, AppState>) -> OverlayInitialStatePayload {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let snap = state.player.snapshot_light();
    let current_song = state.current_song.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let duration_ms = fallback_duration_ms(
        snap.connected,
        &snap.title,
        &snap.artist,
        &snap.album,
        snap.duration_ms,
        current_song.as_ref(),
    );
    OverlayInitialStatePayload {
        settings,
        connected: snap.connected,
        app_id: snap.app_id,
        title: snap.title,
        artist: snap.artist,
        album: snap.album,
        is_playing: snap.is_playing,
        position_ms: snap.position_ms,
        duration_ms,
        current_song,
    }
}

#[tauri::command(async)]
pub fn list_gpu_adapters() -> Vec<GpuAdapterInfo> {
    crate::gpu::list_gpu_adapters()
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn get_initial_state(state: State<'_, AppState>) -> InitialStatePayload {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut player = state.player.snapshot();
    let (current_song, fetch_status) = {
        let song = state.current_song.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let status = state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (song, status)
    };
    player.duration_ms = fallback_duration_ms(
        player.connected,
        &player.title,
        &player.artist,
        &player.album,
        player.duration_ms,
        current_song.as_ref(),
    );
    let local_songs = list_local_songs(Path::new(&settings.lyrics_dir));
    InitialStatePayload {
        settings,
        player,
        current_song,
        fetch_status,
        local_songs,
    }
}

#[tauri::command(async)]
pub fn get_player_snapshot(state: State<'_, AppState>) -> PlayerSnapshot {
    state.player.snapshot()
}

#[tauri::command(async)]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    base_settings: Option<AppSettings>,
    new_settings: AppSettings,
) -> Result<AppSettings, String> {
    let initial_live = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let preview = merge_settings_patch(&initial_live, base_settings.as_ref(), &new_settings);
    let want_dir_change = initial_live.lyrics_dir != preview.lyrics_dir;
    if want_dir_change {
        validate_lyrics_dir(&preview.lyrics_dir)?;
    }

    let shortcut_changed =
        initial_live.global_shortcut_enabled != preview.global_shortcut_enabled;
    let want_shortcut = preview.global_shortcut_enabled;
    // Perform UI/OS shortcut registration & window geometry reads completely OUTSIDE
    // `state.settings_update` so worker threads never block on the Win32 main UI thread
    // while holding `settings_update`.
    if shortcut_changed {
        apply_global_shortcut(&app, want_shortcut)?;
    }
    let apply_geo = read_geometry(&app);

    let persist_outcome = {
        let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
        let live_snapshot = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut candidate = merge_settings_patch(&live_snapshot, base_settings.as_ref(), &new_settings);
        apply_geo(&mut candidate);
        if shortcut_changed {
            candidate.global_shortcut_enabled = want_shortcut;
        }
        let directory_changed = live_snapshot.lyrics_dir != candidate.lyrics_dir;
        let startup_changed = live_snapshot.auto_start != candidate.auto_start;
        let prev_auto_start = live_snapshot.auto_start;
        let language_changed = live_snapshot.language != candidate.language;
        let pin_changed = live_snapshot.overlay.position_mode != candidate.overlay.position_mode
            || live_snapshot.overlay.bottom_margin != candidate.overlay.bottom_margin;
        let final_shortcut_changed =
            live_snapshot.global_shortcut_enabled != candidate.global_shortcut_enabled;

        // Run Windows Registry and disk persistence completely OUTSIDE `state.settings` lock.
        let res = (|| -> Result<(), String> {
            if startup_changed {
                apply_auto_start(candidate.auto_start)?;
            }
            if let Err(err) = save_settings(&state.data_root, &candidate) {
                if startup_changed {
                    if let Err(rb) = apply_auto_start(prev_auto_start) {
                        eprintln!("Auto-start rollback failed: {rb}");
                    }
                }
                return Err(err);
            }
            Ok(())
        })();

        match res {
            Ok(()) => {
                commit_settings_revision(
                    &state,
                    &mut candidate,
                    PendingSettingsEffects {
                        apply_full: true,
                        language_changed,
                        pin_changed,
                        restore_overlay_geometry: false,
                        apply_overlay_state: true,
                        reconcile_shortcut: shortcut_changed || final_shortcut_changed,
                        emit_ui: true,
                    },
                );
                Ok((candidate, directory_changed))
            }
            Err(err) => Err(err),
        }
    };

    let (saved, directory_changed) = match persist_outcome {
        Ok(tuple) => tuple,
        Err(err) => {
            if shortcut_changed {
                // A direct rollback can race with a newer successful writer.
                // Queue reconciliation on the same ordered applier instead.
                {
                    let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
                    let mut latest = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    commit_settings_revision(&state, &mut latest, PendingSettingsEffects {
                        reconcile_shortcut: true,
                        emit_ui: true,
                        ..Default::default()
                    });
                }
                notify_settings_applier(&state);
            }
            return Err(err);
        }
    };

    if directory_changed {
        state
            .track_generation
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        crate::commands::set_song_and_status(&state, "idle", None);
        crate::commands::refresh_library(&app);
        *state
            .last_loaded_track_key
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Default::default();
    }
    notify_settings_applier(&state);
    Ok(saved)
}

#[tauri::command(async)]
pub fn toggle_overlay_lock(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let updated = save_window_settings(&app, &state, |next| {
        next.overlay.locked = !next.overlay.locked;
        Ok(())
    })?;
    notify_settings_applier(&state);
    Ok(updated.overlay.locked)
}

#[tauri::command(async)]
pub fn toggle_overlay_visible(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    set_overlay_visibility(app, state, None)
}

pub fn set_overlay_visibility(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: Option<bool>,
) -> Result<bool, String> {
    let updated = save_window_settings(&app, &state, |next| {
        next.overlay.visible = visible.unwrap_or(!next.overlay.visible);
        Ok(())
    })?;
    notify_settings_applier(&state);
    Ok(updated.overlay.visible)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UiTheme;
    use crate::storage::load_settings;

    #[test]
    fn three_way_merge_preserves_concurrent_overlay_and_offsets_and_clamps_values() {
        let base = load_settings(Path::new("nonexistent-test-dir"));
        let mut live = base.clone();
        live.overlay.locked = true;
        live.overlay.visible = false;
        live.overlay.window_x = Some(320);
        live.player_offsets.qqmusic = 250;

        let mut incoming = base.clone();
        incoming.ui_theme = UiTheme::Light;
        incoming.ui_scale = 9.0;
        incoming.overlay.bg_opacity = 2.5;
        incoming.animation_fps_limit = 77;
        incoming.overlay.font_size = 42;
        // Stale snapshot still has locked=false, visible=true, qqmusic=0

        let merged = merge_settings_patch(&live, Some(&base), &incoming);
        assert_eq!(merged.ui_theme, UiTheme::Light);
        assert_eq!(merged.ui_scale, 1.8);
        assert_eq!(merged.overlay.bg_opacity, 1.0);
        assert_eq!(merged.animation_fps_limit, 77);
        assert_eq!(merged.overlay.font_size, 42);
        // Concurrent fields from `live` must survive intact.
        assert!(merged.overlay.locked);
        assert!(!merged.overlay.visible);
        assert_eq!(merged.overlay.window_x, Some(320));
        assert_eq!(merged.player_offsets.qqmusic, 250);
    }

    #[test]
    fn fps_limit_accepts_slider_values_and_normalizes_sentinel() {
        let base = load_settings(Path::new("nonexistent-test-dir"));
        for (input, expected) in [(0, 0), (1, 30), (30, 30), (77, 77), (240, 240), (400, 400), (401, 0), (900, 0)] {
            let mut incoming = base.clone();
            incoming.animation_fps_limit = input;
            let merged = merge_settings_patch(&base, Some(&base), &incoming);
            assert_eq!(merged.animation_fps_limit, expected);
        }
    }

    #[test]
    fn lyrics_dir_validation_rejects_parent_traversal_and_drive_roots() {
        assert!(validate_lyrics_dir("relative/lyrics").is_err());
        assert!(validate_lyrics_dir("C:\\").is_err());
        assert!(validate_lyrics_dir("C:\\foo\\..").is_err());
    }
}
