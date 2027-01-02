//! Self-test pictures of `overlay-window.md` part 1: the window box as `Placement` makes it, with the notch outline of
//! `motion.md` M1 drawn around `notch_x` at the fitted scale and the hit rectangle shown faintly. Written as PNG when
//! `HOLM_UI_PICTURES` names a folder; the pixel checks run always.

use holm_base::screen::{Rect, Screen, ScreenId};
use holm_view::motion::{Cmd, Shape, outline};
use holm_view::placement::{PlaceSettings, Placement, place};
use vello_cpu::color::AlphaColor;
use vello_cpu::kurbo::{self, Affine, BezPath, Point, SvgArc, Vec2};
use vello_cpu::{Pixmap, RenderContext, Resources};

fn screen(width: i32, scaling: f64) -> Screen {
    Screen {
        id: ScreenId("S".into()),
        name: None,
        x: 0,
        y: 0,
        width,
        height: 1080,
        work: Rect {
            x: 0,
            y: 0,
            width,
            height: 1040,
        },
        scaling,
        refresh_mhz: None,
        primary: true,
    }
}

fn path(cmds: &[Cmd]) -> BezPath {
    let mut p = BezPath::new();
    let mut at = Point::ZERO;
    for c in cmds {
        match *c {
            Cmd::Move(x, y) => p.move_to((x, y)),
            Cmd::Line(x, y) => p.line_to((x, y)),
            Cmd::Arc { r, x, y, cw } => {
                let arc = SvgArc {
                    from: at,
                    to: Point::new(x, y),
                    radii: Vec2::new(r, r),
                    x_rotation: 0.0,
                    large_arc: false,
                    sweep: cw,
                };
                match kurbo::Arc::from_svg_arc(&arc) {
                    Some(a) => a.to_cubic_beziers(0.05, |p1, p2, p3| p.curve_to(p1, p2, p3)),
                    None => p.line_to((x, y)),
                }
            }
        }
        at = match *c {
            Cmd::Move(x, y) | Cmd::Line(x, y) | Cmd::Arc { x, y, .. } => Point::new(x, y),
        };
    }
    p.close_path();
    p
}

fn draw(s: &Screen, shape: &Shape, fraction: Option<f64>) -> (Placement, Pixmap) {
    let set = PlaceSettings {
        monitor: None,
        collapsed_scale: 1.0,
        expanded_scale: 1.0,
        expanded_width: 0.0,
    };
    let p = place(std::slice::from_ref(s), &set, fraction, 0, shape).unwrap();
    let (w, h) = (p.window.width as u16, p.window.height as u16);
    let mut ctx = RenderContext::new(w, h);
    let hit = p.hit;
    ctx.set_paint(AlphaColor::from_rgba8(255, 0, 0, 40));
    ctx.fill_rect(&kurbo::Rect::new(
        hit.x as f64,
        hit.y as f64,
        (hit.x + hit.width) as f64,
        (hit.y + hit.height) as f64,
    ));
    let (o, _) = outline(
        shape.w,
        shape.h,
        shape.radius,
        shape.ear,
        0.0,
        0.0,
        s.scaling,
    );
    ctx.set_transform(Affine::translate((p.notch_x, 0.0)) * Affine::scale(s.scaling * p.scale));
    ctx.set_paint(AlphaColor::from_rgba8(0, 0, 0, 255));
    ctx.fill_path(&path(&o));
    let mut pix = Pixmap::new(w, h);
    ctx.flush();
    ctx.render(&mut pix, &mut Resources::new());
    (p, pix)
}

fn alpha(pix: &Pixmap, x: i32, y: i32) -> u8 {
    pix.sample(x as u16, y as u16).a
}

#[test]
fn placement_pictures() {
    let idle = Shape {
        w: 150.0,
        h: 30.0,
        radius: 15.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    };
    let open = Shape {
        w: 520.0,
        h: 190.0,
        radius: 30.0,
        ear: 10.0,
        scale: 1.0,
        lean: 0.0,
    };
    let cases = [
        ("place-closed-1080p", screen(1920, 1.0), idle, None),
        (
            "place-closed-edge-4k-x2",
            screen(3840, 2.0),
            idle,
            Some(1.0),
        ),
        ("place-open-edge-1080p", screen(1920, 1.0), open, Some(1.0)),
        ("place-open-400px", screen(400, 1.0), open, None),
    ];
    for (name, s, shape, f) in cases {
        let (p, pix) = draw(&s, &shape, f);
        // The notch is drawn inside the box, opaque below its centre, see-through beside the hit rectangle.
        assert_eq!(alpha(&pix, p.notch_x as i32, 2), 255, "{name}");
        assert_eq!(
            alpha(
                &pix,
                p.notch_x as i32,
                (shape.h * p.scale * s.scaling) as i32 - 3
            ),
            255,
            "{name}"
        );
        if p.hit.x > 0 {
            assert_eq!(alpha(&pix, p.hit.x - 1, 1), 0, "{name}");
        }
        assert!(
            p.window.x >= s.x && p.window.x + p.window.width <= s.x + s.width,
            "{name}"
        );
        let png = pix.into_png().expect("png");
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), png).unwrap();
        }
    }
}
