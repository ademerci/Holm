//! Drawing the Holm window (`hub.md` S2.2, S3, S5.1, S8.6) from a `HubView`: frame, sidebar, switch rows and the
//! Achievements tiles. Text is a stand-in bar as in `paint.rs` (no glyph drawing yet, `docs/findings-pkg-3-7.md`).

use crate::paint::{Canvas, Palette};
use crate::widgets::rgb;
use holm_view::design::{Argb, Colours, alpha, with_alpha};
use holm_view::hub::{HubView, StartPage};
use vello_cpu::Pixmap;
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Rect, RoundedRect, Shape};

/// S2.2 and the Limits: window, sidebar, round buttons, tile width, row heights.
pub const WINDOW: (f64, f64) = (980.0, 740.0);
pub const SIDEBAR: f64 = 232.0;
pub const ROUND_BUTTON: f64 = 30.0;
pub const TILE_W: f64 = 203.0;
pub const ROW_H: f64 = 40.0;
pub const ROW_HELP_H: f64 = 56.0;
/// S6.6: the Start page's preview width.
pub const PREVIEW_W: f64 = 236.0;
const SECTION_ROW_H: f64 = 36.0;

/// A colour at `pct` percent of its alpha (S6.6 dimming).
fn fade(c: Argb, pct: u8) -> Argb {
    with_alpha(c, (u32::from(alpha(c)) * u32::from(pct) / 100) as u8)
}

fn colour(c: Argb) -> AlphaColor<Srgb> {
    let v = rgb(c);
    AlphaColor::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, alpha(c))
}

/// An opaque `Argb` from the view's `0xRRGGBB` colour of a tile.
fn opaque(rgb: u32) -> Argb {
    holm_view::design::fixed::BLACK | rgb
}

impl Canvas {
    fn hub_fill(&mut self, s: &impl Shape, c: Argb) {
        self.ctx.set_paint(colour(c));
        self.ctx.fill_path(&s.to_path(0.05));
    }

    /// A text stand-in: a bar as wide as the text would be at ~6.5 px a character.
    fn text_bar(&mut self, x: f64, y: f64, text: &str, c: Argb) {
        let w = (text.chars().count() as f64 * 6.5).min(600.0);
        self.hub_fill(&RoundedRect::new(x, y, x + w, y + 8.0, 2.0), c);
    }

    fn frame(&mut self, v: &HubView, c: &Colours) {
        let (w, h) = WINDOW;
        self.hub_fill(&RoundedRect::new(0.0, 0.0, w, h, 12.0), c.panel_opaque);
        self.hub_fill(&Rect::new(0.0, 0.0, SIDEBAR, h), c.sidebar);
        self.text_bar(20.0, 22.0, "Holm", c.ink);
        self.text_bar(20.0, 38.0, &v.brand, c.dim);
        // Own card, then the three groups of the navigation tree.
        self.hub_fill(
            &RoundedRect::new(12.0, 60.0, SIDEBAR - 12.0, 112.0, 10.0),
            c.card,
        );
        let mut y = 130.0;
        for (group, entries) in [("FRIENDS", 4), ("TOOLS", 3), ("SETTINGS", 13)] {
            self.text_bar(20.0, y, group, c.faint);
            y += 18.0;
            for _ in 0..entries {
                self.hub_fill(&RoundedRect::new(20.0, y + 6.0, 90.0, y + 14.0, 2.0), c.dim);
                y += 24.0;
            }
            y += 8.0;
        }
        for (i, _) in ["maximize", "close"].iter().enumerate() {
            let x = w - 16.0 - ROUND_BUTTON - i as f64 * (ROUND_BUTTON + 8.0);
            self.hub_fill(
                &vello_cpu::kurbo::Circle::new((x + 15.0, 31.0), ROUND_BUTTON / 2.0),
                c.card,
            );
        }
    }

    /// The window on a switch page: every row of `page` with its switch (S5.1).
    pub fn hub_switch_page(
        &mut self,
        v: &HubView,
        c: &Colours,
        p: &Palette,
        drafts: &dyn Fn(usize) -> Option<bool>,
    ) {
        self.frame(v, c);
        let x = SIDEBAR + 24.0;
        self.text_bar(x, 24.0, "General", c.ink);
        let mut y = 64.0;
        for (i, r) in v
            .rows
            .iter()
            .filter(|r| holm_view::rows::row(r.name).is_some_and(|d| d.page == v.page) && !r.hidden)
            .enumerate()
        {
            let h = if r.help.is_empty() { ROW_H } else { ROW_HELP_H };
            self.hub_fill(
                &RoundedRect::new(x, y, WINDOW.0 - 24.0, y + h - 4.0, 8.0),
                c.card,
            );
            self.text_bar(x + 14.0, y + 10.0, &r.title, c.ink);
            if !r.help.is_empty() {
                self.text_bar(x + 14.0, y + 28.0, &r.help, c.dim);
            }
            let on = drafts(i).unwrap_or(r.real);
            self.classic_switch(
                WINDOW.0 - 24.0 - 54.0,
                y + (h - 4.0 - 24.0) / 2.0,
                if on { 1.0 } else { 0.0 },
                p,
            );
            y += h;
        }
        // Footer with *Reset to defaults* and *Apply* (S5.3).
        self.hub_fill(
            &RoundedRect::new(
                WINDOW.0 - 24.0 - 90.0,
                WINDOW.1 - 52.0,
                WINDOW.0 - 24.0,
                WINDOW.1 - 20.0,
                8.0,
            ),
            c.accent,
        );
        self.hub_fill(
            &RoundedRect::new(
                WINDOW.0 - 24.0 - 240.0,
                WINDOW.1 - 52.0,
                WINDOW.0 - 124.0,
                WINDOW.1 - 20.0,
                8.0,
            ),
            c.card,
        );
    }

    /// The Achievements page (S8.6): header with a bar, then 203 px tiles, wrapping.
    pub fn hub_achievements(&mut self, v: &HubView, c: &Colours) {
        self.frame(v, c);
        let a = &v.achievements;
        let x0 = SIDEBAR + 24.0;
        self.text_bar(x0, 24.0, &a.header, c.ink);
        let bar = WINDOW.0 - 24.0 - x0;
        self.hub_fill(&RoundedRect::new(x0, 44.0, x0 + bar, 50.0, 3.0), c.card);
        self.hub_fill(
            &RoundedRect::new(x0, 44.0, x0 + bar * f64::from(a.count) / 22.0, 50.0, 3.0),
            c.accent,
        );
        if let Some(line) = a.line {
            self.text_bar(x0, 60.0, line, c.dim);
        }
        let per_row = ((bar + 10.0) / (TILE_W + 10.0)).floor().max(1.0) as usize;
        for (i, t) in a.tiles.iter().enumerate() {
            let (col, row) = ((i % per_row) as f64, (i / per_row) as f64);
            let (x, y) = (x0 + col * (TILE_W + 10.0), 84.0 + row * 110.0);
            let tint = opaque(t.colour);
            self.hub_fill(&RoundedRect::new(x, y, x + TILE_W, y + 100.0, 12.0), c.card);
            let icon = if t.unlocked { tint } else { c.faint };
            self.hub_fill(
                &RoundedRect::new(x + 12.0, y + 12.0, x + 44.0, y + 44.0, 10.0),
                icon,
            );
            self.text_bar(x + 54.0, y + 16.0, t.title, c.ink);
            self.text_bar(
                x + 54.0,
                y + 32.0,
                &t.description.chars().take(22).collect::<String>(),
                c.dim,
            );
            self.hub_fill(
                &RoundedRect::new(x + 12.0, y + 60.0, x + TILE_W - 12.0, y + 64.0, 2.0),
                c.line,
            );
            let w = (TILE_W - 24.0) * f64::from(t.progress) / 1000.0;
            self.hub_fill(
                &RoundedRect::new(x + 12.0, y + 60.0, x + 12.0 + w, y + 64.0, 2.0),
                tint,
            );
            self.text_bar(x + 12.0, y + 76.0, &t.line, c.dim);
        }
    }
}

impl Canvas {
    /// The Start page (S6.6): the section list with eye and mirror, the tool chips, the chosen chip's check box and
    /// hint, and the 236 px preview with the pointed-at section framed in the accent colour.
    pub fn hub_start(&mut self, v: &HubView, c: &Colours, p: &Palette, ui: &StartPage) {
        self.frame(v, c);
        let x = SIDEBAR + 24.0;
        let list_r = WINDOW.0 - 24.0 - PREVIEW_W - 24.0;
        self.text_bar(x, 24.0, "Start page", c.ink);
        self.text_bar(x, 64.0, "Sections, top to bottom", c.dim);
        let mut y = 84.0;
        for s in &v.start.sections {
            let a = s.alpha(ui.dragging && ui.framed == Some(s.name));
            self.hub_fill(
                &RoundedRect::new(x, y, list_r, y + SECTION_ROW_H - 4.0, 8.0),
                fade(c.card, a),
            );
            self.text_bar(x + 14.0, y + 12.0, &s.title, fade(c.ink, a));
            // Arrows, then eye and mirror where the section allows them.
            for (i, shown) in [true, true, s.can_hide, s.can_mirror].iter().enumerate() {
                if *shown {
                    let bx = list_r - 28.0 - i as f64 * 28.0;
                    self.hub_fill(
                        &RoundedRect::new(bx, y + 6.0, bx + 20.0, y + 26.0, 4.0),
                        fade(c.dim, a),
                    );
                }
            }
            y += SECTION_ROW_H;
        }
        y += 12.0;
        self.text_bar(x, y, "Tool bar, left to right", c.dim);
        y += 20.0;
        let mut cx = x;
        for t in &v.start.tools {
            let a = t.alpha(false);
            let fill = if ui.chosen == Some(t.name) {
                c.accent
            } else {
                c.card
            };
            self.hub_fill(
                &RoundedRect::new(cx, y, cx + 32.0, y + 32.0, 16.0),
                fade(fill, a),
            );
            cx += 38.0;
            if cx + 32.0 > list_r {
                cx = x;
                y += 38.0;
            }
        }
        y += 48.0;
        if let Some((text, ticked, enabled, hint)) = ui.check_box(&v.start) {
            let a = if enabled { 100 } else { 40 };
            let bx = if ticked {
                fade(c.accent, a)
            } else {
                fade(c.card, a)
            };
            self.hub_fill(&RoundedRect::new(x, y, x + 18.0, y + 18.0, 4.0), bx);
            self.text_bar(x + 26.0, y + 5.0, &text, fade(c.ink, a));
            if let Some(h) = hint {
                self.text_bar(x + 26.0, y + 24.0, h, c.dim);
            }
            y += 44.0;
        }
        // The five check boxes of the Start page (S6.6) with their help.
        for r in v.rows.iter().filter(|r| {
            holm_view::rows::row(r.name).is_some_and(|d| d.page == holm_view::PageKey::Start)
        }) {
            self.classic_switch(x, y, if r.real { 1.0 } else { 0.0 }, p);
            self.text_bar(x + 60.0, y + 8.0, &r.title, c.ink);
            y += 32.0;
        }
        // Preview: the open notch's layout, one band per shown section.
        let px = WINDOW.0 - 24.0 - PREVIEW_W;
        self.text_bar(px, 64.0, "Preview", c.dim);
        let mut py = 84.0;
        let shown: Vec<_> = v.start.sections.iter().filter(|s| !s.hidden).collect();
        let top = py;
        self.hub_fill(
            &RoundedRect::new(
                px,
                top,
                px + PREVIEW_W,
                top + 16.0 + 40.0 * shown.len() as f64,
                18.0,
            ),
            holm_view::design::fixed::BLACK,
        );
        py += 8.0;
        for s in shown {
            if ui.framed == Some(s.name) {
                self.hub_fill(
                    &RoundedRect::new(px + 4.0, py - 2.0, px + PREVIEW_W - 4.0, py + 38.0, 8.0),
                    c.accent,
                );
                self.hub_fill(
                    &RoundedRect::new(px + 6.0, py, px + PREVIEW_W - 6.0, py + 36.0, 7.0),
                    holm_view::design::fixed::BLACK,
                );
            }
            let (l, r) = if s.mirrored {
                (px + PREVIEW_W - 90.0, px + PREVIEW_W - 14.0)
            } else {
                (px + 14.0, px + 90.0)
            };
            self.hub_fill(&RoundedRect::new(l, py + 12.0, r, py + 24.0, 3.0), c.faint);
            py += 40.0;
        }
        self.text_bar(
            px,
            py + 16.0,
            "Preview without music. Empty sections stay hidden.",
            c.faint,
        );
        if v.start.can_reset {
            self.hub_fill(
                &RoundedRect::new(px, WINDOW.1 - 52.0, px + 140.0, WINDOW.1 - 20.0, 8.0),
                c.card,
            );
        }
    }

    /// The Language page (S6.7): the seven entries with a tick, and the restart banner.
    pub fn hub_language(&mut self, v: &HubView, c: &Colours, banner: bool) {
        self.frame(v, c);
        let x = SIDEBAR + 24.0;
        self.text_bar(x, 24.0, "Language", c.ink);
        let mut y = 64.0;
        if banner {
            self.hub_fill(
                &RoundedRect::new(x, y, WINDOW.0 - 24.0, y + 44.0, 8.0),
                with_alpha(c.accent, 0x40),
            );
            self.text_bar(
                x + 14.0,
                y + 18.0,
                "Restart Holm to apply your changes.",
                c.ink,
            );
            self.hub_fill(
                &RoundedRect::new(WINDOW.0 - 140.0, y + 8.0, WINDOW.0 - 34.0, y + 36.0, 8.0),
                c.accent,
            );
            y += 56.0;
        }
        for l in &v.languages {
            self.hub_fill(
                &RoundedRect::new(x, y, WINDOW.0 - 24.0, y + ROW_H - 4.0, 8.0),
                c.card,
            );
            self.text_bar(x + 14.0, y + 14.0, l.label, c.ink);
            if l.ticked {
                self.hub_fill(
                    &RoundedRect::new(WINDOW.0 - 60.0, y + 10.0, WINDOW.0 - 44.0, y + 26.0, 3.0),
                    c.accent,
                );
            }
            y += ROW_H;
        }
    }

    /// The Updates page shell (S6.8): "Holm {version}" and the check box; status and buttons are `update.md`'s view.
    pub fn hub_updates(&mut self, v: &HubView, c: &Colours, p: &Palette) {
        self.frame(v, c);
        let x = SIDEBAR + 24.0;
        self.text_bar(x, 24.0, "Updates", c.ink);
        self.text_bar(x, 70.0, &v.updates_title, c.ink);
        if let Some(r) = v
            .rows
            .iter()
            .find(|r| r.name == holm_view::rows::SettingName::CheckForUpdatesAutomatically)
        {
            self.classic_switch(x, 100.0, if r.real { 1.0 } else { 0.0 }, p);
            self.text_bar(x + 60.0, 104.0, &r.title, c.ink);
            self.text_bar(x + 60.0, 120.0, &r.help, c.dim);
        }
    }
}

/// The Start, Language (with banner) and Updates pictures.
pub fn hub_more_pictures(v: &HubView, c: &Colours, p: &Palette, ui: &StartPage) -> [Pixmap; 3] {
    let new = || Canvas::new(WINDOW.0 as u16, WINDOW.1 as u16, 1.0, rgb(c.panel_opaque));
    let (mut a, mut b, mut d) = (new(), new(), new());
    a.hub_start(v, c, p, ui);
    b.hub_language(v, c, true);
    d.hub_updates(v, c, p);
    [a.finish(), b.finish(), d.finish()]
}

/// The self-test pictures: General with one draft, and the Achievements page.
pub fn hub_pictures(v: &HubView, c: &Colours, p: &Palette) -> (Pixmap, Pixmap) {
    let mut a = Canvas::new(WINDOW.0 as u16, WINDOW.1 as u16, 1.0, rgb(c.panel_opaque));
    a.hub_switch_page(v, c, p, &|i| (i == 1).then_some(false));
    let mut trophies = v.clone();
    trophies.page = holm_view::PageKey::Achievements;
    let mut b = Canvas::new(WINDOW.0 as u16, WINDOW.1 as u16, 1.0, rgb(c.panel_opaque));
    b.hub_achievements(&trophies, c);
    (a.finish(), b.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_view::PageKey;
    use holm_view::design::{Colours, builtin};
    use holm_view::hub::{AchievementsView, LockView, RowView, TileView};
    use holm_view::rows::ROWS;

    fn view() -> HubView {
        let rows = ROWS
            .iter()
            .map(|r| RowView {
                name: r.name,
                title: r.title.into(),
                help: r.help.replace("{0}", "Ctrl+H"),
                icon: r.icon,
                real: r.default,
                default: r.default,
                needs_click: false,
                disabled: None,
                hidden: r.name == holm_view::rows::SettingName::Jelly,
            })
            .collect();
        let tiles = [
            (
                "Say hi",
                "Send your first chat message",
                0x30D158,
                true,
                1000,
                "Unlocked 2 Jan 2027",
            ),
            (
                "Regular",
                "Use Holm 7 days in a row",
                0xFFC43D,
                true,
                1000,
                "Unlocked 1 Jan 2027",
            ),
            ("Courier", "Send 25 files", 0x0A84FF, false, 800, "20/25"),
            (
                "Soundtrack",
                "Play 100 songs",
                0x5E5CE6,
                false,
                500,
                "50/100",
            ),
            ("Squad", "Have five friends", 0xFF375F, false, 200, "1/5"),
            (
                "Night owl",
                "Use Holm between 2 and 4 at night",
                0x5E5CE6,
                false,
                0,
                "0/1",
            ),
        ]
        .map(
            |(title, description, colour, unlocked, progress, line)| TileView {
                title,
                description,
                colour,
                icon: 0xE8BD,
                line: line.into(),
                unlocked,
                progress,
            },
        )
        .to_vec();
        HubView {
            locked: false,
            maximized: false,
            brand: "3.0.0 • Skokholm".into(),
            chat_badge: Some("3".into()),
            add_badge: None,
            page: PageKey::General,
            can_go_back: false,
            back_hint: "Close (Esc)".into(),
            rows,
            apply_error: None,
            keys_line: None,
            restart_line: None,
            beam_name_line: None,
            lock: LockView::default(),
            achievements: AchievementsView {
                header: "2 of 22 unlocked".into(),
                count: 2,
                line: Some("Your friends see how many you have."),
                tiles,
                failed: false,
            },
            ask_replace: None,
            own_card: None,
            updates_title: "Holm 3.0.0".into(),
            start: start_view(),
            languages: [
                "System default",
                "English",
                "Deutsch",
                "Español",
                "Italiano",
                "Français",
                "Schwiizerdütsch",
            ]
            .iter()
            .enumerate()
            .map(|(i, l)| holm_view::hub::LanguageRow {
                tag: "x",
                label: l,
                ticked: i == 2,
            })
            .collect(),
            data_lines: Vec::new(),
            settings_question: Vec::new(),
            store_offer: false,
            disabled: false,
        }
    }

    fn start_view() -> holm_view::hub::StartView {
        use holm_view::hub::{ChipView, SectionView, StartView};
        let sections = [
            ("tools", "Tool bar"),
            ("main", "Player and clock"),
            ("today", "Reminder and note"),
            ("live", "Activity"),
            ("shelf", "Shelf"),
            ("status", "Battery and volume"),
        ]
        .map(|(name, t)| SectionView {
            name,
            title: if name == "today" {
                format!("{t} (hidden)")
            } else {
                t.into()
            },
            hidden: name == "today",
            mirrored: name == "status",
            can_hide: matches!(name, "tools" | "today" | "status"),
            can_mirror: matches!(name, "main" | "today" | "status"),
        })
        .to_vec();
        let tools = [
            "notes",
            "reminders",
            "calculator",
            "search",
            "chats",
            "totp",
            "clipboard",
            "mixer",
            "ai",
            "color",
            "beam",
            "settings",
        ]
        .map(|name| ChipView {
            name,
            hidden: name == "search",
            off: name == "ai",
            hint: (name == "ai").then_some("Turn on AI usage below to use this tool."),
        })
        .to_vec();
        StartView {
            sections,
            tools,
            can_reset: true,
        }
    }

    /// S6.6: preview 236 wide, the pointed-at section framed in the accent colour, a hidden section dimmed and left
    /// out of the preview; written as PNG with `HOLM_UI_PICTURES`.
    #[test]
    fn selftest_start_language_updates() {
        let d = builtin("classic").unwrap();
        let c = Colours::of(&d);
        let p = Palette {
            surface: rgb(c.panel_opaque),
            ink: rgb(c.ink),
            accent: rgb(c.accent),
        };
        let mut ui = StartPage::default();
        ui.chosen = Some("ai");
        ui.framed = Some("shelf");
        let v = view();
        let [start, lang, upd] = hub_more_pictures(&v, &c, &p, &ui);
        let px0 = (WINDOW.0 - 24.0 - PREVIEW_W) as u16;
        // Shown: tools, main, live, shelf (4th band), status: the shelf band's frame at its left edge.
        let acc = colour(c.accent).to_rgba8();
        assert_eq!(
            px(&start, px0 + 5, 84 + 8 + 3 * 40 + 18),
            (acc.r, acc.g, acc.b),
            "shelf framed"
        );
        assert_ne!(
            px(&start, px0 + 5, 84 + 8 + 18),
            (acc.r, acc.g, acc.b),
            "tools not framed"
        );
        // Preview right edge at 236: black inside, panel outside.
        assert_eq!(px(&start, px0 + PREVIEW_W as u16 - 20, 84 + 30), (0, 0, 0));
        assert_ne!(px(&start, px0 - 4, 84 + 30), (0, 0, 0));
        // The hidden "today" row (third) is dimmer than the "main" row.
        let x = (SIDEBAR + 24.0 + 200.0) as u16;
        assert_ne!(px(&start, x, 84 + 2 * 36 + 20), px(&start, x, 84 + 36 + 20));
        assert_eq!((lang.width(), upd.width()), (980, 980));
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            let dir = std::path::Path::new(&dir);
            std::fs::write(dir.join("hub-start.png"), start.into_png().unwrap()).unwrap();
            std::fs::write(dir.join("hub-language.png"), lang.into_png().unwrap()).unwrap();
            std::fs::write(dir.join("hub-updates.png"), upd.into_png().unwrap()).unwrap();
        }
    }

    fn px(p: &Pixmap, x: u16, y: u16) -> (u8, u8, u8) {
        let c = p.sample(x, y);
        (c.r, c.g, c.b)
    }

    /// Measures of S2.2 and S8.6 in the picture; written as PNG when `HOLM_UI_PICTURES` names a folder.
    #[test]
    fn selftest_hub() {
        let d = builtin("classic").unwrap();
        let c = Colours::of(&d);
        let p = Palette {
            surface: rgb(c.panel_opaque),
            ink: rgb(c.ink),
            accent: rgb(c.accent),
        };
        let (general, trophies) = hub_pictures(&view(), &c, &p);
        assert_eq!((general.width(), general.height()), (980, 740));
        let sidebar = colour(c.sidebar).to_rgba8();
        assert_eq!(
            px(&general, 5, 700),
            (sidebar.r, sidebar.g, sidebar.b),
            "sidebar 232 wide"
        );
        assert_ne!(px(&general, 240, 700), px(&general, 5, 700));
        // The first tile's icon in its colour; a locked tile's icon is faint.
        assert_eq!(
            px(&trophies, (SIDEBAR + 24.0 + 28.0) as u16, 84 + 28),
            (0x30, 0xD1, 0x58)
        );
        assert_ne!(
            px(
                &trophies,
                (SIDEBAR + 24.0 + 2.0 * (TILE_W + 10.0) + 28.0) as u16,
                84 + 28
            ),
            (0x0A, 0x84, 0xFF)
        );
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            let dir = std::path::Path::new(&dir);
            std::fs::write(dir.join("hub-general.png"), general.into_png().unwrap()).unwrap();
            std::fs::write(
                dir.join("hub-achievements.png"),
                trophies.into_png().unwrap(),
            )
            .unwrap();
        }
    }
}
