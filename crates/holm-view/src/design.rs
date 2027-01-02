//! The design record and its rules (`docs/design/look.md` S1 to S6, S8, S10 step 3, S12 step 1): the 25 built-in
//! designs, derived colours, contrast, accent, the import parser of `formats-neighbours.md` 4, the AI prompt,
//! the Dot Matrix letters and the icon code points. Every fixed colour of the program is a constant of [`fixed`].

use holm_base::json::{self, Node, Value};
use holm_base::text;

/// A colour `0xAARRGGBB`.
pub type Argb = u32;

pub fn alpha(c: Argb) -> u8 {
    (c >> 24) as u8
}
pub fn with_alpha(c: Argb, a: u8) -> Argb {
    (c & 0x00FF_FFFF) | (a as u32) << 24
}
pub fn opaque(c: Argb) -> Argb {
    with_alpha(c, 0xFF)
}

/// Relative luminance (WCAG, `formats-neighbours.md` 4.4 step 8); alpha ignored.
pub fn luminance(c: Argb) -> f64 {
    let lin = |v: u32| {
        let s = (v & 0xFF) as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c >> 16) + 0.7152 * lin(c >> 8) + 0.0722 * lin(c)
}

/// The WCAG ratio, the lighter one on top; alpha ignored.
pub fn contrast(a: Argb, b: Argb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `a` mixed `t` of the way toward `b`, channel by channel, rounded; the result is opaque (S1 step 3).
pub fn mix(a: Argb, b: Argb, t: f64) -> Argb {
    let ch = |s: u32| {
        let (x, y) = ((a >> s & 0xFF) as f64, (b >> s & 0xFF) as f64);
        ((x + (y - x) * t).round() as u32) << s
    };
    0xFF00_0000 | ch(16) | ch(8) | ch(0)
}

/// A see-through colour laid straight over an opaque background (S5).
pub fn over(c: Argb, background: Argb) -> Argb {
    mix(background, c, alpha(c) as f64 / 255.0)
}

/// Text on the accent: white if it reaches 3, else `0B0B0C` (S1 step 5).
pub fn on_accent(accent: Argb) -> Argb {
    if contrast(fixed::WHITE, accent) >= 3.0 {
        fixed::WHITE
    } else {
        fixed::NEAR_BLACK
    }
}

/// Text on badges and initials: black or white, whichever contrasts more (S1 step 5).
pub fn text_on(background: Argb) -> Argb {
    if contrast(fixed::BLACK, background) >= contrast(fixed::WHITE, background) {
        fixed::BLACK
    } else {
        fixed::WHITE
    }
}

/// Colours with a meaning and every other colour a chapter fixes (S4 step 5). No painter holds a literal.
pub mod fixed {
    use super::Argb;
    pub const WHITE: Argb = 0xFFFF_FFFF;
    pub const BLACK: Argb = 0xFF00_0000;
    pub const NEAR_BLACK: Argb = 0xFF0B_0B0C;
    /// Status green, red and gold (DSN-005); green and red are also calls and devices (DSN-011).
    pub const GREEN: Argb = 0xFF30_D158;
    pub const RED: Argb = 0xFFFF_453A;
    pub const GOLD: Argb = 0xFFFF_C43D;
    /// Usage ring (DSN-011).
    pub const RING_GREEN: Argb = 0xFF00_FF88;
    pub const RING_YELLOW: Argb = 0xFFF2_FF00;
    pub const RING_RED: Argb = 0xFFFF_3F00;
    /// Timer and microphone orange (DSN-011), also the classic reminder colour (DSN-009).
    pub const ORANGE: Argb = 0xFFFF_9F0A;
    /// Classic note and rain colours (DSN-009).
    pub const NOTE_YELLOW: Argb = 0xFFFF_D60A;
    pub const RAIN_BLUE: Argb = 0xFF64_D2FF;
    /// Update badge (DSN-038).
    pub const UPDATE_BLUE: Argb = 0xFF0A_84FF;
    pub const UPDATE_RING: Argb = 0xFF49_494D;
    /// Classic menu (DSN-011): the running id `classic` alone.
    pub const CLASSIC_MENU: Argb = 0xF720_2022;
    /// Classic switch track when off and the instrument switch outline when off (DSN-035, `widgets-and-text.md`).
    pub const SWITCH_OFF: Argb = 0xFF78_7880;
    pub const INSTRUMENT_SWITCH_OFF: Argb = 0xFF5C_5E63;
    /// Shadows (DSN-005, DSN-041).
    pub const SHADOW_SOFT: Argb = 0x8000_0000;
    pub const QUESTION_SHADOW: Argb = 0x7300_0000;
    pub const QUESTION_DIM: Argb = 0x6400_0000;
    /// Sky glows, left and right, in the order of the DSN-024 table: rain day, rain night, snow, fog, night,
    /// dawn, dusk, cloudy day, day.
    pub const SKY: [(Argb, Argb); 9] = [
        (0xFF3E_6EB8, 0xFF5A_7FA8),
        (0xFF26_3A78, 0xFF3A_4E80),
        (0xFF8F_BCF5, 0xFFC9_DDF7),
        (0xFF70_7C8C, 0xFF8A_929C),
        (0xFF3A_3FC8, 0xFF6A_3CB0),
        (0xFFFF_8A5C, 0xFFE8_5C9A),
        (0xFFFF_7A2F, 0xFFB0_368E),
        (0xFF55_80C0, 0xFF7D_93B0),
        (0xFF2F_86FF, 0xFFB8_9632),
    ];
    /// Messenger tile without a brand colour (S12 step 5).
    pub const MESSENGER_NONE: Argb = 0xFF5B_5FC7;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Classic,
    Instrument,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    Vertical,
    Diagonal,
    Conic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Sans,
    Mono,
    Serif,
    Plex,
    Spectral,
}

/// Artwork that only built-in ids carry (S1, S10 step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Artwork {
    Liquid,
    Aero,
    DotMatrix,
    Blueprint,
    MarginNotes,
    CommandDeck,
}

/// One design (`look.md` *State*). `None` means "not set"; derived values are computed by [`Colours::of`].
#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    pub id: String,
    pub name: String,
    pub description: String,
    pub layout: Layout,
    pub fill: Vec<Argb>,
    pub kind: FillKind,
    pub edge: Option<Argb>,
    pub edge_width: Option<f32>,
    pub glow: bool,
    pub ink: Argb,
    pub accent: Argb,
    pub toggle: Option<Argb>,
    pub panel: Argb,
    pub sidebar: Argb,
    pub card: Option<Argb>,
    pub card_strong: Option<Argb>,
    pub hover: Option<Argb>,
    pub selected: Option<Argb>,
    pub line: Option<Argb>,
    pub window_edge: Option<Argb>,
    pub dim: Option<Argb>,
    pub faint: Option<Argb>,
    pub corners: f32,
    pub font: Font,
    pub caps: bool,
    pub glass: bool,
    pub shadow: Option<Argb>,
    pub wash: bool,
    pub shade: f32,
    pub artwork: Option<Artwork>,
}

/// The edge width of a design that states none (S1 step 3).
pub const DEFAULT_EDGE_WIDTH: f32 = 1.5;

impl Design {
    /// Dark when the ink's luminance is over 0.5 (S1 step 3).
    pub fn dark(&self) -> bool {
        luminance(self.ink) > 0.5
    }

    /// The edge as drawn: colour and width, none without a colour or with width 0.
    pub fn edge_line(&self) -> Option<(Argb, f32)> {
        let w = self.edge_width.unwrap_or(DEFAULT_EDGE_WIDTH);
        self.edge.filter(|_| w > 0.0).map(|c| (c, w))
    }

    /// The fill as (position, colour) stops (S1 step 2; DSN-001 under the fill table).
    pub fn stops(&self) -> Vec<(f32, Argb)> {
        let f = &self.fill;
        match (self.artwork, f.len()) {
            (Some(Artwork::Aero), 4) => [0.0, 0.32, 0.67, 1.0]
                .into_iter()
                .zip(f.iter().copied())
                .collect(),
            (Some(Artwork::Liquid), 3) => vec![(0.0, f[0]), (0.2, f[1]), (0.7, f[1]), (1.0, f[2])],
            (_, 1) => vec![(0.0, f[0])],
            (_, n) => f
                .iter()
                .enumerate()
                .map(|(i, &c)| (i as f32 / (n - 1) as f32, c))
                .collect(),
        }
    }

    /// Corner size in the window for an element whose Classic size is `c` (S4 step 2).
    pub fn window_corner(&self, c: f32) -> f32 {
        c.min(c * self.corners / 14.0)
    }

    /// The design with an accent applied (S3): the accent replaces the design's, the toggle becomes that accent.
    pub fn with_accent(mut self, accent_text: &str) -> Design {
        if let Some(a) = parse_colour(accent_text) {
            self.accent = opaque(a);
            self.toggle = Some(self.accent);
        }
        self
    }
}

/// Every colour a painter reads, derived values filled in (`look.md` *View updates*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    pub ink: Argb,
    pub dim_notch: Argb,
    pub faint_notch: Argb,
    pub accent: Argb,
    pub on_accent: Argb,
    pub toggle: Argb,
    pub edge: Option<Argb>,
    pub panel: Argb,
    pub panel_opaque: Argb,
    pub sidebar: Argb,
    pub card: Argb,
    pub card_strong: Argb,
    pub hover: Argb,
    pub selected: Argb,
    pub line: Argb,
    pub window_edge: Argb,
    pub dim: Argb,
    pub faint: Argb,
    pub dialog: Argb,
    pub menu: Argb,
    pub menu_border: Argb,
    pub menu_hover: Argb,
    pub field_border: Argb,
    pub field_focus: Argb,
    pub missing_cover: Argb,
    pub ring_track: Argb,
}

impl Colours {
    /// S1 step 3 and 4, S4 step 4 (DSN-011).
    pub fn of(d: &Design) -> Colours {
        let ink = |a| with_alpha(d.ink, a);
        let instrument = d.layout == Layout::Instrument;
        let liquid = d.artwork == Some(Artwork::Liquid);
        let dim = d.dim.unwrap_or(ink(0x99));
        let faint = d.faint.unwrap_or(ink(0x66));
        let panel_opaque = opaque(d.panel);
        Colours {
            ink: d.ink,
            dim_notch: if liquid { dim } else { ink(0xA6) },
            faint_notch: if liquid { faint } else { ink(0x66) },
            accent: d.accent,
            on_accent: on_accent(d.accent),
            toggle: d.toggle.unwrap_or(d.accent),
            edge: d.edge,
            panel: d.panel,
            panel_opaque,
            sidebar: d.sidebar,
            card: d.card.unwrap_or(ink(0x14)),
            card_strong: d.card_strong.unwrap_or(ink(0x1F)),
            hover: d.hover.unwrap_or(ink(0x10)),
            selected: d.selected.unwrap_or(ink(0x26)),
            line: d.line.unwrap_or(ink(0x14)),
            window_edge: d.window_edge.or(d.edge).unwrap_or(ink(0x2E)),
            dim,
            faint,
            dialog: mix(panel_opaque, d.ink, 0.08),
            menu: if d.id == "classic" {
                fixed::CLASSIC_MENU
            } else {
                panel_opaque
            },
            menu_border: ink(0x2E),
            menu_hover: ink(0x24),
            field_border: ink(if instrument { 0x33 } else { 0x1F }),
            field_focus: with_alpha(d.accent, if instrument { 0xCC } else { 0x99 }),
            missing_cover: ink(0x26),
            // shortcut: DSN-011 says only "ink with alpha" for the ring's empty part; ink 26 like the missing
            // cover until the planner names the alpha (docs/findings-pkg-3-4.md).
            ring_track: ink(0x26),
        }
    }
}

struct Row {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    instrument: bool,
    wash: bool,
    font: Font,
    caps: bool,
    corners: f32,
    glass: bool,
    shadow: Option<Argb>,
    fill: &'static [Argb],
    kind: FillKind,
    edge: Option<(Argb, f32)>,
    glow: bool,
    ink: Argb,
    accent: Argb,
    /// Only checks the computation (S1 step 5).
    #[cfg_attr(not(test), allow(dead_code))]
    on_accent: Argb,
    toggle: Option<Argb>,
    /// Ink:panel of the table, checked by the tests.
    #[cfg_attr(not(test), allow(dead_code))]
    ratio: f64,
    /// Panel, sidebar, card, card strong, hover, selected, line, window edge, dim, faint.
    window: [Option<Argb>; 10],
    artwork: Option<Artwork>,
}

/// The 25 built-in designs in the order of DSN-001 (S1 step 1); descriptions of S1 step 6.
#[rustfmt::skip]
const ROWS: [Row; 25] = [
    Row {
        id: "classic", name: "Classic", description: "Holm as it always was: black, round, the cover's colours",
        instrument: false, wash: true, font: Font::Sans, caps: false,
        corners: 14.0, glass: false, shadow: None,
        fill: &[0xFF000000], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFFFFFFFF, accent: 0xFF0A84FF, on_accent: 0xFFFFFFFF, toggle: Some(0xFF30D158), ratio: 16.6,
        window: [Some(0xFA1E1E20), Some(0xFF171719), None, None, None, None, None, None, None, None],
        artwork: None,
    },
    Row {
        id: "festive", name: "Festive", description: "Midnight-blue surfaces and frosted accents",
        instrument: false, wash: true, font: Font::Sans, caps: false,
        corners: 14.0, glass: false, shadow: None,
        fill: &[0xFF20394F, 0xFF111B2D], kind: FillKind::Vertical, edge: Some((0xFF36556D, 1.0)), glow: false,
        ink: 0xFFF3F8FF, accent: 0xFFB7E5F4, on_accent: 0xFF0B0B0C, toggle: Some(0xFF86CFAF), ratio: 15.0,
        window: [Some(0xFF142235), Some(0xFF101B2B), Some(0xFF20324A), None, None, Some(0xFF304C63), Some(0xFF3C5369), None, Some(0xFFB5C6D8), Some(0xFF96AAC2)],
        artwork: None,
    },
    Row {
        id: "instrument", name: "Instrument", description: "Black with white ink, small corners, tools as words",
        instrument: true, wash: false, font: Font::Sans, caps: false,
        corners: 4.0, glass: false, shadow: None,
        fill: &[0xFF000000], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFFF2F2F2, accent: 0xFFF2F2F2, on_accent: 0xFF0B0B0C, toggle: None, ratio: 17.6,
        window: [Some(0xFF0B0B0C), Some(0xFF000000), Some(0xFF141416), Some(0xFF1C1D20), Some(0xFF121214), Some(0xFF1C1D20), Some(0xFF26272A), Some(0xFF26272A), Some(0xFF8A8C91), Some(0xFF5C5E63)],
        artwork: None,
    },
    Row {
        id: "frosted", name: "Frosted Glass", description: "Milky glass the desktop shimmers through",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 18.0, glass: true, shadow: None,
        fill: &[0xC0343A48, 0xA8202430], kind: FillKind::Vertical, edge: Some((0x59FFFFFF, 1.0)), glow: false,
        ink: 0xFFFFFFFF, accent: 0xFF7FB2FF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 14.4,
        window: [Some(0xB8262A34), Some(0x40FFFFFF), Some(0x1FFFFFFF), None, None, None, None, None, None, None],
        artwork: None,
    },
    Row {
        id: "neon", name: "Neon", description: "Glowing lines instead of surfaces",
        instrument: true, wash: false, font: Font::Sans, caps: true,
        corners: 10.0, glass: false, shadow: None,
        fill: &[0xFF07040D], kind: FillKind::Vertical, edge: Some((0xFFFF2BD6, 1.5)), glow: true,
        ink: 0xFFE9E4FF, accent: 0xFF22F0FF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 16.5,
        window: [Some(0xFF07040D), Some(0xFF0B0614), Some(0x00000000), None, None, None, Some(0x5522F0FF), None, Some(0xFFA99BD6), None],
        artwork: None,
    },
    Row {
        id: "paper", name: "Paper", description: "Light and warm like paper, serif headings",
        instrument: false, wash: false, font: Font::Serif, caps: false,
        corners: 14.0, glass: false, shadow: None,
        fill: &[0xFFFBF8F2], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFF2B2724, accent: 0xFFC2410C, on_accent: 0xFFFFFFFF, toggle: None, ratio: 14.0,
        window: [Some(0xFFFBF8F2), Some(0xFFF3EEE5), Some(0xFFFFFFFF), None, None, None, Some(0xFFECE5D8), Some(0xFFE3DBCC), Some(0xFF7A6F63), None],
        artwork: None,
    },
    Row {
        id: "terminal", name: "Terminal", description: "Everything in monospace, green on black",
        instrument: true, wash: false, font: Font::Mono, caps: false,
        corners: 0.0, glass: false, shadow: None,
        fill: &[0xFF020402], kind: FillKind::Vertical, edge: Some((0xFF1D5A2E, 1.0)), glow: false,
        ink: 0xFF39FF7A, accent: 0xFF39FF7A, on_accent: 0xFF0B0B0C, toggle: None, ratio: 15.4,
        window: [Some(0xFF020402), Some(0xFF030803), Some(0x00000000), None, None, None, Some(0xFF1D5A2E), None, Some(0xFF1FAE4F), None],
        artwork: None,
    },
    Row {
        id: "brutalist", name: "Brutalist", description: "Thick black lines, hard shadows, loud",
        instrument: true, wash: false, font: Font::Sans, caps: true,
        corners: 0.0, glass: false, shadow: Some(0xFF000000),
        fill: &[0xFFFFFFFF], kind: FillKind::Vertical, edge: Some((0xFF000000, 3.0)), glow: false,
        ink: 0xFF000000, accent: 0xFFFF4D00, on_accent: 0xFFFFFFFF, toggle: None, ratio: 21.0,
        window: [Some(0xFFFFFFFF), Some(0xFFF4E04D), Some(0xFFFFFFFF), None, None, Some(0xFFFF4D00), Some(0xFF000000), None, Some(0xFF333333), Some(0xFF555555)],
        artwork: None,
    },
    Row {
        id: "aurora", name: "Aurora", description: "Northern lights in the notch, very round",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 22.0, glass: false, shadow: None,
        fill: &[0xFF00785A, 0xFF036A9A, 0xFF6A1590, 0xFF9A4410, 0xFF00785A], kind: FillKind::Conic, edge: None, glow: false,
        ink: 0xFFFFFFFF, accent: 0xFF03E1FF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 19.5,
        window: [Some(0xFF0B0C16), Some(0xFF080912), Some(0x0DFFFFFF), None, None, None, None, None, None, None],
        artwork: None,
    },
    Row {
        id: "liquid", name: "Prism Glass", description: "Silver glass, polished edges and clear lens controls",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 24.0, glass: true, shadow: None,
        fill: &[0xCCF4F7FB, 0xB6E7EBF1, 0xC2DDE4EE], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFF121A24, accent: 0xFF005CAA, on_accent: 0xFFFFFFFF, toggle: Some(0xFF249552), ratio: 14.8,
        window: [Some(0xCDE8ECF1), Some(0x3CF9FCFF), Some(0x40FFFFFF), Some(0x64FFFFFF), Some(0x201A507D), Some(0x385577A1), Some(0x30415570), Some(0x805F6E80), Some(0xFF273344), Some(0xFF303E4E)],
        artwork: Some(Artwork::Liquid),
    },
    Row {
        id: "material", name: "Material", description: "Soft pastel surfaces and very round corners",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 28.0, glass: false, shadow: None,
        fill: &[0xFFE8DEF8], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFF1D192B, accent: 0xFF6750A4, on_accent: 0xFFFFFFFF, toggle: None, ratio: 15.5,
        window: [Some(0xFFF7F2FA), Some(0xFFF3EDF7), Some(0xFFECE6F0), None, None, Some(0xFFE8DEF8), Some(0x00000000), None, Some(0xFF49454F), None],
        artwork: None,
    },
    Row {
        id: "mica", name: "Mica", description: "Tinted like Windows 11, with small corners",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 8.0, glass: true, shadow: None,
        fill: &[0xE6202834], kind: FillKind::Vertical, edge: Some((0x14FFFFFF, 1.0)), glow: false,
        ink: 0xFFFFFFFF, accent: 0xFF60CDFF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 14.8,
        window: [Some(0xD8202834), Some(0x14FFFFFF), Some(0x0DFFFFFF), None, None, None, None, None, None, None],
        artwork: None,
    },
    Row {
        id: "dotmatrix", name: "Dot Matrix", description: "Black and white, dot letters and a red accent",
        instrument: true, wash: false, font: Font::Mono, caps: true,
        corners: 16.0, glass: false, shadow: None,
        fill: &[0xFF000000], kind: FillKind::Vertical, edge: Some((0xFF2A2A2A, 1.0)), glow: false,
        ink: 0xFFFFFFFF, accent: 0xFFD71921, on_accent: 0xFFFFFFFF, toggle: Some(0xFFFFFFFF), ratio: 21.0,
        window: [Some(0xFF000000), Some(0xFF000000), Some(0x00000000), None, None, None, Some(0xFF2A2A2A), None, Some(0xFF8A8A8A), None],
        artwork: Some(Artwork::DotMatrix),
    },
    Row {
        id: "hardware", name: "Hardware", description: "Industrial grey, orange keys, tiny labels",
        instrument: true, wash: false, font: Font::Mono, caps: true,
        corners: 6.0, glass: false, shadow: None,
        fill: &[0xFFE4E4DF], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFF1A1A1A, accent: 0xFFFF5A00, on_accent: 0xFFFFFFFF, toggle: None, ratio: 13.6,
        window: [Some(0xFFE4E4DF), Some(0xFFD6D6D0), Some(0x00000000), None, None, Some(0xFFFF5A00), Some(0xFFC5C5BF), None, Some(0xFF5A5A55), None],
        artwork: None,
    },
    Row {
        id: "aero", name: "Frutiger Aero", description: "Blue skies, green hills and glossy water bubbles",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 16.0, glass: false, shadow: None,
        fill: &[0xFF74CEFF, 0xFFCEF8FF, 0xFF83E6FA, 0xFF36B8EA], kind: FillKind::Vertical, edge: Some((0xFFE2FCFF, 1.0)), glow: false,
        ink: 0xFF0A2B43, accent: 0xFF075C9D, on_accent: 0xFFFFFFFF, toggle: Some(0xFF437D14), ratio: 13.0,
        window: [Some(0xFFDFF6FF), Some(0xFF9DE4FA), Some(0xFFF4FCFF), Some(0xFFC0EBFF), Some(0xFFD6F6FF), Some(0xFFC7F48A), Some(0xFF8EC6D9), Some(0xFF4D9AC2), Some(0xFF214A63), Some(0xFF315870)],
        artwork: Some(Artwork::Aero),
    },
    Row {
        id: "retro98", name: "Retro 98", description: "Plain grey, navy accent and square corners",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 0.0, glass: false, shadow: None,
        fill: &[0xFFC0C0C0], kind: FillKind::Vertical, edge: Some((0xFF808080, 2.0)), glow: false,
        ink: 0xFF000000, accent: 0xFF000080, on_accent: 0xFFFFFFFF, toggle: None, ratio: 11.5,
        window: [Some(0xFFC0C0C0), Some(0xFFFFFFFF), Some(0xFFC0C0C0), None, None, Some(0xFFA6CAF0), Some(0xFF808080), Some(0xFFFFFFFF), Some(0xFF404040), Some(0xFF707070)],
        artwork: None,
    },
    Row {
        id: "pocket", name: "Pocket", description: "Four greens and a pixel feel",
        instrument: true, wash: false, font: Font::Mono, caps: true,
        corners: 0.0, glass: false, shadow: Some(0xFF0F380F),
        fill: &[0xFF9BBC0F], kind: FillKind::Vertical, edge: Some((0xFF306230, 3.0)), glow: false,
        ink: 0xFF0F380F, accent: 0xFF0F380F, on_accent: 0xFFFFFFFF, toggle: None, ratio: 6.0,
        window: [Some(0xFF9BBC0F), Some(0xFF8BAC0F), Some(0x00000000), None, None, Some(0xFF8BAC0F), Some(0xFF306230), None, Some(0xFF306230), Some(0xFF4E7A2A)],
        artwork: None,
    },
    Row {
        id: "album", name: "Album", description: "The cover's colours flow strongly into the notch",
        instrument: false, wash: true, font: Font::Sans, caps: false,
        corners: 10.0, glass: false, shadow: None,
        fill: &[0xFF121212], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFFFFFFFF, accent: 0xFF1ED760, on_accent: 0xFF0B0B0C, toggle: None, ratio: 17.8,
        window: [Some(0xFF181818), Some(0xFF000000), Some(0xFF242424), None, None, Some(0xFF282828), None, None, Some(0xFFB3B3B3), None],
        artwork: None,
    },
    Row {
        id: "blueprint", name: "Blueprint", description: "Cyan drafting lines on engineer’s blue, with monospaced labels",
        instrument: true, wash: false, font: Font::Plex, caps: true,
        corners: 3.0, glass: false, shadow: None,
        fill: &[0xFF183D68], kind: FillKind::Vertical, edge: Some((0xFF739FC5, 1.0)), glow: false,
        ink: 0xFFE6F5FC, accent: 0xFFA8EDFF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 11.2,
        window: [Some(0xFF163557), Some(0xFF102C4C), Some(0xFF1C4063), None, None, Some(0xFF28547A), Some(0xFF456A8D), None, Some(0xFFB2CFDF), Some(0xFF9DBBCC)],
        artwork: Some(Artwork::Blueprint),
    },
    Row {
        id: "matcha", name: "Matcha", description: "Pale celadon, forest-green ink and rounded ceramic surfaces",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 26.0, glass: false, shadow: None,
        fill: &[0xFFE8EED7, 0xFFC4D7B5], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFF203C30, accent: 0xFF35634A, on_accent: 0xFFFFFFFF, toggle: None, ratio: 10.0,
        window: [Some(0xFFE6EDDD), Some(0xFFD1DECB), Some(0xFFF3F5EA), None, None, Some(0xFFBED4B7), Some(0xFFA7BEA4), None, Some(0xFF405B4C), Some(0xFF516958)],
        artwork: None,
    },
    Row {
        id: "kiln", name: "Kiln", description: "Fired clay, cream lettering and a copper lip",
        instrument: false, wash: false, font: Font::Sans, caps: false,
        corners: 12.0, glass: false, shadow: None,
        fill: &[0xFF713E32, 0xFF4B2924, 0xFF392625], kind: FillKind::Diagonal, edge: Some((0xFFCC8966, 1.0)), glow: false,
        ink: 0xFFFFEFDF, accent: 0xFFFFBA86, on_accent: 0xFF0B0B0C, toggle: None, ratio: 11.6,
        window: [Some(0xFF432B27), Some(0xFF34231F), Some(0xFF53352E), None, None, Some(0xFF70483A), Some(0xFF825B4C), None, Some(0xFFE5C6B4), Some(0xFFCFAE9D)],
        artwork: None,
    },
    Row {
        id: "nocturne", name: "Nocturne", description: "Plum velvet with lavender serif type",
        instrument: false, wash: false, font: Font::Spectral, caps: false,
        corners: 18.0, glass: false, shadow: None,
        fill: &[0xFF392B46, 0xFF221D32], kind: FillKind::Vertical, edge: None, glow: false,
        ink: 0xFFF0E6F9, accent: 0xFFD6B2EE, on_accent: 0xFF0B0B0C, toggle: None, ratio: 12.3,
        window: [Some(0xFF2C2438), Some(0xFF221D2E), Some(0xFF393044), None, None, Some(0xFF50405F), Some(0xFF5B4969), None, Some(0xFFCCBFD6), Some(0xFFB7A7C5)],
        artwork: None,
    },
    Row {
        id: "signalbox", name: "Signal Box", description: "Enamel yellow, square keys and railway-red switches",
        instrument: true, wash: false, font: Font::Sans, caps: true,
        corners: 2.0, glass: false, shadow: Some(0xFF493820),
        fill: &[0xFFFFD65C], kind: FillKind::Vertical, edge: Some((0xFF332C21, 2.0)), glow: false,
        ink: 0xFF241F19, accent: 0xFF9F2B1E, on_accent: 0xFFFFFFFF, toggle: None, ratio: 13.3,
        window: [Some(0xFFFFE6A2), Some(0xFFF6C954), Some(0xFFFFF0C8), None, None, Some(0xFFF0BB46), Some(0xFF907740), None, Some(0xFF554731), Some(0xFF685737)],
        artwork: None,
    },
    Row {
        id: "marginnotes", name: "Margin Notes", description: "Terracotta margin rules on warm ivory, with bookish serif type",
        instrument: false, wash: false, font: Font::Spectral, caps: false,
        corners: 10.0, glass: false, shadow: None,
        fill: &[0xFFF7F2E9, 0xFFEDE3D5], kind: FillKind::Vertical, edge: Some((0xFFB9987F, 1.0)), glow: false,
        ink: 0xFF302923, accent: 0xFFA24429, on_accent: 0xFFFFFFFF, toggle: None, ratio: 12.9,
        window: [Some(0xFFF7F3EA), Some(0xFFECE4D7), Some(0xFFFCFAF4), None, None, Some(0xFFE9D4BF), Some(0xFFD5C4AF), None, Some(0xFF5F5146), Some(0xFF726254)],
        artwork: Some(Artwork::MarginNotes),
    },
    Row {
        id: "commanddeck", name: "Command Deck", description: "Graphite panels, blue cursor marks and monospaced tool labels",
        instrument: true, wash: false, font: Font::Plex, caps: false,
        corners: 6.0, glass: false, shadow: None,
        fill: &[0xFF232932, 0xFF14171D], kind: FillKind::Vertical, edge: Some((0xFF526475, 1.0)), glow: false,
        ink: 0xFFE8EEF5, accent: 0xFF8CC8FF, on_accent: 0xFF0B0B0C, toggle: None, ratio: 14.5,
        window: [Some(0xFF191D24), Some(0xFF12151A), Some(0xFF20262F), None, None, Some(0xFF2F4053), Some(0xFF384350), None, Some(0xFFB6C1CF), Some(0xFF96A7BA)],
        artwork: Some(Artwork::CommandDeck),
    },
];

/// Ids of the built-in designs, in order.
pub fn builtin_ids() -> impl Iterator<Item = &'static str> {
    ROWS.iter().map(|r| r.id)
}

/// The built-in designs, in order.
pub fn builtins() -> Vec<Design> {
    ROWS.iter().map(Row::design).collect()
}

/// The built-in design of exactly this id.
pub fn builtin(id: &str) -> Option<Design> {
    ROWS.iter().find(|r| r.id == id).map(Row::design)
}

impl Row {
    fn design(&self) -> Design {
        let w = self.window;
        Design {
            id: self.id.into(),
            name: self.name.into(),
            description: self.description.into(),
            layout: if self.instrument {
                Layout::Instrument
            } else {
                Layout::Classic
            },
            fill: self.fill.to_vec(),
            kind: self.kind,
            edge: self.edge.map(|e| e.0),
            edge_width: self.edge.map(|e| e.1),
            glow: self.glow,
            ink: self.ink,
            accent: self.accent,
            toggle: self.toggle,
            panel: w[0].expect("every design has a panel"),
            sidebar: w[1].expect("every design has a sidebar"),
            card: w[2],
            card_strong: w[3],
            hover: w[4],
            selected: w[5],
            line: w[6],
            window_edge: w[7],
            dim: w[8],
            faint: w[9],
            corners: self.corners,
            font: self.font,
            caps: self.caps,
            glass: self.glass,
            shadow: self.shadow,
            wash: self.wash,
            shade: if self.id == "album" { 0.55 } else { 1.0 },
            artwork: self.artwork,
        }
    }
}

// ---------------------------------------------------------------- colour text (formats-neighbours.md 4.3)

/// `#RGB`, `#RRGGBB` or `#AARRGGBB`, read as one hex number after .NET's white space; `None` if refused.
pub fn parse_colour(s: &str) -> Option<Argb> {
    let units = s.encode_utf16().count();
    let digits = s
        .strip_prefix('#')?
        .trim_matches(|c| matches!(c, '\t'..='\r' | ' '));
    if !matches!(units, 4 | 7 | 9)
        || digits.is_empty()
        || !digits.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let v = u32::from_str_radix(digits, 16).ok()?;
    Some(match units {
        4 => {
            let d = |s: u32| (v >> s & 0xF) * 0x11;
            0xFF00_0000 | d(8) << 16 | d(4) << 8 | d(0)
        }
        7 => 0xFF00_0000 | v,
        _ => v,
    })
}

// ---------------------------------------------------------------- accent (DSN-004, S6 step 4)

/// The eight dots: translation key of the name, colour.
pub const ACCENT_DOTS: [(&str, Argb); 8] = [
    ("Blue", 0xFF0A_84FF),
    ("Purple", 0xFFBF_5AF2),
    ("Pink", 0xFFFF_375F),
    ("Red", 0xFFFF_453A),
    ("Orange", 0xFFFF_9F0A),
    ("Yellow", 0xFFFF_D60A),
    ("Green", 0xFF30_D158),
    ("Graphite", 0xFF8E_8E93),
];

/// The dot whose colour equals the saved text read by S3.
pub fn chosen_dot(saved: &str) -> Option<usize> {
    let c = opaque(parse_colour(saved)?);
    ACCENT_DOTS.iter().position(|d| d.1 == c)
}

/// The text a dot saves.
pub fn dot_text(n: usize) -> String {
    format!("#{:06X}", ACCENT_DOTS[n].1 & 0xFF_FFFF)
}

/// A commit of the hex field: `Some(text to save)` or `None` (the old text comes back).
pub fn commit_hex(input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let d = t.strip_prefix('#').unwrap_or(t);
    (d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("#{}", d.to_ascii_uppercase()))
}

// ---------------------------------------------------------------- which design runs (S2)

/// The design to run: the first built-in then loaded design whose id equals `saved` without letter case, and
/// whether a chosen design could not be loaded (S2 steps 2 and 4).
pub fn choose(saved: &str, instrument_look: bool, loaded: &[(String, Design)]) -> (Design, bool) {
    let want = if saved.is_empty() {
        if instrument_look {
            "instrument"
        } else {
            "classic"
        }
    } else {
        saved
    };
    let found = builtins()
        .into_iter()
        .chain(loaded.iter().map(|l| l.1.clone()))
        .find(|d| d.id.to_lowercase() == want.to_lowercase());
    match found {
        Some(d) => (d, false),
        None => (builtin("classic").expect("classic"), true),
    }
}

/// Files looked at and designs kept when the folder is read (DSN-007).
pub const FOLDER_LOOKED_AT: usize = 128;
pub const FOLDER_LOADED: usize = 64;

/// Loads the texts of `designs/` as the disk worker gives them (S2 step 3, `formats-neighbours.md` 4.4 *Loading
/// the folder*): at most 128 looked at, 64 good loaded; a bad file hides none; a repeated id counts but only the
/// first is kept.
pub fn load_folder(files: &[(String, String)]) -> Vec<(String, Design)> {
    let mut out: Vec<(String, Design)> = Vec::new();
    let mut counted = 0;
    for (name, text) in files.iter().take(FOLDER_LOOKED_AT) {
        if counted == FOLDER_LOADED {
            break;
        }
        if let Ok(d) = parse_import(text) {
            counted += 1;
            if !out.iter().any(|o| o.1.id == d.id) {
                out.push((name.clone(), d));
            }
        }
    }
    out
}

// ---------------------------------------------------------------- import (formats-neighbours.md 4)

/// Largest design file and decoded text (DSN-007).
pub const MAX_DESIGN_BYTES: usize = 65_536;

/// Why a design text is refused (4.4 steps 3 to 8, and the size after decoding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Json(String),
    NotObject,
    NoName,
    Base,
    Member(&'static str),
    Transparent(&'static str),
    TooAlike,
    TooBig,
}

impl Refusal {
    /// The English text (the catalogue translates it, DSN-007).
    pub fn message(&self) -> String {
        match self {
            Refusal::Json(r) => format!("This isn't valid JSON: {r}"),
            Refusal::NotObject => {
                "A design is a JSON object: { \"name\": \"\u{2026}\", \u{2026} }.".into()
            }
            Refusal::NoName => "The design needs a \"name\".".into(),
            Refusal::Base => format!(
                "\"base\" must be one of: {}.",
                builtin_ids().collect::<Vec<_>>().join(", ")
            ),
            Refusal::Member(m) => {
                format!("\"{m}\" isn't valid. Colours look like \"#1E1E20\" or \"#CC1E1E20\".")
            }
            Refusal::Transparent(m) => format!("\"{m}\" is too transparent to read."),
            Refusal::TooAlike => "\"ink\" and \"panel\" are too alike to read.".into(),
            Refusal::TooBig => "The file is too big for a design (64 KB at most).".into(),
        }
    }
}

/// The last member of that exact name (2.2 item 2); a name with a lone surrogate matches none.
fn member<'a>(
    members: &'a [(Result<String, json::TextFault>, Node)],
    name: &str,
) -> Option<&'a Node> {
    members
        .iter()
        .rev()
        .find(|m| m.0.as_deref() == Ok(name))
        .map(|m| &m.1)
}

fn text_of(n: &Node) -> Option<&str> {
    match &n.value {
        Value::Text(Ok(s)) => Some(s),
        _ => None,
    }
}

/// Cleaning of 4.5: Cc and Cf removed per unit, at most `limit` units (no lone first half at the cut), trimmed.
pub fn clean(s: &str, limit: usize) -> Option<String> {
    let mut units: Vec<u16> = s
        .encode_utf16()
        .filter(|&u| !text::is_control_or_format_unit(u))
        .collect();
    if units.len() > limit {
        units.truncate(limit);
        if units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
            units.pop();
        }
    }
    let t = String::from_utf16_lossy(&units).trim().to_owned();
    (!t.is_empty()).then_some(t)
}

/// The id of a cleaned name (4.5).
pub fn slug_id(name: &str) -> String {
    let slug: String = name
        .encode_utf16()
        .map(|u| match u {
            0x41..=0x5A => (u as u8 + 32) as char,
            0x212A => 'k',
            0x61..=0x7A | 0x30..=0x39 => u as u8 as char,
            _ => '-',
        })
        .collect();
    let slug = slug.trim_matches('-');
    format!("custom-{}", if slug.is_empty() { "design" } else { slug })
}

const COLOUR_MEMBERS: [&str; 15] = [
    "edge",
    "ink",
    "accent",
    "toggle",
    "panel",
    "sidebar",
    "card",
    "cardStrong",
    "hover",
    "selected",
    "line",
    "windowEdge",
    "dim",
    "faint",
    "shadow",
];

/// Parses a design text (4.4 steps 3 to 8, 4.5, and the size check after decoding of S8 step 3).
pub fn parse_import(text: &str) -> Result<Design, Refusal> {
    let root = json::parse_design(text).map_err(|f| {
        Refusal::Json(match f {
            json::DocFault::TooDeep => "nested more than 8 levels".into(),
            json::DocFault::Syntax(at) => format!("syntax error at byte {at}"),
            _ => "unreadable".into(),
        })
    })?;
    let Value::Object(m) = &root.value else {
        return Err(Refusal::NotObject);
    };
    let get = |name| member(m, name);
    let name = get("name")
        .and_then(text_of)
        .and_then(|s| clean(s, 40))
        .ok_or(Refusal::NoName)?;
    let base = match get("base").map(|n| text_of(n).ok_or(n)) {
        Some(Ok(b)) => builtin(b).ok_or(Refusal::Base)?,
        _ => builtin("classic").expect("classic"),
    };
    let mut d = Design {
        id: slug_id(&name),
        description: get("description")
            .and_then(text_of)
            .and_then(|s| clean(s, 80))
            .unwrap_or("Imported".into()),
        name,
        artwork: None,
        ..base
    };
    // Step 7: every member read, the first wrong one in the order of 4.4 named.
    let mut wrong: Vec<&'static str> = Vec::new();
    if let Some(n) = get("fill") {
        let items: Option<Vec<Argb>> = match &n.value {
            Value::Text(_) => text_of(n).and_then(parse_colour).map(|c| vec![c]),
            Value::List(l) => l
                .iter()
                .take(8)
                .map(|i| text_of(i).and_then(parse_colour))
                .collect(),
            _ => None,
        };
        match items {
            Some(v) if v.is_empty() => {}
            Some(v) => d.fill = v,
            None => wrong.push("fill"),
        }
    }
    fn word<T: Copy>(
        n: Option<&Node>,
        words: &[(&str, T)],
        keep: &mut T,
        wrong: &mut Vec<&'static str>,
        m: &'static str,
    ) {
        if let Some(Node {
            value: Value::Text(t),
            ..
        }) = n
        {
            {
                match t
                    .as_ref()
                    .ok()
                    .and_then(|t| words.iter().find(|w| w.0 == t))
                {
                    Some(w) => *keep = w.1,
                    None => wrong.push(m),
                }
            }
        }
    }
    word(
        get("layout"),
        &[
            ("classic", Layout::Classic),
            ("instrument", Layout::Instrument),
        ],
        &mut d.layout,
        &mut wrong,
        "layout",
    );
    word(
        get("fillKind"),
        &[
            ("vertical", FillKind::Vertical),
            ("diagonal", FillKind::Diagonal),
            ("conic", FillKind::Conic),
        ],
        &mut d.kind,
        &mut wrong,
        "fillKind",
    );
    for m in COLOUR_MEMBERS {
        let Some(n) = get(m) else { continue };
        let Some(c) = text_of(n).and_then(parse_colour) else {
            wrong.push(m);
            continue;
        };
        match m {
            "edge" => d.edge = Some(c),
            "ink" => d.ink = c,
            "accent" => d.accent = opaque(c),
            "toggle" => d.toggle = Some(c),
            "panel" => d.panel = c,
            "sidebar" => d.sidebar = c,
            "card" => d.card = Some(c),
            "cardStrong" => d.card_strong = Some(c),
            "hover" => d.hover = Some(c),
            "selected" => d.selected = Some(c),
            "line" => d.line = Some(c),
            "windowEdge" => d.window_edge = Some(c),
            "dim" => d.dim = Some(c),
            "faint" => d.faint = Some(c),
            _ => d.shadow = Some(c),
        }
    }
    let fonts = [
        ("sans", Font::Sans),
        ("mono", Font::Mono),
        ("serif", Font::Serif),
        ("plex", Font::Plex),
        ("spectral", Font::Spectral),
    ];
    word(get("font"), &fonts, &mut d.font, &mut wrong, "font");
    if let Some(m) = wrong.first() {
        return Err(Refusal::Member(m));
    }
    let number = |name, lo: f64, hi: f64| match get(name) {
        Some(Node {
            value: Value::Number,
            raw,
        }) => raw.parse::<f64>().ok().map(|v| v.clamp(lo, hi) as f32),
        _ => None,
    };
    if let Some(v) = number("edgeWidth", 0.0, 4.0) {
        d.edge_width = Some(v);
    }
    if let Some(v) = number("corners", 0.0, 30.0) {
        d.corners = v;
    }
    if let Some(v) = number("coverShade", 0.2, 1.5) {
        d.shade = v;
    }
    let flag = |name, keep: bool| match get(name).map(|n| &n.value) {
        Some(Value::Bool(b)) => *b,
        _ => keep,
    };
    d.wash = flag("coverColors", d.wash);
    d.glow = flag("glow", d.glow);
    d.glass = flag("glass", d.glass);
    d.caps = flag("caps", d.caps);
    // Step 8.
    if alpha(d.ink) < 0xCC {
        return Err(Refusal::Transparent("ink"));
    }
    if alpha(d.panel) < if d.glass { 0x40 } else { 0x80 } {
        return Err(Refusal::Transparent("panel"));
    }
    if d.fill.iter().any(|&c| alpha(c) < 0x80) {
        return Err(Refusal::Transparent("fill"));
    }
    if contrast(d.ink, d.panel) < 2.5 {
        return Err(Refusal::TooAlike);
    }
    if text.len() > MAX_DESIGN_BYTES {
        return Err(Refusal::TooBig);
    }
    Ok(d)
}

/// The AI prompt of S8 (English in every language, LF line ends, ends after "The design I want:" and a break).
pub fn ai_prompt() -> String {
    let ids = builtin_ids().collect::<Vec<_>>().join(", ");
    AI_PROMPT.replace("{ids}", &ids)
}

const AI_PROMPT: &str = "Write a design for Holm, a notch app for Windows and Linux, as one JSON object. Holm imports it in Settings \u{203A} Design.
Only \"name\" is required. Colours are \"#RGB\", \"#RRGGBB\" or \"#AARRGGBB\" (alpha first). Keys:
- \"name\": up to 40 characters; \"description\": one short line
- \"base\": the built-in design to start from: {ids}
- \"layout\": \"classic\" (icons, round) or \"instrument\" (tools as words, small corners)
- \"fill\": the notch's colour, or a list of 2-8 colours for a gradient; \"fillKind\": \"vertical\", \"diagonal\" or \"conic\"
- \"edge\": a line around the notch and window; \"edgeWidth\": 0-4; \"glow\": true to make the edge glow
- \"ink\": text and icons; \"accent\": buttons, switches, progress; \"toggle\": switches when on, if not the accent
- \"panel\", \"sidebar\", \"card\", \"cardStrong\", \"hover\", \"selected\", \"line\", \"windowEdge\", \"dim\" (secondary text), \"faint\": the Holm window
- \"corners\": 0-30; \"glass\": true for a frosted window; \"shadow\": a hard shadow colour
- \"font\": \"sans\", \"mono\", \"serif\", \"plex\" (IBM Plex Mono) or \"spectral\" (Spectral serif); \"caps\": true for headings in capitals
- \"coverColors\": true to wash the notch in the playing song's cover colours; \"coverShade\": 0.2-1.5, how strongly that wash is darkened
Keep \"ink\" readable on \"fill\" and \"panel\". Answer with the JSON only.
The design I want:
";

// ---------------------------------------------------------------- Dot Matrix (DSN-014, S10 step 3)

/// The letters: seven rows, five bits each, left column 0x10.
#[rustfmt::skip]
const DOTS: &[(char, [u8; 7])] = &[
    ('0', [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E]), ('1', [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E]),
    ('2', [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F]), ('3', [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E]),
    ('4', [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02]), ('5', [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E]),
    ('6', [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E]), ('7', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E]), ('9', [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C]),
    ('A', [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]), ('B', [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E]),
    ('C', [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E]), ('D', [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E]),
    ('E', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F]), ('F', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10]),
    ('G', [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F]), ('H', [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]),
    ('I', [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E]), ('J', [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C]),
    ('K', [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11]), ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F]),
    ('M', [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11]), ('N', [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11]),
    ('O', [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]), ('P', [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10]),
    ('Q', [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D]), ('R', [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11]),
    ('S', [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E]), ('T', [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('U', [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]), ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04]),
    ('W', [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A]), ('X', [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11]),
    ('Y', [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04]), ('Z', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F]),
    (':', [0x00, 0x00, 0x04, 0x00, 0x04, 0x00, 0x00]), ('.', [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04]),
    (',', [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x08]), ('-', [0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00]),
    ('+', [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00]), ('/', [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10]),
    ('%', [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13]), ('\u{B0}', [0x08, 0x14, 0x08, 0x00, 0x00, 0x00, 0x00]),
    ('!', [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04]), ('?', [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04]),
    ('\'', [0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]), ('(', [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02]),
    (')', [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08]), ('\u{B7}', [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00]),
];

/// One Dot Matrix cell: a space (3 empty columns) or a letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotCell {
    Space,
    Letter(char, [u8; 7]),
}

/// Maps a text to Dot Matrix cells (S10 step 3); `None` if one character has no dots (then the normal font).
pub fn dot_matrix(s: &str) -> Option<Vec<DotCell>> {
    s.chars()
        .map(|c| {
            let c = match c {
                '\u{2013}' | '\u{2014}' => '-',
                '\u{2022}' => '\u{B7}',
                '\u{2009}' | '\u{202F}' | '\u{A0}' | ' ' => return Some(DotCell::Space),
                'a'..='z' => c.to_ascii_uppercase(),
                _ => c,
            };
            DOTS.iter()
                .find(|d| d.0 == c)
                .map(|d| DotCell::Letter(d.0, d.1))
        })
        .collect()
}

/// The columns a letter takes: digits keep all five, other letters lose their empty outer columns (DSN-014).
pub fn dot_columns(c: char, rows: [u8; 7]) -> std::ops::Range<u32> {
    let all = rows.iter().fold(0, |a, r| a | r);
    if c.is_ascii_digit() || all == 0 {
        return 0..5;
    }
    // Column 0 is bit 0x10.
    (all.leading_zeros() - 3)..(5 - all.trailing_zeros())
}

// ---------------------------------------------------------------- icons (S12 step 1)

/// Every icon-font code point the program uses (DSN-040, the 86 rows marked "yes").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Icon {
    Wifi = 0xE701,
    Bluetooth = 0xE702,
    Brightness = 0xE706,
    QuietHours = 0xE708,
    QuickNote = 0xE70B,
    Add = 0xE710,
    Cancel = 0xE711,
    Setting = 0xE713,
    Video = 0xE714,
    Mail = 0xE715,
    People = 0xE716,
    Phone = 0xE717,
    Pin = 0xE718,
    AllApps = 0xE71D,
    Microphone = 0xE720,
    Search = 0xE721,
    Camera = 0xE722,
    Send = 0xE724,
    Back = 0xE72B,
    Share = 0xE72D,
    Lock = 0xE72E,
    FavoriteStar = 0xE734,
    FavoriteStarFill = 0xE735,
    CheckMark = 0xE73E,
    FullScreen = 0xE740,
    Delete = 0xE74D,
    Mute = 0xE74F,
    KeyboardClassic = 0xE765,
    Play = 0xE768,
    Pause = 0xE769,
    ChevronRight = 0xE76C,
    Emoji2 = 0xE76E,
    Globe = 0xE774,
    Contact = 0xE77B,
    Paste = 0xE77F,
    Error = 0xE783,
    Calendar = 0xE787,
    Color = 0xE790,
    RedEye = 0xE7B3,
    Package = 0xE7B8,
    Move = 0xE7C2,
    NotificationBanner = 0xE7E7,
    PowerButton = 0xE7E8,
    TVMonitor = 0xE7F4,
    Speakers = 0xE7F5,
    Headphone = 0xE7F6,
    DeviceLaptopNoPic = 0xE7F8,
    Game = 0xE7FC,
    Location = 0xE81D,
    Recent = 0xE823,
    USB = 0xE88E,
    Clear = 0xE894,
    Download = 0xE896,
    Document = 0xE8A5,
    ViewAll = 0xE8A9,
    Shuffle = 0xE8B1,
    Folder = 0xE8B7,
    Message = 0xE8BD,
    Copy = 0xE8C8,
    TextInAScreenshot = 0xE8D2,
    Audio = 0xE8D6,
    Permissions = 0xE8D7,
    CellPhone = 0xE8EA,
    RepeatOne = 0xE8ED,
    RepeatAll = 0xE8EE,
    Calculator = 0xE8EF,
    ChatBubbles = 0xE8F2,
    NotShared = 0xE8F8,
    AddFriend = 0xE8FA,
    Stopwatch = 0xE916,
    ChromeMinimize = 0xE921,
    Streaming = 0xE93E,
    LightningBolt = 0xE945,
    Headset = 0xE95B,
    Mouse = 0xE962,
    Volume1 = 0xE993,
    Volume2 = 0xE994,
    Volume3 = 0xE995,
    FilledCircle = 0xEA3B,
    Ringer = 0xEA8F,
    Offline = 0xEB63,
    MusicNote = 0xEC4F,
    MicOff = 0xEC54,
    HardDrive = 0xEDA2,
    PenWorkspace = 0xEDC6,
    EyeDropper = 0xEF3C,
}

impl Icon {
    pub const ALL: [Icon; 86] = [
        Icon::Wifi,
        Icon::Bluetooth,
        Icon::Brightness,
        Icon::QuietHours,
        Icon::QuickNote,
        Icon::Add,
        Icon::Cancel,
        Icon::Setting,
        Icon::Video,
        Icon::Mail,
        Icon::People,
        Icon::Phone,
        Icon::Pin,
        Icon::AllApps,
        Icon::Microphone,
        Icon::Search,
        Icon::Camera,
        Icon::Send,
        Icon::Back,
        Icon::Share,
        Icon::Lock,
        Icon::FavoriteStar,
        Icon::FavoriteStarFill,
        Icon::CheckMark,
        Icon::FullScreen,
        Icon::Delete,
        Icon::Mute,
        Icon::KeyboardClassic,
        Icon::Play,
        Icon::Pause,
        Icon::ChevronRight,
        Icon::Emoji2,
        Icon::Globe,
        Icon::Contact,
        Icon::Paste,
        Icon::Error,
        Icon::Calendar,
        Icon::Color,
        Icon::RedEye,
        Icon::Package,
        Icon::Move,
        Icon::NotificationBanner,
        Icon::PowerButton,
        Icon::TVMonitor,
        Icon::Speakers,
        Icon::Headphone,
        Icon::DeviceLaptopNoPic,
        Icon::Game,
        Icon::Location,
        Icon::Recent,
        Icon::USB,
        Icon::Clear,
        Icon::Download,
        Icon::Document,
        Icon::ViewAll,
        Icon::Shuffle,
        Icon::Folder,
        Icon::Message,
        Icon::Copy,
        Icon::TextInAScreenshot,
        Icon::Audio,
        Icon::Permissions,
        Icon::CellPhone,
        Icon::RepeatOne,
        Icon::RepeatAll,
        Icon::Calculator,
        Icon::ChatBubbles,
        Icon::NotShared,
        Icon::AddFriend,
        Icon::Stopwatch,
        Icon::ChromeMinimize,
        Icon::Streaming,
        Icon::LightningBolt,
        Icon::Headset,
        Icon::Mouse,
        Icon::Volume1,
        Icon::Volume2,
        Icon::Volume3,
        Icon::FilledCircle,
        Icon::Ringer,
        Icon::Offline,
        Icon::MusicNote,
        Icon::MicOff,
        Icon::HardDrive,
        Icon::PenWorkspace,
        Icon::EyeDropper,
    ];

    pub fn char(self) -> char {
        char::from_u32(self as u32).expect("private use code point")
    }
}

/// Id, "On accent" and "Ink:panel" columns of DSN-001, which only check the computation.
#[cfg(test)]
pub(crate) fn tests_rows() -> Vec<(&'static str, Argb, f64)> {
    ROWS.iter().map(|r| (r.id, r.on_accent, r.ratio)).collect()
}
