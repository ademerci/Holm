//! Drawing the Holm window (`hub.md` S2.2, S3, S5.1, S8.6) from a `HubView`: frame, sidebar, switch rows and the
//! Achievements tiles. Text is a stand-in bar as in `paint.rs` (no glyph drawing yet, `docs/findings-pkg-3-7.md`).

use crate::paint::{Canvas, Palette};
use crate::widgets::rgb;
use holm_view::design::{Argb, Colours, alpha};
use holm_view::hub::HubView;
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
