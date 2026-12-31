//! Number forms of `formats-basics.md` 3.3.

/// A `double` in old Holm's round-trip form; `None` for NaN and the infinities (3.3 item 4).
pub fn write_f64(v: f64) -> Option<String> {
    v.is_finite().then(|| layout(&format!("{:e}", v), 17))
}

/// A `float` in its own shortest round-trip form; `None` for NaN and the infinities.
pub fn write_f32(v: f32) -> Option<String> {
    v.is_finite().then(|| layout(&format!("{:e}", v), 9))
}

/// Re-lays Rust's shortest `d.ddde<n>` digits: exponent from `1E+<big>` upward and below `0.0001`.
fn layout(sci: &str, big: i32) -> String {
    let (mant, exp) = sci.split_once('e').expect("{:e} has an exponent");
    let exp: i32 = exp.parse().expect("exponent");
    let (sign, mant) = mant.strip_prefix('-').map_or(("", mant), |m| ("-", m));
    let digits: String = mant.chars().filter(|&c| c != '.').collect();
    if digits == "0" {
        return format!("{sign}0");
    }
    if exp >= big || exp < -4 {
        let rest = &digits[1..];
        let point = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let esign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{}{point}E{esign}{:02}", &digits[..1], exp.abs());
    }
    if exp < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize));
    }
    let int_len = exp as usize + 1;
    if digits.len() <= int_len {
        format!("{sign}{digits}{}", "0".repeat(int_len - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..int_len], &digits[int_len..])
    }
}
