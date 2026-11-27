//! CEF message-pump cadence.
//!
//! CEF asks for `DoMessageLoopWork` through `OnScheduleMessagePumpWork`. Some
//! release builds never call it, so the host keeps a fallback timer. Running
//! that timer at 60 Hz while schedules are healthy burns CPU and battery for no
//! visible effect, so it backs off to a coarse safety net in that case.

/// Cadence when CEF has not scheduled work recently (~60 Hz keeps pages paint).
pub(crate) const FALLBACK_FAST_MS: i64 = 16;
/// Safety-net cadence while CEF's own schedule is arriving.
pub(crate) const FALLBACK_SLOW_MS: i64 = 250;
/// A schedule younger than this means `OnScheduleMessagePumpWork` works.
pub(crate) const SCHEDULE_FRESH_MS: i64 = 2_000;

/// Interval before the next fallback pump. `last_schedule_ms` is negative when
/// CEF has never scheduled one (startup, or a build without the callback).
pub(crate) fn fallback_interval_ms(last_schedule_ms: i64, now_ms: i64) -> i64 {
    let fresh =
        last_schedule_ms >= 0 && now_ms.saturating_sub(last_schedule_ms) < SCHEDULE_FRESH_MS;
    if fresh {
        FALLBACK_SLOW_MS
    } else {
        FALLBACK_FAST_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_runs_fast_until_cef_schedules_work() {
        assert_eq!(fallback_interval_ms(-1, 10_000), FALLBACK_FAST_MS);
    }

    #[test]
    fn fallback_backs_off_while_schedules_are_fresh() {
        assert_eq!(fallback_interval_ms(9_900, 10_000), FALLBACK_SLOW_MS);
        assert_eq!(fallback_interval_ms(8_001, 10_000), FALLBACK_SLOW_MS);
    }

    #[test]
    fn fallback_resumes_fast_when_schedules_stop() {
        assert_eq!(fallback_interval_ms(8_000, 10_000), FALLBACK_FAST_MS);
        assert_eq!(fallback_interval_ms(1_000, 10_000), FALLBACK_FAST_MS);
    }
}
