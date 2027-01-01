//! Bluetooth list (WIN-022, `platform-windows.md` C.10): addresses, names, icon words and the merge by address.

use holm_platform::BtDevice;

/// One raw entry of the three enumerators, in the order of the listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawEntry {
    pub instance_id: String,
    pub address: Option<u64>,
    pub class_of_device: Option<u32>,
    pub battery: Option<u8>,
    pub friendly_name: Option<String>,
    pub description: Option<String>,
    pub container: Option<String>,
    pub connected: Option<bool>,
}

/// The 12 hex digits after `DEV_`, `&` or `_` that end the id or are followed by `_` or `\`.
pub fn address_from_instance(id: &str) -> Option<u64> {
    let b = id.as_bytes();
    for start in 0..b.len() {
        let after = if id[start..].starts_with("DEV_") {
            start + 4
        } else if b[start] == b'&' || b[start] == b'_' {
            start + 1
        } else {
            continue;
        };
        let end = after + 12;
        if end > b.len() || !b[after..end].iter().all(u8::is_ascii_hexdigit) {
            continue;
        }
        if end == b.len() || b[end] == b'_' || b[end] == b'\\' {
            return u64::from_str_radix(&id[after..end], 16).ok();
        }
    }
    None
}

/// Paired devices have their own node.
pub fn is_device_node(id: &str) -> bool {
    let up = id.to_ascii_uppercase();
    up.starts_with("BTHENUM\\DEV_") || up.starts_with("BTHLE\\DEV_")
}

const ENDINGS: [&str; 4] = [
    " Hands-Free AG",
    " Hands-Free",
    " Avrcp Transport",
    " Stereo",
];

/// Cuts the endings of a name that came from a part of the device.
pub fn cut_ending(name: &str) -> String {
    for e in ENDINGS {
        if let Some(s) = name.strip_suffix(e) {
            return s.to_string();
        }
    }
    name.to_string()
}

/// The symbol by class of device, if the class says it.
pub fn kind_from_class(cod: u32) -> Option<&'static str> {
    let major = (cod >> 8) & 0x1F;
    let minor_hi = (cod >> 6) & 3;
    let minor_lo = (cod >> 2) & 0xF;
    match major {
        4 => Some("headphones"),
        2 => Some("phone"),
        5 => match minor_hi {
            2 => Some("mouse"),
            1 | 3 => Some("keyboard"),
            0 if minor_lo == 1 || minor_lo == 2 => Some("controller"),
            _ => None,
        },
        _ => None,
    }
}

const WORDS: [(&str, &[&str]); 5] = [
    (
        "keyboard",
        &["keyboard", "tastatur", "keys", "clavier", "teclado"],
    ),
    ("mouse", &["mouse", "maus", "trackball", "trackpad"]),
    (
        "headphones",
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
    ),
    (
        "controller",
        &["controller", "xbox", "dualsense", "gamepad"],
    ),
    ("pen", &["pen", "stift"]),
];

/// The symbol by words in the name, first hit wins; `mx ` counts only at the start (a mouse).
pub fn kind_from_name(name: &str) -> &'static str {
    let low = name.to_lowercase();
    for (kind, words) in WORDS {
        if words.iter().any(|w| low.contains(w)) || (kind == "mouse" && low.starts_with("mx ")) {
            return kind;
        }
    }
    "other"
}

/// Builds the list: every paired device and any other with a battery, merged by address, sorted by name.
/// `bt_filters` are the sound filter ids that are Bluetooth, with the container id of their endpoint.
pub fn build_list(entries: &[RawEntry], bt_filters: &[(String, Option<String>)]) -> Vec<BtDevice> {
    struct Acc {
        addr: u64,
        node: Option<usize>,
        battery: Option<u8>,
        first_name: Option<String>,
    }
    let mut acc: Vec<Acc> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let Some(addr) = e.address.or_else(|| address_from_instance(&e.instance_id)) else {
            continue;
        };
        if addr == 0 {
            continue;
        }
        let pos = match acc.iter().position(|a| a.addr == addr) {
            Some(p) => p,
            None => {
                acc.push(Acc {
                    addr,
                    node: None,
                    battery: None,
                    first_name: None,
                });
                acc.len() - 1
            }
        };
        let a = &mut acc[pos];
        if is_device_node(&e.instance_id) && a.node.is_none() {
            a.node = Some(i);
        }
        if let Some(b) = e.battery.filter(|b| *b <= 100) {
            a.battery = Some(b);
        }
        if !is_device_node(&e.instance_id) && a.first_name.is_none() {
            a.first_name = e
                .friendly_name
                .clone()
                .or_else(|| e.description.clone())
                .filter(|n| !n.trim().is_empty());
        }
    }
    let mut out: Vec<BtDevice> = acc
        .into_iter()
        .filter(|a| a.node.is_some() || a.battery.is_some())
        .map(|a| {
            let node = a.node.map(|i| &entries[i]);
            let own = node.and_then(|n| n.friendly_name.clone().or_else(|| n.description.clone()));
            let name = match own.filter(|n| !n.trim().is_empty()) {
                Some(n) => n,
                None => a.first_name.as_deref().map(cut_ending).unwrap_or_default(),
            };
            let name = if name.trim().is_empty() {
                "Bluetooth device".to_string()
            } else {
                name
            };
            let kind = node
                .and_then(|n| n.class_of_device)
                .and_then(kind_from_class)
                .unwrap_or_else(|| kind_from_name(&name));
            let hex = format!("{:012X}", a.addr);
            let container = node.and_then(|n| n.container.clone());
            let can_connect = bt_filters.iter().any(|(f, c)| {
                f.to_ascii_uppercase().contains(&hex) || (c.is_some() && *c == container)
            });
            BtDevice {
                id: hex,
                name,
                kind: kind.to_string(),
                paired: node.is_some(),
                connected: node.and_then(|n| n.connected),
                can_connect,
                battery: a.battery,
            }
        })
        .collect();
    out.sort_by_key(|d| d.name.to_lowercase());
    out
}

/// "Never twice at once": a second request while one runs joins it (T22).
#[derive(Debug, Default)]
pub struct OneReading {
    running: bool,
    waiting: Vec<holm_base::msg::OpId>,
}

impl OneReading {
    /// True if the caller must start a reading now.
    pub fn ask(&mut self, op: holm_base::msg::OpId) -> bool {
        self.waiting.push(op);
        !std::mem::replace(&mut self.running, true)
    }
    /// The reading ended: every operation that waited gets the same answer.
    pub fn done(&mut self) -> Vec<holm_base::msg::OpId> {
        self.running = false;
        std::mem::take(&mut self.waiting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_base::msg::OpId;

    #[test]
    fn address_from_ids() {
        assert_eq!(
            address_from_instance("BTHENUM\\DEV_A1B2C3D4E5F6\\7&1"),
            Some(0xA1B2C3D4E5F6)
        );
        assert_eq!(
            address_from_instance("BTHLE\\DEV_00112233AABB"),
            Some(0x00112233AABB)
        );
        assert_eq!(
            address_from_instance("BTHENUM\\{0000}_VID&0001_PID&0002\\8&2&A1B2C3D4E5F6_C00000000"),
            Some(0xA1B2C3D4E5F6)
        );
        assert_eq!(address_from_instance("USB\\VID_1234"), None);
    }

    #[test]
    fn name_endings_and_icon_words() {
        assert_eq!(cut_ending("WH-1000 Hands-Free AG"), "WH-1000");
        assert_eq!(cut_ending("Buds Hands-Free"), "Buds");
        assert_eq!(cut_ending("Speaker Avrcp Transport"), "Speaker");
        assert_eq!(cut_ending("Box Stereo"), "Box");
        assert_eq!(kind_from_name("MX Keys"), "keyboard");
        assert_eq!(kind_from_name("MX Master 3"), "mouse");
        assert_eq!(kind_from_name("Galaxy Buds"), "headphones");
        assert_eq!(kind_from_name("Xbox Wireless"), "controller");
        assert_eq!(kind_from_name("Surface Pen"), "pen");
        assert_eq!(kind_from_name("Thing"), "other");
    }

    #[test]
    fn class_of_device() {
        assert_eq!(kind_from_class(4 << 8), Some("headphones"));
        assert_eq!(kind_from_class(2 << 8), Some("phone"));
        assert_eq!(kind_from_class(5 << 8 | 2 << 6), Some("mouse"));
        assert_eq!(kind_from_class(5 << 8 | 1 << 6), Some("keyboard"));
        assert_eq!(kind_from_class(5 << 8 | 3 << 6), Some("keyboard"));
        assert_eq!(kind_from_class(5 << 8 | 1 << 2), Some("controller"));
        assert_eq!(kind_from_class(1 << 8), None);
    }

    #[test]
    fn merge_by_address_name_fallback_and_pc_left_out() {
        let entries = vec![
            RawEntry {
                instance_id: "BTHENUM\\DEV_A1B2C3D4E5F6\\1".into(),
                connected: Some(true),
                ..Default::default()
            },
            RawEntry {
                instance_id: "BTHENUM\\{x}_LOCALMFG&0002\\8&1&A1B2C3D4E5F6_C0".into(),
                friendly_name: Some("Bose QC Hands-Free AG".into()),
                battery: Some(60),
                ..Default::default()
            },
            RawEntry {
                instance_id: "BTHLE\\DEV_00112233AABB".into(),
                friendly_name: Some("MX Keys".into()),
                ..Default::default()
            },
            RawEntry {
                instance_id: "SWD\\x&000000000000_x".into(),
                battery: Some(5),
                ..Default::default()
            },
            RawEntry {
                instance_id: "X".into(),
                address: Some(0xFFEEDDCCBBAA),
                battery: Some(70),
                ..Default::default()
            },
            RawEntry {
                instance_id: "Y".into(),
                address: Some(0xFFEEDDCCBBAA),
                battery: Some(71),
                ..Default::default()
            },
        ];
        let list = build_list(&entries, &[("\\\\?\\bthenum#a1b2c3d4e5f6".into(), None)]);
        assert_eq!(list.len(), 3);
        let bose = list.iter().find(|d| d.id == "A1B2C3D4E5F6").unwrap();
        assert_eq!(
            (
                bose.name.as_str(),
                bose.kind.as_str(),
                bose.battery,
                bose.paired
            ),
            ("Bose QC", "headphones", Some(60), true)
        );
        assert_eq!(bose.connected, Some(true));
        assert!(bose.can_connect);
        let keys = list.iter().find(|d| d.id == "00112233AABB").unwrap();
        assert_eq!(
            (keys.kind.as_str(), keys.battery, keys.connected),
            ("keyboard", None, None)
        );
        let other = list.iter().find(|d| d.id == "FFEEDDCCBBAA").unwrap();
        assert_eq!(
            (other.name.as_str(), other.paired, other.battery),
            ("Bluetooth device", false, Some(71))
        );
    }

    #[test]
    fn two_opens_during_a_reading_run_one() {
        let mut r = OneReading::default();
        assert!(r.ask(OpId(1)));
        assert!(!r.ask(OpId(2)));
        assert_eq!(r.done(), vec![OpId(1), OpId(2)]);
        assert!(r.ask(OpId(3)));
    }
}
