use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::AppState;
use crate::model::AppSettings;

// Window queries may dispatch to the UI thread. Never hold settings while waiting.
pub(crate) fn read_geometry(app: &AppHandle) -> impl FnOnce(&mut AppSettings) + Send + 'static {
    let lifecycle = app.state::<super::WindowLifecycle>().inner().clone();
    let revision = lifecycle.geometry_revision();
    let window = app.get_webview_window("overlay");
    let position = window.as_ref().and_then(|w| w.outer_position().ok())
        .filter(|p| p.x > -10000 && p.y > -10000 && p.x < 20000 && p.y < 20000);
    let size = window.as_ref().and_then(|w| w.inner_size().ok())
        .filter(|s| (300..=8000).contains(&s.width) && (80..=4000).contains(&s.height));
    move |settings| {
        if lifecycle.geometry_revision() != revision {
            return;
        }
        if let Some(pos) = position {
            settings.overlay.window_x = Some(pos.x);
            settings.overlay.window_y = Some(pos.y);
        }
        if let Some(size) = size {
            settings.overlay.window_width = Some(size.width);
            settings.overlay.window_height = Some(size.height);
        }
    }
}

pub(crate) fn save_window_settings_with_geometry(
    state: &AppState,
    apply_geometry: impl FnOnce(&mut AppSettings),
    edit: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<AppSettings, String> {
    let next = {
        let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let prev_visible = next.overlay.visible;
        apply_geometry(&mut next);
        edit(&mut next)?;
        let became_visible = !prev_visible && next.overlay.visible;
        // Persist completely outside `state.settings` lock so `playback_sync` and UI reads never stall.
        crate::storage::save_settings(&state.data_root, &next)?;
        super::commit_settings_revision(
            state,
            &mut next,
            super::PendingSettingsEffects {
                apply_full: false,
                language_changed: false,
                pin_changed: false,
                restore_overlay_geometry: became_visible,
                apply_overlay_state: true,
                reconcile_shortcut: false,
                emit_ui: true,
            },
        );
        next
    };
    Ok(next)
}

pub(crate) fn save_window_settings(
    app: &AppHandle,
    state: &AppState,
    edit: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<AppSettings, String> {
    // Capture live window geometry BEFORE acquiring `state.settings_update` so a worker thread
    // NEVER waits on the Win32 main UI thread while holding `settings_update`.
    let apply_geometry = read_geometry(app);
    save_window_settings_with_geometry(state, apply_geometry, edit)
}

pub fn restore_overlay_geometry(app: &AppHandle, settings: &AppSettings) {
    let Some(overlay) = app.get_webview_window("overlay") else { return };
    let cfg = &settings.overlay;
    // Let Windows switch DPI before restoring the saved physical size.
    if let (Some(x), Some(y)) = (cfg.window_x, cfg.window_y) {
        let visible = overlay.available_monitors().unwrap_or_default().iter().any(|m| {
            let work = m.work_area();
            let dx = i64::from(x) - i64::from(work.position.x);
            let dy = i64::from(y) - i64::from(work.position.y);
            dx > -i64::from(cfg.window_width.unwrap_or(300)) + 60
                && dx < i64::from(work.size.width) - 60
                && dy > -40 && dy < i64::from(work.size.height) - 40
        });
        if visible {
            let _ = overlay.set_position(tauri::PhysicalPosition::new(x, y));
        } else if let Ok(Some(m)) = overlay.primary_monitor() {
            let p = m.work_area().position;
            let _ = overlay.set_position(tauri::PhysicalPosition::new(p.x + 20, p.y + 20));
        }
    }
    if let (Some(w @ 300..=8000), Some(h @ 80..=4000)) = (cfg.window_width, cfg.window_height) {
        let _ = overlay.set_size(tauri::PhysicalSize::new(w, h));
    }
    if matches!(cfg.position_mode.as_str(), "bottom_center" | "top_center") {
        apply_pinned_position(&overlay, &cfg.position_mode, cfg.bottom_margin);
    }
}

pub fn apply_pinned_position(overlay: &tauri::WebviewWindow, mode: &str, margin_px: i32) {
    if overlay.is_minimized().unwrap_or(false) { return; }
    let monitor = overlay
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| overlay.primary_monitor().ok().flatten());
    let Some(m) = monitor else {
        return;
    };
    let work = m.work_area();
    let scale = m.scale_factor();
    let win_size = overlay
        .outer_size()
        .unwrap_or_else(|_| tauri::PhysicalSize::new(960, 220));
    let margin_phys = (margin_px.clamp(0, 10000) as f64 * scale).round().min(work.size.height.saturating_sub(win_size.height) as f64) as i32;

    let x = work.position.x + ((work.size.width as i32 - win_size.width as i32) / 2);
    let y = if mode == "top_center" {
        work.position.y + margin_phys
    } else {
        // bottom_center: docked cleanly above the Windows taskbar work area
        work.position.y + work.size.height as i32 - win_size.height as i32 - margin_phys
    };
    let _ = overlay.set_position(tauri::PhysicalPosition::new(x, y));
}

pub fn apply_main_window_zoom(app: &AppHandle, settings: &AppSettings) {
    // Respect active zoom override (e.g. Viewing Mode locked to 1.0) so settings updates
    // from either window never flash the main window back to Edit Mode's `ui_scale`.
    if let Some(state) = app.try_state::<AppState>() {
        if state
            .main_zoom_override
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some()
        {
            return;
        }
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let clamped = settings.ui_scale.clamp(0.85, 1.8);
        let _ = main_win.set_zoom(clamped);
    }
}

/// Temporarily override main window WebView zoom (e.g. `Some(1.0)` in Viewing Mode so
/// Edit Mode's 120%+ UI scale never double-scales Viewing Mode), or restore `settings.ui_scale`
/// when `zoom` is `None`.
#[tauri::command]
pub fn set_main_window_zoom_override(
    app: AppHandle,
    state: State<'_, AppState>,
    zoom: Option<f64>,
) {
    let clamped_override = zoom.map(|z| z.clamp(0.5, 2.0));
    if let Ok(mut guard) = state.main_zoom_override.lock() {
        *guard = clamped_override;
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let target = clamped_override
            .unwrap_or_else(|| state.settings.lock().unwrap_or_else(|e| e.into_inner()).ui_scale.clamp(0.85, 1.8));
        let _ = main_win.set_zoom(target);
    }
}

/// Register or unregister Windows startup entry in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn apply_auto_start(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };

        let to_wide = |s: &OsStr| -> Vec<u16> {
            s.encode_wide().chain(std::iter::once(0)).collect()
        };

        let subkey = to_wide(OsStr::new(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        ));
        let value_name = to_wide(OsStr::new("LrcStudio"));

        unsafe {
            let exe = if enabled {
                Some(std::env::current_exe().map_err(|e| e.to_string())?)
            } else {
                None
            };
            let mut hkey = HKEY::default();
            let open_res = if enabled {
                RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), &mut hkey)
            } else {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(subkey.as_ptr()),
                    Some(0),
                    KEY_SET_VALUE,
                    &mut hkey,
                )
            };
            if !enabled && open_res == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if open_res.is_err() {
                return Err(format!("无法打开开机自启注册表项: {:?}", open_res));
            }

            let op_res = if let Some(exe) = exe {
                let cmd = format!("\"{}\" --autostart", exe.display());
                let data_w = to_wide(OsStr::new(&cmd));
                let byte_slice = std::slice::from_raw_parts(
                    data_w.as_ptr() as *const u8,
                    data_w.len() * 2,
                );
                let set_res = RegSetValueExW(
                    hkey,
                    PCWSTR(value_name.as_ptr()),
                    Some(0),
                    REG_SZ,
                    Some(byte_slice),
                );
                if set_res.is_err() {
                    Err(format!("写入开机自启注册表失败: {:?}", set_res))
                } else {
                    Ok(())
                }
            } else {
                // Ignore ERROR_FILE_NOT_FOUND when deleting an already-absent entry
                let status = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
                if status.is_ok() || status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(format!("Cannot disable auto-start: {status:?}"))
                }
            };

            let _ = RegCloseKey(hkey);
            op_res
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}

/// Register or unregister the global lock-toggle shortcut (Ctrl+Shift+L) according to the setting.
pub fn apply_global_shortcut(app: &AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};
    let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL);
    let gs = app.global_shortcut();
    if enabled {
        if !gs.is_registered(shortcut) {
            gs.register(shortcut).map_err(|e| e.to_string())?;
        }
    } else if gs.is_registered(shortcut) {
        gs.unregister(shortcut).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn apply_overlay_window_state(app: &AppHandle, settings: &AppSettings) {
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_always_on_top(true);
        let _ = overlay.set_ignore_cursor_events(settings.overlay.locked);
        if settings.overlay.visible {
            let _ = overlay.show();
        } else {
            let _ = overlay.hide();
        }
    }
}

pub fn detect_system_locale() -> &'static str {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        let primary = lang_id & 0x03FF;
        if primary == 0x11 {
            return "ja";
        }
        if primary == 0x04 {
            return match lang_id {
                0x0404 | 0x0C04 | 0x1404 => "zh-Hant",
                _ => "zh-Hans",
            };
        }
        return "en";
    }
    #[cfg(not(windows))]
    {
        "en"
    }
}

pub fn resolve_effective_locale(lang: &str) -> &'static str {
    match lang {
        "zh-Hans" => "zh-Hans",
        "zh-Hant" => "zh-Hant",
        "ja" => "ja",
        "en" => "en",
        _ => detect_system_locale(),
    }
}

pub fn localized_main_title(_lang: &str) -> &'static str {
    "LrcStudio"
}

pub fn apply_main_window_title(app: &AppHandle, settings: &AppSettings) {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.set_title(localized_main_title(&settings.language));
    }
}

/// Hint Windows to trim committed pages from the Rust process working set
/// (e.g. right after dropping the ~70–90MB Lindera IPADIC dictionary or hiding to tray).
pub fn trim_process_working_set() {
    #[cfg(windows)]
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetProcessWorkingSetSize(
                h_process: isize,
                min_size: usize,
                max_size: usize,
            ) -> i32;
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Suspend the hidden Main Window's WebView2 renderer process to release RAM while
/// minimized to system tray (Desktop Overlay continues running undisturbed).
pub fn suspend_main_webview(app: &AppHandle) {
    let _ = set_main_active(app, false);
}

fn set_main_active(app: &AppHandle, active: bool) -> u64 {
    let lifecycle = app.state::<super::WindowLifecycle>().inner().clone();
    lifecycle.set_hidden(!active);
    let id = lifecycle.transition();
    #[cfg(windows)]
    if let Some(win) = app.get_webview_window("main") {
        let lc_cb = lifecycle.clone();
        let result = win.with_webview(move |wv| unsafe {
            use webview2_com::{
                Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler,
            };
            use windows_core::Interface;
            if !lc_cb.current(id) {
                return;
            }
            let controller = wv.controller();
            let core = controller
                .CoreWebView2()
                .and_then(|c| c.cast::<ICoreWebView2_3>());
            if active {
                if let Ok(c) = &core {
                    if let Err(err) = c.Resume() {
                        eprintln!("Resume failed: {err}");
                    }
                }
            }
            if let Err(err) = controller.SetIsVisible(active) {
                eprintln!("WebView visibility failed: {err}");
                return;
            }
            if active {
                return;
            }
            if let Ok(c) = core {
                let resume = c.clone();
                let handler = TrySuspendCompletedHandler::create(Box::new(move |status, ok| {
                    if status.is_ok() && ok && !lc_cb.hidden() {
                        resume.Resume()?;
                    } else if lc_cb.current(id) {
                        if status.is_ok() && ok {
                            trim_process_working_set();
                        } else {
                            eprintln!("WebView suspension declined: {status:?}");
                        }
                    }
                    Ok(())
                }));
                if let Err(err) = c.TrySuspend(&handler) {
                    eprintln!("Suspend failed: {err}");
                }
            }
        });
        if let Err(err) = result {
            eprintln!("WebView dispatch failed: {err}");
        }
    }
    id
}

#[tauri::command]
pub fn show_main_window(app: AppHandle) {
    let epoch = set_main_active(&app, true);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
    tauri::async_runtime::spawn_blocking(move || {
        let is_current = || {
            app.try_state::<super::WindowLifecycle>()
                .is_some_and(|lc| !lc.hidden() && lc.current(epoch))
        };
        if !is_current() {
            return;
        }
        // Resync latest track metadata, loaded song & library in case changes happened while suspended.
        // Song/status resync is routed through the single ordered broadcaster so it can never
        // overwrite a newer `publish_selection` event.
        if let Some(state) = app.try_state::<AppState>() {
            let song = state
                .current_song
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let mut snap = state.player.snapshot();
            if snap.connected && snap.duration_ms == 0 {
                if let Some(ref s) = song {
                    if s.meta.duration_ms > 0
                        && crate::matching::gate::local_match(
                            &snap.title,
                            &snap.artist,
                            &snap.album,
                            0,
                            &s.meta,
                        )
                    {
                        snap.duration_ms = s.meta.duration_ms;
                    }
                }
            }
            let settings = state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if !is_current() {
                return;
            }
            let _ = app.emit_to("main", "settings-updated", &settings);
            let _ = app.emit_to("main", "player-meta-updated", &snap);
            super::request_main_song_resync(&state, epoch);
            let _ = app.emit_to("main", "library-refresh-requested", ());
        }
    });
}
