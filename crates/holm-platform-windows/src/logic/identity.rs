//! DPAPI entropy constants and Windows display-name formatting (`WindowsIdentityPlatform.cs`,
//! `FriendsService.cs:24`, `AccountService.cs:21`, `Native.cs:185-198`).

/// DPAPI optional entropy for sealing the Beam friends identity key (`FriendsService.cs:24`).
pub const FRIENDS_KEY_ENTROPY: &[u8] = b"WinNotch friends key";

/// DPAPI optional entropy for sealing the Holm account session/vault key (`AccountService.cs:21`).
pub const ACCOUNT_ENTROPY: &[u8] = b"Holm account";

/// `CRYPTPROTECT_UI_FORBIDDEN` (`0x1`): never show DPAPI UI prompts during background sealing/unsealing.
pub const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

/// Normalizes a Windows `GetUserNameExW(NameDisplay)` result with `%USERNAME%` fallback,
/// trimmed and capped at 40 characters (`Native.DisplayName`).
pub fn truncate_display_name(raw: &str, username_fallback: &str) -> String {
    let trimmed = raw.trim();
    let chosen = if trimmed.is_empty() {
        username_fallback.trim()
    } else {
        trimmed
    };
    chosen.chars().take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entropies_flags_and_display_name_truncation() {
        assert_eq!(FRIENDS_KEY_ENTROPY, b"WinNotch friends key");
        assert_eq!(ACCOUNT_ENTROPY, b"Holm account");
        assert_eq!(CRYPTPROTECT_UI_FORBIDDEN, 0x1);

        assert_eq!(truncate_display_name("  Ada Lovelace  ", "ada"), "Ada Lovelace");
        assert_eq!(truncate_display_name("   ", "ada"), "ada");
        assert_eq!(truncate_display_name("", ""), "");

        let forty_five: String = "a".repeat(45);
        let truncated = truncate_display_name(&forty_five, "fallback");
        assert_eq!(truncated.chars().count(), 40);
        assert_eq!(truncated, "a".repeat(40));

        // Unicode-safe boundary check
        let multi = "ä".repeat(42);
        let multi_trunc = truncate_display_name(&multi, "fb");
        assert_eq!(multi_trunc.chars().count(), 40);
    }
}
