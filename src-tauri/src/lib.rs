pub mod annotator;
pub mod commands;
pub mod model;
pub mod player;
pub mod sources;
pub mod storage;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::commands::{
    apply_main_window_zoom, apply_overlay_window_state, broadcast_library_and_song,
    capture_overlay_geometry, handle_track_changed, restore_overlay_geometry, AppState,
    PlayerTickPayload,
};
use crate::player::PlayerMonitor;
use crate::storage::{default_data_root, load_settings, load_song_from_folder};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_root = default_data_root();
    let settings = load_settings(&data_root);
    let _ = std::fs::create_dir_all(&settings.lyrics_dir);

    let player = Arc::new(PlayerMonitor::new(settings.preferred_player.clone()));
    let http = sources::build_http_client();

    let app_state = AppState {
        data_root,
        settings: Mutex::new(settings.clone()),
        player,
        http,
        current_song: Mutex::new(None),
        last_loaded_track_key: Mutex::new(String::new()),
        fetch_status: Mutex::new("idle".to_string()),
        track_generation: AtomicU64::new(0),
        last_internal_write_at: Mutex::new(Instant::now() - Duration::from_secs(10)),
        main_zoom_override: Mutex::new(None),
    };

    let lock_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            commands::show_main_window(app.clone());
        }))
        .manage(app_state)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state == ShortcutState::Pressed && shortcut == &lock_shortcut {
                        let state = app.state::<AppState>();
                        let updated = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            capture_overlay_geometry(app, &mut guard);
                            guard.overlay.locked = !guard.overlay.locked;
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &updated);
                        apply_overlay_window_state(app, &updated);
                        let _ = app.emit("settings-updated", &updated);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::get_overlay_initial_state,
            commands::get_player_snapshot,
            commands::update_settings,
            commands::toggle_overlay_lock,
            commands::toggle_overlay_visible,
            commands::show_main_window,
            commands::set_main_window_zoom_override,
            commands::search_lyrics_online,
            commands::preview_search_candidate,
            commands::apply_search_candidate,
            commands::decrypt_local_qrc,
            commands::import_local_lrc,
            commands::inspect_local_song,
            commands::load_local_song,
            commands::reset_to_playing_track,
            commands::list_local_library,
            commands::regenerate_ruby,
            commands::regenerate_single_line_ruby,
            commands::regenerate_romaji,
            commands::update_ruby_span,
            commands::export_translation_template,
            commands::set_song_offset,
            commands::set_song_no_lyrics,
            commands::set_player_global_offset,
            commands::manual_sync_position,
            commands::open_path_in_explorer,
            commands::open_search_log,
            commands::list_system_fonts,
            commands::read_raw_companion_file,
            commands::save_raw_companion_file,
        ])
        .on_window_event(|window, event| {
            let app = window.app_handle();
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = app.state::<AppState>();
                    let snapshot = {
                        let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                        capture_overlay_geometry(app, &mut guard);
                        guard.clone()
                    };
                    let _ = storage::save_settings(&state.data_root, &snapshot);
                    if snapshot.close_action == "tray" {
                        api.prevent_close();
                        let _ = window.hide();
                        commands::suspend_main_webview(app);
                    } else {
                        app.exit(0);
                    }
                }
            } else if window.label() == "overlay" {
                match event {
                    WindowEvent::Resized(_) => {
                        let state = app.state::<AppState>();
                        let snapshot = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            if matches!(
                                guard.overlay.position_mode.as_str(),
                                "bottom_center" | "top_center"
                            ) {
                                if let Some(ov) = app.get_webview_window("overlay") {
                                    commands::apply_pinned_position(
                                        &ov,
                                        &guard.overlay.position_mode,
                                        guard.overlay.bottom_margin,
                                    );
                                }
                            }
                            capture_overlay_geometry(app, &mut guard);
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &snapshot);
                    }
                    WindowEvent::Moved(_) => {
                        let state = app.state::<AppState>();
                        let snapshot = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            capture_overlay_geometry(app, &mut guard);
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &snapshot);
                    }
                    _ => {}
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            // 1. Restore saved main window zoom, title & overlay window position/size/state
            let init_lang = {
                let state = handle.state::<AppState>();
                let current_settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if current_settings.auto_start {
                    // Keep Windows startup registry entry synced if portable exe moved folders
                    let _ = commands::apply_auto_start(true);
                }
                apply_main_window_zoom(&handle, &current_settings);
                commands::apply_main_window_title(&handle, &current_settings);
                restore_overlay_geometry(&handle, &current_settings);
                apply_overlay_window_state(&handle, &current_settings);

                let start_minimized = current_settings.start_minimized_to_tray
                    || std::env::args().any(|a| a == "--minimized");
                if start_minimized {
                    commands::suspend_main_webview(&handle);
                } else if let Some(main_win) = handle.get_webview_window("main") {
                    let _ = main_win.show();
                    let _ = main_win.set_focus();
                }

                current_settings.language.clone()
            };

            // 2. Register global shortcut Ctrl+Shift+L for toggling overlay click-through lock
            if handle.state::<AppState>().settings.lock().unwrap_or_else(|e| e.into_inner()).global_shortcut_enabled {
                let _ = app.global_shortcut().register(lock_shortcut);
            }

            // 3. Build System Tray (localized to configured or OS UI language)
            let (lbl_show, lbl_overlay, lbl_lock, lbl_dir, lbl_quit, lbl_tip) =
                match commands::resolve_effective_locale(&init_lang) {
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
                };
            let show_main = MenuItem::with_id(app, "show_main", lbl_show, true, None::<&str>)?;
            let toggle_overlay =
                MenuItem::with_id(app, "toggle_overlay", lbl_overlay, true, None::<&str>)?;
            let toggle_lock =
                MenuItem::with_id(app, "toggle_lock", lbl_lock, true, None::<&str>)?;
            let open_dir = MenuItem::with_id(app, "open_dir", lbl_dir, true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", lbl_quit, true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&show_main, &toggle_overlay, &toggle_lock, &open_dir, &quit],
            )?;

            let mut tray_builder = TrayIconBuilder::with_id("lrc-studio-tray")
                .tooltip(lbl_tip)
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show_main" => {
                        commands::show_main_window(app.clone());
                    }
                    "toggle_overlay" => {
                        let state = app.state::<AppState>();
                        let updated = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            capture_overlay_geometry(app, &mut guard);
                            guard.overlay.visible = !guard.overlay.visible;
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &updated);
                        apply_overlay_window_state(app, &updated);
                        if updated.overlay.visible {
                            restore_overlay_geometry(app, &updated);
                        }
                        let _ = app.emit("settings-updated", &updated);
                    }
                    "toggle_lock" => {
                        let state = app.state::<AppState>();
                        let updated = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            capture_overlay_geometry(app, &mut guard);
                            guard.overlay.locked = !guard.overlay.locked;
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &updated);
                        apply_overlay_window_state(app, &updated);
                        let _ = app.emit("settings-updated", &updated);
                    }
                    "open_dir" => {
                        let state = app.state::<AppState>();
                        let dir = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
                        let _ = commands::open_path_in_explorer(dir);
                    }
                    "quit" => {
                        let state = app.state::<AppState>();
                        let snapshot = {
                            let mut guard = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                            capture_overlay_geometry(app, &mut guard);
                            guard.clone()
                        };
                        let _ = storage::save_settings(&state.data_root, &snapshot);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        commands::show_main_window(app.clone());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            // 4. Japanese annotator (JMdictFurigana + Lindera IPADIC) is initialized lazily
            //    on the first Japanese song that actually requires furigana generation,
            //    keeping idle RAM low when playing already-saved or non-Japanese tracks!

            // 5. Spawn adaptive SMTC sync & auto-track-change lyric loader loop:
            //    - Uses `snapshot_light()` so the base64 cover art string is NEVER cloned on ticks.
            //    - Emits `player-tick` immediately on state/seek changes, at ~5Hz while playing
            //      (frontends interpolate locally via `clockRef`), and at 1Hz when paused/idle.
            let tick_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let mut last_meta_sig = String::new();
                let mut last_tick_state_sig = String::new();
                let mut last_emit_at = Instant::now() - Duration::from_secs(5);
                let mut last_trim_check_at = Instant::now();
                let mut last_emit_pos_ms: u64 = 0;
                let mut last_emit_playing = false;
                let mut last_main_visible = true;
                let mut last_overlay_visible = true;
                let mut pending_track: Option<(String, String, String, String, String, u64, Instant)> =
                    None;
                let mut prev_track_duration_ms: u64 = 0;

                loop {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    if last_trim_check_at.elapsed() >= Duration::from_secs(15) {
                        last_trim_check_at = Instant::now();
                        if annotator::trim_idle_tokenizer(Duration::from_secs(60)) {
                            commands::trim_process_working_set();
                        }
                    }

                    let state = tick_handle.state::<AppState>();
                    let snap = state.player.snapshot_light();
                    let active_player_key = model::detect_player_key(&snap.app_id).to_string();
                    let global_off = state
                        .settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .global_offset_for_key(&active_player_key);
                    let song_off = state
                        .current_song
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .map(|s| s.meta.offset_ms)
                        .unwrap_or(0);
                    let eff_off = global_off + song_off;

                    let main_visible = tick_handle
                        .get_webview_window("main")
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false);
                    let overlay_visible = tick_handle
                        .get_webview_window("overlay")
                        .and_then(|w| w.is_visible().ok())
                        .unwrap_or(false);
                    let visibility_resumed = (main_visible && !last_main_visible)
                        || (overlay_visible && !last_overlay_visible);
                    last_main_visible = main_visible;
                    last_overlay_visible = overlay_visible;

                    let state_sig = format!(
                        "{}|{}|{}|{}|{}|{}|{}|{}",
                        snap.connected,
                        snap.is_playing,
                        snap.app_id,
                        snap.title,
                        snap.artist,
                        snap.duration_ms,
                        snap.has_timeline,
                        eff_off
                    );
                    let elapsed_ms = last_emit_at.elapsed().as_millis() as u64;
                    let expected_pos = if last_emit_playing {
                        last_emit_pos_ms.saturating_add(elapsed_ms)
                    } else {
                        last_emit_pos_ms
                    };
                    let pos_drift = (snap.position_ms as i64 - expected_pos as i64).abs();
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
                            duration_ms: snap.duration_ms,
                            has_timeline: snap.has_timeline,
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
                        "{}|{}|{}|{}|{}|{}",
                        snap.connected,
                        snap.app_id,
                        snap.title,
                        snap.artist,
                        snap.smtc_sessions.join(","),
                        snap.thumbnail_len
                    );
                    if meta_sig != last_meta_sig {
                        last_meta_sig = meta_sig;
                        let full_snap = state.player.snapshot();
                        // Only Main Window uses cover art & SMTC session list — never send base64 art to Overlay!
                        let _ = tick_handle.emit_to("main", "player-meta-updated", &full_snap);
                    }

                    if snap.connected && !snap.title.trim().is_empty() {
                        let track_key = format!("{}|{}", snap.title.trim(), snap.artist.trim());
                        let already_loaded = {
                            let last = state.last_loaded_track_key.lock().unwrap_or_else(|e| e.into_inner());
                            *last == track_key
                        };

                        if !already_loaded {
                            match &mut pending_track {
                                Some((pk, papp, pt, pa, pal, pd, since)) if *pk == track_key => {
                                    // Refresh latest album & duration as SMTC finishes settling
                                    *papp = snap.app_id.clone();
                                    *pt = snap.title.clone();
                                    *pa = snap.artist.clone();
                                    *pal = snap.album.clone();
                                    *pd = snap.duration_ms;

                                    let dur_settled = snap.duration_ms > 0
                                        && snap.duration_ms != prev_track_duration_ms;
                                    let timed_out = since.elapsed() >= Duration::from_millis(550);
                                    if (dur_settled && since.elapsed() >= Duration::from_millis(120))
                                        || timed_out
                                    {
                                        let (_, app_id, t, a, al, raw_d, _) = pending_track.take().unwrap();
                                        // If SMTC still reports the previous track's stale duration, pass 0
                                        // so scoring won't falsely penalize the new song!
                                        let safe_d = if !dur_settled && raw_d == prev_track_duration_ms {
                                            0
                                        } else {
                                            prev_track_duration_ms = raw_d;
                                            raw_d
                                        };
                                        *state.last_loaded_track_key.lock().unwrap_or_else(|e| e.into_inner()) = track_key;
                                        let gen = state
                                            .track_generation
                                            .fetch_add(1, Ordering::SeqCst)
                                            + 1;
                                        let h = tick_handle.clone();
                                        tauri::async_runtime::spawn(async move {
                                            handle_track_changed(&h, gen, app_id, t, a, al, safe_d).await;
                                        });
                                    }
                                }
                                _ => {
                                    pending_track = Some((
                                        track_key,
                                        snap.app_id.clone(),
                                        snap.title.clone(),
                                        snap.artist.clone(),
                                        snap.album.clone(),
                                        snap.duration_ms,
                                        Instant::now(),
                                    ));
                                }
                            }
                        } else {
                            if snap.duration_ms > 0 {
                                prev_track_duration_ms = snap.duration_ms;
                            }
                            pending_track = None;
                        }
                    }
                }
            });

            // 6. Spawn local lyrics folder watcher for instant hot-reload when user/AI edits files
            let watch_handle = handle.clone();
            let watch_dir = {
                let state = handle.state::<AppState>();
                let dir = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
                PathBuf::from(dir)
            };
            std::thread::Builder::new()
                .name("lyrics-file-watcher".to_string())
                .spawn(move || {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let Ok(mut watcher) = notify::recommended_watcher(move |res| {
                        let _ = tx.send(res);
                    }) else {
                        return;
                    };
                    let _ = std::fs::create_dir_all(&watch_dir);
                    if watcher.watch(&watch_dir, RecursiveMode::Recursive).is_err() {
                        return;
                    }

                    let mut last_reload = Instant::now() - Duration::from_secs(5);
                    for res in rx {
                        let Ok(ev) = res else { continue };
                        let interesting = matches!(
                            ev.kind,
                            EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                        ) && ev.paths.iter().any(|p| {
                            matches!(
                                p.extension().and_then(|e| e.to_str()),
                                Some("lrc" | "json" | "toml")
                            )
                        });
                        if !interesting {
                            continue;
                        }
                        if last_reload.elapsed() < Duration::from_millis(250) {
                            continue;
                        }
                        last_reload = Instant::now();
                        std::thread::sleep(Duration::from_millis(120));

                        let state = watch_handle.state::<AppState>();
                        // Skip self-generated writes from inside LrcStudio (avoids duplicate reloads & 300+ folder rescans!)
                        if state
                            .last_internal_write_at
                            .lock()
                            .map(|t| t.elapsed() < Duration::from_millis(450))
                            .unwrap_or(false)
                        {
                            continue;
                        }
                        let current_folder = state
                            .current_song
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_ref()
                            .map(|s| PathBuf::from(&s.folder_path));

                        // Notify main window about any changed song folder so detached editing hot-reloads too
                        for p in &ev.paths {
                            if let Some(parent) = p.parent() {
                                if parent.join("lyric.lrc").exists() {
                                    let _ = watch_handle.emit_to(
                                        "main",
                                        "local-song-file-changed",
                                        parent.to_string_lossy().to_string(),
                                    );
                                }
                            }
                        }

                        if let Some(folder) = current_folder {
                            if let Ok(reloaded) = load_song_from_folder(&folder) {
                                broadcast_library_and_song(&watch_handle, &state, Some(reloaded));
                                continue;
                            }
                        }
                        let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
                        let lib = storage::list_local_songs(&lyrics_dir);
                        let _ = watch_handle.emit_to("main", "library-updated", &lib);
                    }
                })
                .ok();

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
