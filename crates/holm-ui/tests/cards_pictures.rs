//! Self-test pictures of `notch-cards.md` steps 1 and 2: the outline of `motion.md` M1 at the size `Pick` gives for
//! each state, drawn at scaling 2. Written as PNG when `HOLM_UI_PICTURES` names a folder; the pixel checks run always.

use holm_ui::paint::outline_path;
use holm_view::cards::{PickInput, SlotShows, pick};
use holm_view::motion::outline;
use vello_cpu::color::AlphaColor;
use vello_cpu::kurbo::Affine;
use vello_cpu::{Pixmap, RenderContext, Resources};

const W: u16 = 1_200;
const H: u16 = 440;
const SCALING: f64 = 2.0;

fn draw(i: &PickInput) -> (Pixmap, f64, f64) {
    let p = pick(i);
    let s = p.size;
    let (o, _) = outline(
        s.w as f64,
        s.h as f64,
        s.r as f64,
        s.ear as f64,
        0.0,
        0.0,
        1.0,
    );
    let mut ctx = RenderContext::new(W, H);
    ctx.set_paint(AlphaColor::from_rgba8(255, 255, 255, 255));
    ctx.fill_rect(&vello_cpu::kurbo::Rect::new(0.0, 0.0, W as f64, H as f64));
    let scale = SCALING * s.scale as f64;
    // The outline is centred on x = 0.
    let left = W as f64 / 2.0;
    ctx.set_transform(Affine::translate((left, 0.0)) * Affine::scale(scale));
    ctx.set_paint(AlphaColor::from_rgba8(0, 0, 0, 255));
    ctx.fill_path(&outline_path(&o));
    let mut pix = Pixmap::new(W, H);
    ctx.flush();
    ctx.render(&mut pix, &mut Resources::new());
    (pix, s.w as f64 * scale, s.h as f64 * scale)
}

/// Dark pixels in one row.
fn span(pix: &Pixmap, y: u16) -> usize {
    (0..W).filter(|&x| pix.sample(x, y).r < 128).count()
}

#[test]
fn cards_pictures() {
    let base = PickInput::default();
    let cases: Vec<(&str, PickInput)> = vec![
        ("pick-idle", base.clone()),
        (
            "pick-idle-slim",
            PickInput {
                mini_idle: true,
                ..base.clone()
            },
        ),
        (
            "pick-idle-two-rings",
            PickInput {
                rings: 2,
                ..base.clone()
            },
        ),
        (
            "pick-badge",
            PickInput {
                unread: 1,
                ..base.clone()
            },
        ),
        (
            "pick-media",
            PickInput {
                media_playing: true,
                ..base.clone()
            },
        ),
        (
            "pick-message",
            PickInput {
                slot: SlotShows::Message,
                ..base.clone()
            },
        ),
        (
            "pick-task-three-buttons",
            PickInput {
                card: Some(true),
                ..base.clone()
            },
        ),
        (
            "pick-share-400",
            PickInput {
                sharing: true,
                share_height: Some(120.0),
                ..base.clone()
            },
        ),
        (
            "pick-expanded",
            PickInput {
                open: true,
                open_height: Some(172.0),
                ..base.clone()
            },
        ),
        (
            "pick-idle-hover",
            PickInput {
                hover_growth: true,
                ..base.clone()
            },
        ),
    ];
    for (name, i) in cases {
        let (pix, w, h) = draw(&i);
        // Half way down, the shape is exactly its width wide (ears only at the top); below it, nothing.
        let mid = (h / 2.0) as u16;
        let got = span(&pix, mid) as f64;
        assert!((got - w).abs() <= 2.0, "{name}: {got} vs {w}");
        assert_eq!(span(&pix, (h + 2.0) as u16), 0, "{name}");
        let png = pix.into_png().expect("png");
        if let Some(dir) = std::env::var_os("HOLM_UI_PICTURES") {
            std::fs::write(std::path::Path::new(&dir).join(format!("{name}.png")), png).unwrap();
        }
    }
}
