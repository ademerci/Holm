//! Localization catalogs and string formatting (`Holm.App/Localization/L10n.cs`).
//!
//! Embeds the 5 upstream JSON catalogs directly from `Holm.App/Localization/` via
//! `include_str!` (zero duplicated catalog files).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, RwLock};

const GERMAN_JSON: &str = include_str!("../../../Holm.App/Localization/German.json");
const SPANISH_JSON: &str = include_str!("../../../Holm.App/Localization/Spanish.json");
const ITALIAN_JSON: &str = include_str!("../../../Holm.App/Localization/Italian.json");
const FRENCH_JSON: &str = include_str!("../../../Holm.App/Localization/French.json");
const SWISS_GERMAN_JSON: &str = include_str!("../../../Holm.App/Localization/SwissGerman.json");

static GERMAN_MAP: LazyLock<Arc<HashMap<String, String>>> =
    LazyLock::new(|| parse_catalog(GERMAN_JSON, "German"));
static SPANISH_MAP: LazyLock<Arc<HashMap<String, String>>> =
    LazyLock::new(|| parse_catalog(SPANISH_JSON, "Spanish"));
static ITALIAN_MAP: LazyLock<Arc<HashMap<String, String>>> =
    LazyLock::new(|| parse_catalog(ITALIAN_JSON, "Italian"));
static FRENCH_MAP: LazyLock<Arc<HashMap<String, String>>> =
    LazyLock::new(|| parse_catalog(FRENCH_JSON, "French"));
static SWISS_GERMAN_MAP: LazyLock<Arc<HashMap<String, String>>> =
    LazyLock::new(|| parse_catalog(SWISS_GERMAN_JSON, "SwissGerman"));

fn parse_catalog(json: &str, name: &str) -> Arc<HashMap<String, String>> {
    let map: HashMap<String, String> =
        serde_json::from_str(json).unwrap_or_else(|e| panic!("Invalid {name} catalog JSON: {e}"));
    Arc::new(map)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageEntry {
    pub code: &'static str,
    pub label: &'static str,
    pub catalog: Option<&'static str>,
}

/// Supported UI language entries (`L10n.Languages`).
pub const LANGUAGES: &[LanguageEntry] = &[
    LanguageEntry {
        code: "system",
        label: "System default",
        catalog: None,
    },
    LanguageEntry {
        code: "en",
        label: "English",
        catalog: None,
    },
    LanguageEntry {
        code: "de",
        label: "Deutsch",
        catalog: Some("German"),
    },
    LanguageEntry {
        code: "es",
        label: "Español",
        catalog: Some("Spanish"),
    },
    LanguageEntry {
        code: "it",
        label: "Italiano",
        catalog: Some("Italian"),
    },
    LanguageEntry {
        code: "fr",
        label: "Français",
        catalog: Some("French"),
    },
    LanguageEntry {
        code: "gsw",
        label: "Schwiizerdütsch",
        catalog: Some("SwissGerman"),
    },
];

/// Argument values supported by [`L10n::format`] (`{0}`, `{0:0}`, `{0:N0}`).
#[derive(Debug, Clone, Copy)]
pub enum L10nArg<'a> {
    Str(&'a str),
    Int(i64),
    UInt(u64),
    Float(f64),
}

impl<'a> From<&'a str> for L10nArg<'a> {
    fn from(v: &'a str) -> Self {
        Self::Str(v)
    }
}

impl<'a> From<&'a String> for L10nArg<'a> {
    fn from(v: &'a String) -> Self {
        Self::Str(v.as_str())
    }
}

impl From<i32> for L10nArg<'_> {
    fn from(v: i32) -> Self {
        Self::Int(i64::from(v))
    }
}

impl From<i64> for L10nArg<'_> {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<isize> for L10nArg<'_> {
    fn from(v: isize) -> Self {
        Self::Int(v as i64)
    }
}

impl From<u32> for L10nArg<'_> {
    fn from(v: u32) -> Self {
        Self::UInt(u64::from(v))
    }
}

impl From<u64> for L10nArg<'_> {
    fn from(v: u64) -> Self {
        Self::UInt(v)
    }
}

impl From<usize> for L10nArg<'_> {
    fn from(v: usize) -> Self {
        Self::UInt(v as u64)
    }
}

impl From<f32> for L10nArg<'_> {
    fn from(v: f32) -> Self {
        Self::Float(f64::from(v))
    }
}

impl From<f64> for L10nArg<'_> {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

#[derive(Clone, Debug)]
struct ActiveState {
    code: String,
    translations: Option<Arc<HashMap<String, String>>>,
}

impl Default for ActiveState {
    fn default() -> Self {
        Self {
            code: "en".to_string(),
            translations: None,
        }
    }
}

static ACTIVE: LazyLock<RwLock<ActiveState>> =
    LazyLock::new(|| RwLock::new(ActiveState::default()));

/// Mutex for tests that mutate global `L10n` state.
pub static TEST_L10N_LOCK: Mutex<()> = Mutex::new(());

/// Isolated localization catalog instance (useful for deterministic lookups and tests).
#[derive(Clone, Debug)]
pub struct L10nCatalog {
    code: String,
    translations: Option<Arc<HashMap<String, String>>>,
}

impl L10nCatalog {
    pub fn from_language(language: Option<&str>) -> Self {
        Self::from_language_with_system(language, detect_system_locale().as_deref())
    }

    pub fn from_language_with_system(language: Option<&str>, system_locale: Option<&str>) -> Self {
        let resolved_code = resolve_language_code(language, system_locale);
        let choice = LANGUAGES
            .iter()
            .find(|e| e.code == resolved_code)
            .copied()
            .unwrap_or(LANGUAGES[1]); // "en"
        let translations = choice.catalog.map(catalog_map_by_name);
        Self {
            code: choice.code.to_string(),
            translations,
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn entry_count(&self) -> usize {
        self.translations.as_ref().map_or(0, |m| m.len())
    }

    pub fn t(&self, english: &str) -> String {
        if let Some(ref map) = self.translations
            && let Some(translated) = map.get(english)
        {
            return translated.clone();
        }
        english.to_string()
    }

    pub fn format(&self, template: &str, values: &[L10nArg<'_>]) -> String {
        let localized = self.t(template);
        interpolate(&localized, values, &self.code)
    }

    pub fn format_str(&self, template: &str, values: &[&str]) -> String {
        let args: Vec<L10nArg<'_>> = values.iter().copied().map(L10nArg::Str).collect();
        self.format(template, &args)
    }
}

/// Process-wide localization API matching `Holm.App/Localization/L10n.cs`.
pub struct L10n;

impl L10n {
    pub const LANGUAGES: &'static [LanguageEntry] = LANGUAGES;

    pub fn initialize(language: Option<&str>) {
        let cat = L10nCatalog::from_language(language);
        let mut guard = ACTIVE.write().unwrap_or_else(|e| e.into_inner());
        guard.code = cat.code;
        guard.translations = cat.translations;
    }

    pub fn initialize_with_system(language: Option<&str>, system_locale: Option<&str>) {
        let cat = L10nCatalog::from_language_with_system(language, system_locale);
        let mut guard = ACTIVE.write().unwrap_or_else(|e| e.into_inner());
        guard.code = cat.code;
        guard.translations = cat.translations;
    }

    pub fn current_code() -> String {
        ACTIVE
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .code
            .clone()
    }

    pub fn t(english: &str) -> String {
        let guard = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ref map) = guard.translations
            && let Some(translated) = map.get(english)
        {
            return translated.clone();
        }
        english.to_string()
    }

    pub fn format(template: &str, values: &[L10nArg<'_>]) -> String {
        let guard = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
        let localized = guard
            .translations
            .as_ref()
            .and_then(|m| m.get(template))
            .map(String::as_str)
            .unwrap_or(template);
        interpolate(localized, values, &guard.code)
    }

    pub fn format_str(template: &str, values: &[&str]) -> String {
        let args: Vec<L10nArg<'_>> = values.iter().copied().map(L10nArg::Str).collect();
        Self::format(template, &args)
    }
}

fn catalog_map_by_name(name: &str) -> Arc<HashMap<String, String>> {
    match name {
        "German" => Arc::clone(&GERMAN_MAP),
        "Spanish" => Arc::clone(&SPANISH_MAP),
        "Italian" => Arc::clone(&ITALIAN_MAP),
        "French" => Arc::clone(&FRENCH_MAP),
        "SwissGerman" => Arc::clone(&SWISS_GERMAN_MAP),
        _ => panic!("Missing language catalog: {name}"),
    }
}

/// Windows: the display language, as C#'s `CultureInfo.CurrentUICulture` (LANG is often set
/// by Git Bash/MSYS and must not win). Elsewhere: the POSIX locale variables.
#[cfg(windows)]
fn detect_system_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut count = 0u32;
    let mut len = 0u32;
    // SAFETY: a null buffer asks only for the needed length.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) } == 0
        || len == 0
    {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds `len` u16s as the first call asked for.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    first_multi_sz(&buf)
}

#[cfg(not(windows))]
fn detect_system_locale() -> Option<String> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && trimmed != "C" && trimmed != "POSIX" && !trimmed.starts_with("C.") {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// The first name of a double-NUL-terminated UTF-16 list (e.g. "de-CH\0en-US\0\0").
#[cfg_attr(not(windows), allow(dead_code))]
fn first_multi_sz(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16(&buf[..end])
        .ok()
        .filter(|s| !s.trim().is_empty())
}

fn resolve_language_code(language: Option<&str>, system_locale: Option<&str>) -> String {
    let raw = match language.map(str::trim) {
        None | Some("") | Some("system") => system_locale.unwrap_or("en"),
        Some(code) => code,
    };
    let base = raw
        .split(['.', '@'])
        .next()
        .unwrap_or(raw)
        .split(['_', '-'])
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase();
    if LANGUAGES.iter().any(|e| e.code == base && e.code != "system") {
        base
    } else {
        "en".to_string()
    }
}

fn group_separator(code: &str) -> &'static str {
    match code {
        "de" | "es" | "it" => ".",
        "fr" => "\u{202F}",
        "gsw" => "’",
        _ => ",",
    }
}

fn format_grouped_signed(negative: bool, digits: &str, sep: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 2);
    if negative {
        out.push('-');
    }
    let len = digits.len();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(ch);
    }
    out
}

fn format_arg(arg: L10nArg<'_>, spec: &str, lang_code: &str) -> String {
    match spec {
        "0" => match arg {
            L10nArg::Str(s) => s.to_string(),
            L10nArg::Int(v) => v.to_string(),
            L10nArg::UInt(v) => v.to_string(),
            L10nArg::Float(v) => {
                if !v.is_finite() {
                    return v.to_string();
                }
                let rounded = v.round();
                let normalized = if rounded == 0.0 { 0.0 } else { rounded };
                format!("{normalized:.0}")
            }
        },
        "N0" | "n0" => {
            let sep = group_separator(lang_code);
            match arg {
                L10nArg::Str(s) => s.to_string(),
                L10nArg::Int(v) => {
                    let abs = v.unsigned_abs().to_string();
                    format_grouped_signed(v < 0, &abs, sep)
                }
                L10nArg::UInt(v) => format_grouped_signed(false, &v.to_string(), sep),
                L10nArg::Float(v) => {
                    if !v.is_finite() {
                        return v.to_string();
                    }
                    let rounded = v.round();
                    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
                    let negative = normalized.is_sign_negative() && normalized != 0.0;
                    let digits = format!("{:.0}", normalized.abs());
                    format_grouped_signed(negative, &digits, sep)
                }
            }
        }
        _ => match arg {
            L10nArg::Str(s) => s.to_string(),
            L10nArg::Int(v) => v.to_string(),
            L10nArg::UInt(v) => v.to_string(),
            L10nArg::Float(v) => {
                if v.is_finite() && (v.fract()).abs() < f64::EPSILON {
                    let normalized = if v == 0.0 { 0.0 } else { v };
                    format!("{normalized:.0}")
                } else {
                    v.to_string()
                }
            }
        },
    }
}

fn interpolate(template: &str, values: &[L10nArg<'_>], lang_code: &str) -> String {
    let bytes = template.as_bytes();
    let mut out = String::with_capacity(template.len() + 16);
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'{' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                out.push('{');
                i += 2;
                continue;
            }
            if let Some(rel_end) = template[i + 1..].find('}') {
                let inner = &template[i + 1..i + 1 + rel_end];
                let (idx_str, spec) = match inner.split_once(':') {
                    Some((idx, sp)) => (idx, sp),
                    None => (inner, ""),
                };
                if !idx_str.is_empty()
                    && idx_str.bytes().all(|b| b.is_ascii_digit())
                    && let Ok(idx) = idx_str.parse::<usize>()
                    && let Some(&arg) = values.get(idx)
                {
                    out.push_str(&format_arg(arg, spec, lang_code));
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
            out.push('{');
            i += 1;
        } else if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            out.push('}');
            i += 2;
        } else {
            let ch = template[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_language_catalogs_load_and_resolve_keys() {
        let cases = [
            ("fr", "AI usage", "Utilisation de l’IA"),
            ("de", "AI usage", "KI-Nutzung"),
            ("it", "AI usage", "Uso dell’IA"),
            ("es", "AI usage", "Uso de IA"),
            ("gsw", "AI usage", "KI-Nutzig"),
        ];
        for (code, key, expected) in cases {
            let cat = L10nCatalog::from_language(Some(code));
            assert_eq!(cat.code(), code);
            assert_eq!(
                cat.entry_count(),
                1163,
                "catalog {code} entry count mismatch"
            );
            assert_eq!(cat.t(key), expected, "key lookup failed for {code}");
            assert_eq!(
                cat.t("Unregistered English key fallback"),
                "Unregistered English key fallback"
            );
        }
    }

    #[test]
    fn english_and_system_locale_fallback_cleanly() {
        let en = L10nCatalog::from_language(Some("en"));
        assert_eq!(en.code(), "en");
        assert_eq!(en.entry_count(), 0);
        assert_eq!(en.t("AI usage"), "AI usage");

        let sys_fr = L10nCatalog::from_language_with_system(Some("system"), Some("fr_FR.UTF-8"));
        assert_eq!(sys_fr.code(), "fr");
        assert_eq!(sys_fr.t("AI usage"), "Utilisation de l’IA");

        let sys_gsw = L10nCatalog::from_language_with_system(None, Some("gsw_CH.UTF-8"));
        assert_eq!(sys_gsw.code(), "gsw");
        assert_eq!(sys_gsw.t("AI usage"), "KI-Nutzig");

        // Windows reports BCP-47 names such as "de-CH" and "gsw-CH".
        let wide: Vec<u16> = "gsw-CH\0de-CH\0\0".encode_utf16().collect();
        let first = first_multi_sz(&wide);
        assert_eq!(first.as_deref(), Some("gsw-CH"));
        assert_eq!(L10nCatalog::from_language_with_system(None, first.as_deref()).code(), "gsw");
        assert_eq!(L10nCatalog::from_language_with_system(None, Some("de-CH")).code(), "de");
        assert_eq!(first_multi_sz(&[0, 0]), None);

        let sys_unknown = L10nCatalog::from_language_with_system(Some("system"), Some("ja_JP.UTF-8"));
        assert_eq!(sys_unknown.code(), "en");
        assert_eq!(sys_unknown.t("AI usage"), "AI usage");
    }

    #[test]
    fn format_interpolates_positional_and_numeric_placeholders() {
        let fr = L10nCatalog::from_language(Some("fr"));
        assert_eq!(
            fr.format("{0} of {1} unlocked", &[3.into(), 10.into()]),
            "3 sur 10 débloqués"
        );
        assert_eq!(fr.format("{0:0}% used", &[82.6.into()]), "83 % utilisés");
        assert_eq!(
            fr.format("{0:N0} tokens · 24 h", &[4800.into()]),
            "4\u{202F}800 jetons · 24 h"
        );

        let de = L10nCatalog::from_language(Some("de"));
        assert_eq!(
            de.format("{0:N0} tokens · 24 h", &[102200.into()]),
            "102.200 Tokens · 24 Std."
        );

        let gsw = L10nCatalog::from_language(Some("gsw"));
        assert_eq!(
            gsw.format("{0:N0} tokens · 24 h", &[4800.into()]),
            "4’800 Tokens · 24 Stund"
        );

        let en = L10nCatalog::from_language(Some("en"));
        assert_eq!(
            en.format("Hello {{0}} -> {0} / {1}", &["world".into(), 2.into()]),
            "Hello {0} -> world / 2"
        );
        // Out-of-bounds index never panics
        assert_eq!(en.format("Missing {9}", &["x".into()]), "Missing {9}");
    }

    #[test]
    fn global_l10n_initialize_t_and_format() {
        let _guard = TEST_L10N_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        L10n::initialize(Some("de"));
        assert_eq!(L10n::current_code(), "de");
        assert_eq!(L10n::t("Cancel"), "Abbrechen");
        assert_eq!(
            L10n::format("{0} of {1} unlocked", &[1.into(), 5.into()]),
            "1 von 5 entsperrt"
        );

        L10n::initialize(Some("en"));
        assert_eq!(L10n::current_code(), "en");
        assert_eq!(L10n::t("Cancel"), "Cancel");
    }
}
