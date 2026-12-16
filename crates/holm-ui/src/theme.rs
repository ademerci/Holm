//! `Look`, `HubTheme`, `CoverWashController`, and `SkyFadeController` built directly
//! on top of `holm_core::design::{Design, Designs}`, matching `Look.cs`, `HubTheme.cs`,
//! `NotchWindow.Views.cs`, `NotchWindow.Sky.cs`, and `SettingsWindow.cs`.

use holm_core::design::{Design, Designs};
use holm_core::settings::AppSettings;
use holm_core::sharing::dev_rank::DevRank;
use holm_core::winter::Winter;

use crate::controls::PrismGlass;
use crate::display_list::{
    Affine2D, BoxShadow, Brush, ClipShape, Color32, DisplayCommand, DisplayList, GradientStop,
    Rect, TextureFilter, TextureId,
};
use crate::engine::TweenEase;
use crate::scene::BorderStyle;

/// Resolved design look (`Look.cs`), initialized from a `Design`.
#[derive(Clone, Debug)]
pub struct Look {
    pub current: Design,
    pub instrument: bool,
    pub aero: bool,
    pub prism: bool,
    pub ink: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub dim_notch: Color32,
    pub faint_notch: Color32,
    pub art_fallback: Color32,
}

impl Look {
    pub fn from_design(design: Design) -> Self {
        let instrument = design.instrument;
        let aero = design.id == "aero";
        let prism = design.id == PrismGlass::DESIGN_ID;
        let ink = Color32(design.ink);
        let accent = Color32(design.accent);
        let on_accent = Color32(Designs::on_color(design.accent));
        let dim_notch = if prism {
            Color32(design.dim_color())
        } else {
            Color32(Designs::with_alpha(design.ink, 0xA6))
        };
        let faint_notch = if prism {
            Color32(design.faint_color())
        } else {
            Color32(Designs::with_alpha(design.ink, 0x66))
        };
        Self {
            current: design,
            instrument,
            aero,
            prism,
            ink,
            accent,
            on_accent,
            dim_notch,
            faint_notch,
            art_fallback: Color32(0xFF26_2628),
        }
    }

    pub fn from_settings(settings: &AppSettings) -> Self {
        Self::from_design(Designs::current(settings))
    }

    #[inline]
    pub fn pick<T>(&self, instrument_val: T, classic_val: T) -> T {
        if self.instrument {
            instrument_val
        } else {
            classic_val
        }
    }

    #[inline]
    pub fn ink_a(&self, alpha: u8) -> Color32 {
        Color32(Designs::with_alpha(self.current.ink, alpha))
    }

    /// Readable ink for text and symbols on a solid badge or avatar (`Look.InkOn`).
    pub fn ink_on(&self, background: &Brush) -> Color32 {
        match background {
            Brush::Solid(c) => Self::ink_on_color(*c),
            _ => self.ink,
        }
    }

    pub fn ink_on_color(color: Color32) -> Color32 {
        if Designs::contrast(color.argb(), 0xFFFF_FFFF)
            >= Designs::contrast(color.argb(), 0xFF00_0000)
        {
            Color32::WHITE
        } else {
            Color32::BLACK
        }
    }

    pub fn vertical_gradient(stops: &[(u32, f32)]) -> Brush {
        Brush::LinearGradient {
            start: [0.0, 0.0],
            end: [0.0, 1.0],
            stops: stops
                .iter()
                .map(|&(c, o)| GradientStop {
                    offset: o,
                    color: Color32(c),
                })
                .collect(),
        }
    }

    pub fn diagonal_gradient(stops: &[(u32, f32)]) -> Brush {
        Brush::LinearGradient {
            start: [0.0, 0.0],
            end: [1.0, 1.0],
            stops: stops
                .iter()
                .map(|&(c, o)| GradientStop {
                    offset: o,
                    color: Color32(c),
                })
                .collect(),
        }
    }

    /// Resolves the design's `font` key into the font stack key understood by `TextEngine`.
    pub fn font_for(design: &Design) -> &'static str {
        match design.font.as_str() {
            "mono" => "mono",
            "serif" => "serif",
            "plex" => "plex",
            "spectral" => "spectral",
            _ => "sans",
        }
    }

    pub fn font_key(&self) -> &'static str {
        Self::font_for(&self.current)
    }

    /// Headings as the design writes them (`Look.Heading`).
    pub fn heading(&self, text: &str) -> String {
        if self.current.caps {
            text.to_uppercase()
        } else {
            text.to_string()
        }
    }

    pub fn is_festive(&self) -> bool {
        self.current.id == Winter::DESIGN_ID
    }

    pub fn festive_design() -> Design {
        Designs::find(Some(Winter::DESIGN_ID), &[])
    }

    /// The notch's fill (`Look.NotchFill`): solid color or gradient.
    pub fn notch_fill(&self) -> Brush {
        Self::notch_fill_for(&self.current)
    }

    pub fn notch_fill_for(design: &Design) -> Brush {
        let colors = &design.fill;
        if design.id == PrismGlass::DESIGN_ID {
            return PrismGlass::notch_surface(design);
        }
        if design.id == "aero" && colors.len() >= 4 {
            return Self::vertical_gradient(&[
                (colors[0], 0.0),
                (colors[1], 0.32),
                (colors[2], 0.67),
                (colors[3], 1.0),
            ]);
        }
        if colors.is_empty() {
            return Brush::Solid(Color32::BLACK);
        }
        if colors.len() == 1 {
            return Brush::Solid(Color32(colors[0]));
        }
        let len_m1 = (colors.len() - 1) as f32;
        let stops: Vec<GradientStop> = colors
            .iter()
            .enumerate()
            .map(|(i, &c)| GradientStop {
                offset: i as f32 / len_m1,
                color: Color32(c),
            })
            .collect();
        match design.fill_kind.as_str() {
            "conic" => Brush::ConicGradient {
                center: [0.5, 0.15],
                angle_deg: 200.0,
                stops,
            },
            "diagonal" => Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [1.0, 1.0],
                stops,
            },
            _ => Brush::LinearGradient {
                start: [0.0, 0.0],
                end: [0.0, 1.0],
                stops,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub struct CoverLayerState {
    pub texture: Option<TextureId>,
    pub texture_size: [u32; 2],
    pub opacity: f64,
    pub shade_opacity: f64,
    pub z_index: u8,
    anim_active: bool,
    from: f64,
    to: f64,
    start_s: f64,
    duration_s: f64,
    sine_out: bool,
    clear_other_on_done: bool,
}

impl Default for CoverLayerState {
    fn default() -> Self {
        Self {
            texture: None,
            texture_size: [24, 24],
            opacity: 0.0,
            shade_opacity: 0.5,
            z_index: 1,
            anim_active: false,
            from: 0.0,
            to: 0.0,
            start_s: 0.0,
            duration_s: 0.0,
            sine_out: false,
            clear_other_on_done: false,
        }
    }
}

/// Dual crossfading cover-art wash controller (`NotchWindow.Views.cs:499-533`).
#[derive(Clone, Debug, Default)]
pub struct CoverWashController {
    pub layer_a: CoverLayerState,
    pub layer_b: CoverLayerState,
    pub front_is_a: bool,
    pub shown_backdrop: Option<TextureId>,
}

impl CoverWashController {
    pub fn new() -> Self {
        Self {
            layer_a: CoverLayerState {
                z_index: 2,
                ..Default::default()
            },
            layer_b: CoverLayerState {
                z_index: 1,
                ..Default::default()
            },
            front_is_a: true,
            shown_backdrop: None,
        }
    }

    pub fn media_accent(look: &Look, media_accent: Color32) -> Color32 {
        if look.current.wash {
            media_accent
        } else {
            look.accent
        }
    }

    pub fn is_animating(&self) -> bool {
        self.layer_a.anim_active || self.layer_b.anim_active
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        look: &Look,
        backdrop: Option<(TextureId, u32, u32)>,
        backdrop_shade: f64,
        is_playing: bool,
        expanded: bool,
        animations: bool,
        now_s: f64,
    ) {
        let wanted = if look.current.wash && (is_playing || expanded) {
            backdrop
        } else {
            None
        };
        if wanted.map(|w| w.0) == self.shown_backdrop {
            return;
        }
        self.shown_backdrop = wanted.map(|w| w.0);

        if !animations || !now_s.is_finite() {
            self.layer_a.anim_active = false;
            self.layer_b.anim_active = false;
            let (front, back) = self.front_back_mut();
            front.opacity = if wanted.is_some() { 1.0 } else { 0.0 };
            back.opacity = 0.0;
            if let Some((tex, w, h)) = wanted {
                front.texture = Some(tex);
                front.texture_size = [w.max(1), h.max(1)];
                front.shade_opacity = (backdrop_shade * look.current.shade).clamp(0.0, 1.0);
            }
            return;
        }

        let Some((tex, w, h)) = wanted else {
            for layer in [&mut self.layer_a, &mut self.layer_b] {
                layer.from = layer.opacity;
                layer.to = 0.0;
                layer.start_s = now_s;
                layer.duration_s = 0.500;
                layer.sine_out = false;
                layer.clear_other_on_done = false;
                layer.anim_active = layer.opacity > 0.0;
            }
            return;
        };

        self.front_is_a = !self.front_is_a;
        let (front, back) = self.front_back_mut();
        front.texture = Some(tex);
        front.texture_size = [w.max(1), h.max(1)];
        front.shade_opacity = (backdrop_shade * look.current.shade).clamp(0.0, 1.0);
        front.z_index = 2;
        front.opacity = 0.0;
        front.from = 0.0;
        front.to = 1.0;
        front.start_s = now_s;
        front.duration_s = 0.700;
        front.sine_out = true;
        front.clear_other_on_done = true;
        front.anim_active = true;

        back.z_index = 1;
        back.clear_other_on_done = false;
    }

    pub fn step(&mut self, now_s: f64) -> bool {
        let done_a = step_cover_layer(&mut self.layer_a, now_s);
        let done_b = step_cover_layer(&mut self.layer_b, now_s);
        if done_a && self.front_is_a {
            self.layer_b.anim_active = false;
            self.layer_b.opacity = 0.0;
        }
        if done_b && !self.front_is_a {
            self.layer_a.anim_active = false;
            self.layer_a.opacity = 0.0;
        }
        self.is_animating()
    }

    pub fn front(&self) -> &CoverLayerState {
        if self.front_is_a {
            &self.layer_a
        } else {
            &self.layer_b
        }
    }

    pub fn back(&self) -> &CoverLayerState {
        if self.front_is_a {
            &self.layer_b
        } else {
            &self.layer_a
        }
    }

    fn front_back_mut(&mut self) -> (&mut CoverLayerState, &mut CoverLayerState) {
        if self.front_is_a {
            (&mut self.layer_a, &mut self.layer_b)
        } else {
            (&mut self.layer_b, &mut self.layer_a)
        }
    }

    pub fn paint_layers(&self, bounds: Rect, clip: Option<ClipShape>, list: &mut DisplayList) {
        let layers = if self.layer_a.z_index <= self.layer_b.z_index {
            [&self.layer_a, &self.layer_b]
        } else {
            [&self.layer_b, &self.layer_a]
        };
        let has_clip = clip.is_some();
        if let Some(c) = clip {
            list.push(DisplayCommand::PushClip(c));
        }
        for layer in layers {
            if layer.opacity <= 0.001 {
                continue;
            }
            let Some(tex) = layer.texture else {
                continue;
            };
            let uv = uniform_to_fill_uv(
                bounds.width,
                bounds.height,
                layer.texture_size[0] as f32,
                layer.texture_size[1] as f32,
            );
            list.push(DisplayCommand::PushLayer {
                opacity: layer.opacity.clamp(0.0, 1.0) as f32,
                transform: Affine2D::IDENTITY,
            });
            list.push(DisplayCommand::DrawTexturedQuad {
                dst: bounds,
                uv,
                texture: tex,
                tint: Color32::WHITE,
                filter: TextureFilter::Linear,
                radii: [0.0; 4],
            });
            let shade_alpha = (layer.shade_opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
            if shade_alpha > 0 {
                list.push(DisplayCommand::FillRoundedRect {
                    rect: bounds,
                    radii: [0.0; 4],
                    brush: Brush::Solid(Color32::BLACK.with_alpha(shade_alpha)),
                    shadow: None,
                });
            }
            list.push(DisplayCommand::PopLayer);
        }
        if has_clip {
            list.push(DisplayCommand::PopClip);
        }
    }
}

fn step_cover_layer(layer: &mut CoverLayerState, now_s: f64) -> bool {
    if !layer.anim_active {
        return false;
    }
    if !now_s.is_finite() || !layer.start_s.is_finite() {
        layer.opacity = layer.to;
        layer.anim_active = false;
        let clear = layer.clear_other_on_done;
        layer.clear_other_on_done = false;
        return clear;
    }
    let elapsed = (now_s - layer.start_s).max(0.0);
    let t = if layer.duration_s <= 0.0 {
        1.0
    } else {
        (elapsed / layer.duration_s).clamp(0.0, 1.0)
    };
    let eased = if layer.sine_out {
        TweenEase::SineOut.eval(t)
    } else {
        t
    };
    layer.opacity = layer.from + (layer.to - layer.from) * eased;
    if t >= 1.0 {
        layer.opacity = layer.to;
        layer.anim_active = false;
        let clear = layer.clear_other_on_done;
        layer.clear_other_on_done = false;
        return clear;
    }
    false
}

fn uniform_to_fill_uv(dst_w: f32, dst_h: f32, src_w: f32, src_h: f32) -> Rect {
    if dst_w <= 0.0 || dst_h <= 0.0 || src_w <= 0.0 || src_h <= 0.0 {
        return Rect::new(0.0, 0.0, 1.0, 1.0);
    }
    let dst_ar = dst_w / dst_h;
    let src_ar = src_w / src_h;
    if src_ar > dst_ar {
        let u_w = (dst_ar / src_ar).clamp(0.0, 1.0);
        Rect::new((1.0 - u_w) * 0.5, 0.0, u_w, 1.0)
    } else {
        let u_h = (src_ar / dst_ar).clamp(0.0, 1.0);
        Rect::new(0.0, (1.0 - u_h) * 0.5, 1.0, u_h)
    }
}

/// Sky layer crossfade controller (`NotchWindow.Sky.cs:31-53`):
/// 520 ms (60 ms delay) fade-in, 160 ms fade-out with `CubicEaseOut`.
#[derive(Clone, Debug, Default)]
pub struct SkyFadeController {
    pub opacity: f64,
    pub sky_on: bool,
    anim_active: bool,
    from: f64,
    to: f64,
    start_s: f64,
    delay_s: f64,
    duration_s: f64,
}

impl SkyFadeController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_animating(&self) -> bool {
        self.anim_active
    }

    pub fn update(
        &mut self,
        sky_colors: bool,
        look: &Look,
        expanded: bool,
        media_shown: bool,
        animations: bool,
        now_s: f64,
    ) {
        let on = sky_colors && look.current.wash && expanded && !media_shown;
        if on == self.sky_on {
            return;
        }
        self.sky_on = on;
        let to = if on { 1.0 } else { 0.0 };
        if !animations || !now_s.is_finite() {
            self.opacity = to;
            self.anim_active = false;
            return;
        }
        self.from = self.opacity;
        self.to = to;
        self.start_s = now_s;
        self.delay_s = if on { 0.060 } else { 0.0 };
        self.duration_s = if on { 0.520 } else { 0.160 };
        self.anim_active = true;
    }

    pub fn step(&mut self, now_s: f64) -> bool {
        if !self.anim_active {
            return false;
        }
        if !now_s.is_finite() || !self.start_s.is_finite() {
            self.opacity = self.to;
            self.anim_active = false;
            return false;
        }
        let elapsed = now_s - self.start_s - self.delay_s;
        if elapsed < 0.0 {
            return true;
        }
        let t = if self.duration_s <= 0.0 {
            1.0
        } else {
            (elapsed / self.duration_s).clamp(0.0, 1.0)
        };
        // CubicEaseOut: 1 - (1 - t)^3
        let eased = 1.0 - (1.0 - t).powi(3);
        self.opacity = self.from + (self.to - self.from) * eased;
        if t >= 1.0 {
            self.opacity = self.to;
            self.anim_active = false;
            false
        } else {
            true
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActionButtonTokens {
    pub pad: [f32; 4],
    pub min_height: f32,
    pub font_size: f32,
    pub font_weight: u16,
    pub radius: f32,
    pub border_thickness: f32,
    pub bg: Brush,
    pub border: Color32,
    pub fg: Color32,
    pub hover_opacity: f32,
    pub disabled_opacity: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FieldTokens {
    pub fill: Color32,
    pub border: Color32,
    pub focused_border: Color32,
    pub selection: Color32,
    pub fg: Color32,
    pub placeholder: Color32,
    pub radius: f32,
    pub pad: [f32; 2],
    pub font_size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IconTileTokens {
    pub size: f32,
    pub radius: f32,
    pub bg: Option<Brush>,
    pub border: Option<Color32>,
    pub border_thickness: f32,
    pub glyph_size: f32,
    pub glyph_color: Color32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RankBadgeTokens {
    pub rank: DevRank,
    pub label: &'static str,
    pub tooltip: &'static str,
    pub bg: Color32,
    pub fg: Color32,
    pub radius: f32,
    pub pad: [f32; 4],
    pub margin_left: f32,
    pub font_size: f32,
    pub font_weight: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsShellGeometry {
    pub width: f32,
    pub height: f32,
    pub sidebar_width: f32,
    pub outer_margin: f32,
    pub corners: f32,
    pub border_thickness: f32,
    pub border_color: Color32,
    pub shadow: Option<BoxShadow>,
    pub prism_sidebar_inset: f32,
    pub prism_sidebar_corners: f32,
    pub prism_sidebar_shadow: Option<BoxShadow>,
}

/// Resolved Hub / `SettingsWindow` palette and tokens (`HubTheme.cs` & `SettingsWindow.cs`).
#[derive(Clone, Debug)]
pub struct HubTheme {
    pub look: Look,
    pub panel: Brush,
    pub sidebar: Brush,
    pub edge: Color32,
    pub card: Brush,
    pub card_strong: Color32,
    pub hover: Color32,
    pub selected: Brush,
    pub line: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub green: Color32,
    pub red: Color32,
    pub gold: Color32,
    pub action_fill: Brush,
    pub action_surface: Brush,
    pub raised: Color32,
}

impl HubTheme {
    pub fn from_look(look: Look) -> Self {
        let d = &look.current;
        let panel = if look.aero {
            Look::vertical_gradient(&[(0xFFF1_FCFF, 0.0), (d.panel, 0.56), (0xFFA5_DFFF, 1.0)])
        } else {
            Brush::Solid(Color32(d.panel))
        };
        let sidebar = if look.aero {
            Look::vertical_gradient(&[
                (0xFF61_C5FD, 0.0),
                (0xFFCB_F8FF, 0.29),
                (d.sidebar, 0.52),
                (0xFF44_C7EE, 1.0),
            ])
        } else if look.prism {
            PrismGlass::floating_surface(d.sidebar, d.ink)
        } else {
            Brush::Solid(Color32(d.sidebar))
        };
        let edge = Color32(d.window_edge_color());
        let card = if look.aero {
            Look::vertical_gradient(&[
                (0xFFFF_FFFF, 0.0),
                (d.card_color(), 0.48),
                (0xFFDB_F1FC, 1.0),
            ])
        } else {
            Brush::Solid(Color32(d.card_color()))
        };
        let card_strong = Color32(d.card_strong_color());
        let hover = Color32(d.hover_color());
        let selected = if look.aero {
            Look::vertical_gradient(&[
                (0xFFF9_FFE3, 0.0),
                (0xFFDE_F9AD, 0.46),
                (d.selected_color(), 0.49),
                (0xFF9C_DD57, 1.0),
            ])
        } else {
            Brush::Solid(Color32(d.selected_color()))
        };
        let line = Color32(d.line_color());
        let dim = Color32(d.dim_color());
        let faint = Color32(d.faint_color());
        let accent = look.accent;
        let on_accent = look.on_accent;
        let action_fill = if look.aero {
            Look::vertical_gradient(&[
                (Self::mix(d.accent, 0xFFFF_FFFF, 0.16), 0.0),
                (Self::mix(d.accent, 0xFFFF_FFFF, 0.06), 0.43),
                (Self::mix(d.accent, 0xFF00_0000, 0.18), 0.46),
                (d.accent, 1.0),
            ])
        } else {
            Brush::Solid(accent)
        };
        let action_surface = if look.aero {
            Look::vertical_gradient(&[
                (0xFFFF_FFFF, 0.0),
                (0xFFE1_FAFF, 0.43),
                (0xFFA9_DEF7, 0.46),
                (0xFFDA_F8FF, 1.0),
            ])
        } else if look.prism {
            PrismGlass::floating_surface(d.card_color(), d.ink)
        } else {
            card.clone()
        };
        let raised = Color32(Self::mix(d.panel | 0xFF00_0000, d.ink, 0.08));

        Self {
            look,
            panel,
            sidebar,
            edge,
            card,
            card_strong,
            hover,
            selected,
            line,
            dim,
            faint,
            accent,
            on_accent,
            green: Color32(0xFF30_D158),
            red: Color32(0xFFFF_453A),
            gold: Color32(0xFFFF_C43D),
            action_fill,
            action_surface,
            raised,
        }
    }

    pub fn from_design(design: Design) -> Self {
        Self::from_look(Look::from_design(design))
    }

    pub fn from_settings(settings: &AppSettings) -> Self {
        Self::from_look(Look::from_settings(settings))
    }

    #[inline]
    pub fn round(&self, classic: f64) -> f64 {
        classic.min(self.look.current.corners * classic / 14.0)
    }

    #[inline]
    pub fn mix(a: u32, b: u32, t: f64) -> u32 {
        let ch = |x: u32, shift: u32| ((x >> shift) & 0xFF) as f64;
        let m = |shift: u32| -> u32 {
            let av = ch(a, shift);
            let bv = ch(b, shift);
            (av + (bv - av) * t).round().clamp(0.0, 255.0) as u32
        };
        0xFF00_0000 | (m(16) << 16) | (m(8) << 8) | m(0)
    }

    pub fn action_tokens(&self, primary: bool) -> ActionButtonTokens {
        ActionButtonTokens {
            pad: [14.0, 6.0, 14.0, 6.0],
            min_height: 32.0,
            font_size: 12.0,
            font_weight: 600,
            radius: if self.look.prism {
                16.0
            } else {
                self.round(7.0) as f32
            },
            border_thickness: 1.0,
            bg: if primary {
                self.action_fill.clone()
            } else {
                self.action_surface.clone()
            },
            border: if self.look.aero {
                self.edge
            } else if primary {
                Color32::TRANSPARENT
            } else {
                self.look.ink_a(0x24)
            },
            fg: if primary {
                self.on_accent
            } else {
                self.look.ink
            },
            hover_opacity: 0.82,
            disabled_opacity: 0.4,
        }
    }

    pub fn field_tokens(&self) -> FieldTokens {
        FieldTokens {
            fill: if self.look.aero {
                Color32::WHITE
            } else {
                self.look.ink_a(0x1F)
            },
            border: if self.look.aero {
                self.line
            } else {
                self.look.ink_a(0x24)
            },
            focused_border: self.accent,
            selection: self.look.pick(Color32(0xFF5A_5C61), self.accent),
            fg: self.look.ink,
            placeholder: self.faint,
            radius: self.round(8.0) as f32,
            pad: [10.0, 7.0],
            font_size: 13.0,
        }
    }

    pub fn icon_tile_tokens(&self, color: Color32, size: f32) -> IconTileTokens {
        let radius = self
            .look
            .pick(3.0, self.round((size * 0.27) as f64) as f32);
        let bg = if self.look.aero {
            let c = color.argb();
            Some(Look::vertical_gradient(&[
                (Self::mix(c, 0xFFFF_FFFF, 0.22), 0.0),
                (c, 0.46),
                (Self::mix(c, 0xFF00_0000, 0.22), 0.48),
                (c, 1.0),
            ]))
        } else {
            self.look.pick(None, Some(Brush::Solid(color)))
        };
        let (border, border_thickness) = if self.look.aero {
            (Some(Color32(0x700B_5276)), 1.0)
        } else {
            self.look.pick((Some(self.line), 1.0), (None, 0.0))
        };
        IconTileTokens {
            size,
            radius,
            bg,
            border,
            border_thickness,
            glyph_size: size * 0.47,
            glyph_color: self.look.pick(self.dim, Color32::WHITE),
        }
    }

    /// Developer/admin rank color (`Gold` for `Admin`, `Accent` for `Dev`, `None` otherwise).
    pub fn rank_color(&self, rank: DevRank) -> Option<Color32> {
        match rank {
            DevRank::Admin => Some(self.gold),
            DevRank::Dev => Some(self.accent),
            DevRank::None => None,
        }
    }

    /// Pill badge tokens matching `HubTheme.RankBadge(DevRank)`. Returns `None` for `DevRank::None`.
    pub fn rank_badge_tokens(&self, rank: DevRank) -> Option<RankBadgeTokens> {
        let bg = self.rank_color(rank)?;
        let (label, tooltip) = match rank {
            DevRank::Admin => ("Admin", "Holm admin, checked by their key"),
            DevRank::Dev => ("Dev", "Holm developer, checked by their key"),
            DevRank::None => return None,
        };
        Some(RankBadgeTokens {
            rank,
            label,
            tooltip,
            bg,
            fg: Look::ink_on_color(bg),
            radius: self.look.pick(2.0, self.round(8.0) as f32),
            pad: [6.0, 1.0, 6.0, 1.0],
            margin_left: 6.0,
            font_size: 10.0,
            font_weight: 700,
        })
    }

    /// Avatar ring border width matching `HubTheme.Ringed(Border, DevRank)`.
    pub fn rank_ring_thickness(face_size: f32) -> f32 {
        (face_size / 20.0).max(2.0)
    }

    /// Avatar ring border matching `HubTheme.Ringed`. Returns `None` for `DevRank::None`.
    pub fn rank_ring(&self, face_size: f32, rank: DevRank) -> Option<BorderStyle> {
        let color = self.rank_color(rank)?;
        Some(BorderStyle {
            brush: Brush::Solid(color),
            width: Self::rank_ring_thickness(face_size),
        })
    }

    pub fn settings_shell_geometry(&self, screen_work_height: f32) -> SettingsShellGeometry {
        let d = &self.look.current;
        let max_h = (screen_work_height - 24.0).max(200.0);
        let corners = if self.look.prism {
            (d.corners + 12.0) as f32
        } else if d.glass {
            0.0
        } else {
            d.corners as f32
        };
        let border_thickness = if self.look.prism {
            0.0
        } else if d.edge != 0 {
            d.edge_width as f32
        } else {
            1.0
        };
        let shadow = if self.look.prism {
            None
        } else if d.shadow != 0 {
            Some(BoxShadow {
                offset: [7.0, 7.0],
                blur_radius: 0.0,
                spread: 0.0,
                color: Color32(d.shadow),
            })
        } else {
            Some(BoxShadow {
                offset: [0.0, 4.0],
                blur_radius: 28.0,
                spread: 0.0,
                color: Color32(0x8000_0000),
            })
        };
        let (prism_sidebar_inset, prism_sidebar_corners, prism_sidebar_shadow) = if self.look.prism
        {
            (
                12.0,
                d.corners as f32,
                Some(BoxShadow {
                    offset: [0.0, 4.0],
                    blur_radius: 15.0,
                    spread: 0.0,
                    color: Color32(0x5500_0000),
                }),
            )
        } else {
            (0.0, 0.0, None)
        };
        SettingsShellGeometry {
            width: 980.0,
            height: 740.0_f32.min(max_h),
            sidebar_width: 232.0,
            outer_margin: if d.glass { 0.0 } else { 16.0 },
            corners,
            border_thickness,
            border_color: self.edge,
            shadow,
            prism_sidebar_inset,
            prism_sidebar_corners,
            prism_sidebar_shadow,
        }
    }
}
