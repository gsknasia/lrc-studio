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
