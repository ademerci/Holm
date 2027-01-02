//! Picture sizes and JPEG quality of `formats-streams.md` 6.1 and 6.2, kept here so that `holm-media` and `holm-net`
//! can both call them (`crates.md`).

/// Stream size (6.1): longer side at most 1280, never enlarged, each side at least 1.
pub fn stream_size(w: u32, h: u32) -> (u32, u32) {
    let scale = (1280.0 / f64::from(w.max(h).max(1))).min(1.0);
    let side = |v: u32| ((f64::from(v) * scale).round_ties_even() as u32).max(1);
    (side(w), side(h))
}

/// Call size (6.1): within 640 x 480, even sides, at least 2, never enlarged.
pub fn call_size(w: u32, h: u32) -> (u32, u32) {
    let scale = 1f64
        .min(640.0 / f64::from(w.max(1)))
        .min(480.0 / f64::from(h.max(1)));
    let side = |v: u32| (((f64::from(v) * scale).round_ties_even() as u32) & !1).max(2);
    (side(w), side(h))
}

/// The smoothed round trip of 6.2: the first sample as it is, then 0.6 old + 0.4 new. 0 means no sample yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rtt(pub f64);

impl Rtt {
    pub fn add(&mut self, sample_ms: f64) {
        self.0 = if self.0 == 0.0 {
            sample_ms
        } else {
            0.6 * self.0 + 0.4 * sample_ms
        };
    }
}

/// Which table row of 6.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QualityKind {
    Stream,
    Call,
}

impl QualityKind {
    pub const fn start(self) -> i32 {
        match self {
            QualityKind::Stream => 60,
            QualityKind::Call => 55,
        }
    }

    pub const fn range(self) -> (i32, i32) {
        match self {
            QualityKind::Stream => (30, 75),
            QualityKind::Call => (30, 70),
        }
    }

    /// One quality step by `rtt_ms` (6.2). `rtt_ms = 0` only clamps.
    pub fn step(self, quality: i32, rtt_ms: f64) -> i32 {
        let (big, mid, low, up) = match self {
            QualityKind::Stream => (700.0, 400.0, 200.0, 3),
            QualityKind::Call => (500.0, 250.0, 150.0, 2),
        };
        let q = if rtt_ms == 0.0 {
            quality
        } else if rtt_ms > big {
            quality - 10
        } else if rtt_ms > mid {
            quality - 4
        } else if rtt_ms < low {
            quality + up
        } else {
            quality
        };
        let (lo, hi) = self.range();
        q.clamp(lo, hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_q2_stream_sizes() {
        assert_eq!(stream_size(2560, 1440), (1280, 720));
        assert_eq!(stream_size(1024, 768), (1024, 768));
        assert_eq!(stream_size(5120, 1440), (1280, 360));
        assert_eq!(stream_size(1366, 768), (1280, 720));
        assert_eq!(stream_size(2560, 1441), (1280, 720));
    }

    #[test]
    fn q3_q4_call_sizes() {
        assert_eq!(call_size(1280, 720), (640, 360));
        assert_eq!(call_size(480, 640), (360, 480));
        assert_eq!(call_size(320, 240), (320, 240));
        assert_eq!(call_size(641, 481), (640, 480));
        assert_eq!(call_size(333, 251), (332, 250));
        assert_eq!(call_size(1, 1), (2, 2));
    }

    fn run(kind: QualityKind, sample: f64, n: usize) -> Vec<i32> {
        let mut rtt = Rtt::default();
        let mut q = kind.start();
        let mut out = vec![q];
        for _ in 0..n {
            rtt.add(sample);
            q = kind.step(q, rtt.0);
            out.push(q);
        }
        out
    }

    #[test]
    fn q5_to_q8_quality() {
        assert_eq!(run(QualityKind::Stream, 800.0, 4), [60, 50, 40, 30, 30]);
        assert_eq!(
            run(QualityKind::Stream, 100.0, 6),
            [60, 63, 66, 69, 72, 75, 75]
        );
        assert_eq!(run(QualityKind::Call, 600.0, 3), [55, 45, 35, 30]);
        assert_eq!(run(QualityKind::Call, 300.0, 1), [55, 51]);
        assert_eq!(run(QualityKind::Call, 200.0, 1), [55, 55]);
        assert_eq!(run(QualityKind::Call, 100.0, 1), [55, 57]);
        assert_eq!(QualityKind::Stream.step(80, 0.0), 75);
    }

    #[test]
    fn rtt_smoothing() {
        let mut r = Rtt::default();
        r.add(100.0);
        r.add(200.0);
        assert!((r.0 - 140.0).abs() < 1e-9);
    }
}
