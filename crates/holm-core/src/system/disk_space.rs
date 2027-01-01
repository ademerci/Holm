/// Low-disk-space detection with hysteresis so a drive hovering near the threshold doesn't nag.
pub struct DiskSpace;

impl DiskSpace {
    pub const GB: i64 = 1024 * 1024 * 1024;
    pub const LOW_BYTES: i64 = 10 * Self::GB;
    pub const ROOMY_BYTES: i64 = 12 * Self::GB;
    pub const LOW_SHARE: f64 = 0.10;
    pub const ROOMY_SHARE: f64 = 0.12;

    pub fn is_low(free: i64, total: i64) -> bool {
        total > 0 && (free < Self::LOW_BYTES || (free as f64) < (total as f64) * Self::LOW_SHARE)
    }

    pub fn is_roomy(free: i64, total: i64) -> bool {
        total > 0
            && free >= Self::ROOMY_BYTES
            && (free as f64) >= (total as f64) * Self::ROOMY_SHARE
    }

    /// Whether to warn now. `warned` remembers that this low spell was told already and is cleared
    /// once there is room again.
    pub fn should_warn(free: i64, total: i64, warned: &mut bool) -> bool {
        if Self::is_roomy(free, total) {
            *warned = false;
        }
        if *warned || !Self::is_low(free, total) {
            return false;
        }
        *warned = true;
        true
    }

    /// Formats `"8.4 GB free · 6 %"`.
    pub fn describe(free: i64, total: i64) -> String {
        let gb = free as f64 / Self::GB as f64;
        let size = if gb < 10.0 {
            format!("{gb:.1}")
        } else {
            format!("{}", gb.floor() as i64)
        };
        let percent = if total > 0 {
            (100.0 * free as f64 / total as f64).floor() as i64
        } else {
            0
        };
        format!("{size} GB free · {percent} %")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_warns_once_and_resets_when_roomy() {
        let total = 1000 * DiskSpace::GB;
        let mut warned = false;
        assert!(!DiskSpace::should_warn(200 * DiskSpace::GB, total, &mut warned));
        assert!(DiskSpace::should_warn(80 * DiskSpace::GB, total, &mut warned));
        assert!(warned);
        assert!(!DiskSpace::should_warn(70 * DiskSpace::GB, total, &mut warned));
        assert!(!DiskSpace::should_warn(110 * DiskSpace::GB, total, &mut warned));
        assert!(!DiskSpace::should_warn(95 * DiskSpace::GB, total, &mut warned));
        assert!(warned);
        assert!(!DiskSpace::should_warn(130 * DiskSpace::GB, total, &mut warned));
        assert!(!warned);
        assert!(DiskSpace::should_warn(90 * DiskSpace::GB, total, &mut warned));
        assert!(warned);
    }

    #[test]
    fn boundary_and_unknown_total_cases() {
        assert!(!DiskSpace::is_low(0, 0));
        assert!(!DiskSpace::is_roomy(0, 0));
        assert!(!DiskSpace::is_low(100 * DiskSpace::GB, 1000 * DiskSpace::GB));
        assert!(!DiskSpace::is_low(10 * DiskSpace::GB, 64 * DiskSpace::GB));
        assert!(DiskSpace::is_low(9 * DiskSpace::GB, 64 * DiskSpace::GB));
        assert!(DiskSpace::is_low(99 * DiskSpace::GB, 1000 * DiskSpace::GB));
        assert!(!DiskSpace::is_roomy(11 * DiskSpace::GB, 64 * DiskSpace::GB));
        assert!(DiskSpace::is_roomy(12 * DiskSpace::GB, 64 * DiskSpace::GB));
    }

    #[test]
    fn describe_formats_gb_and_percent() {
        assert_eq!(
            DiskSpace::describe((8.4 * DiskSpace::GB as f64) as i64, 100 * DiskSpace::GB),
            "8.4 GB free · 8 %"
        );
        assert_eq!(
            DiskSpace::describe((23.9 * DiskSpace::GB as f64) as i64, 250 * DiskSpace::GB),
            "23 GB free · 9 %"
        );
        assert_eq!(
            DiskSpace::describe((0.2 * DiskSpace::GB as f64) as i64, 100 * DiskSpace::GB),
            "0.2 GB free · 0 %"
        );
        assert_eq!(DiskSpace::describe(0, 0), "0.0 GB free · 0 %");
    }
}
