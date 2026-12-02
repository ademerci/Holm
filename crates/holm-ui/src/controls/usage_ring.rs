//! `UsageRing` and `AiMarks` (Claude 13-ray spark + OpenAI knot) wired to
//! `holm_core::system::ai_usage::{AiTool, AiUsageSnapshot}`
//! (`Holm.App/NotchWindow.AiUsage.cs:27-120` & `Holm.App/AiMarks.cs`).

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Mutex};

use holm_core::system::ai_usage::{AiTool, AiUsageSnapshot};
use taffy::AvailableSpace;

use crate::display_list::{
    Affine2D, Brush, Color32, DisplayCommand, DisplayList, LineCap, LineJoin, Rect, VectorPath,
    VectorPathBuilder,
};
use crate::scene::CustomControl;
use crate::text::TextEngine;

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

    pub fn paint(tool: AiTool, bounds: Rect, color: Option<Color32>, list: &mut DisplayList) {
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return;
        }
        list.push(DisplayCommand::PushLayer {
            opacity: 1.0,
            transform: Affine2D::translate(bounds.x, bounds.y)
                * Affine2D::scale(bounds.width / 24.0, bounds.height / 24.0),
        });
        match tool {
            AiTool::ClaudeCode => {
                list.push(DisplayCommand::StrokePath {
                    path: Self::spark_path(),
                    brush: Brush::Solid(color.unwrap_or(CLAUDE_COLOR)),
                    width: 2.35,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    glow: None,
                });
            }
            AiTool::Codex => {
                list.push(DisplayCommand::FillPath {
                    path: Self::knot_path(),
                    brush: Brush::Solid(color.unwrap_or(Color32::WHITE)),
                    even_odd: false,
                });
            }
        }
        list.push(DisplayCommand::PopLayer);
    }
}

struct UsageRingInner {
    size: f32,
    tool: AiTool,
    percent: Option<f64>,
    is_stale: bool,
    working: bool,
    animate: bool,
    ink: Color32,
    spin_angle_deg: f32,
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
                tool: AiTool::ClaudeCode,
                percent: None,
                is_stale: false,
                working: false,
                animate: true,
                ink,
                spin_angle_deg: 0.0,
            })),
        }
    }

    pub fn color_of(percent: Option<f64>) -> Color32 {
        match percent {
            Some(p) if p >= 70.0 => CRITICAL_COLOR,
            Some(p) if p >= 50.0 => WATCH_COLOR,
            _ => AMPLE_COLOR,
        }
    }

    pub fn name_of(tool: AiTool) -> &'static str {
        match tool {
            AiTool::ClaudeCode => "Claude",
            AiTool::Codex => "Codex",
        }
    }

    pub fn update(&self, usage: &AiUsageSnapshot, animate: bool) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tool = usage.tool;
        g.percent = usage.percent;
        g.is_stale = usage.is_stale;
        g.working = !usage.active.is_empty();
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
        let arc_opacity = if g.is_stale { 0.45 } else { 1.0 };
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
        AiMarks::paint(g.tool, mark_rect, Some(g.ink), list);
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

    fn paint(&self, bounds: Rect, list: &mut DisplayList, _text: &mut TextEngine) {
        UsageRing::paint(self, bounds, list);
    }

    fn needs_frames(&self) -> bool {
        self.is_spinning()
    }
}

/// Parses an SVG path data string (`M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `Q/q`, `A/a`, `Z/z`)
/// into a `VectorPath`.
pub fn svg_path_to_vector_path(d: &str) -> VectorPath {
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut pb = VectorPathBuilder::new();
    let mut cur = [0.0f32, 0.0f32];
    let mut start = [0.0f32, 0.0f32];
    let mut cmd = b'M';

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
                continue;
            }
        }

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
