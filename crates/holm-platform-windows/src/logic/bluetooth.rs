//! Bluetooth device classification, SetupDi property decoding, and audio filter matching
//! (`BluetoothBattery.cs`, `BluetoothControl.cs`).

use holm_platform::DeviceGlyphs;

pub const DEVPROP_TYPE_BYTE: u32 = 0x03;
pub const DEVPROP_TYPE_UINT32: u32 = 0x07;
pub const DEVPROP_TYPE_GUID: u32 = 0x0D;
pub const DEVPROP_TYPE_BOOLEAN: u32 = 0x11;
pub const DEVPROP_TYPE_STRING: u32 = 0x12;

const NOISE_SUFFIXES: &[&str] = &[
    " Hands-Free AG",
    " Hands-Free",
    " Avrcp Transport",
    " Stereo",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtDevice {
    pub address: String,
    pub name: String,
    pub fallback_name: Option<String>,
    pub battery: i32,
    pub connected: Option<bool>,
    pub class_of_device: u32,
    pub container_id: [u8; 16],
    pub paired: bool,
}

impl Default for BtDevice {
    fn default() -> Self {
        Self {
            address: String::new(),
            name: String::new(),
            fallback_name: None,
            battery: -1,
            connected: None,
            class_of_device: 0,
            container_id: [0u8; 16],
            paired: false,
        }
    }
}

impl BtDevice {
    pub fn is_connected(&self) -> bool {
        self.connected.unwrap_or(true)
    }

    pub fn glyph(&self) -> &'static str {
        device_glyph(self.class_of_device, &self.name)
    }
}

/// Maps `ClassOfDevice` (when non-zero) or Bluetooth LE device name to a `HolmIcons.ttf` glyph.
/// Checks keyboard patterns before mouse patterns so `"MX Keys"` is classified as a keyboard.
pub fn device_glyph(class_of_device: u32, name: &str) -> &'static str {
    let major = (class_of_device >> 8) & 0x1F;
    if major == 0x04 {
        return DeviceGlyphs::HEADPHONES;
    }
    if major == 0x05 {
        let kind = (class_of_device >> 6) & 0x3;
        if kind == 2 {
            return DeviceGlyphs::MOUSE;
        }
        if kind != 0 {
            return DeviceGlyphs::KEYBOARD;
        }
        let minor = (class_of_device >> 2) & 0xF;
        if minor == 1 || minor == 2 {
            return DeviceGlyphs::CONTROLLER;
        }
    }
    if major == 0x02 {
        return DeviceGlyphs::PHONE;
    }

    let n = name.to_lowercase();
    if contains_any(&n, &["keyboard", "tastatur", "keys", "clavier", "teclado"]) {
        return DeviceGlyphs::KEYBOARD;
    }
    if n.starts_with("mx ") || contains_any(&n, &["mouse", "maus", "trackball", "trackpad"]) {
        return DeviceGlyphs::MOUSE;
    }
    if contains_any(
        &n,
        &[
            "buds",
            "pods",
            "head",
            "kopfh",
            "ear",
            "anc",
            "crusher",
            "wh-",
            "wf-",
            "bose",
            "beats",
            "jbl",
            "sony",
            "sennheiser",
            "jabra",
        ],
    ) {
        return DeviceGlyphs::HEADPHONES;
    }
    if contains_any(&n, &["controller", "xbox", "dualsense", "gamepad"]) {
        return DeviceGlyphs::CONTROLLER;
    }
    if contains_any(&n, &["pen", "stift"]) {
        return DeviceGlyphs::PEN;
    }
    DeviceGlyphs::OTHER
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// Extracts the 12-hex Bluetooth address from a PnP instance ID matching
/// `(?:DEV_|&|_)([0-9A-F]{12})(?:_|\\|$)`.
pub fn extract_address_from_instance_id(id: &str) -> Option<String> {
    let bytes = id.as_bytes();
    let len = bytes.len();
    for (i, _) in id.char_indices() {
        let prefix_len = if bytes[i..].len() >= 4 && bytes[i..i + 4].eq_ignore_ascii_case(b"DEV_")
        {
            4
        } else if bytes[i] == b'&' || bytes[i] == b'_' {
            1
        } else {
            continue;
        };
        let start = i + prefix_len;
        let end = start + 12;
        if end > len {
            continue;
        }
        let candidate = &bytes[start..end];
        if !candidate.iter().all(u8::is_ascii_hexdigit) {
            continue;
        }
        let trailing_ok = end == len || matches!(bytes[end], b'_' | b'\\');
        if trailing_ok {
            return std::str::from_utf8(candidate)
                .ok()
                .map(|s| s.to_ascii_uppercase());
        }
    }
    None
}

pub fn is_zero_address(addr: &str) -> bool {
    addr.trim_matches('0').is_empty()
}

pub fn is_device_node(instance_id: &str) -> bool {
    let bytes = instance_id.as_bytes();
    let prefix_bthenum = b"BTHENUM\\DEV_";
    let prefix_bthle = b"BTHLE\\DEV_";
    bytes
        .get(..prefix_bthenum.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(prefix_bthenum))
        || bytes
            .get(..prefix_bthle.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix_bthle))
}

pub fn clean_noise_suffix(name: &str) -> String {
    let bytes = name.as_bytes();
    for suffix in NOISE_SUFFIXES {
        let sbytes = suffix.as_bytes();
        if bytes.len() >= sbytes.len()
            && bytes[bytes.len() - sbytes.len()..].eq_ignore_ascii_case(sbytes)
        {
            return name
                .get(..name.len() - sbytes.len())
                .unwrap_or(name)
                .to_string();
        }
    }
    name.to_string()
}

pub fn decode_devprop_string(prop_type: u32, bytes: &[u8]) -> Option<String> {
    if prop_type != DEVPROP_TYPE_STRING || bytes.len() < 2 {
        return None;
    }
    let even_len = bytes.len() & !1;
    let units: Vec<u16> = bytes[..even_len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let decoded = String::from_utf16_lossy(&units);
    let trimmed = decoded.trim_end_matches('\0');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn decode_devprop_u8(prop_type: u32, bytes: &[u8]) -> Option<u8> {
    if prop_type == DEVPROP_TYPE_BYTE && !bytes.is_empty() {
        Some(bytes[0])
    } else {
        None
    }
}

pub fn decode_devprop_bool(prop_type: u32, bytes: &[u8]) -> Option<bool> {
    if prop_type == DEVPROP_TYPE_BOOLEAN && !bytes.is_empty() {
        Some(bytes[0] != 0)
    } else {
        None
    }
}

pub fn decode_devprop_guid(prop_type: u32, bytes: &[u8]) -> Option<[u8; 16]> {
    if prop_type == DEVPROP_TYPE_GUID && bytes.len() >= 16 {
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&bytes[..16]);
        Some(guid)
    } else {
        None
    }
}

pub fn decode_devprop_u32(prop_type: u32, bytes: &[u8]) -> Option<u32> {
    if prop_type == DEVPROP_TYPE_UINT32 && bytes.len() >= 4 {
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    } else {
        None
    }
}

pub fn belongs_to_bt_device(filter_id: &str, container: [u8; 16], device: &BtDevice) -> bool {
    let addr_match = device.address.len() == 12
        && filter_id
            .to_ascii_lowercase()
            .contains(&device.address.to_ascii_lowercase());
    let container_match = container != [0u8; 16] && container == device.container_id;
    addr_match || container_match
}

pub fn is_bluetooth_filter(filter_id: &str) -> bool {
    filter_id.to_ascii_lowercase().contains("\\\\?\\bth")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_glyph_class_of_device_and_le_names() {
        // Major 0x04 = Audio/Video -> Headphones
        assert_eq!(device_glyph(0x04 << 8, "Unknown"), DeviceGlyphs::HEADPHONES);
        // Major 0x05 Peripheral: kind=2 Mouse, kind=1|3 Keyboard, minor 1|2 Controller
        assert_eq!(
            device_glyph((0x05 << 8) | (2 << 6), "Mouse"),
            DeviceGlyphs::MOUSE
        );
        assert_eq!(
            device_glyph((0x05 << 8) | (1 << 6), "Kb"),
            DeviceGlyphs::KEYBOARD
        );
        assert_eq!(
            device_glyph((0x05 << 8) | (3 << 6), "Combo"),
            DeviceGlyphs::KEYBOARD
        );
        assert_eq!(
            device_glyph((0x05 << 8) | (1 << 2), "Pad"),
            DeviceGlyphs::CONTROLLER
        );
        assert_eq!(
            device_glyph((0x05 << 8) | (2 << 2), "Gamepad"),
            DeviceGlyphs::CONTROLLER
        );
        // Major 0x02 Phone
        assert_eq!(device_glyph(0x02 << 8, "Pixel"), DeviceGlyphs::PHONE);

        // LE name fallback (CoD = 0): Keyboards checked BEFORE Mice ("MX Keys" -> Keyboard!)
        assert_eq!(device_glyph(0, "MX Keys"), DeviceGlyphs::KEYBOARD);
        assert_eq!(device_glyph(0, "MX Master 3S"), DeviceGlyphs::MOUSE);
        assert_eq!(device_glyph(0, "Logitech Trackball"), DeviceGlyphs::MOUSE);
        assert_eq!(device_glyph(0, "WH-1000XM5"), DeviceGlyphs::HEADPHONES);
        assert_eq!(device_glyph(0, "AirPods Pro"), DeviceGlyphs::HEADPHONES);
        assert_eq!(device_glyph(0, "DualSense Wireless Controller"), DeviceGlyphs::CONTROLLER);
        assert_eq!(device_glyph(0, "Surface Pen"), DeviceGlyphs::PEN);
        assert_eq!(device_glyph(0, "Random BLE Sensor"), DeviceGlyphs::OTHER);
    }

    #[test]
    fn instance_id_address_extraction_and_suffix_cleaning() {
        assert_eq!(
            extract_address_from_instance_id(r"BTHENUM\DEV_aabbccddeeff\8&1234&0&0000"),
            Some("AABBCCDDEEFF".to_string())
        );
        assert_eq!(
            extract_address_from_instance_id(r"BTHLE\DEV_112233445566_7788\9"),
            Some("112233445566".to_string())
        );
        assert_eq!(
            extract_address_from_instance_id(r"BTHLEDEVICE\{0000180f}&112233445566"),
            Some("112233445566".to_string())
        );
        assert_eq!(
            extract_address_from_instance_id(r"BTHLE\SERV_AABBCCDDEEFF"),
            Some("AABBCCDDEEFF".to_string())
        );
        assert_eq!(extract_address_from_instance_id("DEV_SHORT"), None);

        assert!(is_zero_address("000000000000"));
        assert!(is_zero_address(""));
        assert!(!is_zero_address("AABBCCDDEEFF"));

        assert!(is_device_node(r"bthenum\dev_AABBCCDDEEFF\1"));
        assert!(is_device_node(r"BTHLE\DEV_112233445566\1"));
        assert!(!is_device_node(r"BTHLEDEVICE\DEV_112233445566\1"));

        assert_eq!(clean_noise_suffix("Bose QC35 Hands-Free AG"), "Bose QC35");
        assert_eq!(clean_noise_suffix("Sony WH Hands-Free"), "Sony WH");
        assert_eq!(clean_noise_suffix("AirPods Avrcp Transport"), "AirPods");
        assert_eq!(clean_noise_suffix("JBL Flip Stereo"), "JBL Flip");
        assert_eq!(clean_noise_suffix("Normal Name"), "Normal Name");
    }

    #[test]
    fn devprop_decoders_and_filter_matching() {
        let utf16: Vec<u8> = "Sony\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(
            decode_devprop_string(DEVPROP_TYPE_STRING, &utf16).as_deref(),
            Some("Sony")
        );
        assert_eq!(decode_devprop_string(DEVPROP_TYPE_UINT32, &utf16), None);
        assert_eq!(decode_devprop_string(DEVPROP_TYPE_STRING, &[0]), None);
        assert_eq!(decode_devprop_string(DEVPROP_TYPE_STRING, &[0, 0]), None);

        assert_eq!(decode_devprop_u8(DEVPROP_TYPE_BYTE, &[85]), Some(85));
        assert_eq!(decode_devprop_u8(DEVPROP_TYPE_BYTE, &[]), None);
        assert_eq!(decode_devprop_bool(DEVPROP_TYPE_BOOLEAN, &[1]), Some(true));
        assert_eq!(decode_devprop_bool(DEVPROP_TYPE_BOOLEAN, &[0]), Some(false));
        assert_eq!(decode_devprop_u32(DEVPROP_TYPE_UINT32, &[1, 2, 0, 0]), Some(513));
        assert_eq!(decode_devprop_u32(DEVPROP_TYPE_UINT32, &[1, 2]), None);
        let guid = [7u8; 16];
        assert_eq!(decode_devprop_guid(DEVPROP_TYPE_GUID, &guid), Some(guid));
        assert_eq!(decode_devprop_guid(DEVPROP_TYPE_GUID, &[7u8; 15]), None);

        let dev = BtDevice {
            address: "AABBCCDDEEFF".to_string(),
            container_id: [9u8; 16],
            ..Default::default()
        };
        assert!(belongs_to_bt_device(r"{2}.\\?\bthenum#dev_aabbccddeeff", [0; 16], &dev));
        assert!(belongs_to_bt_device(r"{2}.\\?\bthhfenum#foo", [9u8; 16], &dev));
        assert!(!belongs_to_bt_device(r"{2}.\\?\hdaudio#func_01", [1u8; 16], &dev));
        assert!(is_bluetooth_filter(r"{2}.\\?\bthenum#dev_aabbccddeeff"));
        assert!(!is_bluetooth_filter(r"{2}.\\?\hdaudio#func_01"));
    }

    #[test]
    fn bluetooth_parsers_handle_multibyte_utf8_without_panicking() {
        for input in ["€€", "€€€", "a€€€€", "€€€€€", "_€€€€€", "DEV_€€€€€"] {
            assert_eq!(extract_address_from_instance_id(input), None);
            assert!(!is_device_node(input));
            assert_eq!(clean_noise_suffix(input), input);
        }
        assert_eq!(clean_noise_suffix("€€ Hands-Free"), "€€");
        assert_eq!(clean_noise_suffix("€€€ Stereo"), "€€€");
    }
}
