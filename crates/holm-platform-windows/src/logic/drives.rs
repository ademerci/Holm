//! `WM_DEVICECHANGE` / `DEV_BROADCAST_VOLUME` decoding (`WindowsRemovableDrivesPlatform.cs`),
//! delegating bitmask/size formatting to `holm_core::system::usb_drives::UsbDrives`.

pub use holm_core::system::usb_drives::{UsbDrive, UsbDrives};
use holm_platform::RemovableDrive;

pub const DBT_DEVICEARRIVAL: usize = 0x8000;
pub const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
pub const DBT_DEVTYP_VOLUME: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeEvent {
    Arrived(Vec<char>),
    Removed(Vec<char>),
}

pub const fn is_plain_volume_change(dev_type: u32, flags: u16) -> bool {
    dev_type == DBT_DEVTYP_VOLUME && (flags & 0x3) == 0
}

/// Decodes a `WM_DEVICECHANGE` `lParam` buffer (`DEV_BROADCAST_VOLUME`: size at +0, devicetype at +4,
/// unitmask at +12, flags at +16).
pub fn decode_volume_event(wparam: usize, broadcast_bytes: &[u8]) -> Option<VolumeEvent> {
    if (wparam != DBT_DEVICEARRIVAL && wparam != DBT_DEVICEREMOVECOMPLETE)
        || broadcast_bytes.len() < 18
    {
        return None;
    }
    let dev_type = u32::from_le_bytes([
        broadcast_bytes[4],
        broadcast_bytes[5],
        broadcast_bytes[6],
        broadcast_bytes[7],
    ]);
    let unit_mask = u32::from_le_bytes([
        broadcast_bytes[12],
        broadcast_bytes[13],
        broadcast_bytes[14],
        broadcast_bytes[15],
    ]);
    let flags = u16::from_le_bytes([broadcast_bytes[16], broadcast_bytes[17]]);
    if !is_plain_volume_change(dev_type, flags) {
        return None;
    }
    let letters = UsbDrives::letters(unit_mask);
    if letters.is_empty() {
        return None;
    }
    if wparam == DBT_DEVICEARRIVAL {
        Some(VolumeEvent::Arrived(letters))
    } else {
        Some(VolumeEvent::Removed(letters))
    }
}

pub fn to_removable_drive(drive: &UsbDrive) -> RemovableDrive {
    RemovableDrive {
        id: drive.letter.to_string(),
        name: drive.name(),
        root: drive.root(),
        total: drive.total,
        free: drive.free,
    }
}

pub fn normalize_volume_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "USB drive".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Skips legacy floppy letters `A:` and `B:` when scanning removable drives (`UsbDrives.Present`).
pub const fn is_scannable_drive_letter(letter: char) -> bool {
    let upper = letter.to_ascii_uppercase();
    upper > 'B' && upper.is_ascii_uppercase()
}

/// Parses a single ASCII drive letter id (e.g. `"E"` or `"e"` -> `Some('E')`).
pub fn parse_eject_id(id: &str) -> Option<char> {
    let mut chars = id.chars();
    match (chars.next(), chars.next()) {
        (Some(ch), None) if ch.is_ascii_alphabetic() => Some(ch.to_ascii_uppercase()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume_broadcast(dev_type: u32, mask: u32, flags: u16) -> Vec<u8> {
        let mut buf = vec![0u8; 20];
        buf[0..4].copy_from_slice(&20u32.to_le_bytes());
        buf[4..8].copy_from_slice(&dev_type.to_le_bytes());
        buf[12..16].copy_from_slice(&mask.to_le_bytes());
        buf[16..18].copy_from_slice(&flags.to_le_bytes());
        buf
    }

    #[test]
    fn decodes_volume_events_and_rejects_media_or_net() {
        let e_arrival = volume_broadcast(DBT_DEVTYP_VOLUME, 1 << 4, 0);
        assert_eq!(
            decode_volume_event(DBT_DEVICEARRIVAL, &e_arrival),
            Some(VolumeEvent::Arrived(vec!['E']))
        );
        assert_eq!(
            decode_volume_event(DBT_DEVICEREMOVECOMPLETE, &e_arrival),
            Some(VolumeEvent::Removed(vec!['E']))
        );

        // DBTF_MEDIA (1) and DBTF_NET (2) ignored
        assert_eq!(
            decode_volume_event(DBT_DEVICEARRIVAL, &volume_broadcast(DBT_DEVTYP_VOLUME, 1 << 4, 1)),
            None
        );
        assert_eq!(
            decode_volume_event(DBT_DEVICEARRIVAL, &volume_broadcast(DBT_DEVTYP_VOLUME, 1 << 4, 2)),
            None
        );
        // Non-volume type (e.g. DBT_DEVTYP_DEVICEINTERFACE = 5) ignored
        assert_eq!(
            decode_volume_event(DBT_DEVICEARRIVAL, &volume_broadcast(5, 1 << 4, 0)),
            None
        );
        // Short buffer ignored
        assert_eq!(decode_volume_event(DBT_DEVICEARRIVAL, &[0u8; 17]), None);

        let drive = UsbDrive::new('E', "Backup", 32 * 1024 * 1024 * 1024, 16 * 1024 * 1024 * 1024);
        let rem = to_removable_drive(&drive);
        assert_eq!(rem.id, "E");
        assert_eq!(rem.name, "Backup (E:)");
        assert_eq!(rem.root, "E:\\");

        assert_eq!(normalize_volume_label("  MyUSB  "), "MyUSB");
        assert_eq!(normalize_volume_label("   "), "USB drive");
        assert_eq!(normalize_volume_label(""), "USB drive");

        assert!(!is_scannable_drive_letter('A'));
        assert!(!is_scannable_drive_letter('b'));
        assert!(is_scannable_drive_letter('C'));
        assert!(is_scannable_drive_letter('z'));
        assert!(!is_scannable_drive_letter('1'));

        assert_eq!(parse_eject_id("E"), Some('E'));
        assert_eq!(parse_eject_id("e"), Some('E'));
        assert_eq!(parse_eject_id("E:"), None);
        assert_eq!(parse_eject_id(""), None);
        assert_eq!(parse_eject_id("1"), None);
    }
}
