//! Quick reactions and the picker (`chat.md` P4, CHT-019).

use holm_wire::note::reaction;

pub const DEFAULTS: [&str; 6] = ["❤️", "😂", "😮", "😢", "😡", "👍"];

/// The 64 emoji of the picker, in order.
pub const PICKER: [&str; 64] = [
    "❤️", "😂", "😮", "😢", "😡", "👍", "🔥", "😍", "🥰", "😘", "😊", "😁", "🤣", "😅", "😭", "🥺",
    "😎", "🤔", "🙄", "😴", "🤯", "😱", "🥳", "😇", "😈", "💀", "🤡", "👀", "👏", "🙌", "🙏", "💪",
    "👎", "👌", "✌️", "🤝", "💯", "✨", "🎉", "💔", "💕", "💙", "💚", "💜", "🖤", "🤍", "⭐", "⚡",
    "✅", "❌", "❓", "‼️", "😬", "🫠", "🫡", "🤗", "🤩", "😤", "🤤", "🤪", "😜", "🐐", "🍕", "⚽",
];

/// The saved `QuickReactions` as shown: every valid emoji once, in order, at most six, filled up with the defaults
/// not yet there.
pub fn quick(saved: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in saved {
        if let Some(e) = reaction(s)
            && !out.contains(&e)
            && out.len() < 6
        {
            out.push(e);
        }
    }
    for d in DEFAULTS {
        if out.len() == 6 {
            break;
        }
        if !out.iter().any(|o| o == d) {
            out.push(d.to_owned());
        }
    }
    out
}

/// *Customize reactions*: `emoji` goes to `place` (0 to 5); where it stood, the old one of that place goes.
pub fn set(saved: &[String], place: usize, emoji: &str) -> Vec<String> {
    let mut q = quick(saved);
    let Some(e) = reaction(emoji) else {
        return q;
    };
    if place >= q.len() {
        return q;
    }
    if let Some(i) = q.iter().position(|x| *x == e) {
        q.swap(i, place);
    } else {
        q[place] = e;
    }
    q
}

/// Choosing the emoji I already have takes it away (`None`); another replaces it.
pub fn toggle(mine: Option<&str>, chosen: &str) -> Option<String> {
    (mine != Some(chosen)).then(|| chosen.to_owned())
}
