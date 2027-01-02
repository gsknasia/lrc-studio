mod transport;
pub use transport::TransportAction;
mod cover;
use cover::{Cover, Refresh};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::PlayerSnapshot;

/// Internal clock state used to smoothly interpolate playback position at 60fps
/// between coarse Windows SMTC timeline updates.
#[derive(Debug, Clone)]
struct ClockAnchor {
    #[cfg(windows)]
    session: Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession>,
    connected: bool,
    app_id: String,
    title: String,
    artist: String,
    album: String,
    is_playing: bool,
    base_position_ms: u64,
    duration_ms: u64,
    has_timeline: bool,
    seek_generation: u32,
    can_seek: bool,
    force_seek: bool,
    anchor_instant: Instant,
    last_smtc_position_ms: u64,
    last_smtc_updated_ticks: i64,
    /// When a track just switched, Windows SMTC frequently reports the *previous* track's
    /// tail position (e.g. `03:18`) for 200-1200ms before resetting to `0:00`.
    /// Holding `awaiting_zero_reset = true` gates position at `0:00` until SMTC resets,
    /// preventing the jarring flash of the song's last lyric line!
    awaiting_zero_reset: bool,
    track_changed_at: Instant,
    prev_track_tail_pos_ms: u64,
    cover: Option<Arc<Cover>>,
    cover_revision: u64,
    // Independent of the debounced lyric generation and thumbnail refresh.
    track_revision: u64,
    manual_cover_sequence: u64,
    smtc_sessions: Vec<String>,
    preferred_filter: String,
}

impl Default for ClockAnchor {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            session: None,
            connected: false,
            app_id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            is_playing: false,
            base_position_ms: 0,
            duration_ms: 0,
            has_timeline: false,
            seek_generation: 0,
            can_seek: false,
            force_seek: false,
            anchor_instant: Instant::now(),
            last_smtc_position_ms: 0,
            last_smtc_updated_ticks: 0,
            awaiting_zero_reset: false,
            track_changed_at: Instant::now(),
            prev_track_tail_pos_ms: 0,
            cover: None,
            cover_revision: 0,
            track_revision: 0,
            manual_cover_sequence: 0,
            smtc_sessions: Vec::new(),
            preferred_filter: "auto".to_string(),
        }
    }
}

/// Lightweight player snapshot without cloning the multi-hundred-KB base64 cover art string.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct RecordingKey {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl From<&LightPlayerSnapshot> for RecordingKey {
    fn from(snap: &LightPlayerSnapshot) -> Self {
        Self {
            app_id: snap.app_id.clone(),
            title: snap.title.clone(),
            artist: snap.artist.clone(),
            album: snap.album.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LightPlayerSnapshot {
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
    pub cover_revision: u64,
    pub smtc_sessions: Vec<String>,
}

/// Captured under the player's anchor lock with identity checks. Manual selections
/// do not depend on SMTC thumbnail refreshes; all requests are scoped to one track visit.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CoverTrackStamp {
    track_revision: u64,
    thumbnail_revision: Option<u64>,
    manual_sequence: Option<u64>,
}

pub struct PlayerMonitor {
    anchor: Arc<Mutex<ClockAnchor>>,
    seek_seq: AtomicU64,
}

impl PlayerMonitor {
    pub fn new(preferred_filter: String, force_seek: bool) -> Self {
        let mut init = ClockAnchor::default();
        init.preferred_filter = preferred_filter;
        init.force_seek = force_seek;
        let anchor = Arc::new(Mutex::new(init));
        let worker_anchor = Arc::clone(&anchor);

        #[cfg(windows)]
        std::thread::Builder::new()
            .name("smtc-monitor".to_string())
            .spawn(move || {
                smtc_worker_loop(worker_anchor);
            })
            .expect("failed to spawn smtc-monitor thread");

        Self {
            anchor,
            seek_seq: AtomicU64::new(0),
        }
    }

    pub fn set_preferences(&self, filter: String, force_seek: bool) {
        if let Ok(mut guard) = self.anchor.lock() {
            if guard.force_seek != force_seek || guard.preferred_filter != filter {
                guard.seek_generation = guard.seek_generation.wrapping_add(1);
            }
            guard.force_seek = force_seek;
            guard.preferred_filter = filter;
        }
    }

    // Check the live anchor before committing slow network work. The UI tick
    // and the debounced track generation can both lag behind SMTC.
    pub(crate) fn still_playing_track(
        &self, app: &str, title: &str, artist: &str, album: &str,
    ) -> bool {
        self.anchor.lock().unwrap_or_else(|e| e.into_inner())
            .matches_recording(app, title, artist, album)
    }

    pub(crate) fn cover_request_stamp(
        &self, app: &str, title: &str, artist: &str, album: &str, manual: bool,
    ) -> Option<CoverTrackStamp> {
        self.anchor.lock().unwrap_or_else(|e| e.into_inner())
            .cover_request_stamp(app, title, artist, album, manual)
    }

    pub(crate) fn cover_request_current(
        &self, stamp: CoverTrackStamp, app: &str, title: &str, artist: &str, album: &str,
    ) -> bool {
        self.anchor.lock().unwrap_or_else(|e| e.into_inner())
            .cover_request_current(stamp, app, title, artist, album)
    }

    /// Read playback state without cloning the cover image.
    pub fn snapshot_light(&self) -> LightPlayerSnapshot {
        let guard = self.anchor.lock().unwrap_or_else(|e| e.into_inner());
        let mut pos = guard.base_position_ms;
        if guard.connected && guard.is_playing && !guard.awaiting_zero_reset {
            let elapsed = guard.anchor_instant.elapsed().as_millis() as u64;
            pos = pos.saturating_add(elapsed);
            if guard.duration_ms > 0 && pos > guard.duration_ms {
                pos = guard.duration_ms;
            }
        }
        LightPlayerSnapshot {
            connected: guard.connected,
            app_id: guard.app_id.clone(),
            title: guard.title.clone(),
            artist: guard.artist.clone(),
            album: guard.album.clone(),
            is_playing: guard.is_playing,
            position_ms: pos,
            duration_ms: guard.duration_ms,
            has_timeline: guard.has_timeline,
            seek_id: guard.seek_id(),
            cover_revision: guard.cover_revision,
            smtc_sessions: guard.smtc_sessions.clone(),
        }
    }

    /// Return the current player snapshot with high-precision locally interpolated `position_ms`.
    pub fn snapshot(&self) -> PlayerSnapshot {
        let guard = self.anchor.lock().unwrap_or_else(|e| e.into_inner());
        let mut pos = guard.base_position_ms;
        if guard.connected && guard.is_playing && !guard.awaiting_zero_reset {
            let elapsed = guard.anchor_instant.elapsed().as_millis() as u64;
            pos = pos.saturating_add(elapsed);
            if guard.duration_ms > 0 && pos > guard.duration_ms {
                pos = guard.duration_ms;
            }
        }
        let cover = guard.cover.clone();
        let mut snapshot = PlayerSnapshot {
            connected: guard.connected,
            app_id: guard.app_id.clone(),
            title: guard.title.clone(),
            artist: guard.artist.clone(),
            album: guard.album.clone(),
            is_playing: guard.is_playing,
            position_ms: pos,
            duration_ms: guard.duration_ms,
            has_timeline: guard.has_timeline,
            seek_id: guard.seek_id(),
            thumbnail_data_url: None,
            smtc_sessions: guard.smtc_sessions.clone(),
            active_session_filter: guard.preferred_filter.clone(),
        };
        drop(guard);
        snapshot.thumbnail_data_url = cover.map(|image| image.data_url());
        snapshot
    }

    /// Manual fallback seek (useful if a player version fails to report SMTC timeline).
    pub fn manual_sync_position(&self, position_ms: u64) {
        let mut guard = self.anchor.lock().unwrap_or_else(|e| e.into_inner());
        let clamped = if guard.duration_ms > 0 {
            position_ms.min(guard.duration_ms)
        } else {
            position_ms.min(i64::MAX as u64)
        };
        guard.base_position_ms = clamped;
        guard.awaiting_zero_reset = false;
        guard.anchor_instant = Instant::now();
    }
}

/// Convert `SystemTime::now()` to Windows FILETIME ticks (100ns since 1601-01-01 UTC).
fn now_windows_ticks() -> i64 {
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = unix.as_secs() + EPOCH_DIFF_SECS;
    (total_secs as i64) * 10_000_000 + (unix.subsec_nanos() as i64) / 100
}

#[cfg(windows)]
fn smtc_worker_loop(anchor: Arc<Mutex<ClockAnchor>>) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };

    let mut refresh = Refresh::new(Instant::now());

    loop {
        let manager_res = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .and_then(|op| op.get());

        let manager = match manager_res {
            Ok(m) => m,
            Err(_) => {
                if let Ok(mut g) = anchor.lock() {
                    g.session = None;
                    g.mark_disconnected();
                    g.is_playing = false;
                    g.awaiting_zero_reset = false;
                    g.smtc_sessions.clear();
                    g.update_cover(true, None);
                }
                std::thread::sleep(Duration::from_millis(1000));
                continue;
            }
        };

        // Inner polling loop once manager is acquired (fast ~200ms poll for instant seek/track reaction)
        for _ in 0..150 {
            let filter = anchor
                .lock()
                .map(|g| g.preferred_filter.clone())
                .unwrap_or_else(|_| "auto".to_string());

            let sessions_vec: Vec<GlobalSystemMediaTransportControlsSession> = manager
                .GetSessions()
                .map(|list| {
                    let count = list.Size().unwrap_or(0);
                    (0..count).filter_map(|i| list.GetAt(i).ok()).collect()
                })
                .unwrap_or_default();

            let session_ids: Vec<String> = sessions_vec
                .iter()
                .filter_map(|s| s.SourceAppUserModelId().ok().map(|h| h.to_string_lossy()))
                .collect();

            let chosen = choose_session(&manager, &sessions_vec, &filter);

            if let Some(session) = chosen {
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|h| h.to_string_lossy())
                    .unwrap_or_default();

                let info = session.GetPlaybackInfo();
                let can_seek = info.as_ref().ok()
                    .and_then(|p| p.Controls().ok())
                    .and_then(|controls| controls.IsPlaybackPositionEnabled().ok())
                    .unwrap_or(false);
                let is_playing = info
                    .and_then(|info| info.PlaybackStatus())
                    .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);

                let Ok((title, artist, album, thumb_ref)) = session
                    .TryGetMediaPropertiesAsync()
                    .and_then(|op| op.get())
                    .map(|props| {
                        let t = props.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
                        let a = props.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
                        let al = props
                            .AlbumTitle()
                            .map(|h| h.to_string_lossy())
                            .unwrap_or_default();
                        let th = props.Thumbnail().ok();
                        (t, a, al, th)
                    }) else {
                        // A failed metadata read must not look like a track change.
                        std::thread::sleep(Duration::from_millis(150));
                        continue;
                    };

                let (new_cover_key, missing) = {
                    let g = anchor.lock().unwrap_or_else(|e| e.into_inner());
                    (!g.connected || g.app_id != app_id || g.title != title ||
                        g.artist != artist || g.album != album, g.cover.is_none())
                };
                let now = Instant::now();
                if new_cover_key { refresh = Refresh::new(now); }
                let cover = if !title.is_empty() && refresh.due(now, missing || new_cover_key) {
                    thumb_ref.as_ref().and_then(read_smtc_thumbnail)
                } else { None };

                let sampled_at = Instant::now();
                let (smtc_pos_ms, end_ms, updated_ticks, has_timeline) = session
                    .GetTimelineProperties()
                    .map(|tl| {
                        let pos = tl.Position().map(|ts| ts.Duration).unwrap_or(0);
                        let end = tl.EndTime().map(|ts| ts.Duration).unwrap_or(0);
                        let upd = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);
                        let pos_ms = (pos.max(0) / 10_000) as u64;
                        let end_ms = (end.max(0) / 10_000) as u64;
                        let valid = end_ms > 0 || pos_ms > 0;
                        (pos_ms, end_ms, upd, valid)
                    })
                    .unwrap_or((0, 0, 0, false));

                let now_inst = Instant::now();
                let now_ticks = now_windows_ticks();

                if let Ok(mut g) = anchor.lock() {
                    // A seek may have completed while GetTimelineProperties was in flight.
                    if g.anchor_instant > sampled_at {
                        continue;
                    }
                    let prev_local_pos = if g.connected && g.is_playing && !g.awaiting_zero_reset {
                        g.base_position_ms
                            .saturating_add(g.anchor_instant.elapsed().as_millis() as u64)
                    } else {
                        g.base_position_ms
                    };
                    let prev_local_pos = if g.duration_ms > 0 { prev_local_pos.min(g.duration_ms) } else { prev_local_pos };
                    let prev_updated_ticks = g.last_smtc_updated_ticks;
                    let stale_updated_ticks = smtc_pos_ms != g.last_smtc_position_ms
                        && updated_ticks == prev_updated_ticks;
                    let extrapolate = || {
                        if stale_updated_ticks {
                            if end_ms > 0 { smtc_pos_ms.min(end_ms) } else { smtc_pos_ms }
                        } else {
                            extrapolate_from_ticks(smtc_pos_ms, updated_ticks, now_ticks, is_playing, end_ms)
                        }
                    };
                    let same_session = g.connected && g.app_id == app_id;
                    let track_changed = g.update_track_revision(&app_id, &title, &artist, &album);
                    let play_state_changed = g.is_playing != is_playing;
                    let smtc_timeline_updated = smtc_pos_ms != g.last_smtc_position_ms
                        || updated_ticks != g.last_smtc_updated_ticks;

                    if track_changed || g.can_seek != can_seek {
                        g.seek_generation = g.seek_generation.wrapping_add(1);
                    }
                    g.can_seek = can_seek;
                    g.session = Some(session);
                    g.connected = true;
                    g.app_id = app_id;
                    g.title = title;
                    g.artist = artist;
                    g.album = album;
                    g.duration_ms = end_ms;
                    g.has_timeline = has_timeline;
                    g.update_cover(new_cover_key, cover);
                    g.smtc_sessions = session_ids;

                    if track_changed {
                        let extrapolated = extrapolate();
                        g.track_changed_at = now_inst;
                        g.prev_track_tail_pos_ms = prev_local_pos;
                        // Detect stale previous-track tail timestamp: if SMTC still shows a high
                        // position (> 3500ms) right on track change (especially matching/near the
                        // previous song's tail or with an un-updated timestamp), gate at 0:00 until
                        // SMTC resets to 0:00!
                        let looks_stale_tail = stale_tail(same_session, extrapolated, prev_local_pos,
                            updated_ticks, prev_updated_ticks);
                        if looks_stale_tail {
                            g.awaiting_zero_reset = true;
                            g.base_position_ms = 0;
                        } else {
                            g.awaiting_zero_reset = false;
                            g.base_position_ms = extrapolated;
                        }
                        g.anchor_instant = now_inst;
                        g.last_smtc_position_ms = smtc_pos_ms;
                        g.last_smtc_updated_ticks = updated_ticks;
                    } else if g.awaiting_zero_reset {
                        let extrapolated = extrapolate();
                        let reset_to_start = extrapolated <= 3_500;
                        let fresh_tick = updated_ticks > prev_updated_ticks && smtc_timeline_updated;
                        let timed_out = g.track_changed_at.elapsed() >= Duration::from_millis(2600);
                        if reset_to_start || fresh_tick {
                            g.awaiting_zero_reset = false;
                            g.base_position_ms = extrapolated;
                            g.anchor_instant = now_inst;
                        } else if timed_out {
                            g.awaiting_zero_reset = false;
                            let elapsed = if is_playing {
                                let ms = g.track_changed_at.elapsed().as_millis() as u64;
                                if end_ms > 0 { ms.min(end_ms) } else { ms }
                            } else {
                                0
                            };
                            g.base_position_ms = elapsed;
                            g.anchor_instant = now_inst;
                        }
                        g.last_smtc_position_ms = smtc_pos_ms;
                        g.last_smtc_updated_ticks = updated_ticks;
                    } else if (has_timeline || confirmed_zero_seek(
                        g.last_smtc_position_ms, prev_updated_ticks, updated_ticks,
                    )) && smtc_timeline_updated {
                        // Some players (notably NetEase Cloud Music 3.x) occasionally update
                        // `Position` after a seek without refreshing `LastUpdatedTime`; in that
                        // case extrapolating from the stale `updated_ticks` jumps far ahead.
                        let extrapolated = extrapolate();
                        // SMTC timeline smoothing:
                        // - Ignore micro-jitter <= 65ms so monotonic 120fps clock stays silky smooth
                        // - Gently blend small 65..450ms drift (35% step) to avoid visible stutter
                        // - Snap immediately on real seeks (> 450ms) or paused state
                        let smoothed = if is_playing {
                            let abs_diff = extrapolated.abs_diff(prev_local_pos);
                            if abs_diff <= 65 {
                                prev_local_pos
                            } else if abs_diff <= 450 {
                                let step = abs_diff * 35 / 100;
                                if extrapolated >= prev_local_pos {
                                    prev_local_pos.saturating_add(step)
                                } else {
                                    prev_local_pos.saturating_sub(step)
                                }
                            } else {
                                extrapolated
                            }
                        } else {
                            extrapolated
                        };
                        g.base_position_ms = smoothed;
                        g.anchor_instant = now_inst;
                        g.last_smtc_position_ms = smtc_pos_ms;
                        g.last_smtc_updated_ticks = updated_ticks;
                    } else if play_state_changed {
                        if !is_playing {
                            // Freeze interpolated position on pause
                            let elapsed = g.anchor_instant.elapsed().as_millis() as u64;
                            g.base_position_ms = g.base_position_ms.saturating_add(elapsed);
                            if end_ms > 0 && g.base_position_ms > end_ms {
                                g.base_position_ms = end_ms;
                            }
                            g.anchor_instant = now_inst;
                        } else {
                            // A fresh timeline was already handled above. Reusing a stale
                            // timestamp here would count time spent paused as playback.
                            g.anchor_instant = now_inst;
                        }
                    }

                    g.is_playing = is_playing;
                }
            } else if let Ok(mut g) = anchor.lock() {
                g.update_cover(true, None);
                g.session = None;
                g.mark_disconnected();
                g.is_playing = false;
                g.awaiting_zero_reset = false;
                g.smtc_sessions = session_ids;
            }

            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

// A zero position without EndTime can also be a failed timeline read.
fn confirmed_zero_seek(previous_ms: u64, previous_ticks: i64, ticks: i64) -> bool {
    previous_ms > 0 && previous_ticks > 0 && ticks > previous_ticks
}

fn stale_tail(same_session: bool, pos: u64, previous: u64, ticks: i64, previous_ticks: i64) -> bool {
    same_session && pos > 3500 && previous > 3500
        && ticks <= previous_ticks && pos.abs_diff(previous) < 3000
}

#[test]
fn switching_sessions_does_not_drop_mid_track_position() {
    assert!(!stale_tail(false, 75000, 75000, 1, 1));
    assert!(!stale_tail(true, 75000, 90000, 1, 1));
    assert!(!stale_tail(true, 75000, 75000, 2, 1));
    assert!(stale_tail(true, 75000, 75100, 1, 1));
}

fn extrapolate_from_ticks(
    smtc_pos_ms: u64,
    updated_ticks: i64,
    now_ticks: i64,
    is_playing: bool,
    end_ms: u64,
) -> u64 {
    if !is_playing || updated_ticks <= 0 || now_ticks < updated_ticks {
        return smtc_pos_ms;
    }
    let delta_ms = ((now_ticks - updated_ticks) / 10_000) as u64;
    // Guard against stale/bogus LastUpdatedTime values (> 10 minutes)
    if delta_ms > 600_000 {
        return smtc_pos_ms;
    }
    let mut est = smtc_pos_ms.saturating_add(delta_ms);
    if end_ms > 0 && est > end_ms {
        est = end_ms;
    }
    est
}

#[cfg(test)]
mod timeline_tests {
    use super::extrapolate_from_ticks;

    #[test]
    fn track_guard_distinguishes_releases_players_and_disconnects() {
        let monitor = super::PlayerMonitor {
            anchor: Default::default(),
            seek_seq: Default::default(),
        };
        {
            let mut live = monitor.anchor.lock().unwrap();
            live.connected = true;
            live.app_id = "qq".into();
            live.title = "Song".into();
            live.artist = "Band".into();
            live.album = "Single".into();
        }
        assert!(monitor.still_playing_track("qq", "Song", "Band", "Single"));
        assert!(!monitor.still_playing_track("qq", "Song", "Band", "Live"));
        assert!(!monitor.still_playing_track("other", "Song", "Band", "Single"));
        assert!(!monitor.still_playing_track("qq", "Next", "Band", "Single"));
        monitor.anchor.lock().unwrap().connected = false;
        assert!(!monitor.still_playing_track("qq", "Song", "Band", "Single"));
    }

    #[test]
    fn manual_cover_ignores_thumbnail_refresh_but_newer_choice_and_revisit_supersede_it() {
        use super::*;
        let mut live = ClockAnchor {
            connected: true,
            app_id: "player".into(),
            title: "song".into(),
            artist: "band".into(),
            album: "album".into(),
            ..Default::default()
        };
        let (app, title, artist, album) = ("player", "song", "band", "album");
        let auto = live.cover_request_stamp(app, title, artist, album, false).unwrap();
        // Thumbnail changes cancel only requests based on the old thumbnail.
        live.update_cover(false, Some(Cover { mime: "image/png".into(), bytes: vec![1] }));
        assert!(!live.cover_request_current(auto, app, title, artist, album));
        let next_auto = live.cover_request_stamp(app, title, artist, album, false).unwrap();
        let manual = live.cover_request_stamp(app, title, artist, album, true).unwrap();
        assert!(live.cover_request_current(next_auto, app, title, artist, album));
        live.update_cover(false, Some(Cover { mime: "image/png".into(), bytes: vec![2] }));
        assert!(live.cover_request_current(manual, app, title, artist, album));
        let newest = live.cover_request_stamp(app, title, artist, album, true).unwrap();
        assert!(!live.cover_request_current(manual, app, title, artist, album));
        assert!(live.cover_request_current(newest, app, title, artist, album));
        assert!(!live.update_track_revision(app, title, artist, album));
        assert!(live.cover_request_current(newest, app, title, artist, album));
        // Album alone identifies a different recording visit and gates stale tail.
        assert!(live.update_track_revision(app, title, artist, "other album"));
        live.album = "other album".into();
        assert!(live.update_track_revision(app, title, artist, album));
        live.album = album.into();
        assert!(!live.cover_request_current(newest, app, title, artist, album));
        let before_disconnect = live.cover_request_stamp(app, title, artist, album, true).unwrap();
        live.mark_disconnected();
        assert!(live.update_track_revision(app, title, artist, album));
        live.connected = true;
        assert!(!live.cover_request_current(before_disconnect, app, title, artist, album));
    }

    #[test]
    fn zero_seek_needs_a_fresh_timestamp_when_duration_is_missing() {
        assert!(super::confirmed_zero_seek(12_300, 100, 120));
        assert!(!super::confirmed_zero_seek(12_300, 100, 100));
        assert!(!super::confirmed_zero_seek(12_300, 100, 0));
        assert!(!super::confirmed_zero_seek(0, 100, 120));
    }

    #[test]
    fn extrapolate_handles_bounds_and_invalid_ticks() {
        // Normal extrapolation
        assert_eq!(extrapolate_from_ticks(10_000, 1_000_000, 21_000_000, true, 180_000), 12_000);
        // Clamped to EndTime
        assert_eq!(extrapolate_from_ticks(179_000, 1_000_000, 51_000_000, true, 180_000), 180_000);
        // Paused or zero ticks does not extrapolate
        assert_eq!(extrapolate_from_ticks(10_000, 1_000_000, 21_000_000, false, 180_000), 10_000);
        assert_eq!(extrapolate_from_ticks(10_000, 0, 21_000_000, true, 180_000), 10_000);
        // Bogus stale LastUpdatedTime (>10 min) ignored
        assert_eq!(extrapolate_from_ticks(10_000, 1, 7_000_000_001, true, 0), 10_000);
    }
}

#[cfg(windows)]
fn read_smtc_thumbnail(
    tref: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<Cover> {
    use windows::Storage::Streams::DataReader;

    let stream = tref.OpenReadAsync().ok()?.get().ok()?;
    stream.Seek(0).ok()?;
    let total_size = cover::stream_size(stream.Size().ok()?)?;

    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let mut buf = vec![0u8; total_size];
    let mut offset = 0;
    while offset < total_size {
        let remaining = (total_size - offset).min(65536) as u32;
        let loaded = reader.LoadAsync(remaining).ok()?.get().ok()? as usize;
        if loaded == 0 || loaded > remaining as usize { return None; }
        reader.ReadBytes(&mut buf[offset..offset + loaded]).ok()?;
        offset += loaded;
    }

    // Always sniff magic bytes FIRST! Windows SMTC for QQ Music returns a comma-separated
    // ContentType like "image/jpeg,image/jpe,image/jpg", which breaks RFC 2397 data: URLs
    // if inserted verbatim before `;base64,`.
    let mime = if buf.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg".to_string()
    } else if buf.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "image/png".to_string()
    } else if buf.len() >= 12 && &buf[0..4] == b"RIFF" && &buf[8..12] == b"WEBP" {
        "image/webp".to_string()
    } else if buf.starts_with(b"GIF8") {
        "image/gif".to_string()
    } else if buf.starts_with(b"BM") {
        "image/bmp".to_string()
    } else {
        let raw_mime = stream
            .ContentType()
            .map(|h| h.to_string_lossy())
            .unwrap_or_default();
        let first = raw_mime
            .split([',', ';'])
            .next()
            .map(|s| s.trim())
            .unwrap_or("");
        if first.starts_with("image/") {
            first.to_string()
        } else {
            "image/jpeg".to_string()
        }
    };

    Some(Cover { mime, bytes: buf })
}

#[cfg(windows)]
fn is_known_music_player_id(app_id_lower: &str) -> bool {
    const KNOWN_MUSIC_PLAYERS: &[&str] = &[
        "qqmusic",
        "cloudmusic",
        "netease",
        "applemusic",
        "appleinc.applemusic",
        "itunes",
        "spotify",
        "foobar2000",
        "musicbee",
        "kugou",
        "kuwo",
        "lx-music",
        "yesplaymusic",
        "cider",
        "aimp",
        "potplayer",
    ];
    KNOWN_MUSIC_PLAYERS.iter().any(|k| app_id_lower.contains(k))
}

#[cfg(windows)]
fn session_matches_filter(app_id_lower: &str, fl: &str) -> bool {
    match fl {
        "qqmusic" => app_id_lower.contains("qqmusic"),
        "cloudmusic" | "netease" => {
            app_id_lower.contains("cloudmusic") || app_id_lower.contains("netease")
        }
        "applemusic" | "apple" => {
            app_id_lower.contains("applemusic")
                || app_id_lower.contains("appleinc.applemusic")
                || app_id_lower.contains("itunes")
        }
        _ => app_id_lower.contains(fl),
    }
}

#[cfg(windows)]
fn session_is_playing(
    s: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> bool {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus;
    s.GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false)
}

#[cfg(windows)]
fn choose_session(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    sessions: &[windows::Media::Control::GlobalSystemMediaTransportControlsSession],
    filter: &str,
) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    let fl = filter.trim().to_ascii_lowercase();
    if fl.is_empty() || fl == "auto" {
        let current = manager.GetCurrentSession().ok();
        let current_id = current
            .as_ref()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();

        // 1. If Windows' current active session is a known music player and is playing, pick it.
        if let Some(ref cur) = current {
            if is_known_music_player_id(&current_id) && session_is_playing(cur) {
                return Some(cur.clone());
            }
        }

        // 2. Otherwise pick any currently PLAYING known music player (QQ / NetEase / Apple Music / etc.)
        //    so background browser tabs don't hijack lyrics while a music app is playing.
        for s in sessions {
            if let Ok(id) = s.SourceAppUserModelId() {
                let lower = id.to_string_lossy().to_ascii_lowercase();
                if is_known_music_player_id(&lower) && session_is_playing(s) {
                    return Some(s.clone());
                }
            }
        }

        // 3. If paused, still prefer Windows' current session if it is a known music player.
        if let Some(ref cur) = current {
            if is_known_music_player_id(&current_id) {
                return Some(cur.clone());
            }
        }

        // 4. Otherwise keep any open known music player session before falling back to generic SMTC.
        for s in sessions {
            if let Ok(id) = s.SourceAppUserModelId() {
                let lower = id.to_string_lossy().to_ascii_lowercase();
                if is_known_music_player_id(&lower) {
                    return Some(s.clone());
                }
            }
        }

        return current.or_else(|| sessions.first().cloned());
    }

    if fl == "any" {
        return manager.GetCurrentSession().ok().or_else(|| sessions.first().cloned());
    }

    // Match explicit preferred player filter (`qqmusic`, `cloudmusic`, `applemusic`, or custom ID)
    let mut paused_fallback = None;
    for s in sessions {
        if let Ok(id) = s.SourceAppUserModelId() {
            let lower = id.to_string_lossy().to_ascii_lowercase();
            if session_matches_filter(&lower, &fl) {
                if session_is_playing(s) {
                    return Some(s.clone());
                }
                if paused_fallback.is_none() {
                    paused_fallback = Some(s.clone());
                }
            }
        }
    }
    if paused_fallback.is_some() {
        return paused_fallback;
    }

    if fl == "qqmusic_or_auto" {
        return manager.GetCurrentSession().ok();
    }
    None
}

impl ClockAnchor {
    fn matches_recording(&self, app: &str, title: &str, artist: &str, album: &str) -> bool {
        self.connected && !title.trim().is_empty() && self.app_id == app
            && self.title == title && self.artist == artist && self.album == album
    }

    // Reconnection, even to the same recording, is a new track visit.
    fn mark_disconnected(&mut self) {
        if self.connected {
            self.track_revision = self.track_revision.wrapping_add(1);
        }
        self.connected = false;
    }

    fn update_track_revision(&mut self, app: &str, title: &str, artist: &str, album: &str) -> bool {
        let changed = !self.connected || self.app_id != app || self.title != title
            || self.artist != artist || self.album != album;
        if changed {
            self.track_revision = self.track_revision.wrapping_add(1);
        }
        changed
    }

    fn cover_request_stamp(
        &mut self, app: &str, title: &str, artist: &str, album: &str, manual: bool,
    ) -> Option<CoverTrackStamp> {
        if !self.matches_recording(app, title, artist, album) {
            return None;
        }
        if manual {
            // A newer explicit selection supersedes all older in-flight selections.
            self.manual_cover_sequence = self.manual_cover_sequence.wrapping_add(1);
        }
        Some(CoverTrackStamp {
            track_revision: self.track_revision,
            thumbnail_revision: (!manual).then_some(self.cover_revision),
            manual_sequence: manual.then_some(self.manual_cover_sequence),
        })
    }

    fn cover_request_current(
        &self, stamp: CoverTrackStamp, app: &str, title: &str, artist: &str, album: &str,
    ) -> bool {
        self.matches_recording(app, title, artist, album)
            && stamp.track_revision == self.track_revision
            && stamp.manual_sequence.is_none_or(|seq| seq == self.manual_cover_sequence)
            && stamp.thumbnail_revision.is_none_or(|rev| rev == self.cover_revision)
    }

    fn update_cover(&mut self, changed_track: bool, incoming: Option<Cover>) {
        if incoming.is_none() && !changed_track { return; }
        if self.cover.as_deref() != incoming.as_ref() {
            self.cover = incoming.map(Arc::new);
            self.cover_revision = self.cover_revision.wrapping_add(1);
        }
    }
}
