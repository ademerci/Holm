//! The catalogue (widgets-and-text step 2): the text id is the English text; five languages are flat JSON files
//! copied from tag `v2.10.1` (plus the new texts, conflict 2). Lookup falls back to English, never an empty text.

use std::collections::HashMap;

/// The five translated languages, in Settings order after English.
pub const LANGS: [&str; 5] = ["de", "es", "it", "fr", "gsw"];

/// Texts of the widgets area (`holm-ui`): reader names of step 6. T3 walks this list.
pub const WIDGET_TEXTS: &[&str] = &[
    "Play",
    "Pause",
    "Previous",
    "Next",
    "Sleep timer",
    "Volume",
    "Output device",
    "Muted",
    "Animations",
    "Notes",
    "Reminders",
    "Calculator",
    "Search the web",
    "Chats",
    "Authenticator",
    "Beam: send and receive files",
    "Clipboard history",
    "Volume per app",
    "AI usage",
    "Pick a color from the screen (Esc cancels)",
    "Settings",
];

fn file(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "de" => include_str!("../../../assets/lang/de.json"),
        "es" => include_str!("../../../assets/lang/es.json"),
        "it" => include_str!("../../../assets/lang/it.json"),
        "fr" => include_str!("../../../assets/lang/fr.json"),
        "gsw" => include_str!("../../../assets/lang/gsw.json"),
        _ => return None,
    })
}

/// One language's entries; empty for English.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalogue {
    map: HashMap<String, String>,
}

impl Catalogue {
    /// Parses one flat object `{"English": "translation"}`; a byte order mark is accepted.
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        let map = serde_json::from_str(json.strip_prefix('\u{feff}').unwrap_or(json))?;
        Ok(Self { map })
    }

    /// The built-in catalogue of a language; English (empty) for `en`, an unknown code or a damaged file
    /// (failure table row 2).
    pub fn load(lang: &str) -> Self {
        file(lang)
            .and_then(|j| Self::parse(j).ok())
            .unwrap_or_default()
    }

    /// The active language's entry, else the English text.
    pub fn t<'a>(&'a self, english: &'a str) -> &'a str {
        match self.map.get(english) {
            Some(s) if !s.is_empty() => s,
            _ => english,
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.map.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

/// Hole numbers of a template, sorted: `{0}` and `{0:N0}` both count as hole 0.
pub fn holes(text: &str) -> Vec<usize> {
    let mut v: Vec<usize> = text
        .split('{')
        .skip(1)
        .filter_map(|s| {
            let end = s.find('}')?;
            let n = s[..end].split(':').next()?;
            n.parse().ok()
        })
        .collect();
    v.sort_unstable();
    v
}

/// Fills numbered holes (`{0}`, `{0:N0}`) with the values' text unchanged.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let hole = tail.find('}').and_then(|e| {
            let n: usize = tail[..e].split(':').next()?.parse().ok()?;
            Some((args.get(n)?, e))
        });
        match hole {
            Some((v, e)) => {
                out.push_str(v);
                rest = &tail[e + 1..];
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// (days long, days short, months long, months short), Sunday and January first (step 2.6).
type Dates = (
    [&'static str; 7],
    [&'static str; 7],
    [&'static str; 12],
    [&'static str; 12],
);

fn dates(lang: &str) -> Dates {
    match lang {
        "de" => (
            [
                "Sonntag",
                "Montag",
                "Dienstag",
                "Mittwoch",
                "Donnerstag",
                "Freitag",
                "Samstag",
            ],
            ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
            [
                "Januar",
                "Februar",
                "März",
                "April",
                "Mai",
                "Juni",
                "Juli",
                "August",
                "September",
                "Oktober",
                "November",
                "Dezember",
            ],
            [
                "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.",
                "Nov.", "Dez.",
            ],
        ),
        "es" => (
            [
                "domingo",
                "lunes",
                "martes",
                "miércoles",
                "jueves",
                "viernes",
                "sábado",
            ],
            ["dom", "lun", "mar", "mié", "jue", "vie", "sáb"],
            [
                "enero",
                "febrero",
                "marzo",
                "abril",
                "mayo",
                "junio",
                "julio",
                "agosto",
                "septiembre",
                "octubre",
                "noviembre",
                "diciembre",
            ],
            [
                "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
            ],
        ),
        "it" => (
            [
                "domenica",
                "lunedì",
                "martedì",
                "mercoledì",
                "giovedì",
                "venerdì",
                "sabato",
            ],
            ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
            [
                "gennaio",
                "febbraio",
                "marzo",
                "aprile",
                "maggio",
                "giugno",
                "luglio",
                "agosto",
                "settembre",
                "ottobre",
                "novembre",
                "dicembre",
            ],
            [
                "gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic",
            ],
        ),
        "fr" => (
            [
                "dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi",
            ],
            ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
            [
                "janvier",
                "février",
                "mars",
                "avril",
                "mai",
                "juin",
                "juillet",
                "août",
                "septembre",
                "octobre",
                "novembre",
                "décembre",
            ],
            [
                "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.",
                "nov.", "déc.",
            ],
        ),
        "gsw" => (
            [
                "Sunntig",
                "Määntig",
                "Ziischtig",
                "Mittwuch",
                "Dunschtig",
                "Friitig",
                "Samschtig",
            ],
            ["Su.", "Mä.", "Zi.", "Mi.", "Du.", "Fr.", "Sa."],
            [
                "Januar",
                "Februar",
                "März",
                "April",
                "Mai",
                "Juni",
                "Juli",
                "Auguscht",
                "Septämber",
                "Oktoober",
                "Novämber",
                "Dezämber",
            ],
            [
                "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
            ],
        ),
        _ => (
            [
                "Sunday",
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
            ],
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
            [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ],
            [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ],
        ),
    }
}

/// Day name, `weekday` 0 = Sunday. Out of range gives `None`.
pub fn day(lang: &str, weekday: usize, long: bool) -> Option<&'static str> {
    let d = dates(lang);
    if long { d.0 } else { d.1 }.get(weekday).copied()
}

/// Month name, `month` 1 = January. Out of range gives `None`.
pub fn month(lang: &str, month: usize, long: bool) -> Option<&'static str> {
    let d = dates(lang);
    if long { d.2 } else { d.3 }
        .get(month.checked_sub(1)?)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T3: every listed text has all five translations; every translation has the same holes as the English.
    #[test]
    fn t3_catalogue_check() {
        for lang in LANGS {
            let c = Catalogue::parse(file(lang).unwrap()).expect(lang);
            for en in WIDGET_TEXTS {
                assert!(
                    c.map.get(*en).is_some_and(|s| !s.is_empty()),
                    "{lang}: {en}"
                );
            }
            for (en, tr) in c.entries() {
                assert_eq!(holes(en), holes(tr), "{lang}: {en} -> {tr}");
            }
        }
    }

    #[test]
    fn all_five_files_have_the_same_keys() {
        let keys = |l| {
            let mut k: Vec<String> = Catalogue::load(l).map.into_keys().collect();
            k.sort();
            k
        };
        let de = keys("de");
        assert!(de.len() >= 1163);
        for l in LANGS {
            assert_eq!(keys(l), de, "{l}");
        }
    }

    #[test]
    fn lookup_falls_back_to_english() {
        let de = Catalogue::load("de");
        assert_eq!(de.t("Volume"), "Lautstärke");
        assert_eq!(de.t("not in any file"), "not in any file");
        assert_eq!(Catalogue::load("en").t("Volume"), "Volume");
        assert_eq!(Catalogue::load("xx").t("Volume"), "Volume");
        let bom = Catalogue::parse("\u{feff}{\"A\":\"B\",\"C\":\"\"}").unwrap();
        assert_eq!((bom.t("A"), bom.t("C")), ("B", "C"));
        assert!(Catalogue::parse("[1]").is_err());
    }

    #[test]
    fn holes_and_fill() {
        assert_eq!(holes("{1} of {0:N0}"), vec![0, 1]);
        assert_eq!(
            fill("{0} is taken by {1}", &["Ctrl+H", "x"]),
            "Ctrl+H is taken by x"
        );
        assert_eq!(fill("{0:N0} files", &["1'234"]), "1'234 files");
        assert_eq!(fill("{0}", &["{1}"]), "{1}");
        assert_eq!(fill("a {x} {2} {", &["v"]), "a {x} {2} {");
    }

    #[test]
    fn date_table_has_38_entries_per_language() {
        for l in ["en", "de", "es", "it", "fr", "gsw"] {
            let d = dates(l);
            assert_eq!(d.0.len() + d.1.len() + d.2.len() + d.3.len(), 38);
        }
        assert_eq!(day("gsw", 2, true), Some("Ziischtig"));
        assert_eq!(month("fr", 2, false), Some("févr."));
        assert_eq!(month("de", 0, true), None);
        assert_eq!(day("en", 7, true), None);
    }
}
