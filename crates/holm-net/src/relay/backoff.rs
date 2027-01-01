//! Reconnecting (`relay.md` R8) and the cut-off sign (C1), as small values the core's `Relay` area keeps.

const FIRST: u64 = 2_000;
const MOST: u64 = 120_000;
const HELD_RESET: u64 = 60_000;

/// R8: wait 2 s, doubling up to 120 s; back to 2 s only after a connection that held 60 s; 0 to 10 % taken off.
#[derive(Clone, Debug)]
pub struct RetryWait {
    next: u64,
}

impl Default for RetryWait {
    fn default() -> Self {
        RetryWait { next: FIRST }
    }
}

impl RetryWait {
    /// A connection ended after holding `held_ms`; gives the wait before the next try. `random` is uniform in
    /// 0..=1 (from `Seed`).
    pub fn after_close(&mut self, held_ms: u64, random: f64) -> u64 {
        if held_ms >= HELD_RESET {
            self.next = FIRST;
        }
        let wait = self.next;
        self.next = (self.next * 2).min(MOST);
        let off = (wait as f64 * 0.1 * random.clamp(0.0, 1.0)) as u64;
        wait - off
    }

    /// C3: the wait goes back to 2 s.
    pub fn reset(&mut self) {
        self.next = FIRST;
    }
}

/// C1: a close 1000 `idle` 50 to 70 s after opening counts; two in a row (no other close between) mean cut off.
#[derive(Clone, Debug, Default)]
pub struct IdleWatch {
    idle_in_row: u8,
}

impl IdleWatch {
    /// Takes one close; `true` when the state becomes `CutOff`.
    pub fn close(&mut self, code: Option<u16>, reason: &str, held_ms: u64) -> bool {
        if is_idle_close(code, reason, held_ms) {
            self.idle_in_row += 1;
            self.idle_in_row >= 2
        } else {
            self.idle_in_row = 0;
            false
        }
    }

    /// Emptied when the state becomes `Off` and on a new token.
    pub fn clear(&mut self) {
        self.idle_in_row = 0;
    }
}

pub fn is_idle_close(code: Option<u16>, reason: &str, held_ms: u64) -> bool {
    code == Some(1000) && reason == "idle" && (50_000..=70_000).contains(&held_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_to_two_minutes_and_resets_after_a_minute_held() {
        let mut w = RetryWait::default();
        let waits: Vec<u64> = (0..8).map(|_| w.after_close(1_000, 0.0)).collect();
        assert_eq!(
            waits,
            [
                2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 120_000, 120_000
            ]
        );
        assert_eq!(w.after_close(59_999, 0.0), 120_000);
        assert_eq!(w.after_close(60_000, 0.0), 2_000);
    }

    #[test]
    fn up_to_ten_percent_off_never_longer() {
        let mut w = RetryWait::default();
        for _ in 0..7 {
            w.after_close(0, 0.0);
        }
        assert_eq!(w.after_close(0, 1.0), 108_000);
        assert_eq!(w.after_close(0, 0.5), 114_000);
        assert!(w.after_close(0, 7.0) <= 120_000);
    }

    #[test]
    fn two_idle_closes_in_a_row_cut_off() {
        let mut c = IdleWatch::default();
        assert!(!c.close(Some(1000), "idle", 60_000));
        assert!(c.close(Some(1000), "idle", 55_000));
        let mut c = IdleWatch::default();
        assert!(!c.close(Some(1000), "idle", 60_000));
        assert!(!c.close(None, "", 3_000), "another close between");
        assert!(!c.close(Some(1000), "idle", 60_000));
        // outside 50 to 70 s it does not count
        let mut c = IdleWatch::default();
        assert!(!c.close(Some(1000), "idle", 49_999));
        assert!(!c.close(Some(1000), "idle", 70_001));
        assert!(!c.close(Some(1000), "bye", 60_000));
    }
}
