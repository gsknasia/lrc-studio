use crate::{
    annotator, commands,
    commands::{handle_track_changed, AppState, PlayerTickPayload},
    model,
};
use std::{
    sync::{atomic::{AtomicU64, Ordering}, Mutex},
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};
fn invalidate_disconnected_track(last: &Mutex<crate::player::RecordingKey>, generation: &AtomicU64) {
    // Clear the matching key under the same lock used to bind a new loader generation.
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    *last = Default::default();
    generation.fetch_add(1, Ordering::SeqCst);
}

pub fn start(tick_handle: tauri::AppHandle) {
    // Spawn adaptive SMTC sync & auto-track-change lyric loader loop:
    //    - Uses `snapshot_light()` so the base64 cover art string is NEVER cloned on ticks.
    //    - Emits `player-tick` immediately on state/seek changes, at ~5Hz while playing
    //      (frontends interpolate locally via `clockRef`), and at 1Hz when paused/idle.

    tauri::async_runtime::spawn(async move {
        let mut last_meta_sig = String::new();
        let mut last_tick_state_sig = String::new();
        let mut last_emit_at = Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now);
        let mut last_trim_check_at = Instant::now();
        let mut last_emit_pos_ms: u64 = 0;
        let mut last_emit_playing = false;
        let mut last_main_visible = true;
        let mut last_overlay_visible = true;
        let mut pending_track: Option<(crate::player::RecordingKey, Instant)> = None;
        let mut prev_track_duration_ms: u64 = 0;
        let mut prev_actual_key = crate::player::RecordingKey::default();
        let mut was_connected = false;

        loop {
            tokio::time::sleep(Duration::from_millis(80)).await;
            if last_trim_check_at.elapsed() >= Duration::from_secs(15) {
                last_trim_check_at = Instant::now();
                if annotator::trim_idle_tokenizer(Duration::from_secs(60)) {
                    commands::trim_process_working_set();
                }
            }

            let state = tick_handle.state::<AppState>();
            commands::flush_geometry_if_due(&tick_handle);
            let snap = state.player.snapshot_light();
            if was_connected && !snap.connected {
                invalidate_disconnected_track(&state.last_loaded_track_key, &state.track_generation);
            }
            was_connected = snap.connected;
            let active_player_key = model::detect_player_key(&snap.app_id).to_string();
            let global_off = state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .global_offset_for_key(&active_player_key);
            let (song_off, fallback_dur) = {
                let guard = state
                    .current_song
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let off = guard.as_ref().map(|s| s.meta.offset_ms).unwrap_or(0);
                let dur = guard
                    .as_ref()
                    .filter(|s| {
                        snap.connected && snap.duration_ms == 0
                            && crate::matching::gate::local_match(
                                &snap.title, &snap.artist, &snap.album, 0, &s.meta,
                            )
                    })
                    .map(|s| s.meta.duration_ms)
                    .unwrap_or(0);
                (off, dur)
            };
            let eff_off = global_off.saturating_add(song_off);
            let effective_duration_ms = if snap.duration_ms > 0 {
                snap.duration_ms
            } else {
                fallback_dur
            };

            let main_visible = !tick_handle.state::<commands::WindowLifecycle>().hidden()
                && tick_handle.get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
            let overlay_visible = tick_handle
                .get_webview_window("overlay")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            let main_resumed = main_visible && !last_main_visible;
            let visibility_resumed =
                (main_visible && !last_main_visible) || (overlay_visible && !last_overlay_visible);
            last_main_visible = main_visible;
            last_overlay_visible = overlay_visible;

            let state_sig = format!(
                "{}|{}|{}|{}|{}|{}|{}|{}|{}|{:?}",
                snap.connected,
                snap.is_playing,
                snap.app_id,
                snap.title,
                snap.artist,
                snap.album,
                effective_duration_ms,
                snap.has_timeline,
                eff_off,
                snap.seek_id
            );
            let elapsed_ms = last_emit_at.elapsed().as_millis() as u64;
            let expected_pos = if last_emit_playing {
                last_emit_pos_ms.saturating_add(elapsed_ms)
            } else {
                last_emit_pos_ms
            };
            let pos_drift = snap.position_ms.abs_diff(expected_pos);
            let state_changed = state_sig != last_tick_state_sig;
            let seek_detected = pos_drift > 120;
            let due_interval = if snap.connected && snap.is_playing {
                elapsed_ms >= 200
            } else {
                elapsed_ms >= 1000
            };

            if (main_visible || overlay_visible)
                && (state_changed || seek_detected || visibility_resumed || due_interval)
            {
                last_tick_state_sig = state_sig;
                last_emit_at = Instant::now();
                last_emit_pos_ms = snap.position_ms;
                last_emit_playing = snap.connected && snap.is_playing;

                let tick = PlayerTickPayload {
                    connected: snap.connected,
                    app_id: snap.app_id.clone(),
                    active_player_key,
                    title: snap.title.clone(),
                    artist: snap.artist.clone(),
                    album: snap.album.clone(),
                    is_playing: snap.is_playing,
                    position_ms: snap.position_ms,
                    duration_ms: effective_duration_ms,
                    has_timeline: snap.has_timeline,
                    seek_id: snap.seek_id,
                    player_global_offset_ms: global_off,
                    effective_offset_ms: eff_off,
                };
                if main_visible {
                    let _ = tick_handle.emit_to("main", "player-tick", &tick);
                }
                if overlay_visible {
                    let _ = tick_handle.emit_to("overlay", "player-tick", &tick);
                }
            }

            let meta_sig = format!(
                "{}|{}|{}|{}|{}|{}|{}",
                snap.album,
                snap.connected,
                snap.app_id,
                snap.title,
                snap.artist,
                snap.smtc_sessions.join(","),
                snap.cover_revision
            );
            if main_visible && (meta_sig != last_meta_sig || main_resumed) {
                last_meta_sig = meta_sig;
                let mut full_snap = state.player.snapshot();
                if full_snap.duration_ms == 0 && full_snap.connected
                    && full_snap.app_id == snap.app_id && full_snap.title == snap.title
                    && full_snap.artist == snap.artist && full_snap.album == snap.album
                {
                    full_snap.duration_ms = fallback_dur;
                }
                // Only Main Window uses cover art & SMTC session list — never send base64 art to Overlay!
                let _ = tick_handle.emit_to("main", "player-meta-updated", &full_snap);
            }

            if snap.connected && !snap.title.trim().is_empty() {
                let track_key = crate::player::RecordingKey::from(&snap);
                let already_loaded = {
                    let last = state
                        .last_loaded_track_key
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    *last == track_key
                };

                if !already_loaded {
                    match &mut pending_track {
                        Some((pk, since)) if *pk == track_key => {
                            let dur_settled =
                                snap.duration_ms > 0 && snap.duration_ms != prev_track_duration_ms;
                            let timed_out = since.elapsed() >= Duration::from_millis(550);
                            if (dur_settled && since.elapsed() >= Duration::from_millis(120))
                                || timed_out
                            {
                                pending_track = None;
                                let raw_d = snap.duration_ms;
                                // If SMTC still reports the previous track's stale duration, pass 0
                                // so scoring won't falsely penalize the new song!
                                let safe_d = if !dur_settled && raw_d == prev_track_duration_ms && track_key != prev_actual_key {
                                    0
                                } else {
                                    prev_track_duration_ms = raw_d;
                                    raw_d
                                };
                                prev_actual_key = track_key.clone();
                                let gen = {
                                    let mut last = state.last_loaded_track_key
                                        .lock().unwrap_or_else(|e| e.into_inner());
                                    *last = track_key;
                                    state.track_generation.fetch_add(1, Ordering::SeqCst) + 1
                                };
                                let h = tick_handle.clone();
                                tauri::async_runtime::spawn(async move {
                                    handle_track_changed(
                                        &h,
                                        gen,
                                        snap.app_id,
                                        snap.title,
                                        snap.artist,
                                        snap.album,
                                        safe_d,
                                    )
                                    .await;
                                });
                            }
                        }
                        _ => {
                            pending_track = Some((track_key, Instant::now()));
                        }
                    }
                } else {
                    if snap.duration_ms > 0 {
                        prev_track_duration_ms = snap.duration_ms;
                    }
                    pending_track = None;
                }
            } else {
                pending_track = None;
                let reset_loading = {
                    let _current = state
                        .current_song
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let mut st = state.fetch_status.lock().unwrap_or_else(|e| e.into_inner());
                    if st.as_str() == "loading" {
                        *st = "idle".to_string();
                        state.song_broadcast.seq.fetch_add(1, Ordering::SeqCst);
                        true
                    } else {
                        false
                    }
                };
                if reset_loading {
                    state.song_broadcast.notify.notify_one();
                }
            }
        }
    });
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnect_invalidates_inflight_loader_and_allows_same_track_reload() {
        let key = crate::player::RecordingKey {
            app_id: "player".into(),
            title: "track".into(),
            artist: "artist".into(),
            album: "album".into(),
        };
        let stored = Mutex::new(key.clone());
        let generation = AtomicU64::new(5);
        invalidate_disconnected_track(&stored, &generation);
        assert_eq!(generation.load(Ordering::SeqCst), 6);
        assert_ne!(*stored.lock().unwrap(), key);
        assert_eq!(*stored.lock().unwrap(), Default::default());
    }
}
