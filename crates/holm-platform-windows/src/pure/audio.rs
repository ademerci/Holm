//! Volume, outputs and microphone mute (WIN-016, WIN-017, WIN-036, C.6): the rules on raw Core Audio answers.

use holm_platform::{Output, OutputKind};

/// Shown for an output whose friendly name is empty or unreadable.
pub const UNKNOWN: &str = "Unknown device";

/// One active render endpoint as Core Audio gave it.
#[derive(Clone, Debug, Default)]
pub struct RawOutput {
    pub id: String,
    pub name: Option<String>,
    /// `PKEY_AudioEndpoint_FormFactor` (`EndpointFormFactor`).
    pub form_factor: Option<u32>,
}

/// Headphones (3), headset (5), digital display / HDMI (9), everything else speakers.
pub fn kind(form_factor: Option<u32>) -> OutputKind {
    match form_factor {
        Some(3) => OutputKind::Headphones,
        Some(5) => OutputKind::Headset,
        Some(9) => OutputKind::Display,
        _ => OutputKind::Speakers,
    }
}

/// The list sent as `OutputsChanged`: named, sorted by name, the default marked.
pub fn outputs(raw: Vec<RawOutput>, default_id: Option<&str>) -> Vec<Output> {
    let mut v: Vec<Output> = raw
        .into_iter()
        .map(|r| Output {
            current: default_id == Some(r.id.as_str()),
            name: r
                .name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| UNKNOWN.to_string()),
            kind: kind(r.form_factor),
            id: r.id,
        })
        .collect();
    v.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    v
}

/// A level from the core as the system takes it: 0 to 1, anything not a number is 0.
pub fn level(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) }
}

/// `MuteMic`: both defaults are always tried; the first error is the answer, nothing is set back.
pub fn mic_mute_result(
    console: Result<(), i32>,
    communications: Result<(), i32>,
) -> Result<(), i32> {
    console.and(communications)
}

/// `ChooseOutput` (WIN-017, T18): `set(role, id)` for console, multimedia, communications (roles 0, 1, 2) in that order;
/// if one fails, those already changed are set back to `old` (the defaults read first). True when all three took.
pub fn choose(id: &str, old: [Option<String>; 3], mut set: impl FnMut(u32, &str) -> bool) -> bool {
    for role in 0..3u32 {
        if !set(role, id) {
            for back in 0..role {
                if let Some(o) = &old[back as usize] {
                    set(back, o);
                }
            }
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, name: Option<&str>, ff: Option<u32>) -> RawOutput {
        RawOutput {
            id: id.into(),
            name: name.map(str::to_string),
            form_factor: ff,
        }
    }

    #[test]
    fn outputs_are_named_sorted_and_marked() {
        let v = outputs(
            vec![
                r("b", Some("Speakers (Realtek)"), Some(1)),
                r("a", Some(""), Some(3)),
                r("c", Some("Headset"), Some(5)),
                r("d", None, Some(9)),
                r("e", Some("Line"), Some(2)),
            ],
            Some("c"),
        );
        let names: Vec<_> = v.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(
            names,
            ["Headset", "Line", "Speakers (Realtek)", UNKNOWN, UNKNOWN]
        );
        assert!(v[0].current && v.iter().filter(|o| o.current).count() == 1);
        assert_eq!(v[0].kind, OutputKind::Headset);
        assert_eq!(v[1].kind, OutputKind::Speakers);
        assert_eq!(v[3].kind, OutputKind::Headphones);
        assert_eq!(v[4].kind, OutputKind::Display);
        assert!(
            outputs(vec![r("x", Some("X"), None)], None)
                .iter()
                .all(|o| !o.current)
        );
    }

    #[test]
    fn levels_and_mic_results() {
        assert_eq!(level(f32::NAN), 0.0);
        assert_eq!(level(-1.0), 0.0);
        assert_eq!(level(2.0), 1.0);
        assert_eq!(level(0.38), 0.38);
        assert_eq!(mic_mute_result(Ok(()), Ok(())), Ok(()));
        assert_eq!(mic_mute_result(Err(5), Ok(())), Err(5));
        assert_eq!(mic_mute_result(Ok(()), Err(7)), Err(7));
    }

    #[test]
    fn t18_second_default_refused_sets_the_first_back() {
        let mut calls = Vec::new();
        let old = [Some("a".into()), Some("b".into()), Some("c".into())];
        let ok = choose("new", old, |role, id| {
            calls.push((role, id.to_string()));
            !(role == 1 && id == "new")
        });
        assert!(!ok);
        assert_eq!(
            calls,
            [(0, "new".into()), (1, "new".into()), (0, "a".into())]
        );
        let mut n = 0;
        assert!(choose("x", [None, None, None], |_, _| {
            n += 1;
            true
        }));
        assert_eq!(n, 3);
    }
}
