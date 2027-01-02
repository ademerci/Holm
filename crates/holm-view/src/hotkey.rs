//! Part 3 of `overlay-window.md`: the reader and writer of the shortcut text and the recorder rule (OVL-038, OVL-039).

pub use holm_base::screen::HotKeyCombo;

/// The key in its written form, or `None` if it is not one of A-Z, 0-9, F1-F12, Space.
fn key_name(word: &str) -> Option<String> {
    let up = word.to_ascii_uppercase();
    let b = up.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(up);
    }
    if up == "SPACE" {
        return Some("Space".into());
    }
    if let Some(n) = up.strip_prefix('F')
        && let Ok(n) = n.parse::<u8>()
        && (1..=12).contains(&n)
        && !n.to_string().starts_with('0')
        && n.to_string() == up[1..]
    {
        return Some(format!("F{n}"));
    }
    None
}

fn is_f_key(key: &str) -> bool {
    key.len() > 1 && key.starts_with('F')
}

/// At least one of Ctrl, Alt, Win, except for an F key; Shift alone is not enough.
pub fn allowed(c: &HotKeyCombo) -> bool {
    key_name(&c.key).as_deref() == Some(c.key.as_str())
        && (c.ctrl || c.alt || c.win || is_f_key(&c.key))
}

/// Ctrl+H, the value of anything unreadable.
pub fn default_combo() -> HotKeyCombo {
    HotKeyCombo {
        ctrl: true,
        key: "H".into(),
        ..Default::default()
    }
}

/// Reads stored text; anything unreadable or not allowed reads as Ctrl+H (the text itself is not rewritten).
pub fn read(text: &str) -> HotKeyCombo {
    let mut c = HotKeyCombo::default();
    let mut key: Option<&str> = None;
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => c.ctrl = true,
            "alt" => c.alt = true,
            "shift" => c.shift = true,
            "win" | "super" | "meta" | "cmd" => c.win = true,
            _ => key = Some(part),
        }
    }
    match key.and_then(key_name) {
        Some(k) => {
            c.key = k;
            if allowed(&c) { c } else { default_combo() }
        }
        None => default_combo(),
    }
}

fn mods(c: &HotKeyCombo) -> Vec<&'static str> {
    [
        (c.ctrl, "Ctrl"),
        (c.alt, "Alt"),
        (c.shift, "Shift"),
        (c.win, "Win"),
    ]
    .into_iter()
    .filter_map(|(on, n)| on.then_some(n))
    .collect()
}

/// Written form: Ctrl, Alt, Shift, Win in this order, then the key, joined with `+`.
pub fn write(c: &HotKeyCombo) -> String {
    let mut p = mods(c);
    p.push(&c.key);
    p.join("+")
}

/// What one key press in the dialog gives (step 11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// Only modifiers, or a key that is not allowed: the modifiers followed by "…", no hint.
    Partial(String),
    /// A key without Ctrl, Alt or Win (and not an F key): the red hint, the dialog waits.
    Refused(String),
    /// A valid combination: the dialog closes.
    Accepted(HotKeyCombo),
}

pub const HINT: &str = "Add Ctrl, Alt or Win (or use an F-key)";

/// The recorder rule: the same rule as `read`, applied to the pressed keys.
pub fn record(ctrl: bool, alt: bool, shift: bool, win: bool, key: Option<&str>) -> Recorded {
    let mut c = HotKeyCombo {
        ctrl,
        alt,
        shift,
        win,
        key: String::new(),
    };
    match key.and_then(key_name) {
        None => {
            let mut p = mods(&c).join("+");
            if !p.is_empty() {
                p.push('+');
            }
            p.push('…');
            Recorded::Partial(p)
        }
        Some(k) => {
            c.key = k;
            if allowed(&c) {
                Recorded::Accepted(c)
            } else {
                Recorded::Refused(write(&c))
            }
        }
    }
}
