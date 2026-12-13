use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::diag::Diag;
use crate::security::SecurityGuards;
use crate::settings::AppSettings;

/// One look for the notch and the Holm window: its surfaces, ink, accent, corners and type.
/// Colours are ARGB (`0xAARRGGBB`).
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The instrument layout: tools as words, small corners, plain lists, no greeting.
    pub instrument: bool,
    /// The cover's colours wash the notch and the sky glows in it; off, the notch keeps its own fill.
    pub wash: bool,
    /// How dark the cover wash is (1 as the classic look, less is brighter).
    pub shade: f64,

    // The notch
    pub fill: Vec<u32>,
    /// `"vertical"`, `"diagonal"` or `"conic"` when `fill` has more than one colour.
    pub fill_kind: String,
    /// A line around the notch and the window, or 0.
    pub edge: u32,
    pub edge_width: f64,
    /// The edge glows.
    pub glow: bool,
    /// Text and icons.
    pub ink: u32,

    // Both
    pub accent: u32,
    /// Switches when on, if not the accent.
    pub toggle: Option<u32>,

    // The Holm window
    pub panel: u32,
    pub sidebar: u32,
    pub card: Option<u32>,
    pub card_strong: Option<u32>,
    pub hover: Option<u32>,
    pub selected: Option<u32>,
    pub line: Option<u32>,
    pub window_edge: Option<u32>,
    pub dim: Option<u32>,
    pub faint: Option<u32>,
    /// The window's corners; the rows' corners follow.
    pub corners: f64,
    /// The window is frosted glass where the system can blur, see-through elsewhere.
    pub glass: bool,
    /// A hard shadow under the window, or 0.
    pub shadow: u32,
    /// `"sans"`, `"mono"`, `"serif"`, `"plex"` (IBM Plex Mono) or `"spectral"`.
    pub font: String,
    /// Headings and tool words in capitals.
    pub caps: bool,
    /// Imported from a file (the file's path), or `None` when built in.
    pub source: Option<String>,
}

impl Default for Design {
    fn default() -> Self {
        Self {
            id: "classic".to_string(),
            name: "Classic".to_string(),
            description: String::new(),
            instrument: false,
            wash: true,
            shade: 1.0,
            fill: vec![0xFF000000],
            fill_kind: "vertical".to_string(),
            edge: 0,
            edge_width: 1.5,
            glow: false,
            ink: 0xFFFFFFFF,
            accent: 0xFF0A84FF,
            toggle: None,
            panel: 0xFA1E1E20,
            sidebar: 0xFF171719,
            card: None,
            card_strong: None,
            hover: None,
            selected: None,
            line: None,
            window_edge: None,
            dim: None,
            faint: None,
            corners: 14.0,
            glass: false,
            shadow: 0,
            font: "sans".to_string(),
            caps: false,
            source: None,
        }
    }
}

impl Design {
    pub fn card_color(&self) -> u32 {
        self.card.unwrap_or_else(|| Designs::with_alpha(self.ink, 0x14))
    }

    pub fn card_strong_color(&self) -> u32 {
        self.card_strong
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x1F))
    }

    pub fn hover_color(&self) -> u32 {
        self.hover
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x10))
    }

    pub fn selected_color(&self) -> u32 {
        self.selected
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x26))
    }

    pub fn line_color(&self) -> u32 {
        self.line
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x14))
    }

    pub fn window_edge_color(&self) -> u32 {
        self.window_edge.unwrap_or_else(|| {
            if self.edge != 0 {
                self.edge
            } else {
                Designs::with_alpha(self.ink, 0x2E)
            }
        })
    }

    pub fn dim_color(&self) -> u32 {
        self.dim
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x99))
    }

    pub fn faint_color(&self) -> u32 {
        self.faint
            .unwrap_or_else(|| Designs::with_alpha(self.ink, 0x66))
    }

    pub fn toggle_color(&self) -> u32 {
        self.toggle.unwrap_or(self.accent)
    }

    pub fn is_dark(&self) -> bool {
        Designs::luminance(self.ink) > 0.5
    }
}

static BUILT_IN: LazyLock<Vec<Design>> = LazyLock::new(|| {
    vec![
        Design {
            id: "classic".into(),
            name: "Classic".into(),
            description: "Holm as it always was: black, round, the cover's colours".into(),
            toggle: Some(0xFF30D158),
            ..Default::default()
        },
        Design {
            id: crate::winter::Winter::DESIGN_ID.into(),
            name: "Festive".into(),
            description: "Midnight-blue surfaces and frosted accents".into(),
            fill: vec![0xFF20394F, 0xFF111B2D],
            ink: 0xFFF3F8FF,
            accent: 0xFFB7E5F4,
            toggle: Some(0xFF86CFAF),
            edge: 0xFF36556D,
            edge_width: 1.0,
            panel: 0xFF142235,
            sidebar: 0xFF101B2B,
            card: Some(0xFF20324A),
            selected: Some(0xFF304C63),
            line: Some(0xFF3C5369),
            dim: Some(0xFFB5C6D8),
            faint: Some(0xFF96AAC2),
            ..Default::default()
        },
        Design {
            id: "instrument".into(),
            name: "Instrument".into(),
            description: "Black with white ink, small corners, tools as words".into(),
            instrument: true,
            wash: false,
            ink: 0xFFF2F2F2,
            accent: 0xFFF2F2F2,
            panel: 0xFF0B0B0C,
            sidebar: 0xFF000000,
            window_edge: Some(0xFF26272A),
            card: Some(0xFF141416),
            card_strong: Some(0xFF1C1D20),
            hover: Some(0xFF121214),
            selected: Some(0xFF1C1D20),
            line: Some(0xFF26272A),
            dim: Some(0xFF8A8C91),
            faint: Some(0xFF5C5E63),
            corners: 4.0,
            ..Default::default()
        },
        Design {
            id: "frosted".into(),
            name: "Frosted Glass".into(),
            description: "Milky glass the desktop shimmers through".into(),
            wash: false,
            fill: vec![0xC0343A48, 0xA8202430],
            edge: 0x59FFFFFF,
            edge_width: 1.0,
            accent: 0xFF7FB2FF,
            panel: 0xB8262A34,
            sidebar: 0x40FFFFFF,
            card: Some(0x1FFFFFFF),
            corners: 18.0,
            glass: true,
            ..Default::default()
        },
        Design {
            id: "neon".into(),
            name: "Neon".into(),
            description: "Glowing lines instead of surfaces".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF07040D],
            edge: 0xFFFF2BD6,
            edge_width: 1.5,
            glow: true,
            ink: 0xFFE9E4FF,
            accent: 0xFF22F0FF,
            panel: 0xFF07040D,
            sidebar: 0xFF0B0614,
            card: Some(0x00000000),
            line: Some(0x5522F0FF),
            dim: Some(0xFFA99BD6),
            corners: 10.0,
            caps: true,
            ..Default::default()
        },
        Design {
            id: "paper".into(),
            name: "Paper".into(),
            description: "Light and warm like paper, serif headings".into(),
            wash: false,
            fill: vec![0xFFFBF8F2],
            ink: 0xFF2B2724,
            accent: 0xFFC2410C,
            panel: 0xFFFBF8F2,
            sidebar: 0xFFF3EEE5,
            card: Some(0xFFFFFFFF),
            line: Some(0xFFECE5D8),
            window_edge: Some(0xFFE3DBCC),
            dim: Some(0xFF7A6F63),
            font: "serif".into(),
            ..Default::default()
        },
        Design {
            id: "terminal".into(),
            name: "Terminal".into(),
            description: "Everything in monospace, green on black".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF020402],
            edge: 0xFF1D5A2E,
            edge_width: 1.0,
            ink: 0xFF39FF7A,
            accent: 0xFF39FF7A,
            panel: 0xFF020402,
            sidebar: 0xFF030803,
            card: Some(0x00000000),
            line: Some(0xFF1D5A2E),
            dim: Some(0xFF1FAE4F),
            corners: 0.0,
            font: "mono".into(),
            ..Default::default()
        },
        Design {
            id: "brutalist".into(),
            name: "Brutalist".into(),
            description: "Thick black lines, hard shadows, loud".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFFFFFFFF],
            edge: 0xFF000000,
            edge_width: 3.0,
            ink: 0xFF000000,
            accent: 0xFFFF4D00,
            panel: 0xFFFFFFFF,
            sidebar: 0xFFF4E04D,
            card: Some(0xFFFFFFFF),
            line: Some(0xFF000000),
            dim: Some(0xFF333333),
            faint: Some(0xFF555555),
            selected: Some(0xFFFF4D00),
            corners: 0.0,
            shadow: 0xFF000000,
            caps: true,
            ..Default::default()
        },
        Design {
            id: "aurora".into(),
            name: "Aurora".into(),
            description: "Northern lights in the notch, very round".into(),
            wash: false,
            fill: vec![0xFF00785A, 0xFF036A9A, 0xFF6A1590, 0xFF9A4410, 0xFF00785A],
            fill_kind: "conic".into(),
            accent: 0xFF03E1FF,
            panel: 0xFF0B0C16,
            sidebar: 0xFF080912,
            card: Some(0x0DFFFFFF),
            corners: 22.0,
            ..Default::default()
        },
        Design {
            id: "liquid".into(),
            name: "Prism Glass".into(),
            description: "Silver glass, polished edges and clear lens controls".into(),
            wash: false,
            fill: vec![0xCCF4F7FB, 0xB6E7EBF1, 0xC2DDE4EE],
            window_edge: Some(0x805F6E80),
            ink: 0xFF121A24,
            accent: 0xFF005CAA,
            toggle: Some(0xFF249552),
            dim: Some(0xFF273344),
            faint: Some(0xFF303E4E),
            panel: 0xCDE8ECF1,
            sidebar: 0x3CF9FCFF,
            card: Some(0x40FFFFFF),
            card_strong: Some(0x64FFFFFF),
            hover: Some(0x201A507D),
            selected: Some(0x385577A1),
            line: Some(0x30415570),
            corners: 24.0,
            glass: true,
            ..Default::default()
        },
        Design {
            id: "material".into(),
            name: "Material".into(),
            description: "Soft pastel surfaces, thick bars, pill buttons".into(),
            wash: false,
            fill: vec![0xFFE8DEF8],
            ink: 0xFF1D192B,
            accent: 0xFF6750A4,
            panel: 0xFFF7F2FA,
            sidebar: 0xFFF3EDF7,
            card: Some(0xFFECE6F0),
            selected: Some(0xFFE8DEF8),
            line: Some(0x00000000),
            dim: Some(0xFF49454F),
            corners: 28.0,
            ..Default::default()
        },
        Design {
            id: "mica".into(),
            name: "Mica".into(),
            description: "Tinted like Windows 11, small corners, a line for the accent".into(),
            wash: false,
            fill: vec![0xE6202834],
            edge: 0x14FFFFFF,
            edge_width: 1.0,
            accent: 0xFF60CDFF,
            panel: 0xD8202834,
            sidebar: 0x14FFFFFF,
            card: Some(0x0DFFFFFF),
            corners: 8.0,
            glass: true,
            ..Default::default()
        },
        Design {
            id: "dotmatrix".into(),
            name: "Dot Matrix".into(),
            description: "Black and white, wide capitals, one red dot".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF000000],
            edge: 0xFF2A2A2A,
            edge_width: 1.0,
            ink: 0xFFFFFFFF,
            accent: 0xFFD71921,
            toggle: Some(0xFFFFFFFF),
            panel: 0xFF000000,
            sidebar: 0xFF000000,
            card: Some(0x00000000),
            line: Some(0xFF2A2A2A),
            dim: Some(0xFF8A8A8A),
            corners: 16.0,
            font: "mono".into(),
            caps: true,
            ..Default::default()
        },
        Design {
            id: "hardware".into(),
            name: "Hardware".into(),
            description: "Industrial grey, orange keys, tiny labels".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFFE4E4DF],
            ink: 0xFF1A1A1A,
            accent: 0xFFFF5A00,
            panel: 0xFFE4E4DF,
            sidebar: 0xFFD6D6D0,
            card: Some(0x00000000),
            line: Some(0xFFC5C5BF),
            selected: Some(0xFFFF5A00),
            dim: Some(0xFF5A5A55),
            corners: 6.0,
            font: "mono".into(),
            caps: true,
            ..Default::default()
        },
        Design {
            id: "aero".into(),
            name: "Frutiger Aero".into(),
            description: "Blue skies, green hills and glossy water bubbles".into(),
            wash: false,
            fill: vec![0xFF74CEFF, 0xFFCEF8FF, 0xFF83E6FA, 0xFF36B8EA],
            edge: 0xFFE2FCFF,
            edge_width: 1.0,
            ink: 0xFF0A2B43,
            accent: 0xFF075C9D,
            toggle: Some(0xFF437D14),
            panel: 0xFFDFF6FF,
            sidebar: 0xFF9DE4FA,
            card: Some(0xFFF4FCFF),
            card_strong: Some(0xFFC0EBFF),
            hover: Some(0xFFD6F6FF),
            selected: Some(0xFFC7F48A),
            line: Some(0xFF8EC6D9),
            window_edge: Some(0xFF4D9AC2),
            dim: Some(0xFF214A63),
            faint: Some(0xFF315870),
            corners: 16.0,
            ..Default::default()
        },
        Design {
            id: "retro98".into(),
            name: "Retro 98".into(),
            description: "Grey 3D edges and a blue title bar".into(),
            wash: false,
            fill: vec![0xFFC0C0C0],
            edge: 0xFF808080,
            edge_width: 2.0,
            ink: 0xFF000000,
            accent: 0xFF000080,
            panel: 0xFFC0C0C0,
            sidebar: 0xFFFFFFFF,
            card: Some(0xFFC0C0C0),
            selected: Some(0xFFA6CAF0),
            line: Some(0xFF808080),
            window_edge: Some(0xFFFFFFFF),
            dim: Some(0xFF404040),
            faint: Some(0xFF707070),
            corners: 0.0,
            font: "sans".into(),
            ..Default::default()
        },
        Design {
            id: "pocket".into(),
            name: "Pocket".into(),
            description: "Four greens and a pixel feel".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF9BBC0F],
            edge: 0xFF306230,
            edge_width: 3.0,
            ink: 0xFF0F380F,
            accent: 0xFF0F380F,
            panel: 0xFF9BBC0F,
            sidebar: 0xFF8BAC0F,
            card: Some(0x00000000),
            line: Some(0xFF306230),
            selected: Some(0xFF8BAC0F),
            dim: Some(0xFF306230),
            faint: Some(0xFF4E7A2A),
            corners: 0.0,
            shadow: 0xFF0F380F,
            font: "mono".into(),
            caps: true,
            ..Default::default()
        },
        Design {
            id: "album".into(),
            name: "Album".into(),
            description: "The cover's colours flow strongly into the notch".into(),
            wash: true,
            shade: 0.55,
            fill: vec![0xFF121212],
            accent: 0xFF1ED760,
            panel: 0xFF181818,
            sidebar: 0xFF000000,
            card: Some(0xFF242424),
            selected: Some(0xFF282828),
            dim: Some(0xFFB3B3B3),
            corners: 10.0,
            ..Default::default()
        },
        Design {
            id: "blueprint".into(),
            name: "Blueprint".into(),
            description: "Cyan drafting lines on engineer’s blue, with monospaced labels".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF183D68],
            edge: 0xFF739FC5,
            edge_width: 1.0,
            ink: 0xFFE6F5FC,
            accent: 0xFFA8EDFF,
            panel: 0xFF163557,
            sidebar: 0xFF102C4C,
            card: Some(0xFF1C4063),
            selected: Some(0xFF28547A),
            line: Some(0xFF456A8D),
            dim: Some(0xFFB2CFDF),
            faint: Some(0xFF9DBBCC),
            corners: 3.0,
            font: "plex".into(),
            caps: true,
            ..Default::default()
        },
        Design {
            id: "matcha".into(),
            name: "Matcha".into(),
            description: "Pale celadon, forest-green ink and rounded ceramic surfaces".into(),
            wash: false,
            fill: vec![0xFFE8EED7, 0xFFC4D7B5],
            ink: 0xFF203C30,
            accent: 0xFF35634A,
            panel: 0xFFE6EDDD,
            sidebar: 0xFFD1DECB,
            card: Some(0xFFF3F5EA),
            selected: Some(0xFFBED4B7),
            line: Some(0xFFA7BEA4),
            dim: Some(0xFF405B4C),
            faint: Some(0xFF516958),
            corners: 26.0,
            ..Default::default()
        },
        Design {
            id: "kiln".into(),
            name: "Kiln".into(),
            description: "Fired clay, cream lettering and a copper lip".into(),
            wash: false,
            fill: vec![0xFF713E32, 0xFF4B2924, 0xFF392625],
            fill_kind: "diagonal".into(),
            edge: 0xFFCC8966,
            edge_width: 1.0,
            ink: 0xFFFFEFDF,
            accent: 0xFFFFBA86,
            panel: 0xFF432B27,
            sidebar: 0xFF34231F,
            card: Some(0xFF53352E),
            selected: Some(0xFF70483A),
            line: Some(0xFF825B4C),
            dim: Some(0xFFE5C6B4),
            faint: Some(0xFFCFAE9D),
            corners: 12.0,
            ..Default::default()
        },
        Design {
            id: "nocturne".into(),
            name: "Nocturne".into(),
            description: "Plum velvet with lavender serif type".into(),
            wash: false,
            fill: vec![0xFF392B46, 0xFF221D32],
            ink: 0xFFF0E6F9,
            accent: 0xFFD6B2EE,
            panel: 0xFF2C2438,
            sidebar: 0xFF221D2E,
            card: Some(0xFF393044),
            selected: Some(0xFF50405F),
            line: Some(0xFF5B4969),
            dim: Some(0xFFCCBFD6),
            faint: Some(0xFFB7A7C5),
            corners: 18.0,
            font: "spectral".into(),
            ..Default::default()
        },
        Design {
            id: "signalbox".into(),
            name: "Signal Box".into(),
            description: "Enamel yellow, square keys and railway-red switches".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFFFFD65C],
            edge: 0xFF332C21,
            edge_width: 2.0,
            ink: 0xFF241F19,
            accent: 0xFF9F2B1E,
            panel: 0xFFFFE6A2,
            sidebar: 0xFFF6C954,
            card: Some(0xFFFFF0C8),
            selected: Some(0xFFF0BB46),
            line: Some(0xFF907740),
            dim: Some(0xFF554731),
            faint: Some(0xFF685737),
            corners: 2.0,
            shadow: 0xFF493820,
            caps: true,
            ..Default::default()
        },
        Design {
            id: "marginnotes".into(),
            name: "Margin Notes".into(),
            description: "Terracotta margin rules on warm ivory, with bookish serif type".into(),
            wash: false,
            fill: vec![0xFFF7F2E9, 0xFFEDE3D5],
            edge: 0xFFB9987F,
            edge_width: 1.0,
            ink: 0xFF302923,
            accent: 0xFFA24429,
            panel: 0xFFF7F3EA,
            sidebar: 0xFFECE4D7,
            card: Some(0xFFFCFAF4),
            selected: Some(0xFFE9D4BF),
            line: Some(0xFFD5C4AF),
            dim: Some(0xFF5F5146),
            faint: Some(0xFF726254),
            corners: 10.0,
            font: "spectral".into(),
            ..Default::default()
        },
        Design {
            id: "commanddeck".into(),
            name: "Command Deck".into(),
            description: "Graphite panels, blue cursor marks and monospaced tool labels".into(),
            instrument: true,
            wash: false,
            fill: vec![0xFF232932, 0xFF14171D],
            edge: 0xFF526475,
            edge_width: 1.0,
            ink: 0xFFE8EEF5,
            accent: 0xFF8CC8FF,
            panel: 0xFF191D24,
            sidebar: 0xFF12151A,
            card: Some(0xFF20262F),
            selected: Some(0xFF2F4053),
            line: Some(0xFF384350),
            dim: Some(0xFFB6C1CF),
            faint: Some(0xFF96A7BA),
            corners: 6.0,
            font: "plex".into(),
            ..Default::default()
        },
    ]
});

/// The built-in designs and imported custom designs (`designs/*.json`).
pub struct Designs;

impl Designs {
    pub const MAX_FILE_BYTES: usize = 64 * 1024;
    pub const MAX_IMPORTED_FILES: usize = 64;
    pub const MAX_JSON_DEPTH: usize = 8;

    pub fn folder() -> PathBuf {
        Diag::folder().join("designs")
    }

    pub fn built_in() -> &'static [Design] {
        &BUILT_IN
    }

    /// Finds a design by `id` (case-insensitive) among `built_in` then `imported`, falling back to Classic.
    pub fn find(id: Option<&str>, imported: &[Design]) -> Design {
        if let Some(id) = id {
            for d in BUILT_IN.iter().chain(imported.iter()) {
                if d.id.eq_ignore_ascii_case(id) {
                    return d.clone();
                }
            }
        }
        BUILT_IN[0].clone()
    }

    /// The active design from `settings`, loading `designs/*.json` if a `custom-*` design is chosen
    /// and applying `settings.accent_color` if valid.
    pub fn current(settings: &AppSettings) -> Design {
        Self::current_in(settings, &Self::folder())
    }

    pub fn current_in(settings: &AppSettings, designs_folder: &Path) -> Design {
        let id = if settings.design.is_empty() {
            if settings.instrument_look {
                "instrument"
            } else {
                "classic"
            }
        } else {
            settings.design.as_str()
        };
        let imported = if id.starts_with("custom-") {
            Self::load_imported_in(designs_folder)
        } else {
            Vec::new()
        };
        let mut design = Self::find(Some(id), &imported);
        if let Some(accent) = Self::try_color(&settings.accent_color) {
            design.accent = accent | 0xFF000000;
            design.toggle = None;
        }
        design
    }

    pub fn load_imported() -> Vec<Design> {
        Self::load_imported_in(&Self::folder())
    }

    /// The designs imported into `folder`; a broken or symlinked file is skipped.
    pub fn load_imported_in(folder: &Path) -> Vec<Design> {
        let mut list = Vec::new();
        if SecurityGuards::is_link(folder) {
            return list;
        }
        let Ok(entries) = fs::read_dir(folder) else {
            return list;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|de| de.path()))
            .filter(|p| {
                p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            })
            .collect();
        files.sort_by_key(|a| a.to_string_lossy().to_ascii_lowercase());

        // Broken files count too: at most twice the cap is looked at.
        for file in files.into_iter().take(Self::MAX_IMPORTED_FILES * 2) {
            if list.len() >= Self::MAX_IMPORTED_FILES {
                break;
            }
            if SecurityGuards::is_link(&file) {
                continue;
            }
            let Ok(meta) = fs::metadata(&file) else {
                continue;
            };
            if meta.is_dir() || meta.len() > Self::MAX_FILE_BYTES as u64 {
                continue;
            }
            let Ok(json) = fs::read_to_string(&file) else {
                continue;
            };
            if let Ok(mut design) = Self::parse(&json) {
                design.source = Some(file.to_string_lossy().into_owned());
                list.push(design);
            }
        }
        list
    }

    pub fn import(path: &Path) -> Result<Design, String> {
        Self::import_into(path, &Self::folder())
    }

    pub fn import_into(path: &Path, designs_folder: &Path) -> Result<Design, String> {
        if path.to_string_lossy().trim().is_empty() || SecurityGuards::is_link(path) {
            return Err("Holm couldn't read the file.".to_string());
        }
        let meta = fs::metadata(path)
            .ok()
            .filter(|meta| !meta.is_dir())
            .ok_or_else(|| "Holm couldn't read the file.".to_string())?;
        if meta.len() > Self::MAX_FILE_BYTES as u64 {
            return Err("The file is too big for a design (64 KB at most).".to_string());
        }
        let json = fs::read_to_string(path)
            .map_err(|e| format!("Holm couldn't read the file: {e}"))?;
        let mut design = Self::parse(&json)?;
        SecurityGuards::ensure_private_directory(designs_folder)
            .map_err(|e| format!("Holm couldn't read the file: {e}"))?;
        let target = designs_folder.join(format!("{}.json", design.id));
        SecurityGuards::write_private_file(&target, json.as_bytes())
            .map_err(|e| format!("Holm couldn't read the file: {e}"))?;
        design.source = Some(target.to_string_lossy().into_owned());
        Ok(design)
    }

    /// Parses a JSON/JSONC design file (supporting `//` and `/* */` comments, trailing commas,
    /// max depth 8) with clamping and contrast >= 2.5 validation.
    pub fn parse(json: &str) -> Result<Design, String> {
        let cleaned = strip_jsonc_and_check_depth(json, Self::MAX_JSON_DEPTH)
            .map_err(|e| format!("This isn't valid JSON: {e}"))?;
        let root: serde_json::Value = serde_json::from_str(&cleaned)
            .map_err(|e| format!("This isn't valid JSON: {e}"))?;

        let Some(obj) = root.as_object() else {
            return Err("A design is a JSON object: { \"name\": \"…\", … }.".to_string());
        };

        let Some(name) = clean_label(str_prop(obj, "name"), 40) else {
            return Err("The design needs a \"name\".".to_string());
        };

        let base_id = str_prop(obj, "base");
        if let Some(b) = base_id
            && !BUILT_IN.iter().any(|d| d.id == b)
        {
            let allowed: Vec<&str> = BUILT_IN.iter().map(|d| d.id.as_str()).collect();
            return Err(format!("\"base\" must be one of: {}.", allowed.join(", ")));
        }

        let mut d = Self::find(Some(base_id.unwrap_or("classic")), &[]);
        let slug_raw: String = name
            .chars()
            .map(|c| if c == '\u{0130}' { 'i' } else { c })
            .flat_map(char::to_lowercase)
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug_raw.trim_matches('-');
        d.id = format!("custom-{}", if slug.is_empty() { "design" } else { slug });
        d.name = name;
        d.description =
            clean_label(str_prop(obj, "description"), 80).unwrap_or_else(|| "Imported".to_string());

        let mut bad: Option<&str> = None;

        fn parse_color(
            obj: &serde_json::Map<String, serde_json::Value>,
            key: &'static str,
            fallback: u32,
            bad: &mut Option<&'static str>,
        ) -> u32 {
            let Some(v) = obj.get(key) else {
                return fallback;
            };
            if let Some(s) = v.as_str()
                && let Some(c) = Designs::try_color(s)
            {
                return c;
            }
            bad.get_or_insert(key);
            fallback
        }

        fn parse_opt_color(
            obj: &serde_json::Map<String, serde_json::Value>,
            key: &'static str,
            fallback: Option<u32>,
            bad: &mut Option<&'static str>,
        ) -> Option<u32> {
            let Some(v) = obj.get(key) else {
                return fallback;
            };
            if let Some(s) = v.as_str()
                && let Some(c) = Designs::try_color(s)
            {
                return Some(c);
            }
            bad.get_or_insert(key);
            fallback
        }

        let num = |key: &str, fallback: f64, min: f64, max: f64| -> f64 {
            obj.get(key)
                .and_then(|v| v.as_f64())
                .map(|n| n.clamp(min, max))
                .unwrap_or(fallback)
        };

        let flag = |key: &str, fallback: bool| -> bool {
            obj.get(key).and_then(|v| v.as_bool()).unwrap_or(fallback)
        };

        fn parse_pick(
            obj: &serde_json::Map<String, serde_json::Value>,
            key: &'static str,
            fallback: &str,
            allowed: &[&str],
            bad: &mut Option<&'static str>,
        ) -> String {
            let Some(s) = str_prop(obj, key) else {
                return fallback.to_string();
            };
            if allowed.contains(&s) {
                return s.to_string();
            }
            bad.get_or_insert(key);
            fallback.to_string()
        }

        let mut fill = d.fill.clone();
        if let Some(f) = obj.get("fill") {
            let items: Vec<&serde_json::Value> = match f.as_array() {
                Some(arr) => arr.iter().take(8).collect(),
                None => vec![f],
            };
            let mut parsed = Vec::new();
            for item in items {
                if let Some(s) = item.as_str()
                    && let Some(c) = Self::try_color(s)
                {
                    parsed.push(c);
                } else {
                    bad.get_or_insert("fill");
                }
            }
            if !parsed.is_empty() {
                fill = parsed;
            }
        }

        let current_layout = if d.instrument { "instrument" } else { "classic" };
        let layout = parse_pick(obj, "layout", current_layout, &["classic", "instrument"], &mut bad);
        d.instrument = layout == "instrument";
        d.wash = flag("coverColors", d.wash);
        d.fill = fill;
        d.fill_kind = parse_pick(
            obj,
            "fillKind",
            &d.fill_kind,
            &["vertical", "diagonal", "conic"],
            &mut bad,
        );
        d.edge = parse_color(obj, "edge", d.edge, &mut bad);
        d.edge_width = num("edgeWidth", d.edge_width, 0.0, 4.0);
        d.glow = flag("glow", d.glow);
        d.ink = parse_color(obj, "ink", d.ink, &mut bad);
        d.accent = parse_color(obj, "accent", d.accent, &mut bad) | 0xFF000000;
        d.toggle = parse_opt_color(obj, "toggle", d.toggle, &mut bad);
        d.panel = parse_color(obj, "panel", d.panel, &mut bad);
        d.sidebar = parse_color(obj, "sidebar", d.sidebar, &mut bad);
        d.card = parse_opt_color(obj, "card", d.card, &mut bad);
        d.card_strong = parse_opt_color(obj, "cardStrong", d.card_strong, &mut bad);
        d.hover = parse_opt_color(obj, "hover", d.hover, &mut bad);
        d.selected = parse_opt_color(obj, "selected", d.selected, &mut bad);
        d.line = parse_opt_color(obj, "line", d.line, &mut bad);
        d.window_edge = parse_opt_color(obj, "windowEdge", d.window_edge, &mut bad);
        d.dim = parse_opt_color(obj, "dim", d.dim, &mut bad);
        d.faint = parse_opt_color(obj, "faint", d.faint, &mut bad);
        d.corners = num("corners", d.corners, 0.0, 30.0);
        d.glass = flag("glass", d.glass);
        d.shadow = parse_color(obj, "shadow", d.shadow, &mut bad);
        d.font = parse_pick(
            obj,
            "font",
            &d.font,
            &["sans", "mono", "serif", "plex", "spectral"],
            &mut bad,
        );
        d.caps = flag("caps", d.caps);
        d.shade = num("coverShade", d.shade, 0.2, 1.5);

        if let Some(bad_key) = bad {
            return Err(format!(
                "\"{bad_key}\" isn't valid. Colours look like \"#1E1E20\" or \"#CC1E1E20\"."
            ));
        }
        if (d.ink >> 24) < 0xCC {
            return Err("\"ink\" is too transparent to read.".to_string());
        }
        if (!d.glass && (d.panel >> 24) < 0x80) || (d.glass && (d.panel >> 24) < 0x40) {
            return Err("\"panel\" is too transparent to read.".to_string());
        }
        if d.fill.iter().any(|c| (c >> 24) < 0x80) {
            return Err("\"fill\" is too transparent to read.".to_string());
        }
        if Self::contrast(d.ink, d.panel) < 2.5 {
            return Err("\"ink\" and \"panel\" are too alike to read.".to_string());
        }
        Ok(d)
    }

    /// Parses `#RGB`, `#RRGGBB`, or `#AARRGGBB` as ARGB `u32`.
    pub fn try_color(text: &str) -> Option<u32> {
        let hex = text.strip_prefix('#')?;
        if !matches!(hex.len(), 3 | 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(hex, 16).ok()?;
        let argb = match hex.len() {
            3 => {
                0xFF000000
                    | (((v >> 8) & 0xF) * 0x11) << 16
                    | (((v >> 4) & 0xF) * 0x11) << 8
                    | ((v & 0xF) * 0x11)
            }
            6 => 0xFF000000 | v,
            8 => v,
            _ => return None,
        };
        Some(argb)
    }

    pub const fn with_alpha(argb: u32, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | (argb & 0x00FF_FFFF)
    }

    /// WCAG relative luminance (0 black .. 1 white), alpha ignored.
    pub fn luminance(argb: u32) -> f64 {
        fn lin(c: u32) -> f64 {
            let s = c as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin((argb >> 16) & 0xFF)
            + 0.7152 * lin((argb >> 8) & 0xFF)
            + 0.0722 * lin(argb & 0xFF)
    }

    pub fn contrast(a: u32, b: u32) -> f64 {
        let la = Self::luminance(a);
        let lb = Self::luminance(b);
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// White or near-black, whichever reads better on `argb`.
    pub fn on_color(argb: u32) -> u32 {
        if Self::contrast(argb, 0xFFFFFFFF) >= 3.0 {
            0xFFFFFFFF
        } else {
            0xFF0B0B0C
        }
    }
}

fn str_prop<'a>(obj: &'a serde_json::Map<String, serde_json::Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(|v| v.as_str())
}

/// A label without control or invisible formatting characters (bidi overrides, zero-width
/// marks), cut to `max` UTF-16 units and trimmed; `None` when nothing is left.
fn clean_label(s: Option<&str>, max: usize) -> Option<String> {
    let s = s.filter(|s| !s.trim().is_empty())?;
    let mut clean = String::new();
    let mut units = 0;
    for c in s.chars() {
        if c.is_control() || is_bmp_format_char(c) {
            continue;
        }
        if units + c.len_utf16() > max {
            break;
        }
        clean.push(c);
        units += c.len_utf16();
        if units >= max {
            break;
        }
    }
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_string())
}

/// Unicode category Format (Cf) in the basic plane: what .NET's per-`char` check sees.
fn is_bmp_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// Strips `//` and `/* */` comments and trailing commas before `}` / `]`, while enforcing `max_depth`.
fn strip_jsonc_and_check_depth(input: &str, max_depth: usize) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut depth: usize = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            let ch = input[i..].chars().next().unwrap();
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += ch.len_utf8();
            continue;
        }

        if b == b'"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err("Unterminated block comment.".to_string());
                }
                continue;
            }
        }

        if b == b'{' || b == b'[' {
            depth += 1;
            if depth > max_depth {
                return Err(format!("Maximum JSON depth of {max_depth} exceeded."));
            }
        } else if b == b'}' || b == b']' {
            depth = depth.saturating_sub(1);
        }

        let ch = input[i..].chars().next().unwrap();
        no_comments.push(ch);
        i += ch.len_utf8();
    }

    // Second pass: strip trailing commas immediately preceding '}' or ']'.
    let mut out = String::with_capacity(no_comments.len());
    let nb = no_comments.as_bytes();
    let mut j = 0;
    let mut in_str = false;
    let mut esc = false;

    while j < nb.len() {
        let b = nb[j];
        if in_str {
            let ch = no_comments[j..].chars().next().unwrap();
            out.push(ch);
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            j += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            j += 1;
            continue;
        }
        if b == b',' {
            let mut k = j + 1;
            while k < nb.len() && nb[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < nb.len() && (nb[k] == b'}' || nb[k] == b']') {
                j += 1;
                continue;
            }
        }
        let ch = no_comments[j..].chars().next().unwrap();
        out.push(ch);
        j += ch.len_utf8();
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_built_in_design_has_its_own_id_and_readable_ink() {
        let built_in = Designs::built_in();
        assert_eq!(built_in.len(), 25);
        let ids: HashSet<&str> = built_in.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids.len(), built_in.len());

        for d in built_in {
            assert!(
                Designs::contrast(d.ink, d.panel) >= 4.5,
                "{}: ink on panel",
                d.id
            );
            assert!(
                Designs::contrast(d.ink, d.fill[0]) >= 3.0,
                "{}: ink on notch",
                d.id
            );
            if d.selected_color() >> 24 == 0xFF {
                assert!(
                    Designs::contrast(d.ink, d.selected_color()) >= 3.0,
                    "{}: ink on selected",
                    d.id
                );
            }
            if d.card_color() >> 24 == 0xFF {
                assert!(
                    Designs::contrast(d.ink, d.card_color()) >= 4.5,
                    "{}: ink on cards",
                    d.id
                );
            }
        }
    }

    #[test]
    fn frutiger_aero_is_opaque_and_readable_across_the_notch_gradient() {
        let aero = Designs::find(Some("aero"), &[]);
        assert!(!aero.glass);
        for surface in aero
            .fill
            .iter()
            .copied()
            .chain([aero.panel, aero.sidebar, aero.card_color()])
        {
            assert_eq!(surface >> 24, 0xFF);
            assert!(Designs::contrast(aero.ink, surface) >= 4.5);
        }
    }

    #[test]
    fn saved_liquid_design_keeps_text_readable_over_light_and_dark_desktops() {
        let prism = Designs::current(&AppSettings {
            design: "liquid".into(),
            ..Default::default()
        });
        assert_eq!(prism.name, "Prism Glass");
        assert!(prism.glass);

        for tint in prism.fill.iter().copied().chain([prism.panel]) {
            let alpha = tint >> 24;
            assert!((1..=254).contains(&alpha));
            for bg in [0_u32, 255_u32] {
                let channel =
                    |shift: u32| (((tint >> shift) & 0xFF) * alpha + bg * (255 - alpha) + 127) / 255;
                let surface = 0xFF000000 | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                for ink in [prism.ink, prism.dim_color(), prism.faint_color()] {
                    assert!(
                        Designs::contrast(ink, surface) >= 4.5,
                        "Ink {ink:08X} on glass {surface:08X}"
                    );
                }
            }
        }
    }

    #[test]
    fn new_designs_load_from_settings_and_support_readable_json_derivatives() {
        let cases = [
            ("blueprint", true),
            ("matcha", false),
            ("kiln", false),
            ("nocturne", false),
            ("signalbox", true),
            ("marginnotes", false),
            ("commanddeck", true),
            (crate::winter::Winter::DESIGN_ID, false),
        ];
        for (id, instrument) in cases {
            let saved = Designs::current(&AppSettings {
                design: id.into(),
                ..Default::default()
            });
            assert_eq!(saved.id, id);
            assert_eq!(saved.instrument, instrument);
            let json = format!(r#"{{ "name": "My edition", "base": "{id}" }}"#);
            let imported = Designs::parse(&json).unwrap();
            assert_eq!(saved.fill, imported.fill);
            assert_eq!(saved.font, imported.font);
            for surface in saved
                .fill
                .iter()
                .copied()
                .chain([saved.sidebar, saved.card_color(), saved.selected_color()])
            {
                assert!(Designs::contrast(saved.ink, surface) >= 4.5, "{id}");
            }
        }
    }

    #[test]
    fn classic_stays_the_default_and_the_old_instrument_switch_still_counts() {
        assert_eq!(Designs::current(&AppSettings::default()).id, "classic");
        assert_eq!(
            Designs::current(&AppSettings {
                instrument_look: true,
                ..Default::default()
            })
            .id,
            "instrument"
        );
        assert_eq!(
            Designs::current(&AppSettings {
                instrument_look: true,
                design: "neon".into(),
                ..Default::default()
            })
            .id,
            "neon"
        );
        assert_eq!(
            Designs::current(&AppSettings {
                design: "gone".into(),
                ..Default::default()
            })
            .id,
            "classic"
        );
    }

    #[test]
    fn the_chosen_accent_replaces_the_designs_own() {
        let d = Designs::current(&AppSettings {
            design: "classic".into(),
            accent_color: "#FF9F0A".into(),
            ..Default::default()
        });
        assert_eq!(d.accent, 0xFFFF9F0A);
        assert_eq!(d.toggle_color(), 0xFFFF9F0A);
        assert_eq!(Designs::find(Some("classic"), &[]).toggle_color(), 0xFF30D158);
        assert_eq!(
            Designs::current(&AppSettings {
                accent_color: "nonsense".into(),
                ..Default::default()
            })
            .accent,
            0xFF0A84FF
        );
    }

    #[test]
    fn an_imported_design_starts_from_its_base_and_keeps_values_in_range() {
        let json = r##"
            // leading comment
            { "name": "Ocean Night!", "base": "instrument", "fill": ["#02060A", "#0B1620"], "fillKind": "diagonal",
              /* inline comment */
              "accent": "#32ADE6", "corners": 99, "edgeWidth": -3, "font": "mono", "unknown": 1, }
        "##;
        let d = Designs::parse(json).unwrap();
        assert_eq!(d.id, "custom-ocean-night");
        assert!(d.instrument);
        assert_eq!(d.fill, vec![0xFF02060A, 0xFF0B1620]);
        assert_eq!(d.corners, 30.0);
        assert_eq!(d.edge_width, 0.0);
        assert_eq!(d.font, "mono");
    }

    #[test]
    fn a_broken_design_says_what_is_wrong() {
        let cases = [
            (r##"{ "fill": "#000" }"##, "name"),
            (r##"{ "name": "x", "accent": "blue" }"##, "accent"),
            (r##"{ "name": "x", "font": "Comic Sans" }"##, "font"),
            (r##"{ "name": "x", "base": "nope" }"##, "base"),
            (r##"{ "name": "x", "ink": "#1E1E20", "panel": "#1E1E20" }"##, "read"),
            (r##"[1, 2]"##, "object"),
            (r##"{ "name": "##, "JSON"),
        ];
        for (json, hint) in cases {
            let err = Designs::parse(json).unwrap_err();
            assert!(err.contains(hint), "expected '{hint}' in '{err}'");
        }
    }

    #[test]
    fn max_depth_8_is_enforced_in_jsonc_parser() {
        // 9 nested objects exceeds MaxDepth = 8
        let deep = r#"{"a":{"b":{"c":{"d":{"e":{"f":{"g":{"h":{"i":1}}}}}}}}}"#;
        let err = Designs::parse(deep).unwrap_err();
        assert!(err.contains("JSON"));
    }

    #[test]
    fn colours_read_in_three_lengths() {
        assert_eq!(Designs::try_color("#FFF"), Some(0xFFFFFFFF));
        assert_eq!(Designs::try_color("#0A84FF"), Some(0xFF0A84FF));
        assert_eq!(Designs::try_color("#800A84FF"), Some(0x800A84FF));
        assert_eq!(Designs::try_color("#1234"), None);
        assert_eq!(Designs::try_color("FFF"), None);
    }

    #[test]
    fn try_color_rejects_signs_and_non_hex_digits() {
        for bad in ["#+FF", "#+12345", "#+1234567", "#-FF", "#-12345", "# 12", "#_12"] {
            assert_eq!(Designs::try_color(bad), None, "bad={bad}");
        }
        assert!(Designs::parse(r##"{"name":"x","accent":"#+FF"}"##).is_err());
    }

    #[test]
    fn turkish_capital_i_with_dot_slugifies_like_csharp_to_lower_invariant() {
        let d = Designs::parse(r#"{"name":"İa"}"#).unwrap();
        assert_eq!(d.id, "custom-ia");
        let single = Designs::parse(r#"{"name":"İ"}"#).unwrap();
        assert_eq!(single.id, "custom-i");
    }

    #[test]
    fn text_on_the_accent_is_white_unless_it_cannot_be_read() {
        assert_eq!(Designs::on_color(0xFF0A84FF), 0xFFFFFFFF);
        assert_eq!(Designs::on_color(0xFFF2F2F2), 0xFF0B0B0C);
        assert_eq!(Designs::on_color(0xFFFFD60A), 0xFF0B0B0C);
    }

    #[test]
    fn parse_rejects_transparent_ink_panel_and_fill_stops() {
        for json in [
            r##"{ "name": "Ghost Ink", "ink": "#00FFFFFF", "panel": "#FF000000" }"##,
            r##"{ "name": "Faint Ink", "ink": "#80FFFFFF", "panel": "#FF000000" }"##,
            r##"{ "name": "Invisible Panel", "ink": "#FFFFFFFF", "panel": "#00000000" }"##,
            r##"{ "name": "Invisible Glass Panel", "glass": true, "ink": "#FFFFFFFF", "panel": "#10000000" }"##,
            r##"{ "name": "Invisible Fill", "fill": ["#FF000000", "#00000000"] }"##,
        ] {
            let error = Designs::parse(json).unwrap_err();
            assert!(error.contains("transparent"), "{json}: {error}");
        }
        // Glass may be half as solid as a plain panel
        assert!(Designs::parse(r##"{ "name": "Glass", "glass": true, "ink": "#FFFFFFFF", "panel": "#40000000" }"##).is_ok());
    }

    #[test]
    fn parse_strips_control_and_bidi_override_characters() {
        let json = "{\"name\":\"Safe\\u202EName\\u0007\",\"description\":\"Clean\\u2066Desc\\r\\nLine\"}";
        let design = Designs::parse(json).unwrap();
        assert_eq!(design.name, "SafeName");
        assert_eq!(design.description, "CleanDescLine");

        assert_eq!(Designs::parse(&format!(r#"{{"name":"  {}  "}}"#, "n".repeat(60))).unwrap().name, "n".repeat(38));
        assert!(Designs::parse("{\"name\":\"\\u202E\\u200B\"}").unwrap_err().contains("name"));
        assert_eq!(Designs::parse(r#"{"name":"x","description":" "}"#).unwrap().description, "Imported");
    }

    #[test]
    fn load_imported_caps_at_64_files_and_skips_symlinks() {
        let root = std::env::temp_dir().join(format!(
            "holm-design-cap-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let folder = root.join("designs");
        fs::create_dir_all(&folder).unwrap();
        for i in 0..75 {
            fs::write(folder.join(format!("d{i:03}.json")), format!(r#"{{"name":"Theme {i}"}}"#)).unwrap();
        }
        assert_eq!(Designs::load_imported_in(&folder).len(), Designs::MAX_IMPORTED_FILES);

        // Broken files count too: after 128 looked at, the rest is left alone
        let broken = root.join("broken");
        fs::create_dir_all(&broken).unwrap();
        for i in 0..128 {
            fs::write(broken.join(format!("a{i:03}.json")), "nope").unwrap();
        }
        fs::write(broken.join("z.json"), r#"{"name":"Late"}"#).unwrap();
        assert!(Designs::load_imported_in(&broken).is_empty());

        let missing = Designs::import_into(&root.join("missing.json"), &folder).unwrap_err();
        assert_eq!(missing, "Holm couldn't read the file.");

        #[cfg(unix)]
        {
            let link_dir = root.join("links");
            fs::create_dir_all(&link_dir).unwrap();
            let outside = root.join("outside.json");
            fs::write(&outside, r#"{"name":"Outside"}"#).unwrap();
            let linked = link_dir.join("linked.json");
            std::os::unix::fs::symlink(&outside, &linked).unwrap();
            assert!(Designs::load_imported_in(&link_dir).is_empty());
            assert_eq!(Designs::import_into(&linked, &folder).unwrap_err(), "Holm couldn't read the file.");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn import_and_load_imported_designs_round_trip_and_skip_oversized() {
        let root = std::env::temp_dir().join(format!(
            "holm-design-import-test-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        let src_dir = root.join("src");
        let designs_dir = root.join("designs");
        fs::create_dir_all(&src_dir).unwrap();

        let src_file = src_dir.join("sunset.json");
        fs::write(
            &src_file,
            r##"{ "name": "Warm Sunset", "base": "classic", "accent": "#FF6B35" }"##,
        )
        .unwrap();

        let imported = Designs::import_into(&src_file, &designs_dir).unwrap();
        assert_eq!(imported.id, "custom-warm-sunset");
        assert!(imported.source.as_deref().unwrap().ends_with("custom-warm-sunset.json"));

        // Oversized (>64 KiB) broken file in designs folder is skipped by load_imported_in
        let big_file = designs_dir.join("too-big.json");
        fs::write(&big_file, vec![b' '; Designs::MAX_FILE_BYTES + 1]).unwrap();

        let loaded = Designs::load_imported_in(&designs_dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "custom-warm-sunset");

        let active = Designs::current_in(
            &AppSettings {
                design: "custom-warm-sunset".into(),
                ..Default::default()
            },
            &designs_dir,
        );
        assert_eq!(active.id, "custom-warm-sunset");
        assert_eq!(active.accent, 0xFFFF6B35);

        let _ = fs::remove_dir_all(&root);
    }
}
