use base64::{engine::general_purpose::STANDARD, Engine};
use std::time::{Duration, Instant};

// Keep the SMTC byte budget bounded before allocating or encoding for IPC.
pub(super) fn stream_size(bytes: u64) -> Option<usize> {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    (1..=MAX_BYTES).contains(&bytes).then_some(bytes as usize)
}

#[derive(Debug, PartialEq)]
pub(super) struct Cover {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl Cover {
    pub fn data_url(&self) -> String {
        let mut url = String::with_capacity(32 + self.bytes.len().div_ceil(3) * 4);
        url.push_str("data:");
        url.push_str(&self.mime);
        url.push_str(";base64,");
        STANDARD.encode_string(&self.bytes, &mut url);
        url
    }
}

pub(super) struct Refresh {
    since: Instant,
    next: Option<Duration>,
}

impl Refresh {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            next: Some(Duration::ZERO),
        }
    }

    // SMTC can publish the previous cover before publishing the current one.
    // Skip missed deadlines instead of issuing several reads back to back.
    pub fn due(&mut self, now: Instant, missing: bool) -> bool {
        let elapsed = now.saturating_duration_since(self.since);
        let Some(next) = self.next else { return false };
        if elapsed < next {
            return false;
        }
        self.next = [180, 450, 900, 1500, 2500]
            .into_iter()
            .map(Duration::from_millis)
            .find(|&d| d > elapsed)
            .or_else(|| missing.then_some(elapsed + Duration::from_millis(1500)));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumbnail_budget_allows_large_originals_but_rejects_invalid_streams() {
        assert_eq!(stream_size(0), None);
        assert_eq!(stream_size(8 << 20), Some(8 << 20));
        assert_eq!(stream_size(16 << 20), Some(16 << 20));
        assert_eq!(stream_size((16 << 20) + 1), None);
        assert_eq!(stream_size(u64::MAX), None);
    }

    #[test]
    fn same_size_changes_replace_cover_but_failed_reads_do_not() {
        let mut state = super::super::ClockAnchor::default();
        let image = |v| {
            Some(Cover {
                mime: "image/png".into(),
                bytes: vec![v; 3],
            })
        };
        state.update_cover(true, image(0));
        let first = state.cover_revision;
        state.update_cover(false, image(0));
        state.update_cover(false, None);
        assert_eq!(first, state.cover_revision);
        state.update_cover(false, image(1));
        assert_ne!(first, state.cover_revision);
        assert_eq!(
            state.cover.as_ref().unwrap().data_url(),
            "data:image/png;base64,AQEB"
        );
        state.update_cover(true, None);
        assert!(state.cover.is_none());
    }

    #[test]
    fn bounded_rechecks_and_track_reset() {
        let start = Instant::now();
        let mut r = Refresh::new(start);
        for (ms, due) in [
            (0, true),
            (100, false),
            (180, true),
            (500, true),
            (700, false),
            (900, true),
            (1500, true),
            (2500, true),
            (9000, false),
        ] {
            assert_eq!(r.due(start + Duration::from_millis(ms), false), due);
        }
        let now = start + Duration::from_secs(10);
        assert!(Refresh::new(now).due(now, false));
    }
    #[test]
    fn missing_cover_backs_off() {
        let start = Instant::now();
        let mut r = Refresh::new(start);
        assert!(r.due(start, true));
        assert!(r.due(start + Duration::from_millis(2500), true));
        assert!(!r.due(start + Duration::from_millis(3200), true));
        assert!(r.due(start + Duration::from_millis(4000), true));
    }
}
