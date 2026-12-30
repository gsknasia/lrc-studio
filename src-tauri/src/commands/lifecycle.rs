use super::{window::read_geometry, AppState};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

#[derive(Default, Clone)]
pub struct WindowLifecycle {
    hidden: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    geometry_revision: Arc<AtomicU64>,
    moved: Arc<Mutex<Option<Instant>>>,
    flushing: Arc<AtomicBool>,
}

impl WindowLifecycle {
    pub fn hidden(&self) -> bool { self.hidden.load(Ordering::SeqCst) }
    pub fn set_hidden(&self, hidden: bool) { self.hidden.store(hidden, Ordering::SeqCst); }
    pub fn transition(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1)
    }
    pub fn current(&self, id: u64) -> bool {
        self.epoch.load(Ordering::SeqCst) == id
    }
    pub fn geometry_revision(&self) -> u64 {
        self.geometry_revision.load(Ordering::SeqCst)
    }
    pub fn geometry_changed(&self) {
        self.geometry_revision.fetch_add(1, Ordering::SeqCst);
        *self.moved.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
    // Only the debounced writer consumes pending changes. Other saves may have older snapshots.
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
    let lifecycle = app.state::<WindowLifecycle>().inner().clone();
    if lifecycle.flushing.load(Ordering::Acquire) || !lifecycle.take_due(Instant::now()) {
        return;
    }
    if lifecycle
        .flushing
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        struct Reset(Arc<AtomicBool>);
        impl Drop for Reset {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _reset = Reset(lifecycle.flushing.clone());
        let state = handle.state::<AppState>();
        // Query live overlay geometry BEFORE locking `state.settings_update` to prevent AB-BA
        // deadlocks with the Win32 main UI thread.
        let apply_geometry = read_geometry(&handle);
        let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
        if lifecycle
            .moved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return;
        }
        let mut next = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
        apply_geometry(&mut next);
        // Write settings.json outside `state.settings` lock so `playback_sync` never blocks.
        match crate::storage::save_settings(&state.data_root, &next) {
            Ok(()) => {
                *state.settings.lock().unwrap_or_else(|e| e.into_inner()) = next;
            }
            Err(err) => eprintln!("Overlay geometry save failed: {err}"),
        }
    });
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

#[test]
fn later_geometry_survives_an_older_snapshot() {
    let lifecycle = WindowLifecycle::default();
    lifecycle.geometry_changed();
    let snapshot = lifecycle.geometry_revision();
    lifecycle.geometry_changed();
    assert_ne!(snapshot, lifecycle.geometry_revision());
    assert!(lifecycle.take_due(Instant::now() + Duration::from_secs(1)));
    assert_ne!(snapshot, lifecycle.geometry_revision());
}
