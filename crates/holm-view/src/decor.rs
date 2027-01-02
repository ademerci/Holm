//! `DecorView` of `docs/design/winter-and-verity.md`: what the painter draws of Verity and of winter, the winter
//! colours of *Drawing measures* (DSN-018, DSN-021, DSN-026 to DSN-031) and the switch rows of the Winter page
//! (HUB-014, `docs/features/hub.md` table *Switches*).

use crate::catalogue::{Catalogue, fill};
use crate::design::Argb;

/// A catalogue text: the English key, its `{0}` and, for the greeting, the first name after ", ".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub key: &'static str,
    pub arg: Option<String>,
    pub name: Option<String>,
}

impl Text {
    pub fn plain(key: &'static str) -> Self {
        Text {
            key,
            arg: None,
            name: None,
        }
    }
    /// The text in the catalogue's language.
    pub fn say(&self, cat: &Catalogue) -> String {
        let mut s = match &self.arg {
            Some(a) => fill(cat.t(self.key), &[a]),
            None => cat.t(self.key).to_owned(),
        };
        if let Some(n) = &self.name {
            s.push_str(", ");
            s.push_str(n);
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyes {
    Open,
    Shut,
    Round,
    Happy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouth {
    Smile,
    Pout,
    Oh,
    /// The part of the yawn cue gone, 0 to 1.
    Yawn(f32),
    /// c = |sin(3 pi t)|.
    Chew(f32),
    OpenSmile,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VerityView {
    pub closed: bool,
    pub x: f32,
    pub lift: f32,
    pub angle: f32,
    pub squash: f32,
    pub gaze: f32,
    pub eyes: Eyes,
    pub mouth: Mouth,
    pub zzz: bool,
    pub hearts: Option<f32>,
    pub hat: bool,
    pub hint: Text,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flake {
    pub x: f32,
    pub y: f32,
    pub speed: f32,
    pub phase: f32,
    pub size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flakes {
    pub all: [Flake; 44],
    pub n: u8,
    /// Seconds the surface has been seen with Animations on.
    pub t: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SceneView {
    pub flakes: Option<Flakes>,
    pub edge: bool,
    pub lights: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sparkle {
    Still,
    /// Seconds since 00:00:00.
    At(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sleigh {
    Still,
    /// Progress 0 to 1.
    At(f32),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DecorView {
    pub verity_room: bool,
    pub verity: Option<VerityView>,
    /// x, height, part left (1 to 0).
    pub cookie: Option<(f32, f32, f32)>,
    /// x, y above the floor, age 0 to 1.
    pub prints: Vec<(f32, f32, f32)>,
    /// x, height above the floor line.
    pub snowball: Option<(f32, f32)>,
    pub greeting: Option<Text>,
    pub countdown: Option<Text>,
    pub village: bool,
    pub notch: Option<SceneView>,
    pub window: Option<SceneView>,
    pub sparkle: Option<Sparkle>,
    pub sleigh: Option<Sleigh>,
    pub logo_hat: bool,
    pub frost: bool,
    pub ribbon: bool,
    pub candle: bool,
}

/// Winter colours (DSN-026 to DSN-031), dark design first, light second.
pub mod colours {
    use super::Argb;
    pub const WARM: (Argb, Argb) = (0xFFFF_C17A, 0xFFA1_4A19);
    pub const WARM_INSTRUMENT: (Argb, Argb) = (0xFFFF_CB88, 0xFF9A_4A16);
    pub const GLOW: (Argb, Argb) = (0x42FF_BB6D, 0x30C4_7120);
    pub const ICE: (Argb, Argb) = (0xFFC5_E9F7, 0xFF28_6783);
    pub const CRANBERRY: (Argb, Argb) = (0xFFED_777C, 0xFFA0_2746);
    pub const EVERGREEN: (Argb, Argb) = (0xFF88_CAA9, 0xFF2B_6D5A);
    /// Ribbon stops at 0, .55, 1.
    pub const RIBBON_DARK: [Argb; 3] = [0xFFFF_B58B, 0xFFDA_5D65, 0xFFA8_425E];
    pub const RIBBON_LIGHT: [Argb; 3] = [0xFFC9_5C66, 0xFFA6_3853, 0xFF83_2F48];
    /// Verity's ball from the middle outward (at 0, .62, 1), her eyes, the shine, hearts, cookie and chips.
    pub const BALL: [Argb; 3] = [0xFFF7_E35A, 0xFFF0_D52E, 0xFFD4_A915];
    pub const EYES: Argb = 0xFF15_120A;
    pub const SHINE: Argb = 0x55FF_FAD0;
    pub const HEART: Argb = 0xFFFF_375F;
    pub const COOKIE: Argb = 0xFFD0_8A3E;
    pub const CHIP: Argb = 0xFF5A_3418;
    /// Hat crown (0, .58, 1), fold, sheen, brim and ball (0, .55, 1).
    pub const HAT_CROWN: [Argb; 3] = [0xFFFF_4B4D, 0xFFD9_203D, 0xFF99_0D2B];
    pub const HAT_FOLD: Argb = 0x85A2_0D30;
    pub const HAT_SHEEN: Argb = 0x55FF_9794;
    pub const HAT_FUR: [Argb; 3] = [0xFFFF_FEF8, 0xFFF7_F0EB, 0xFFD7_CAD0];

    pub fn pick(c: (Argb, Argb), dark: bool) -> Argb {
        if dark { c.0 } else { c.1 }
    }
}

/// What a switch row of the Winter page stores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinterSwitch {
    Bit(u8),
    LogoHat,
}

/// The 16 rows of the Winter page in order: title, description, what it stores, icon code point.
pub const WINTER_ROWS: [(&str, &str, WinterSwitch, char); 16] = [
    (
        "Falling snow",
        "Snow drifts inside Settings and the expanded notch, including during playback.",
        WinterSwitch::Bit(0),
        '\u{E708}',
    ),
    (
        "Snow along the bottom",
        "A thin layer of snow along the bottom of Settings and the open notch.",
        WinterSwitch::Bit(1),
        '\u{E708}',
    ),
    (
        "Match local weather",
        "Adjust falling snow to the weather Holm already shows.",
        WinterSwitch::Bit(2),
        '\u{E706}',
    ),
    (
        "Warm string lights",
        "Steady amber lights along the top edges of Settings and the open notch.",
        WinterSwitch::Bit(3),
        '\u{E734}',
    ),
    (
        "Santa hat",
        "Put a red Santa hat on the Holm icon in the sidebar.",
        WinterSwitch::LogoHat,
        '\u{E734}',
    ),
    (
        "Verity's Santa hat",
        "Put a Santa hat on Verity when Verity is enabled.",
        WinterSwitch::Bit(5),
        '\u{E734}',
    ),
    (
        "Verity's paw prints",
        "Verity leaves little tracks when animations are enabled.",
        WinterSwitch::Bit(6),
        '\u{E76E}',
    ),
    (
        "Verity's snowball",
        "Pet Verity to toss a tiny snowball when animations are enabled.",
        WinterSwitch::Bit(7),
        '\u{E76E}',
    ),
    (
        "Winter village",
        "Light up a row of tiny houses below the clock.",
        WinterSwitch::Bit(8),
        '\u{E734}',
    ),
    (
        "New Year's countdown",
        "Count down to local midnight on December 31.",
        WinterSwitch::Bit(9),
        '\u{E916}',
    ),
    (
        "Midnight sparkle",
        "Show a short sparkle at the start of January 1.",
        WinterSwitch::Bit(10),
        '\u{E734}',
    ),
    (
        "Christmas Eve sleigh",
        "A sleigh crosses the first time you open the notch on December 24.",
        WinterSwitch::Bit(11),
        '\u{E734}',
    ),
    (
        "Winter music colors",
        "Blend the album art's accent with an icy tint.",
        WinterSwitch::Bit(12),
        '\u{E790}',
    ),
    (
        "Frosted progress bar",
        "Add a rim of frost to the expanded player's seek bar.",
        WinterSwitch::Bit(13),
        '\u{E8D6}',
    ),
    (
        "Beam transfer ribbon",
        "Turn the Beam transfer progress bar into a festive ribbon.",
        WinterSwitch::Bit(14),
        '\u{E724}',
    ),
    (
        "Timer candle",
        "Show a small candle on Holm timers and Focumon focus sessions.",
        WinterSwitch::Bit(15),
        '\u{E916}',
    ),
];

/// The page's title, subtitle and line (W4).
pub const WINTER_PAGE: [&str; 3] = [
    "Winter",
    "Choose winter effects for any design.",
    "Winter effects show in December.",
];

/// `WinterFeatures` default: every bit 0 to 15 but the unused bit 4.
pub const WINTER_DEFAULT: i32 = 65519;

/// *Reset to defaults* of the page: all 16 on; bit 4 and bits above 15 are kept as read (W2).
pub fn winter_reset(bits: i32) -> (i32, bool) {
    ((bits & !WINTER_DEFAULT) | WINTER_DEFAULT, true)
}
