mod async_guard;
pub(crate) use async_guard::wait_while_current;
mod lifecycle;
pub use lifecycle::*;
pub mod annotate;
pub mod cover;
pub mod fonts;
pub mod library;
pub mod search;
pub mod settings;
pub mod window;

pub use annotate::*;
pub use cover::*;
pub use fonts::*;
pub use library::*;
pub use search::*;
pub use settings::*;
pub use window::*;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use reqwest::Client;
use serde::Serialize;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager};

pub struct TrayMenuState {
    pub show_main: MenuItem<tauri::Wry>,
    pub toggle_overlay: MenuItem<tauri::Wry>,
    pub toggle_lock: MenuItem<tauri::Wry>,
    pub open_dir: MenuItem<tauri::Wry>,
    pub quit: MenuItem<tauri::Wry>,
}

pub fn tray_labels(
    lang: &str,
    visible: bool,
    locked: bool,
) -> (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str) {
    match resolve_effective_locale(lang) {
        "zh-Hans" => (
            "显示主窗口",
            if visible { "隐藏桌面歌词" } else { "显示桌面歌词" },
            if locked { "解锁桌面歌词" } else { "锁定桌面歌词" },
            "打开本地歌词目录",
            "退出 LrcStudio",
            "LrcStudio",
        ),
        "zh-Hant" => (
            "顯示主視窗",
            if visible { "隱藏桌面歌詞" } else { "顯示桌面歌詞" },
            if locked { "解鎖桌面歌詞" } else { "鎖定桌面歌詞" },
            "開啟本機歌詞目錄",
            "結束 LrcStudio",
            "LrcStudio",
        ),
        "ja" => (
            "メイン画面を表示",
            if visible { "デスクトップ歌詞を非表示" } else { "デスクトップ歌詞を表示" },
            if locked { "デスクトップ歌詞のロックを解除" } else { "デスクトップ歌詞をロック" },
            "歌詞フォルダを開く",
            "LrcStudio を終了",
            "LrcStudio",
        ),
        _ => (
            "Show Main Window",
            if visible { "Hide Desktop Lyrics" } else { "Show Desktop Lyrics" },
            if locked { "Unlock Desktop Lyrics" } else { "Lock Desktop Lyrics" },
            "Open Lyrics Folder",
            "Quit LrcStudio",
            "LrcStudio",
        ),
    }
}

pub fn update_tray_menu(app: &AppHandle, settings: &AppSettings) {
    let Some(tray) = app.try_state::<TrayMenuState>() else {
        return;
    };
    let (lbl_show, lbl_overlay, lbl_lock, lbl_dir, lbl_quit, _) = tray_labels(
        &settings.language,
        settings.overlay.visible,
        settings.overlay.locked,
    );
    let _ = tray.show_main.set_text(lbl_show);
    let _ = tray.toggle_overlay.set_text(lbl_overlay);
    let _ = tray.toggle_lock.set_text(lbl_lock);
    let _ = tray.open_dir.set_text(lbl_dir);
    let _ = tray.quit.set_text(lbl_quit);
}

#[cfg(test)]
mod tray_menu_tests {
    use super::tray_labels;

    #[test]
    fn tray_labels_describe_the_next_action_in_all_locales() {
        for (lang, show, hide, lock, unlock) in [
            ("zh-Hans", "显示桌面歌词", "隐藏桌面歌词", "锁定桌面歌词", "解锁桌面歌词"),
            ("zh-Hant", "顯示桌面歌詞", "隱藏桌面歌詞", "鎖定桌面歌詞", "解鎖桌面歌詞"),
            ("ja", "デスクトップ歌詞を表示", "デスクトップ歌詞を非表示", "デスクトップ歌詞をロック", "デスクトップ歌詞のロックを解除"),
            ("en", "Show Desktop Lyrics", "Hide Desktop Lyrics", "Lock Desktop Lyrics", "Unlock Desktop Lyrics"),
        ] {
            for visible in [false, true] {
                for locked in [false, true] {
                    let labels = tray_labels(lang, visible, locked);
                    assert_eq!(labels.1, if visible { hide } else { show });
                    assert_eq!(labels.2, if locked { unlock } else { lock });
                    assert!(!labels.1.contains("Ctrl+"));
                    assert!(!labels.2.contains("Ctrl+"));
                }
            }
        }
    }
}

use crate::model::{AppSettings, LoadedSong, PlayerSnapshot, SongMeta};
use crate::player::PlayerMonitor;
use crate::storage::load_song_from_folder;

pub struct SongBroadcastState {
    pub seq: AtomicU64,
    pub main_resync_epoch: AtomicU64,
    pub notify: tokio::sync::Notify,
}

impl Default for SongBroadcastState {
    fn default() -> Self {
        Self {
            seq: AtomicU64::new(0),
            main_resync_epoch: AtomicU64::new(0),
            notify: tokio::sync::Notify::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PendingSettingsEffects {
    pub apply_full: bool,
    pub language_changed: bool,
    pub pin_changed: bool,
    pub restore_overlay_geometry: bool,
    pub apply_overlay_state: bool,
    pub reconcile_shortcut: bool,
    pub emit_ui: bool,
}

impl PendingSettingsEffects {
    pub fn merge(&mut self, other: Self) {
        self.apply_full |= other.apply_full;
        self.language_changed |= other.language_changed;
        self.pin_changed |= other.pin_changed;
        self.restore_overlay_geometry |= other.restore_overlay_geometry;
        self.apply_overlay_state |= other.apply_overlay_state;
        self.reconcile_shortcut |= other.reconcile_shortcut;
        self.emit_ui |= other.emit_ui;
    }

    pub fn take(&mut self) -> Self {
        std::mem::take(self)
    }
}

pub struct SettingsBroadcastState {
    pub seq: AtomicU64,
    pub effects: Mutex<PendingSettingsEffects>,
    pub notify: tokio::sync::Notify,
}

impl Default for SettingsBroadcastState {
    fn default() -> Self {
        Self {
            seq: AtomicU64::new(0),
            effects: Mutex::new(PendingSettingsEffects::default()),
            notify: tokio::sync::Notify::new(),
        }
    }
}

pub struct AppState {
    pub data_root: PathBuf,
    pub settings: Mutex<AppSettings>,
    pub player: Arc<PlayerMonitor>,
    pub http: Client,
    pub current_song: Mutex<Option<LoadedSong>>,
    pub last_loaded_track_key: Mutex<crate::player::RecordingKey>,
    pub fetch_status: Mutex<String>,
    pub settings_update: Mutex<()>,
    pub calibration: Arc<Mutex<()>>,
    pub track_generation: AtomicU64,
    pub cover_cache_epoch: AtomicU64,
    pub cover_cache_mutation: Mutex<()>,
    pub cover_probe_generation: tokio::sync::watch::Sender<u64>,
    pub last_internal_write_at: Mutex<Instant>,
    pub main_zoom_override: Mutex<Option<f64>>,
    pub song_broadcast: Arc<SongBroadcastState>,
    pub settings_broadcast: Arc<SettingsBroadcastState>,
}

pub fn mark_internal_write(state: &AppState) {
    if let Ok(mut g) = state.last_internal_write_at.lock() {
        *g = Instant::now();
    }
}

/// Validate a single folder name (rejects `..`, absolute paths, or nested path separators).
pub(crate) fn safe_child_folder(lyrics_dir: &Path, folder_name: &str) -> Result<PathBuf, String> {
    let mut comps = Path::new(folder_name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => verify_folder_within_library(lyrics_dir, &lyrics_dir.join(folder_name)),
        _ => Err("非法的歌词目录名称".to_string()),
    }
}

/// Verify that `folder_path` stays inside `lyrics_dir` (guards against arbitrary filesystem reads/writes).
/// Returns the original clean `folder_path` (without Windows `\\?\` extended-length prefix from
/// `fs::canonicalize`) so path comparisons with `current_song.folder_path` stay consistent!
pub(crate) fn verify_folder_within_library(
    lyrics_dir: &Path,
    folder_path: &Path,
) -> Result<PathBuf, String> {
    let root = fs::canonicalize(lyrics_dir).map_err(|e| e.to_string())?;
    let target = fs::canonicalize(folder_path).map_err(|e| format!("歌曲目录不存在: {e}"))?;
    if !target.is_dir() || target.parent() != Some(root.as_path()) {
        return Err("拒绝访问非歌词库直属目录".into());
    }
    Ok(lyrics_dir.join(target.file_name().ok_or("Invalid song path")?))
}

/// Resolve the target's path without parsing lyric files. Raw editing must remain
/// possible even if a file is malformed. Reuse the same library-boundary checks.
pub(crate) fn resolve_target_folder(
    state: &AppState,
    folder_path: Option<&str>,
) -> Result<PathBuf, String> {
    let lyrics_dir = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    if let Some(fp) = folder_path.filter(|s| !s.trim().is_empty()) {
        return verify_folder_within_library(&lyrics_dir, Path::new(fp));
    }
    let folder = state.current_song.lock().unwrap_or_else(|e| e.into_inner())
        .as_ref().map(|song| PathBuf::from(&song.folder_path))
        .ok_or_else(|| "当前未加载任何歌曲".to_string())?;
    verify_folder_within_library(&lyrics_dir, &folder)
}

pub(crate) fn load_target_song(
    state: &AppState,
    folder_path: Option<&str>,
) -> Result<(LoadedSong, PathBuf), String> {
    let folder = resolve_target_folder(state, folder_path)?;
    Ok((load_song_from_folder(&folder)?, folder))
}

pub(crate) fn reload_after_edit(
    app: &AppHandle,
    state: &AppState,
    folder: &Path,
) -> Result<LoadedSong, String> {
    use std::sync::atomic::Ordering::SeqCst;
    mark_internal_write(state);
    // Internal mutations serialize under WRITER. Read exactly once and publish
    // while still holding the writer, so another edit cannot overtake us.
    // Only acquire current_song after parsing; never hold its lock during disk I/O.
    let (reloaded, published) = {
        let _guard = crate::storage::transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        crate::storage::transaction::recover(folder).map_err(|e| e.to_string())?;
        let reloaded = crate::storage::load_song_locked(folder)?;
        let mut live = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        let published = live.as_ref().is_some_and(|s| s.folder_path == reloaded.folder_path);
        if published {
            *live = Some(reloaded.clone());
            state.song_broadcast.seq.fetch_add(1, SeqCst);
        }
        (reloaded, published)
    };
    if published {
        state.song_broadcast.notify.notify_one();
    }
    refresh_library(app);
    Ok(reloaded)
}

#[derive(Debug, Clone, Serialize)]
pub struct InitialStatePayload {
    pub settings: AppSettings,
    pub player: PlayerSnapshot,
    pub current_song: Option<LoadedSong>,
    pub fetch_status: String,
    pub local_songs: Vec<SongMeta>,
}

/// Lightweight initial state for the Desktop Overlay window: omits `local_songs` (300+ items)
/// and `thumbnail_data_url` (multi-hundred-KB base64 cover) so the overlay renderer stays tiny!
#[derive(Debug, Clone, Serialize)]
pub struct OverlayInitialStatePayload {
    pub settings: AppSettings,
    pub connected: bool,
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub current_song: Option<LoadedSong>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerTickPayload {
    pub connected: bool,
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub has_timeline: bool,
    pub seek_id: Option<u32>,
    pub active_player_key: String,
    pub player_global_offset_ms: i64,
    pub effective_offset_ms: i64,
}

pub fn broadcast_library_and_song(app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    broadcast_song_only(app, state, song);
    refresh_library(app);
}

/// Emit only `song-loaded` / `song-status` via the single ordered broadcaster
/// (avoids re-scanning 300+ lyric folders on disk on every track change and prevents
/// out-of-order emissions across concurrent threads).
pub fn broadcast_song_only(_app: &AppHandle, state: &AppState, song: Option<LoadedSong>) {
    {
        let mut current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        *current = song;
        state
            .song_broadcast
            .seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    state.song_broadcast.notify.notify_one();
}

/// Atomically clear/update both `current_song` and `fetch_status` and trigger the ordered broadcaster.
pub fn set_song_and_status(state: &AppState, status: &str, song: Option<LoadedSong>) {
    {
        let mut current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        *current = song;
        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = status.to_string();
        state
            .song_broadcast
            .seq
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    state.song_broadcast.notify.notify_one();
}

/// Commit a persisted `AppSettings` under `state.settings_update` with a monotonically
/// increasing revision and enqueue ordered OS/UI application (caller must release
/// `settings_update` before or right after calling `notify_settings_applier`).
pub(crate) fn commit_settings_revision(
    state: &AppState,
    next: &mut AppSettings,
    effects: PendingSettingsEffects,
) {
    // Same lock order as the consumer. Publish the sequence only after both
    // the snapshot and pending effects are committed, so no wake can consume
    // a revision with stale data or lose an effect.
    let mut live = state.settings.lock().unwrap_or_else(|e| e.into_inner());
    let mut pending = state.settings_broadcast.effects.lock().unwrap_or_else(|e| e.into_inner());
    let rev = state.settings_broadcast.seq.load(std::sync::atomic::Ordering::SeqCst) + 1;
    next.revision = rev;
    *live = next.clone();
    pending.merge(effects);
    state.settings_broadcast.seq.store(rev, std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn notify_settings_applier(state: &AppState) {
    state.settings_broadcast.notify.notify_one();
}

/// Single-consumer ordered applier for committed settings revisions.
/// Ensures OS window state, tray language, shortcut registration, player preferences,
/// and `settings-updated` UI events ALWAYS converge to the newest committed revision
/// without holding `settings_update` across Win32/UI calls.
pub fn start_settings_applier(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_seq = 0u64;
        let broadcast = Arc::clone(&app.state::<AppState>().settings_broadcast);
        loop {
            broadcast.notify.notified().await;
            loop {
                let target_seq = broadcast.seq.load(std::sync::atomic::Ordering::SeqCst);
                if target_seq == last_seq {
                    break;
                }
                let app_bg = app.clone();
                let broadcast_bg = Arc::clone(&broadcast);
                let applied = tauri::async_runtime::spawn_blocking(move || {
                    let app = app_bg;
                    let broadcast = broadcast_bg;
                    let state = app.state::<AppState>();
                    let (saved, effects, snap_seq) = {
                        let live = state.settings.lock().unwrap_or_else(|e| e.into_inner());
                        let eff = broadcast
                            .effects
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .take();
                        let seq = broadcast.seq.load(std::sync::atomic::Ordering::SeqCst);
                        (live.clone(), eff, seq)
                    };
                    if effects.reconcile_shortcut {
                        if let Err(err) = apply_global_shortcut(&app, saved.global_shortcut_enabled) {
                            eprintln!("Global shortcut reconcile failed: {err}");
                            if saved.global_shortcut_enabled {
                                let _serialize = state.settings_update.lock().unwrap_or_else(|e| e.into_inner());
                                let mut live = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
                                if live.revision == saved.revision && live.global_shortcut_enabled {
                                    live.global_shortcut_enabled = false;
                                    if let Err(save_err) = crate::storage::save_settings(&state.data_root, &live) {
                                        eprintln!("Shortcut rollback persistence failed: {save_err}");
                                    }
                                    commit_settings_revision(&state, &mut live, PendingSettingsEffects {
                                        emit_ui: true, ..Default::default()
                                    });
                                    notify_settings_applier(&state);
                                }
                            }
                        }
                    }
                    if effects.apply_full {
                        state
                            .player
                            .set_preferences(saved.preferred_player.clone(), saved.force_smtc_seek);
                        apply_main_window_zoom(&app, &saved);
                        apply_main_window_title(&app, &saved);
                    }
                    if effects.restore_overlay_geometry && saved.overlay.visible {
                        restore_overlay_geometry(&app, &saved);
                    }
                    if effects.pin_changed
                        && matches!(
                            saved.overlay.position_mode.as_str(),
                            "bottom_center" | "top_center"
                        )
                    {
                        if let Some(overlay) = app.get_webview_window("overlay") {
                            apply_pinned_position(
                                &overlay,
                                &saved.overlay.position_mode,
                                saved.overlay.bottom_margin,
                            );
                        }
                    }
                    if effects.apply_full || effects.apply_overlay_state {
                        apply_overlay_window_state(&app, &saved);
                    }
                    // Keep the tray's actions in the same ordered revision as the overlay,
                    // including changes from the shortcut, close button, and settings UI.
                    if effects.language_changed || effects.apply_full || effects.apply_overlay_state {
                        update_tray_menu(&app, &saved);
                    }
                    if effects.emit_ui {
                        emit_ui(&app, "settings-updated", &saved);
                    }
                    snap_seq
                }).await;
                let snap_seq = match applied {
                    Ok(seq) => seq,
                    Err(err) => {
                        eprintln!("Settings applier task failed: {err}");
                        // The failed task may have consumed effects. Reconcile
                        // the full latest snapshot on the next iteration.
                        broadcast.effects.lock().unwrap_or_else(|e| e.into_inner()).merge(PendingSettingsEffects {
                            apply_full: true, language_changed: true, pin_changed: true,
                            restore_overlay_geometry: true, apply_overlay_state: true,
                            reconcile_shortcut: true, emit_ui: true,
                        });
                        // Avoid a tight loop if the platform repeatedly fails.
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        continue;
                    }
                };
                last_seq = snap_seq;
            }
        }
    });
}

/// Trigger the ordered broadcaster to push the latest `(song-status, song-loaded)` snapshot
/// to the main window after resume from tray (guarded by `WindowLifecycle` epoch).
pub fn request_main_song_resync(state: &AppState, epoch: u64) {
    state
        .song_broadcast
        .main_resync_epoch
        .fetch_max(epoch, std::sync::atomic::Ordering::SeqCst);
    state.song_broadcast.notify.notify_one();
}

/// Single-consumer ordered broadcaster for `song-status` and `song-loaded`.
/// Holds `current_song` + `fetch_status` only for an instant to clone the latest state,
/// NEVER across `emit_ui`, while guaranteeing stale preempted threads can never emit
/// an older track after a newer one.
pub fn start_song_broadcaster(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut last_seq = 0u64;
        let mut last_main_epoch = 0u64;
        let notify_state = Arc::clone(&app.state::<AppState>().song_broadcast);
        loop {
            notify_state.notify.notified().await;
            loop {
                let state = app.state::<AppState>();
                let target_seq = notify_state.seq.load(std::sync::atomic::Ordering::SeqCst);
                let target_epoch = notify_state
                    .main_resync_epoch
                    .load(std::sync::atomic::Ordering::SeqCst);
                let need_broadcast = target_seq != last_seq;
                let need_main_resync = target_epoch != last_main_epoch;
                if !need_broadcast && !need_main_resync {
                    break;
                }
                let (song, status, snap_seq) = {
                    let current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
                    let status = state
                        .fetch_status
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    let seq = notify_state.seq.load(std::sync::atomic::Ordering::SeqCst);
                    (current.clone(), status, seq)
                };
                if need_broadcast {
                    emit_ui(&app, "song-status", &status);
                    emit_ui(&app, "song-loaded", &song);
                    last_seq = snap_seq;
                    if need_main_resync {
                        last_main_epoch = target_epoch;
                    }
                } else if need_main_resync {
                    if app.state::<WindowLifecycle>().current(target_epoch) {
                        emit_main(&app, "song-status", &status);
                        emit_main(&app, "song-loaded", &song);
                    }
                    last_main_epoch = target_epoch;
                }
            }
        }
    });
}

#[tauri::command]
pub async fn control_playback(
    state: tauri::State<'_, AppState>,
    app_id: String,
    action: crate::player::TransportAction,
) -> Result<bool, String> {
    let monitor = Arc::clone(&state.player);
    tauri::async_runtime::spawn_blocking(move || monitor.control(&app_id, action))
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn seek_playback(
    state: tauri::State<'_, AppState>,
    seek_id: u32,
    position_ms: u64,
) -> Result<bool, String> {
    let monitor = Arc::clone(&state.player);
    tauri::async_runtime::spawn_blocking(move || monitor.seek(seek_id, position_ms))
        .await
        .map_err(|err| err.to_string())
}

pub(crate) fn emit_main(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    if !app.state::<WindowLifecycle>().hidden() {
        let _ = app.emit_to("main", event, payload);
    }
}

pub(crate) fn emit_ui(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    let _ = app.emit_to("overlay", event, &payload);
    emit_main(app, event, payload);
}

pub(crate) fn refresh_library(app: &AppHandle) {
    emit_main(app, "library-refresh-requested", ());
}

// Publish status and song together via the single ordered broadcaster; never scan
// the library between checking the generation and updating the selection.
pub(crate) fn publish_selection(
    app: &AppHandle, state: &AppState, generation: u64, status: &str,
    song: Option<LoadedSong>, manual: bool,
) -> Result<(), String> {
    publish_selection_if(app, state, generation, status, song, manual, || true)
}

/// Recheck slow work's live context as close to publication as possible.
/// The predicate may take short-lived settings or player snapshot locks only;
/// it must not perform I/O, acquire WRITER, or acquire current_song/last-loaded locks.
pub(crate) fn publish_selection_if(
    _app: &AppHandle, state: &AppState, generation: u64, status: &str,
    song: Option<LoadedSong>, manual: bool,
    still_current: impl FnOnce() -> bool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    {
        let mut current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
        if !still_current() {
            return Err("Track or library changed".into());
        }
        if manual {
            state.track_generation.compare_exchange(generation, generation.wrapping_add(1), SeqCst, SeqCst)
                .map_err(|_| "Track changed")?;
        } else if state.track_generation.load(SeqCst) != generation {
            return Err("Track changed".into());
        }
        current.clone_from(&song);
        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = status.into();
        state.song_broadcast.seq.fetch_add(1, SeqCst);
    }
    state.song_broadcast.notify.notify_one();
    Ok(())
}
