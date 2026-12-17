//! `UsageRing` and `AiMarks` for all 6 local AI tools (`ClaudeCode`, `Codex`,
//! `GeminiCli`, `Antigravity`, `GitHubCopilot`, `Pi`) wired to
//! `holm_core::system::ai_usage::{AiTool, AiUsageLimit, AiUsageSnapshot, LocalAiTool, LocalAiUsageSnapshot}`
//! (`Holm.App/NotchWindow.AiUsage.cs:27-129` & `Holm.App/AiMarks.cs`).

use std::f32::consts::{PI, TAU};
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::system::ai_usage::{
    AiTool, AiUsageLimit, AiUsageSnapshot, LocalAiTool, LocalAiUsageSnapshot,
};
use image::ImageReader;
use taffy::AvailableSpace;

use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, PositionedGlyph,
    Rect, TextureFilter, TextureId, VectorPath, VectorPathBuilder,
};
use crate::fonts::ai_launcher_png;
use crate::renderer::TextureStore;
use crate::scene::CustomControl;
use crate::text::{TextEngine, TextStyle};

pub const AMPLE_COLOR: Color32 = Color32(0xFF00_FF88);
pub const WATCH_COLOR: Color32 = Color32(0xFFF2_FF00);
pub const CRITICAL_COLOR: Color32 = Color32(0xFFFF_3F00);
pub const TRACK_COLOR: Color32 = Color32(0xFF30_3030);
pub const CLAUDE_COLOR: Color32 = Color32(0xFFD9_7757);

/// Claude's 13 uneven rays on a 24×24 grid (`AiMarks.cs:20-24`).
const CLAUDE_RAYS: &[(f32, f32)] = &[
    (-4.0, 10.6),
    (27.0, 8.4),
    (52.0, 10.2),
    (83.0, 9.0),
    (113.0, 10.8),
    (141.0, 8.2),
    (168.0, 10.4),
    (197.0, 9.4),
    (226.0, 10.9),
    (254.0, 8.0),
    (284.0, 10.1),
    (313.0, 8.8),
    (338.0, 9.7),
];

/// OpenAI's knot from Simple Icons on a 24×24 grid (`AiMarks.cs:42-58`).
pub const OPENAI_KNOT_SVG: &str = "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818\
a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001\
A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729z\
m-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686\
a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944z\
m-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324\
a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464z\
M2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685\
a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872z\
m16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772\
a.79.79 0 0 0-.407-.667z\
m2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615\
l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66z\
M8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459\
a.7948.7948 0 0 0-.3927.6813z\
m1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z";

/// Antigravity mono mark from Lobe Icons (MIT, see `Assets/AiLauncher/LICENSE.txt`) on a 24×24 grid.
pub const ANTIGRAVITY_SVG: &str =
    "M21.751 22.607c1.34 1.005 3.35.335 1.508-1.508C17.73 15.74 18.904 1 12.037 1 \
     5.17 1 6.342 15.74.815 21.1c-2.01 2.009.167 2.511 1.507 1.506 \
     5.192-3.517 4.857-9.714 9.715-9.714 4.857 0 4.522 6.197 9.714 9.715z";

static NEXT_LAUNCHER_TEXTURE_ID: AtomicU64 = AtomicU64::new(0x5000_0000_0000_0001);

/// Optional uploaded PNG textures for launcher-tile marks (`gemini`, `github-copilot`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiLauncherTextures {
    pub gemini: Option<TextureId>,
    pub copilot: Option<TextureId>,
}

/// Clockwise 12-o'clock arc path (`UsageRing.Arc`). Returns `None` for `< 0.5%` or `>= 99.5%`.
pub fn usage_arc_path(c: f32, r: f32, percent: f64) -> Option<VectorPath> {
    if !c.is_finite()
        || !r.is_finite()
        || r <= 0.0
        || !percent.is_finite()
        || !(0.5..99.5).contains(&percent)
    {
        return None;
    }
    let angle = (percent as f32 / 100.0) * TAU;
    let end_x = c + r * angle.sin();
    let end_y = c - r * angle.cos();
    let mut pb = VectorPathBuilder::new();
    pb.move_to([c, c - r])
        .arc_to(r, r, 0.0, angle > PI, true, [end_x, end_y]);
    Some(pb.build())
}

pub struct AiMarks;

impl AiMarks {
    pub fn spark_path() -> VectorPath {
        let mut pb = VectorPathBuilder::new();
        for &(angle_deg, length) in CLAUDE_RAYS {
            let a = angle_deg.to_radians();
            let dx = a.sin();
            let dy = -a.cos();
            pb.move_to([12.0 + dx * 1.2, 12.0 + dy * 1.2])
                .line_to([12.0 + dx * length, 12.0 + dy * length]);
        }
        pb.build()
    }

    pub fn knot_path() -> VectorPath {
        svg_path_to_vector_path(OPENAI_KNOT_SVG)
    }

    pub fn antigravity_path() -> VectorPath {
        svg_path_to_vector_path(ANTIGRAVITY_SVG)
    }

    pub fn upload_launcher_textures(store: &mut TextureStore) -> AiLauncherTextures {
        AiLauncherTextures {
            gemini: decode_and_upload_png(ai_launcher_png("gemini"), store),
            copilot: decode_and_upload_png(ai_launcher_png("github-copilot"), store),
        }
    }

    pub fn paint(tool: AiTool, bounds: Rect, color: Option<Color32>, list: &mut DisplayList) {
        Self::paint_local(LocalAiTool::from(tool), bounds, color, list);
    }

    pub fn paint_local(
        tool: LocalAiTool,
        bounds: Rect,
        color: Option<Color32>,
        list: &mut DisplayList,
    ) {
        Self::paint_local_with(tool, bounds, color, None, None, list);
    }

    pub fn paint_local_with(
        tool: LocalAiTool,
        bounds: Rect,
        color: Option<Color32>,
        textures: Option<&AiLauncherTextures>,
        text: Option<&mut TextEngine>,
        list: &mut DisplayList,
    ) {
        if !bounds.width.is_finite()
            || !bounds.height.is_finite()
            || bounds.width <= 0.0
            || bounds.height <= 0.0
        {
            return;
        }
        match tool {
            LocalAiTool::ClaudeCode | LocalAiTool::Codex | LocalAiTool::Antigravity => {
                list.push(DisplayCommand::PushLayer {
                    opacity: 1.0,
                    transform: Affine2D::translate(bounds.x, bounds.y)
                        * Affine2D::scale(bounds.width / 24.0, bounds.height / 24.0),
                });
                match tool {
                    LocalAiTool::ClaudeCode => {
                        list.push(DisplayCommand::StrokePath {
                            path: Self::spark_path(),
                            brush: Brush::Solid(color.unwrap_or(CLAUDE_COLOR)),
                            width: 2.35,
                            cap: LineCap::Round,
                            join: LineJoin::Round,
                            glow: None,
                        });
                    }
                    LocalAiTool::Codex => {
                        list.push(DisplayCommand::FillPath {
                            path: Self::knot_path(),
                            brush: Brush::Solid(color.unwrap_or(Color32::WHITE)),
                            even_odd: false,
                        });
                    }
                    LocalAiTool::Antigravity => {
                        list.push(DisplayCommand::FillPath {
                            path: Self::antigravity_path(),
                            brush: Brush::Solid(color.unwrap_or(Color32::WHITE)),
                            even_odd: false,
                        });
                    }
                    _ => unreachable!(),
                }
                list.push(DisplayCommand::PopLayer);
            }
            LocalAiTool::GeminiCli => {
                let tex = textures.and_then(|t| t.gemini);
                paint_ai_tile(bounds, tex, true, list);
            }
            LocalAiTool::GitHubCopilot => {
                let tex = textures.and_then(|t| t.copilot);
                paint_ai_tile(bounds, tex, false, list);
            }
            LocalAiTool::Cursor => {
                // A plain isometric cube, its top face filled (`AiMarks.Cube`, no brand artwork).
                let ink = Brush::Solid(color.unwrap_or(Color32::WHITE));
                list.push(DisplayCommand::PushLayer {
                    opacity: 1.0,
                    transform: Affine2D::translate(bounds.x, bounds.y)
                        * Affine2D::scale(bounds.width / 24.0, bounds.height / 24.0),
                });
                list.push(DisplayCommand::FillPath {
                    path: svg_path_to_vector_path("M12,2.5 L20.5,7.25 L12,12 L3.5,7.25 Z"),
                    brush: ink.clone(),
                    even_odd: false,
                });
                list.push(DisplayCommand::StrokePath {
                    path: svg_path_to_vector_path(
                        "M12,2.5 L20.5,7.25 L20.5,16.75 L12,21.5 L3.5,16.75 L3.5,7.25 Z M3.5,7.25 L12,12 L20.5,7.25 M12,12 L12,21.5",
                    ),
                    brush: ink,
                    width: 1.9,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
                list.push(DisplayCommand::PopLayer);
            }
            LocalAiTool::Pi => {
                let ink = color.unwrap_or(Color32::WHITE);
                if let Some(engine) = text {
                    let style = TextStyle {
                        font_family: "sans".to_string(),
                        font_size: bounds.height.max(6.0),
                        weight: 600,
                        color: ink,
                        ..TextStyle::default()
                    };
                    let laid = engine.layout_text("π", &style, None);
                    let ox = bounds.x + (bounds.width - laid.width) * 0.5;
                    let oy = bounds.y + (bounds.height - laid.height) * 0.5;
                    for batch in &laid.runs {
                        let glyphs = batch
                            .glyphs
                            .iter()
                            .map(|g| PositionedGlyph {
                                glyph_key: g.glyph_key,
                                x: ox + g.x,
                                y: oy + g.y,
                            })
                            .collect();
                        list.push(DisplayCommand::DrawGlyphRun {
                            color: batch.color,
                            glyphs,
                        });
                    }
                } else {
                    list.push(DisplayCommand::PushLayer {
                        opacity: 1.0,
                        transform: Affine2D::translate(bounds.x, bounds.y)
                            * Affine2D::scale(bounds.width / 24.0, bounds.height / 24.0),
                    });
                    list.push(DisplayCommand::StrokePath {
                        path: svg_path_to_vector_path("M4,7 H20 M9,7 V18 C9,19.5 8,20 7,20 M15,7 V17 C15,19 16,20 18,19"),
                        brush: Brush::Solid(ink),
                        width: 2.2,
                        cap: LineCap::Round,
                        join: LineJoin::Round,
                        glow: None,
                    });
                    list.push(DisplayCommand::PopLayer);
                }
            }
        }
    }
}

fn decode_and_upload_png(png_bytes: Option<&[u8]>, store: &mut TextureStore) -> Option<TextureId> {
    let bytes = png_bytes?;
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let rgba = reader.decode().ok()?.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let id = TextureId(NEXT_LAUNCHER_TEXTURE_ID.fetch_add(1, Ordering::Relaxed));
    store.insert_rgba_straight(id, w, h, rgba.as_raw());
    Some(id)
}

fn paint_ai_tile(
    bounds: Rect,
    texture: Option<TextureId>,
    is_gemini: bool,
    list: &mut DisplayList,
) {
    let size = bounds.width.min(bounds.height);
    let r = size * 0.28;
    list.push(DisplayCommand::FillRoundedRect {
        rect: bounds,
        radii: [r; 4],
        brush: Brush::Solid(Color32::WHITE),
        shadow: None,
    });
    let inner_size = size * 0.76;
    let inner = Rect::new(
        bounds.x + (bounds.width - inner_size) * 0.5,
        bounds.y + (bounds.height - inner_size) * 0.5,
        inner_size,
        inner_size,
    );
    if let Some(tex) = texture {
        list.push(DisplayCommand::DrawTexturedQuad {
            dst: inner,
            uv: Rect::new(0.0, 0.0, 1.0, 1.0),
            texture: tex,
            tint: Color32::WHITE,
            filter: TextureFilter::Linear,
            radii: [0.0; 4],
        });
        return;
    }
    list.push(DisplayCommand::PushLayer {
        opacity: 1.0,
        transform: Affine2D::translate(inner.x, inner.y)
            * Affine2D::scale(inner.width / 24.0, inner.height / 24.0),
    });
    if is_gemini {
        let star = svg_path_to_vector_path(
            "M12,2 Q12,12 22,12 Q12,12 12,22 Q12,12 2,12 Q12,12 12,2 Z",
        );
        list.push(DisplayCommand::FillPath {
            path: star,
            brush: Brush::Solid(Color32(0xFF42_85F4)),
            even_odd: false,
        });
    } else {
        list.push(DisplayCommand::FillRoundedRect {
            rect: Rect::new(3.0, 7.0, 18.0, 11.0),
            radii: [5.0; 4],
            brush: Brush::Solid(Color32(0xFF24_292F)),
            shadow: None,
        });
        list.push(DisplayCommand::FillEllipse {
            center: [8.5, 12.5],
            rx: 1.8,
            ry: 2.2,
            brush: Brush::Solid(Color32::WHITE),
        });
        list.push(DisplayCommand::FillEllipse {
            center: [15.5, 12.5],
            rx: 1.8,
            ry: 2.2,
            brush: Brush::Solid(Color32::WHITE),
        });
    }
    list.push(DisplayCommand::PopLayer);
}

struct UsageRingInner {
    size: f32,
    tool: LocalAiTool,
    percent: Option<f64>,
    is_stale: bool,
    disabled: bool,
    working: bool,
    animate: bool,
    ink: Color32,
    spin_angle_deg: f32,
    launcher_textures: Option<AiLauncherTextures>,
}

#[derive(Clone)]
pub struct UsageRing {
    inner: Arc<Mutex<UsageRingInner>>,
}

impl UsageRing {
    pub const SPIN_PERIOD_S: f64 = 1.4;

    pub fn new(size: f32, ink: Color32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(UsageRingInner {
                size,
                tool: LocalAiTool::ClaudeCode,
                percent: None,
                is_stale: false,
                disabled: false,
                working: false,
                animate: true,
                ink,
                spin_angle_deg: 0.0,
                launcher_textures: None,
            })),
        }
    }

    pub fn with_launcher_textures(self, textures: AiLauncherTextures) -> Self {
        self.set_launcher_textures(textures);
        self
    }

    pub fn set_launcher_textures(&self, textures: AiLauncherTextures) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .launcher_textures = Some(textures);
    }

    pub fn color_of(percent: Option<f64>) -> Color32 {
        match percent {
            Some(p) if p >= 70.0 => CRITICAL_COLOR,
            Some(p) if p >= 50.0 => WATCH_COLOR,
            _ => AMPLE_COLOR,
        }
    }

    pub fn color_of_limit(limit: &AiUsageLimit) -> Color32 {
        if limit.is_disabled {
            TRACK_COLOR
        } else {
            Self::color_of(Some(limit.used_percent))
        }
    }

    pub fn name_of(tool: AiTool) -> &'static str {
        Self::name_of_local(LocalAiTool::from(tool))
    }

    pub fn name_of_local(tool: LocalAiTool) -> &'static str {
        match tool {
            LocalAiTool::ClaudeCode => "Claude",
            LocalAiTool::Codex => "Codex",
            LocalAiTool::GeminiCli => "Gemini CLI",
            LocalAiTool::Antigravity => "Antigravity",
            LocalAiTool::GitHubCopilot => "GitHub Copilot",
            LocalAiTool::Pi => "Pi",
            LocalAiTool::Cursor => "Cursor",
        }
    }

    pub fn set_disabled(&self, disabled: bool) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .disabled = disabled;
    }

    pub fn is_disabled(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .disabled
    }

    pub fn tool(&self) -> LocalAiTool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).tool
    }

    pub fn update(&self, usage: &AiUsageSnapshot, animate: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tool = LocalAiTool::from(usage.tool);
        g.percent = usage.percent;
        g.is_stale = usage.is_stale;
        g.disabled = !usage.limits.is_empty() && usage.limits.iter().all(|l| l.is_disabled);
        g.working = !usage.active.is_empty();
        g.animate = animate;
        if !g.working || !g.animate {
            g.spin_angle_deg = 0.0;
        }
    }

    pub fn update_local(&self, usage: &LocalAiUsageSnapshot, animate: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tool = usage.tool;
        if let Some(ref snap) = usage.snapshot {
            g.percent = snap.percent;
            g.is_stale = snap.is_stale;
            g.disabled = !snap.limits.is_empty() && snap.limits.iter().all(|l| l.is_disabled);
            g.working = !snap.active.is_empty();
        } else {
            g.percent = None;
            g.is_stale = false;
            g.disabled = false;
            g.working = false;
        }
        g.animate = animate;
        if !g.working || !g.animate {
            g.spin_angle_deg = 0.0;
        }
    }

    pub fn update_limits(
        &self,
        tool: LocalAiTool,
        percent: Option<f64>,
        limits: &[AiUsageLimit],
        is_stale: bool,
        working: bool,
        animate: bool,
    ) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tool = tool;
        g.percent = percent;
        g.is_stale = is_stale;
        g.disabled = !limits.is_empty() && limits.iter().all(|l| l.is_disabled);
        g.working = working;
        g.animate = animate;
        if !g.working || !g.animate {
            g.spin_angle_deg = 0.0;
        }
    }

    pub fn step(&self, elapsed_s: f64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !g.working || !g.animate {
            g.spin_angle_deg = 0.0;
            return false;
        }
        if !elapsed_s.is_finite() {
            return true;
        }
        g.spin_angle_deg = (((elapsed_s % Self::SPIN_PERIOD_S) / Self::SPIN_PERIOD_S) * 360.0) as f32;
        true
    }

    pub fn is_spinning(&self) -> bool {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.working && g.animate
    }

    pub fn paint(&self, bounds: Rect, list: &mut DisplayList) {
        self.paint_with_text(bounds, list, None);
    }

    pub fn paint_with_text(
        &self,
        bounds: Rect,
        list: &mut DisplayList,
        text: Option<&mut TextEngine>,
    ) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let size = bounds.width.min(bounds.height).max(1.0);
        let stroke = (size / 11.0).max(1.8);
        let radius = (size - stroke) * 0.5;
        let cx = bounds.x + bounds.width * 0.5;
        let cy = bounds.y + bounds.height * 0.5;

        // Track ring
        list.push(DisplayCommand::StrokeEllipse {
            center: [cx, cy],
            rx: radius,
            ry: radius,
            brush: Brush::Solid(TRACK_COLOR),
            width: stroke,
        });

        // Usage arc
        let pct = g
            .percent
            .filter(|p| p.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        let arc_color = Self::color_of(g.percent);
        let arc_opacity = if g.is_stale || g.disabled { 0.45 } else { 1.0 };
        if pct >= 0.5 {
            if arc_opacity < 0.999 {
                list.push(DisplayCommand::PushLayer {
                    opacity: arc_opacity,
                    transform: Affine2D::IDENTITY,
                });
            }
            if pct >= 99.5 {
                list.push(DisplayCommand::StrokeEllipse {
                    center: [cx, cy],
                    rx: radius,
                    ry: radius,
                    brush: Brush::Solid(arc_color),
                    width: stroke,
                });
            } else if let Some(arc) = usage_arc_path(0.0, radius, pct) {
                list.push(DisplayCommand::PushLayer {
                    opacity: 1.0,
                    transform: Affine2D::translate(cx, cy),
                });
                list.push(DisplayCommand::StrokePath {
                    path: arc,
                    brush: Brush::Solid(arc_color),
                    width: stroke,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
                list.push(DisplayCommand::PopLayer);
            }
            if arc_opacity < 0.999 {
                list.push(DisplayCommand::PopLayer);
            }
        }

        // Inner working 22% arc
        if g.working {
            let inner_r = (radius - stroke - 0.8).max(1.0);
            if let Some(arc) = usage_arc_path(0.0, inner_r, 22.0) {
                list.push(DisplayCommand::PushLayer {
                    opacity: 1.0,
                    transform: Affine2D::translate(cx, cy) * Affine2D::rotate_deg(g.spin_angle_deg),
                });
                list.push(DisplayCommand::StrokePath {
                    path: arc,
                    brush: Brush::Solid(g.ink),
                    width: (stroke * 0.55).max(1.0),
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
                list.push(DisplayCommand::PopLayer);
            }
        }

        // Centered AiMarks
        let mark_size = (size * 0.46).round().max(4.0);
        let mark_rect = Rect::new(
            cx - mark_size * 0.5,
            cy - mark_size * 0.5,
            mark_size,
            mark_size,
        );
        if g.disabled {
            list.push(DisplayCommand::PushLayer {
                opacity: 0.55,
                transform: Affine2D::IDENTITY,
            });
        }
        AiMarks::paint_local_with(
            g.tool,
            mark_rect,
            Some(g.ink),
            g.launcher_textures.as_ref(),
            text,
            list,
        );
        if g.disabled {
            list.push(DisplayCommand::PopLayer);
        }
    }
}

impl CustomControl for UsageRing {
    fn measure(
        &self,
        known: taffy::Size<Option<f32>>,
        _available: taffy::Size<AvailableSpace>,
        _text: &mut TextEngine,
    ) -> taffy::Size<f32> {
        let size = self.inner.lock().unwrap_or_else(|e| e.into_inner()).size;
        taffy::Size {
            width: known.width.unwrap_or(size),
            height: known.height.unwrap_or(size),
        }
    }

    fn paint(&self, bounds: Rect, list: &mut DisplayList, text: &mut TextEngine) {
        UsageRing::paint_with_text(self, bounds, list, Some(text));
    }

    // The owner steps the spin from a ~30 fps timer: as a frame source it kept the whole
    // window at 60 fps for as long as an agent worked.
    fn needs_frames(&self) -> bool {
        false
    }
}

/// Parses an SVG path data string (`M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `S/s`, `Q/q`, `T/t`,
/// `A/a`, `Z/z`) into a `VectorPath`.
pub fn svg_path_to_vector_path(d: &str) -> VectorPath {
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut pb = VectorPathBuilder::new();
    let mut cur = [0.0f32, 0.0f32];
    let mut start = [0.0f32, 0.0f32];
    let mut cmd = b'M';
    // The last control point of a cubic or quadratic segment, which `S` and `T` mirror.
    let mut last_cubic: Option<[f32; 2]> = None;
    let mut last_quad: Option<[f32; 2]> = None;

    let skip_sep = |idx: &mut usize| {
        while *idx < bytes.len()
            && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',')
        {
            *idx += 1;
        }
    };

    let parse_num = |idx: &mut usize| -> Option<f32> {
        skip_sep(idx);
        if *idx >= bytes.len() {
            return None;
        }
        let begin = *idx;
        if bytes[*idx] == b'+' || bytes[*idx] == b'-' {
            *idx += 1;
        }
        let mut has_digit = false;
        while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
            has_digit = true;
            *idx += 1;
        }
        if *idx < bytes.len() && bytes[*idx] == b'.' {
            *idx += 1;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                has_digit = true;
                *idx += 1;
            }
        }
        if !has_digit {
            *idx = begin;
            return None;
        }
        if *idx < bytes.len() && (bytes[*idx] == b'e' || bytes[*idx] == b'E') {
            let exp_pos = *idx;
            *idx += 1;
            if *idx < bytes.len() && (bytes[*idx] == b'+' || bytes[*idx] == b'-') {
                *idx += 1;
            }
            let mut exp_digits = false;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                exp_digits = true;
                *idx += 1;
            }
            if !exp_digits {
                *idx = exp_pos;
            }
        }
        std::str::from_utf8(&bytes[begin..*idx])
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
    };

    let parse_flag = |idx: &mut usize| -> Option<bool> {
        skip_sep(idx);
        if *idx >= bytes.len() {
            return None;
        }
        match bytes[*idx] {
            b'0' => {
                *idx += 1;
                Some(false)
            }
            b'1' => {
                *idx += 1;
                Some(true)
            }
            _ => None,
        }
    };

    while i < bytes.len() {
        skip_sep(&mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                pb.close();
                cur = start;
                (last_cubic, last_quad) = (None, None);
                continue;
            }
        }

        let (prev_cubic, prev_quad) = (last_cubic.take(), last_quad.take());
        let mirror = |c: Option<[f32; 2]>, at: [f32; 2]| c.map_or(at, |c| [2.0 * at[0] - c[0], 2.0 * at[1] - c[1]]);
        match cmd {
            b'M' | b'm' => {
                let Some(x) = parse_num(&mut i) else { break };
                let Some(y) = parse_num(&mut i) else { break };
                let pt = if cmd == b'm' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                pb.move_to(pt);
                cur = pt;
                start = pt;
                // Subsequent coordinate pairs are implicit L/l
                cmd = if cmd == b'm' { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let Some(x) = parse_num(&mut i) else { break };
                let Some(y) = parse_num(&mut i) else { break };
                let pt = if cmd == b'l' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                pb.line_to(pt);
                cur = pt;
            }
            b'H' | b'h' => {
                let Some(x) = parse_num(&mut i) else { break };
                let nx = if cmd == b'h' { cur[0] + x } else { x };
                cur = [nx, cur[1]];
                pb.line_to(cur);
            }
            b'V' | b'v' => {
                let Some(y) = parse_num(&mut i) else { break };
                let ny = if cmd == b'v' { cur[1] + y } else { y };
                cur = [cur[0], ny];
                pb.line_to(cur);
            }
            b'C' | b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                ) else {
                    break;
                };
                let (c1, c2, end) = if cmd == b'c' {
                    (
                        [cur[0] + x1, cur[1] + y1],
                        [cur[0] + x2, cur[1] + y2],
                        [cur[0] + x, cur[1] + y],
                    )
                } else {
                    ([x1, y1], [x2, y2], [x, y])
                };
                pb.cubic_to(c1, c2, end);
                cur = end;
                last_cubic = Some(c2);
            }
            b'S' | b's' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                ) else {
                    break;
                };
                let (c2, end) = if cmd == b's' {
                    ([cur[0] + x2, cur[1] + y2], [cur[0] + x, cur[1] + y])
                } else {
                    ([x2, y2], [x, y])
                };
                pb.cubic_to(mirror(prev_cubic, cur), c2, end);
                cur = end;
                last_cubic = Some(c2);
            }
            b'Q' | b'q' => {
                let (Some(cx), Some(cy), Some(x), Some(y)) = (
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                ) else {
                    break;
                };
                let (c, end) = if cmd == b'q' {
                    ([cur[0] + cx, cur[1] + cy], [cur[0] + x, cur[1] + y])
                } else {
                    ([cx, cy], [x, y])
                };
                pb.quad_to(c, end);
                cur = end;
                last_quad = Some(c);
            }
            b'T' | b't' => {
                let (Some(x), Some(y)) = (parse_num(&mut i), parse_num(&mut i)) else {
                    break;
                };
                let end = if cmd == b't' { [cur[0] + x, cur[1] + y] } else { [x, y] };
                let c = mirror(prev_quad, cur);
                pb.quad_to(c, end);
                cur = end;
                last_quad = Some(c);
            }
            b'A' | b'a' => {
                let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some(x), Some(y)) = (
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                    parse_flag(&mut i),
                    parse_flag(&mut i),
                    parse_num(&mut i),
                    parse_num(&mut i),
                ) else {
                    break;
                };
                let end = if cmd == b'a' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                pb.arc_to(rx, ry, rot, large, sweep, end);
                cur = end;
            }
            _ => break,
        }
    }

    pb.build()
}
