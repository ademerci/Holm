//! B.1: how long the system events thread may sleep in `MsgWaitForMultipleObjectsEx`.

use std::time::Instant;

/// `INFINITE` of the system call.
pub const FOREVER: u32 = u32::MAX;
/// `MAXIMUM_WAIT_OBJECTS` is 64; the message queue takes no slot, so 64 handles fit.
pub const MAX_HANDLES: usize = 64;

/// Milliseconds until the earliest deadline, rounded up so a wake is never early; `FOREVER` with none.
pub fn timeout(now: Instant, deadlines: impl IntoIterator<Item = Instant>) -> u32 {
    match deadlines.into_iter().min() {
        None => FOREVER,
        Some(d) => {
            let left = d.saturating_duration_since(now);
            let ms = left.as_micros().div_ceil(1000);
            ms.min(u128::from(FOREVER - 1)) as u32
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timeout_rules() {
        let now = Instant::now();
        assert_eq!(timeout(now, []), FOREVER);
        assert_eq!(timeout(now, [now]), 0);
        assert_eq!(
            timeout(now + Duration::from_millis(5), [now]),
            0,
            "a past deadline is due now"
        );
        let d = [
            now + Duration::from_millis(300),
            now + Duration::from_micros(60_001),
        ];
        assert_eq!(timeout(now, d), 61, "earliest, rounded up");
        assert_eq!(
            timeout(now, [now + Duration::from_secs(10_000_000)]),
            FOREVER - 1,
            "never INFINITE by accident"
        );
    }
}
