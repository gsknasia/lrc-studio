use super::PlayerMonitor;

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportAction {
    Previous,
    Play,
    Pause,
    Next,
}

impl PlayerMonitor {
    #[cfg(windows)]
    pub fn control(&self, app_id: &str, action: TransportAction) -> bool {
        // Use the same session instance as the monitor, even with multiple sessions per app.
        let session = {
            let Ok(anchor) = self.anchor.lock() else { return false };
            if !anchor.connected || app_id.is_empty() || anchor.app_id != app_id {
                return false;
            }
            anchor.session.clone()
        };
        let Some(session) = session else { return false };
        let operation = match action {
            TransportAction::Previous => session.TrySkipPreviousAsync(),
            TransportAction::Play => session.TryPlayAsync(),
            TransportAction::Pause => session.TryPauseAsync(),
            TransportAction::Next => session.TrySkipNextAsync(),
        };
        operation.and_then(|op| op.get()).unwrap_or(false)
    }

    #[cfg(not(windows))]
    pub fn control(&self, _: &str, _: TransportAction) -> bool {
        false
    }
}

impl super::ClockAnchor {
    pub(super) fn seek_id(&self) -> Option<u32> {
        (self.connected && (self.can_seek || self.force_seek) && self.has_timeline && self.duration_ms > 0
            && !self.awaiting_zero_reset).then_some(self.seek_generation)
    }

    fn seek_ticks(&self, id: u32, position_ms: u64) -> Option<i64> {
        if self.seek_id() != Some(id) || position_ms > self.duration_ms {
            return None;
        }
        i64::try_from(position_ms).ok()?.checked_mul(10_000)
    }
}

impl PlayerMonitor {
    #[cfg(windows)]
    pub fn seek(&self, id: u32, position_ms: u64) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let seq = self.seek_seq.fetch_add(1, SeqCst).wrapping_add(1);
        let (session, ticks) = {
            let Ok(anchor) = self.anchor.lock() else { return false };
            let Some(ticks) = anchor.seek_ticks(id, position_ms) else { return false };
            (anchor.session.clone(), ticks)
        };
        let Some(session) = session else { return false };
        if !session.TryChangePlaybackPositionAsync(ticks)
            .and_then(|op| op.get()).unwrap_or(false) {
            return false;
        }
        let Ok(mut anchor) = self.anchor.lock() else { return false };
        if self.seek_seq.load(SeqCst) != seq || anchor.seek_id() != Some(id) {
            return false;
        }
        // Wake both views through the regular player tick, including paused seeks.
        anchor.base_position_ms = position_ms;
        anchor.anchor_instant = std::time::Instant::now();
        true
    }

    #[cfg(not(windows))]
    pub fn seek(&self, _: u32, _: u64) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::ClockAnchor;

    #[test]
    fn seek_requires_current_seekable_timeline_and_bounded_ticks() {
        let mut clock = ClockAnchor {
            connected: true, has_timeline: true, duration_ms: 180_000,
            seek_generation: 7, ..Default::default()
        };
        assert_eq!(clock.seek_id(), None);
        clock.force_seek = true;
        assert_eq!(clock.seek_ticks(7, 100), Some(1_000_000));
        assert_eq!(clock.seek_ticks(6, 100), None);
        assert_eq!(clock.seek_ticks(7, 180001), None);
        clock.has_timeline = false;
        assert_eq!(clock.seek_id(), None);
        clock.has_timeline = true;
        clock.force_seek = false;
        assert_eq!(clock.seek_id(), None);
        clock.can_seek = true;
        assert_eq!(clock.seek_ticks(7, 0), Some(0));
        assert_eq!(clock.seek_ticks(7, 12345), Some(123450000));
        assert_eq!(clock.seek_ticks(6, 12345), None);
        assert_eq!(clock.seek_ticks(7, 180001), None);
        clock.awaiting_zero_reset = true;
        assert_eq!(clock.seek_id(), None);
        clock.awaiting_zero_reset = false;
        clock.connected = false;
        assert_eq!(clock.seek_id(), None);
    }
}
