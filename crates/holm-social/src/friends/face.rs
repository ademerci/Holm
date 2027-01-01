//! F3, F5, B3/G4: default face, profile hash and the shortened key.

use holm_base::base64::encode_url;
use holm_base::text::clusters;
use holm_wire::sha256;

/// F5: the six colours, in the order of the picker (F1).
pub const COLOURS: [&str; 6] = [
    "#FF7A59", "#34C759", "#5E5CE6", "#FF2D55", "#32ADE6", "#FF9F0A",
];

/// F5 `default_face(name, chosen colour)`: initials and colour (the chosen one, else the name colour).
pub fn default_face(name: &str, chosen: Option<&str>) -> (String, String) {
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = |w: &str| clusters(w).next().unwrap_or("").to_uppercase();
    let initials = match words.as_slice() {
        [] => "?".to_string(),
        [one] => first(one),
        [a, .., b] => first(a) + &first(b),
    };
    let mut h: i32 = 0;
    for u in name.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(u));
    }
    let colour = chosen.map_or_else(
        || COLOURS[((h & i32::MAX) % 6) as usize].to_string(),
        str::to_string,
    );
    (initials, colour)
}

/// F3: the first 22 characters of base64url(SHA-256(name LF status LF colour LF picture bytes)).
pub fn profile_hash(name: &str, status: &str, colour: &str, picture: &[u8]) -> String {
    let text = format!("{name}\n{status}\n{colour}\n");
    let mut out = encode_url(&sha256(&[text.as_bytes(), picture]));
    out.truncate(22);
    out
}

/// G4, B3: the first 4 bytes of SHA-256 of the key as 8 hex digits, never characters of the key.
pub fn short_key(key: &str) -> String {
    sha256(&[key.as_bytes()])[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
