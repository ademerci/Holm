//! Small text and number rules: the user name (WIN-040) and the rounded position (WIN-043).

/// Trimmed, at most 40 UTF-16 units; a cut that would split a surrogate pair drops both halves.
pub fn user_name(display: Option<&str>, logon: Option<&str>) -> Option<String> {
    fn pick(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|s| !s.is_empty())
    }
    let name = pick(display).or_else(|| pick(logon))?;
    let mut out = String::new();
    let mut units = 0;
    for c in name.chars() {
        units += c.len_utf16();
        if units > 40 {
            break;
        }
        out.push(c);
    }
    Some(out)
}

/// Rounded to 0.1 degree, half to even, before a position leaves the backend.
pub fn round_tenth(v: f64) -> f64 {
    let x = v * 10.0;
    let r = x.round();
    let half = (x - x.trunc()).abs() == 0.5;
    let r = if half && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    };
    r / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            user_name(Some("  Ada Lovelace "), Some("ada")),
            Some("Ada Lovelace".into())
        );
        assert_eq!(user_name(Some(""), Some("ada")), Some("ada".into()));
        assert_eq!(user_name(None, None), None);
        let long = format!("{}\u{1F600}", "a".repeat(39));
        assert_eq!(user_name(Some(&long), None), Some("a".repeat(39)));
        assert_eq!(user_name(Some(&"b".repeat(50)), None).unwrap().len(), 40);
    }

    #[test]
    fn rounding() {
        assert_eq!(round_tenth(47.37), 47.4);
        assert_eq!(round_tenth(8.54), 8.5);
        assert_eq!(round_tenth(0.25), 0.2);
        assert_eq!(round_tenth(-0.25), -0.2);
    }
}
