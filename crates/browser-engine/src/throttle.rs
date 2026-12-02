//! Download progress throttling.
//!
//! Chromium calls `on_download_updated` for every chunk; forwarding each call
//! floods the event queue and repaints the downloads panel continuously. The
//! CEF handler always forwards state changes and limits plain progress to one
//! event per interval.

use std::time::{Duration, Instant};

/// Minimum gap between two progress-only events for the same file.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(120);

/// `force` covers complete/cancel/pause/interrupt and the first event.
pub fn should_emit(last: Option<Instant>, now: Instant, force: bool) -> bool {
    force || last.is_none_or(|last| now.saturating_duration_since(last) >= PROGRESS_INTERVAL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_limited_but_state_changes_pass() {
        let start = Instant::now();
        assert!(should_emit(None, start, false));
        assert!(!should_emit(
            Some(start),
            start + Duration::from_millis(50),
            false
        ));
        assert!(should_emit(Some(start), start + PROGRESS_INTERVAL, false));
        assert!(should_emit(
            Some(start),
            start + Duration::from_millis(1),
            true
        ));
    }
}
