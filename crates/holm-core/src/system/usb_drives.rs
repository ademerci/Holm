/// A removable drive (USB stick, SD card) as the notch shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDrive {
    pub letter: char,
    pub label: String,
    pub total: i64,
    pub free: i64,
}

impl UsbDrive {
    pub fn new(letter: char, label: impl Into<String>, total: i64, free: i64) -> Self {
        Self {
            letter,
            label: label.into(),
            total,
            free,
        }
    }

    pub fn root(&self) -> String {
        format!("{}:\\", self.letter)
    }

    pub fn name(&self) -> String {
        format!("{} ({}:)", self.label, self.letter)
    }

    pub fn detail(&self) -> String {
        UsbDrives::describe(self.total, self.free)
    }
}

/// Pure helpers for removable drive volume bitmasks and size formatting.
pub struct UsbDrives;

impl UsbDrives {
    /// The drive letters in a `DEV_BROADCAST_VOLUME`'s unit mask (bit 0 is `A:`).
    pub fn letters(unit_mask: u32) -> Vec<char> {
        let mut letters = Vec::new();
        for bit in 0..26 {
            if (unit_mask & (1u32 << bit)) != 0 {
                letters.push((b'A' + bit as u8) as char);
            }
        }
        letters
    }

    /// `"29.8 GB · 12 GB free"`, or just the size when full or unknown.
    pub fn describe(total: i64, free: i64) -> String {
        if total <= 0 {
            return "Removable drive".to_string();
        }
        let size = Self::size_str(total);
        if free > 0 {
            format!("{size} · {} free", Self::size_str(free))
        } else {
            size
        }
    }

    pub fn size_str(bytes: i64) -> String {
        let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        if gb < 1.0 {
            let mb = bytes as f64 / (1024.0 * 1024.0);
            return format!("{:.0} MB", mb.round());
        }
        if gb < 100.0 {
            let rounded = (gb * 10.0).round() / 10.0;
            if (rounded.fract()).abs() < 1e-9 {
                format!("{:.0} GB", rounded)
            } else {
                format!("{rounded:.1} GB")
            }
        } else {
            format!("{:.0} GB", gb.round())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: i64 = 1024 * 1024;
    const GB: i64 = 1024 * MB;

    #[test]
    fn letters_decodes_volume_bitmask() {
        assert_eq!(UsbDrives::letters(0b101100), vec!['C', 'D', 'F']);
        assert_eq!(UsbDrives::letters(0), Vec::<char>::new());
        assert_eq!(UsbDrives::letters(1 << 25), vec!['Z']);
    }

    #[test]
    fn describe_formats_sizes_and_fallbacks() {
        assert_eq!(
            UsbDrives::describe(32 * GB, 12 * GB),
            "32 GB · 12 GB free"
        );
        assert_eq!(
            UsbDrives::describe(512 * MB, 256 * MB),
            "512 MB · 256 MB free"
        );
        assert_eq!(
            UsbDrives::describe((29.8 * GB as f64) as i64, 0),
            "29.8 GB"
        );
        assert_eq!(UsbDrives::describe(0, 0), "Removable drive");
        assert_eq!(UsbDrives::describe(-1, 100), "Removable drive");
        assert_eq!(UsbDrives::describe(128 * GB, 64 * GB), "128 GB · 64 GB free");
    }

    #[test]
    fn usb_drive_accessors() {
        let drive = UsbDrive::new('E', "Backup", 64 * GB, 16 * GB);
        assert_eq!(drive.root(), "E:\\");
        assert_eq!(drive.name(), "Backup (E:)");
        assert_eq!(drive.detail(), "64 GB · 16 GB free");
    }
}
