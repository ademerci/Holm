//! Network rules of steps D.4 (online value) and D.5 (link details from `nmcli`).

/// NetworkManager `Connectivity` 4 is online; every other value is offline (D.4).
pub fn online(nm_connectivity: u32) -> bool {
    nm_connectivity == 4
}

/// Interface name rule of D.5: `[A-Za-z0-9._@-]{1,15}`, not starting with `-`.
pub fn iface_ok(name: &str) -> bool {
    (1..=15).contains(&name.len())
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._@-".contains(&b))
}

/// Splits one `nmcli -t` line at `:` not preceded by `\`, then unescapes `\:` and `\\` (D.5).
pub fn nmcli_fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(n @ (':' | '\\')) => out.last_mut().unwrap().push(n),
                Some(n) => {
                    let f = out.last_mut().unwrap();
                    f.push('\\');
                    f.push(n);
                }
                None => out.last_mut().unwrap().push('\\'),
            },
            ':' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub struct Wifi {
    /// The SSID; empty for a hidden network.
    pub name: String,
    pub bars: u8,
    pub link_bps: Option<u64>,
}

/// The Wi-Fi row from `nmcli -t -f ACTIVE,SSID,SIGNAL,RATE` output: the line whose first field is `yes`.
pub fn nmcli_wifi(output: &str) -> Option<Wifi> {
    output
        .lines()
        .map(nmcli_fields)
        .find(|f| f.len() == 4 && f[0] == "yes")
        .map(|f| Wifi {
            name: f[1].clone(),
            bars: f[2]
                .trim()
                .parse::<u32>()
                .map(|s| bars(s.min(100)))
                .unwrap_or(0),
            link_bps: f[3]
                .trim()
                .strip_suffix(" Mbit/s")
                .and_then(|n| n.trim().parse::<u64>().ok())
                .map(|n| n * 1_000_000),
        })
}

/// Signal 0 to 100 as 0 to 5 bars: `ceil(signal ÷ 20)`.
pub fn bars(signal: u32) -> u8 {
    signal.min(100).div_ceil(20) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colon_in_ssid() {
        assert_eq!(
            nmcli_fields(r"yes:a\:b:80:54 Mbit/s"),
            vec!["yes", "a:b", "80", "54 Mbit/s"]
        );
        assert_eq!(nmcli_fields(r"yes:c\\:1:x"), vec!["yes", r"c\", "1", "x"]);
        let w = nmcli_wifi("no:other:99:1 Mbit/s\nyes:a\\:b:61:130 Mbit/s\n").unwrap();
        assert_eq!(
            w,
            Wifi {
                name: "a:b".into(),
                bars: 4,
                link_bps: Some(130_000_000)
            }
        );
        assert_eq!(
            nmcli_wifi("yes::0:junk").unwrap(),
            Wifi {
                name: String::new(),
                bars: 0,
                link_bps: None
            }
        );
        assert_eq!(nmcli_wifi("no:x:1:1 Mbit/s"), None);
    }

    #[test]
    fn bars_and_names_and_online() {
        assert_eq!(
            [bars(0), bars(1), bars(20), bars(21), bars(100)],
            [0, 1, 1, 2, 5]
        );
        assert!(
            iface_ok("wlp2s0")
                && iface_ok("br-1.2@x")
                && !iface_ok("-x")
                && !iface_ok("a b")
                && !iface_ok("")
        );
        assert!(!iface_ok("abcdefghijklmnop"));
        assert!(online(4) && !online(0) && !online(3));
    }
}
