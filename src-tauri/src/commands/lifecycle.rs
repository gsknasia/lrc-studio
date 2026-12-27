use super::{capture_overlay_geometry, AppState};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

#[derive(Default, Clone)]
pub struct WindowLifecycle {
    epoch: Arc<AtomicU64>,
    moved: Arc<Mutex<Option<Instant>>>,
}

impl WindowLifecycle {
    pub fn transition(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
    }
    pub fn current(&self, id: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) == id
    }
    pub fn geometry_changed(&self) {
        *self.moved.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
    fn take_due(&self, now: Instant) -> bool {
        let mut last = self.moved.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_millis(500)) {
            *last = None;
            true
        } else {
            false
        }
    }
}

pub fn flush_geometry_if_due(app: &AppHandle) {
    let lifecycle = app.state::<WindowLifecycle>();
    if !lifecycle.take_due(Instant::now()) {
        return;
    }
    let state = app.state::<AppState>();
    let mut snapshot = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    capture_overlay_geometry(app, &mut snapshot);
    let mut settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
    if lifecycle
        .moved
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
    {
        return;
    }
    let src = snapshot.overlay;
    let dest = &mut settings.overlay;
    dest.window_x = src.window_x;
    dest.window_y = src.window_y;
    dest.window_width = src.window_width;
    dest.window_height = src.window_height;
    if let Err(err) = crate::storage::save_settings(&state.data_root, &settings) {
        eprintln!("Overlay geometry save failed: {err}");
    }
}

#[cfg(windows)]
pub fn watch_renderers(app: &AppHandle) {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, ProcessFailedEventHandler};
    for label in ["main", "overlay"] {
        let Some(win) = app.get_webview_window(label) else {
            continue;
        };
        let result = win.with_webview(move |wv| unsafe {
            let Ok(core) = wv.controller().CoreWebView2() else {
                return;
            };
            let mut last: Option<Instant> = None;
            let handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
                let (Some(sender), Some(args)) = (sender, args) else {
                    return Ok(());
                };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                eprintln!("{label} WebView2 process failure {kind:?}");
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    && !last.is_some_and(|t| t.elapsed() < Duration::from_secs(30))
                {
                    last = Some(Instant::now());
                    if let Err(err) = sender.Reload() {
                        eprintln!("{label} reload failed: {err}");
                    }
                }
                Ok(())
            }));
            let mut token = 0;
            if let Err(err) = core.add_ProcessFailed(&handler, &mut token) {
                eprintln!("{label} watch failed: {err}");
            }
        });
        if let Err(err) = result {
            eprintln!("{label} webview unavailable: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_suspend_after_reopen_and_hide() {
        let s = WindowLifecycle::default();
        let old = s.transition();
        let show = s.clone().transition();
        let new = s.transition();
        assert!(!s.current(old));
        assert!(!s.current(show));
        assert!(s.current(new));
    }
    #[test]
    fn geometry_flushes_once_after_last_move() {
        let s = WindowLifecycle::default();
        let t = Instant::now();
        s.geometry_changed();
        assert!(!s.take_due(t + Duration::from_millis(499)));
        *s.moved.lock().unwrap() = Some(t + Duration::from_millis(400));
        assert!(!s.take_due(t + Duration::from_millis(500)));
        assert!(s.take_due(t + Duration::from_millis(900)));
        assert!(!s.take_due(t + Duration::from_secs(2)));
    }
}
