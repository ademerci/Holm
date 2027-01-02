//! Part 1 of `overlay-window.md`: `Placement`, a pure function from screens, settings and shape to the window box,
//! the notch position, the fitted scale and the hit rectangle (OVL-003, OVL-004, OVL-005, the arithmetic of OVL-006).

use holm_base::screen::{Rect, Screen, ScreenId};

use crate::motion::Shape;

/// The settings part 1 reads (`Monitor`, `CollapsedScale`, `ExpandedScale`, `ExpandedWidth`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlaceSettings {
    pub monitor: Option<String>,
    pub collapsed_scale: f64,
    pub expanded_scale: f64,
    pub expanded_width: f64,
}

/// What part 1 gives: all device px except `scale`; `cx` is on the desktop, `notch_x` and `hit` relative to the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub screen: usize,
    pub window: Rect,
    pub cx: f64,
    pub notch_x: f64,
    pub scale: f64,
    pub hit: Rect,
}

/// One entry of the screen menu (step 8).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub id: ScreenId,
    pub label: String,
    pub ticked: bool,
}

const EAR: f64 = 10.0;
const BASE_WIDTH: f64 = 560.0;

/// Device px: nearest, half to even (part 1).
fn round(v: f64) -> i32 {
    v.round_ties_even() as i32
}

fn scaling(s: &Screen) -> f64 {
    if s.scaling.is_finite() && s.scaling > 0.0 {
        s.scaling
    } else {
        1.0
    }
}

/// Scales from settings, clamped to 0.7 to 1.5 (`storage.md`).
fn setting_scale(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.7, 1.5)
    } else {
        1.0
    }
}

/// Step 1: the key of a screen, its name or `X,Y` of its top left corner.
pub fn screen_key(s: &Screen) -> String {
    s.name.clone().unwrap_or_else(|| format!("{},{}", s.x, s.y))
}

/// Step 1: the chosen screen. `Monitor` is compared ignoring case, first with the names, then with `X,Y`; no match:
/// the primary, else the first. `None` only for an empty list.
pub fn choose(screens: &[Screen], monitor: Option<&str>) -> Option<usize> {
    if screens.is_empty() {
        return None;
    }
    let m = monitor.map(str::to_lowercase);
    let found = m.as_deref().and_then(|m| {
        screens
            .iter()
            .position(|s| s.name.as_deref().is_some_and(|n| n.to_lowercase() == m))
            .or_else(|| screens.iter().position(|s| format!("{},{}", s.x, s.y) == m))
    });
    Some(
        found
            .or_else(|| screens.iter().position(|s| s.primary))
            .unwrap_or(0),
    )
}

/// Step 1 and conflict 4: what choosing screen `i` stores in `Monitor`: its name, or `X,Y` if it has none or the name
/// is not unique.
pub fn store_key(screens: &[Screen], i: usize) -> String {
    let s = &screens[i];
    match &s.name {
        Some(n)
            if screens
                .iter()
                .filter(|o| {
                    o.name
                        .as_deref()
                        .is_some_and(|o| o.to_lowercase() == n.to_lowercase())
                })
                .count()
                == 1 =>
        {
            n.clone()
        }
        _ => format!("{},{}", s.x, s.y),
    }
}

/// Step 2: the usable width `A` in device-independent px.
pub fn usable_width(s: &Screen) -> f64 {
    (s.width as f64 / scaling(s)).floor().max(3.0)
}

/// Step 3: `frame` and the fitted scale of a shape on a screen of usable width `a`.
pub fn fit(shape: &Shape, a: f64) -> (f64, f64) {
    let frame = shape.w + 2.0 * (EAR + shape.lean.abs());
    let fitted = shape.scale.min((a - 2.0).max(1.0) / frame);
    (frame, fitted)
}

/// Step 4: the base width `B` in device-independent px.
fn base_width(st: &PlaceSettings) -> f64 {
    let ew = if st.expanded_width.is_finite() {
        st.expanded_width
    } else {
        0.0
    };
    let big = setting_scale(st.collapsed_scale).max(setting_scale(st.expanded_scale));
    (BASE_WIDTH.max((ew + 20.0) * 1.12) * big).ceil()
}

/// Step 5: the notch centre on the desktop for fraction `f` and base width `wb` (device px).
fn centre(s: &Screen, f: Option<f64>, wb: f64) -> f64 {
    let f = f
        .filter(|f| f.is_finite())
        .map_or(0.5, |f| f.clamp(0.0, 1.0));
    clamp_centre(s, s.x as f64 + s.width as f64 * f, wb)
}

fn clamp_centre(s: &Screen, cx: f64, wb: f64) -> f64 {
    let (left, right) = (s.x as f64, s.x as f64 + s.width as f64);
    let lo = left + wb / 2.0;
    cx.clamp(lo, lo.max(right - wb / 2.0))
}

/// Step 5: the box's `x` for a centre and box width `wd`, kept on the screen.
pub fn box_x(s: &Screen, cx: f64, wd: i32) -> i32 {
    let left = s.x;
    round(cx - wd as f64 / 2.0).clamp(left, left.max(s.x + s.width - wd))
}

/// Step 6: the fraction of a centre `cx` (for a drag).
pub fn fraction(s: &Screen, cx: f64) -> f64 {
    ((cx - s.x as f64) / (s.width as f64).max(1.0)).clamp(0.0, 1.0)
}

/// Step 5 for a drag: the centre of `cx` clamped as step 5 does, with the base width of these settings.
pub fn clamp_cx(s: &Screen, st: &PlaceSettings, cx: f64) -> f64 {
    clamp_centre(
        s,
        cx,
        round(base_width(st).min(usable_width(s)) * scaling(s)) as f64,
    )
}

/// Step 7: the hit rectangle of a shape of width `w` and height `h` at `scale`, around `notch_x`, cut to `bx`
/// (the box, relative to itself).
pub fn hit_rect(w: f64, h: f64, scale: f64, notch_x: f64, scaling: f64, bx: Rect) -> Rect {
    let half = (w + 20.0) * 1.12 * scale * scaling / 2.0;
    let l = (notch_x - half).floor() as i32;
    let r = (notch_x + half).ceil() as i32;
    let b = ((h * scale * 1.15 + 2.0) * scaling).ceil() as i32;
    Rect {
        x: l,
        y: 0,
        width: r - l,
        height: b,
    }
    .intersect(Rect { x: 0, y: 0, ..bx })
}

/// Part 1, steps 1 to 7. `None` only for an empty screen list.
pub fn place(
    screens: &[Screen],
    st: &PlaceSettings,
    fraction: Option<f64>,
    top_offset: i32,
    shape: &Shape,
) -> Option<Placement> {
    let i = choose(screens, st.monitor.as_deref())?;
    let s = &screens[i];
    let k = scaling(s);
    let a = usable_width(s);
    let (frame, scale) = fit(shape, a);
    let b = base_width(st);
    let w = a.min(b.max((frame * scale).ceil() + 2.0));
    let wb = round(a.min(b) * k);
    let wd = round(w * k);
    let hd = round((((shape.h.max(1.0)) * scale * 1.15).ceil() + 2.0) * k);
    let cx = centre(s, fraction, wb as f64);
    let x = box_x(s, cx, wd);
    let notch_x = cx - x as f64;
    let window = Rect {
        x,
        y: s.y + top_offset,
        width: wd,
        height: hd,
    };
    let hit = hit_rect(shape.w, shape.h, scale, notch_x, k, window);
    Some(Placement {
        screen: i,
        window,
        cx,
        notch_x,
        scale,
        hit,
    })
}

/// Step 8: the screen menu; empty for one screen. The chosen entry is ticked by index.
pub fn screen_menu(screens: &[Screen], chosen: usize) -> Vec<MenuEntry> {
    if screens.len() < 2 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..screens.len()).collect();
    order.sort_by_key(|&i| (screens[i].x, screens[i].y));
    let n = order.len();
    order
        .iter()
        .enumerate()
        .map(|(pos, &i)| {
            let mut label = match (n, pos) {
                (2, 0) | (3, 0) => "Left screen".to_string(),
                (3, 1) => "Middle screen".to_string(),
                (2, 1) | (3, 2) => "Right screen".to_string(),
                _ => format!("Screen {}", pos + 1),
            };
            if screens[i].primary {
                label.push_str(" (main display)");
            }
            MenuEntry {
                id: screens[i].id.clone(),
                label,
                ticked: i == chosen,
            }
        })
        .collect()
}
