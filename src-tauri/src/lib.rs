mod matching;
pub mod annotator;
pub mod commands;
pub mod gpu;
pub mod model;
pub mod player;
pub mod sources;
pub mod storage;

mod playback_sync;
mod library_watcher;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};


use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::commands::{
    apply_main_window_zoom, apply_overlay_window_state, read_geometry,
    restore_overlay_geometry, save_window_settings_with_geometry, AppState,
};
use crate::player::PlayerMonitor;
use crate::storage::{default_data_root, load_settings};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let data_root = default_data_root();
    let settings = load_settings(&data_root);
    let _ = std::fs::create_dir_all(&settings.lyrics_dir);
    // Apply configured GPU renderer BEFORE Tauri initializes WebView2 environment.
    gpu::apply_gpu_preference_env(&settings.gpu_preference);

    let player = Arc::new(PlayerMonitor::new(
        settings.preferred_player.clone(),
        settings.force_smtc_seek,
    ));
    let http = sources::build_http_client();

    let app_state = AppState {
        data_root,
        settings: Mutex::new(settings.clone()),
        player,
        http,
        current_song: Mutex::new(None),
        last_loaded_track_key: Mutex::default(),
        fetch_status: Mutex::new("idle".to_string()),
        settings_update: Default::default(),
        calibration: Default::default(),
        track_generation: AtomicU64::new(0),
        cover_cache_epoch: AtomicU64::new(0),
        cover_cache_mutation: Mutex::new(()),
        cover_probe_generation: tokio::sync::watch::channel(0).0,
        last_internal_write_at: Mutex::new(Instant::now().checked_sub(Duration::from_secs(10)).unwrap_or_else(Instant::now)),
        main_zoom_override: Mutex::new(None),
        song_broadcast: Default::default(),
        settings_broadcast: Default::default(),
    };

    let lock_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            commands::show_main_window(app.clone());
        }))
        .manage(app_state)
        .manage(commands::WindowLifecycle::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state == ShortcutState::Pressed && shortcut == &lock_shortcut {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) = commands::toggle_overlay_lock(
                                app_handle.clone(),
                                app_handle.state(),
                            ) {
                                eprintln!("Overlay lock failed: {err}");
                            }
                        });
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_initial_state,
            commands::get_overlay_initial_state,
            commands::get_player_snapshot,
            commands::control_playback,
            commands::seek_playback,
            commands::update_settings,
            commands::toggle_overlay_lock,
            commands::toggle_overlay_visible,
            commands::show_main_window,
            commands::set_main_window_zoom_override,
            commands::resolve_album_cover,
            commands::search_covers_online,
            commands::cancel_cover_probes,
            commands::probe_cover_resolutions,
            commands::cover_sample,
            commands::get_cached_cover,
            commands::download_best_cover,
            commands::apply_manual_cover,
            commands::clear_track_cover_cache,
            commands::get_cover_cache_stats,
            commands::clear_cover_cache,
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
            commands::clear_library_calibration,
            commands::set_song_no_lyrics,
            commands::set_player_global_offset,
            commands::manual_sync_position,
            commands::open_path_in_explorer,
            commands::open_search_log,
            commands::list_system_fonts,
            commands::list_gpu_adapters,
            commands::restart_app,
            commands::read_raw_companion_file,
            commands::save_raw_companion_file,
        ])
        .on_window_event(|window, event| {
            let app = window.app_handle();
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let state = app.state::<AppState>();
                    let close_action = state
                        .settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .close_action
                        .clone();
                    // Snapshot overlay geometry on the UI thread, then persist off-thread so the
                    // Win32 UI thread NEVER blocks on `settings_update` or disk I/O.
                    let apply_geometry = read_geometry(app);
                    let app_bg = app.clone();
                    if close_action == "tray" {
                        if window.hide().is_ok() {
                            commands::suspend_main_webview(app);
                        }
                        tauri::async_runtime::spawn_blocking(move || {
                            let st = app_bg.state::<AppState>();
                            if let Err(err) = save_window_settings_with_geometry(
                                &st,
                                apply_geometry,
                                |_| Ok(()),
                            ) {
                                eprintln!("Window settings save failed: {err}");
                            }
                        });
                    } else {
                        tauri::async_runtime::spawn_blocking(move || {
                            let st = app_bg.state::<AppState>();
                            if let Err(err) = save_window_settings_with_geometry(
                                &st,
                                apply_geometry,
                                |_| Ok(()),
                            ) {
                                eprintln!("Window settings save failed: {err}");
                            }
                            app_bg.exit(0);
                        });
                    }
                }
            } else if window.label() == "overlay" {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let app_bg = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) = commands::set_overlay_visibility(
                                app_bg.clone(),
                                app_bg.state(),
                                Some(false),
                            ) {
                                eprintln!("Cannot hide overlay: {err}");
                            }
                        });
                    }
                    WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                        if matches!(event, WindowEvent::Resized(size) if size.width == 0 || size.height == 0)
                            || window.is_minimized().unwrap_or(false) { return; }
                        app.state::<commands::WindowLifecycle>().geometry_changed();
                        if matches!(event, WindowEvent::Resized(_)) {
                            let state = app.state::<AppState>();
                            let cfg = state.settings.lock().unwrap_or_else(|e| e.into_inner()).overlay.clone();
                            if matches!(cfg.position_mode.as_str(), "bottom_center" | "top_center") {
                                if let Some(ov) = app.get_webview_window("overlay") {
                                    commands::apply_pinned_position(&ov, &cfg.position_mode, cfg.bottom_margin);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                let app = webview.app_handle();
                if let Some(state) = app.try_state::<AppState>() {
                    *state.main_zoom_override.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    let cfg = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    apply_main_window_zoom(app, &cfg);
                }
                if app.state::<commands::WindowLifecycle>().hidden() {
                    commands::suspend_main_webview(app);
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(windows)]
            commands::watch_renderers(&handle);

            // 1. Restore saved main window zoom, title & overlay window position/size/state
            let init_settings = {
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
                    handle.state::<commands::WindowLifecycle>().set_hidden(true);
                } else if let Some(main_win) = handle.get_webview_window("main") {
                    let _ = main_win.show();
                    let _ = main_win.set_focus();
                }

                current_settings
            };

            // 2. Register global shortcut Ctrl+Shift+L for toggling overlay click-through lock
            let want_shortcut = handle
                .state::<AppState>()
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .global_shortcut_enabled;
            if want_shortcut {
                if let Err(err) = app.global_shortcut().register(lock_shortcut) {
                    eprintln!("Startup global shortcut registration failed: {err}");
                    handle
                        .state::<AppState>()
                        .settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .global_shortcut_enabled = false;
                }
            }

            // 3. Build System Tray (localized to configured or OS UI language)
            let (lbl_show, lbl_overlay, lbl_lock, lbl_dir, lbl_quit, lbl_tip) =
                commands::tray_labels(
                    &init_settings.language,
                    init_settings.overlay.visible,
                    init_settings.overlay.locked,
                );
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
            app.manage(commands::TrayMenuState {
                show_main: show_main.clone(),
                toggle_overlay: toggle_overlay.clone(),
                toggle_lock: toggle_lock.clone(),
                open_dir: open_dir.clone(),
                quit: quit.clone(),
            });

            let mut tray_builder = TrayIconBuilder::with_id("lrc-studio-tray")
                .tooltip(lbl_tip)
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show_main" => {
                        commands::show_main_window(app.clone());
                    }
                    "toggle_overlay" => {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) = commands::toggle_overlay_visible(
                                app_handle.clone(),
                                app_handle.state(),
                            ) {
                                eprintln!("Overlay toggle failed: {err}");
                            }
                        });
                    }
                    "toggle_lock" => {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            if let Err(err) = commands::toggle_overlay_lock(
                                app_handle.clone(),
                                app_handle.state(),
                            ) {
                                eprintln!("Overlay lock failed: {err}");
                            }
                        });
                    }
                    "open_dir" => {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let state = app_handle.state::<AppState>();
                            let dir = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
                            if let Err(err) = commands::open_path_in_explorer(state, dir) {
                                eprintln!("Open lyrics directory failed: {err}");
                            }
                        });
                    }
                    "quit" => {
                        let apply_geometry = read_geometry(app);
                        let app_bg = app.clone();
                        tauri::async_runtime::spawn_blocking(move || {
                            let st = app_bg.state::<AppState>();
                            if let Err(err) = save_window_settings_with_geometry(
                                &st,
                                apply_geometry,
                                |_| Ok(()),
                            ) {
                                eprintln!("Window settings save failed: {err}");
                            }
                            app_bg.exit(0);
                        });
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

            commands::start_song_broadcaster(handle.clone());
            commands::start_settings_applier(handle.clone());
            playback_sync::start(handle.clone());
            library_watcher::start(handle)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
