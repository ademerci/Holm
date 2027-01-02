//! `HubView` built from the area's state, the achievements card, page titles.

use super::start::{SECTIONS, TOOLS};
use super::{PageKey, SettingName, State, Win};
use holm_tools::achievements::{self as ach, TABLE};
use holm_view::hub::{
    AchievementsView, ChipView, ChoiceRow, HubView, LanguageRow, LockView, RowView, SectionView,
    StartView, TileView, badge,
};
use holm_view::rows::{ROWS, is_draft_page};

/// The footer with *Reset to defaults* and *Apply*: the seven draft pages and Profile (S5.3).
pub fn has_footer(p: PageKey) -> bool {
    is_draft_page(p) || p == PageKey::Profile
}

/// The titles of the navigation tree (`features/hub.md`).
pub fn title(p: PageKey) -> &'static str {
    use PageKey::*;
    match p {
        Activity => "Active now",
        Chat => "Chat",
        Achievements => "Achievements",
        Add => "Add a friend",
        Totp => "Authenticator",
        Network => "Wi-Fi",
        Color => "Color picker",
        Profile => "Profile",
        Language => "Language",
        General => "General",
        Winter => "Winter",
        Popouts => "Pop-outs",
        Privacy => "Calls and privacy",
        Beam => "Beam",
        Friends => "Friends",
        Weather => "Weather",
        Start => "Start page",
        Design => "Design",
        Lock => "Settings lock",
        Updates => "Updates",
    }
}

/// S6.7 and `widgets-and-text.md` 3: tag and label.
pub const LANGUAGES: [(&str, &str); 7] = [
    ("system", "System default"),
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("fr", "Français"),
    ("gsw", "Schwiizerdütsch"),
];

/// OVL-034's section names.
pub fn section_title(name: &str) -> &'static str {
    match name {
        "tools" => "Tool bar",
        "main" => "Player and clock",
        "today" => "Reminder and note",
        "live" => "Activity",
        "shelf" => "Shelf",
        _ => "Battery and volume",
    }
}

/// The achievements card of S8.5.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub count: usize,
    pub first: &'static str,
}

impl Card {
    pub fn of(pending: &[&'static str]) -> Card {
        Card {
            count: pending.len(),
            first: pending[0],
        }
    }
    fn def(&self) -> &'static ach::Def {
        ach::def(self.first).expect("a table id")
    }
    /// The symbol of the first achievement in its colour.
    pub fn look(&self) -> (u32, u32) {
        (self.def().icon, self.def().colour)
    }
    pub fn heading(&self) -> String {
        if self.count == 1 {
            "Achievement unlocked".into()
        } else {
            format!("{} achievements unlocked", self.count)
        }
    }
    pub fn body(&self) -> String {
        format!("{} · {}", self.def().title, self.def().description)
    }
    /// The 5 s line when another card has the slot: the heading and only the first title.
    pub fn line(&self) -> String {
        format!("{} {}", self.heading(), self.def().title)
    }
    pub const AUTO_HIDE_MS: u64 = 8_000;
    pub const LINE_MS: u64 = 5_000;
    pub const BUTTONS: [&'static str; 2] = ["Show", "OK"];
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "2 Jan 2027": day, short month, year, in local time.
pub fn date(unix_s: i64, offset_min: i32) -> String {
    let u = ach::Use::at(unix_s.saturating_mul(1000), offset_min);
    let t = holm_base::time::day_text(u.day);
    let (y, m, d) = (
        &t[..t.len() - 6],
        &t[t.len() - 5..t.len() - 3],
        &t[t.len() - 2..],
    );
    let m: usize = m.parse().unwrap_or(1);
    format!("{} {} {}", d.trim_start_matches('0'), MONTHS[m - 1], y)
}

impl State {
    fn row_view(&self, n: SettingName) -> Option<RowView> {
        let r = holm_view::rows::row(n)?;
        if self.row_hidden(n) {
            return None;
        }
        let combo = if self.settings.hotkey.is_empty() {
            "Ctrl+H"
        } else {
            &self.settings.hotkey
        };
        Some(RowView {
            name: n,
            title: r.title.into(),
            help: r.help.replace("{0}", combo),
            icon: r.icon,
            real: self.real(n),
            default: r.default,
            needs_click: self.needs_click.contains(&n),
            disabled: (n == SettingName::SkyColors && self.look.is_some_and(|l| !l.0))
                .then_some("Sky colours need a design with cover colours."),
            // S5.7: `Jelly` shows while typed (`JellyShown`) or on.
            hidden: n == SettingName::Jelly && !self.jelly_shown && !self.real(n),
        })
    }

    pub fn view(&self) -> HubView {
        let brand = match &self.island {
            Some(i) => format!("{} • {}", self.version, i),
            None => self.version.clone(),
        };
        let back_hint = match self.history.last() {
            Some(p) => format!("Back to {} (Alt+Left)", title(*p)),
            None => "Close (Esc)".into(),
        };
        HubView {
            locked: self.win == Win::Locked,
            maximized: self.maximized,
            brand,
            chat_badge: badge(self.chat_unread),
            add_badge: badge(self.requests),
            page: self.page,
            can_go_back: !self.history.is_empty(),
            back_hint,
            rows: ROWS.iter().filter_map(|r| self.row_view(r.name)).collect(),
            apply_error: self.apply_error.clone(),
            keys_line: self.keys_held.map(|n| {
                format!("Holm got {n} of the 7 keys. The others are held by another program.")
            }),
            restart_line: self
                .restart_line
                .then_some("Holm couldn't restart. Quit it and start it again."),
            beam_name_line: self
                .settings
                .profile_name
                .trim()
                .is_empty()
                .then_some("Set a name in your profile so others can recognise this computer."),
            lock: LockView {
                message: self.lock.message.clone(),
                busy: self.lock.busy(),
                status_on: self.lock_on(),
                damaged: (self.lock_on() && self.settings.lock_damaged)
                    .then_some("The stored password is damaged. See the Settings lock page."),
                taken: self.lock.taken,
            },
            achievements: self.achievements_view(),
            ask_replace: self.replace_name.clone(),
            own_card: self.own_card.clone(),
            updates_title: format!("Holm {}", self.version),
            start: self.start_view(),
            languages: self.languages(),
            data_lines: self
                .data_lines
                .iter()
                .filter(|(p, _)| *p == self.page)
                .flat_map(|(_, l)| l.iter().cloned())
                .collect(),
            settings_question: self
                .settings_question
                .iter()
                .map(|(m, f, u)| ChoiceRow {
                    member: m.clone(),
                    label: ROWS
                        .iter()
                        .find(|r| r.member == m.as_str())
                        .map_or_else(|| m.clone(), |r| r.title.to_string()),
                    in_file: f.clone(),
                    in_holm: u.clone(),
                })
                .collect(),
            store_offer: self.store_offer,
            disabled: self.shortcut_open,
        }
    }

    /// S6.7: the seven entries, the saved tag ticked.
    fn languages(&self) -> Vec<LanguageRow> {
        let tag = if self.settings.language.is_empty() {
            "system"
        } else {
            self.settings.language.as_str()
        };
        LANGUAGES
            .iter()
            .map(|&(t, label)| LanguageRow {
                tag: t,
                label,
                ticked: t == tag,
            })
            .collect()
    }

    /// S6.6: the normalised layout with the section and chip states.
    fn start_view(&self) -> StartView {
        let l = self.layout();
        let on = |m: &str| {
            self.settings.bools.get(m).copied().unwrap_or_else(|| {
                ROWS.iter()
                    .find(|r| r.member == m)
                    .is_none_or(|r| r.default)
            })
        };
        StartView {
            sections: l
                .section_order()
                .iter()
                .filter_map(|n| SECTIONS.iter().find(|s| *s == n))
                .map(|&name| {
                    let hidden = l.hidden.iter().any(|h| h == name);
                    let title = section_title(name);
                    SectionView {
                        name,
                        title: if hidden { format!("{title} (hidden)") } else { title.into() },
                        hidden,
                        mirrored: l.swapped.iter().any(|h| h == name),
                        can_hide: matches!(name, "tools" | "today" | "status"),
                        can_mirror: matches!(name, "main" | "today" | "status"),
                    }
                })
                .collect(),
            tools: l
                .tool_order()
                .iter()
                .filter_map(|n| TOOLS.iter().find(|s| *s == n))
                .map(|&name| {
                    let off = super::start::feature(name).is_some_and(|m| !on(m));
                    ChipView {
                        name,
                        hidden: l.hidden_tools.iter().any(|h| h == name),
                        off,
                        hint: match name {
                            "clipboard" if off => Some(
                                "Enable clipboard recording in Settings › Calls and privacy to use this tool.",
                            ),
                            "ai" if off => Some("Turn on AI usage below to use this tool."),
                            _ => None,
                        },
                    }
                })
                .collect(),
            can_reset: !l.is_usual(),
        }
    }

    fn achievements_view(&self) -> AchievementsView {
        let empty = ach::Trophies::default();
        let t = self.trophies.as_ref().unwrap_or(&empty);
        let count = t.count() as u32;
        let share = self
            .settings
            .bools
            .get("ShareActivity")
            .copied()
            .unwrap_or(true);
        AchievementsView {
            header: format!("{count} of {} unlocked", TABLE.len()),
            count,
            line: if count as usize == TABLE.len() {
                Some("You have them all.")
            } else if share {
                Some("Your friends see how many you have.")
            } else {
                None
            },
            tiles: ach::tiles(t)
                .into_iter()
                .map(|x| TileView {
                    title: x.def.title,
                    description: x.def.description,
                    colour: x.def.colour,
                    icon: x.def.icon,
                    line: match x.unlocked_at {
                        Some(at) => format!("Unlocked {}", date(at, self.offset_min)),
                        None => format!("{}/{}", x.value, x.def.goal),
                    },
                    unlocked: x.unlocked_at.is_some(),
                    progress: if x.unlocked_at.is_some() {
                        1000
                    } else {
                        (x.value.min(x.def.goal) * 1000 / x.def.goal) as u16
                    },
                })
                .collect(),
            failed: self.trophies_failed,
        }
    }
}
