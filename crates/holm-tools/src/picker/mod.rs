//! The colour picker's result (`tools.md` F4, TLA-021, HUB-023). The magnifier and pixel reads are in `holm-view`.

/// `#RRGGBB` in capital hex.
pub fn hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// The picker's start delay, ms (F1).
pub const DELAY: i64 = 250;

#[cfg(test)]
mod tests {
    #[test]
    fn hex_codes() {
        assert_eq!(super::hex(10, 132, 255), "#0A84FF");
        assert_eq!(super::hex(0, 0, 0), "#000000");
        assert_eq!(super::hex(255, 255, 255), "#FFFFFF");
    }
}
