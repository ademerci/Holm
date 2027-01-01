use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use holm_core::spring::SpringConfig;
use taffy::prelude::*;

use holm_ui::{
    ActiveRenderer, Affine2D, AnimationTimingLease, BUNDLED_FONT_BLOBS, BoxShadow, Brush,
    ClipShape, Color32, CpuRenderer, DirtyFlags, DisplayCommand, DisplayList, FontRegistry,
    GlyphAtlas, GradientStop, HitRect, LineCap, LineJoin, MAX_EAR, MotionScheduler, NativeWindow,
    NodeKind, NodeTransform, NotchShapeTarget, NotchWindowPlatform, PatternKey, PointerButton,
    Rect, RenderBackend, RenderError, Scene, SurfaceRole, TextAlign, TextEngine, TextNodeData,
    TextStyle, TextTrimming, TextureFilter, TextureId, TweenEase, TweenSpec, UiEngine,
    VectorPathBuilder, WgpuRenderer, ai_launcher_png, is_software_adapter_info,
    parse_font_metadata,
};

#[test]
fn bundled_fonts_metadata_and_inter_six_weights() {
    let mut inter_weights = Vec::new();
    let mut inter_subfamilies = Vec::new();
    for &(label, bytes) in BUNDLED_FONT_BLOBS {
        let meta = parse_font_metadata(bytes).expect(label);
        if meta.family == "Inter" {
            inter_weights.push(meta.weight);
            inter_subfamilies.push(meta.subfamily);
        }
        if label == "IBMPlexMono-SemiBold" {
            assert_eq!(meta.family, "IBM Plex Mono", "nameId 16 typographic family");
            assert_eq!(meta.weight, 600);
        }
        if label == "Spectral-SemiBold" {
            assert_eq!(meta.family, "Spectral", "nameId 16 typographic family");
            assert_eq!(meta.weight, 600);
        }
        if label == "HolmIcons" {
            assert_eq!(meta.family, "Holm Icons");
        }
    }
    inter_weights.sort();
    // Inter-Thin in Avalonia 12.1.6 uses usWeightClass=250 (Windows GDI compatibility)
    assert_eq!(inter_weights, vec![250, 300, 400, 500, 600, 700]);
    assert_eq!(inter_subfamilies.len(), 6);

    for name in ["chatgpt", "claude", "copilot", "gemini", "github-copilot"] {
        let png = ai_launcher_png(name).expect("bundled AI launcher PNG");
        assert!(png.starts_with(b"\x89PNG"));
    }
}

#[test]
fn holm_icons_covers_all_91_codepoints_from_icons_txt() {
    // Exact 91 codepoints from tools/icon-font/icons.txt (U+E701..=U+EF3C)
    const ICON_CODEPOINTS: &[u32] = &[
        0xE701, 0xE702, 0xE706, 0xE708, 0xE70B, 0xE710, 0xE711, 0xE713, 0xE714, 0xE715, 0xE716,
        0xE717, 0xE718, 0xE71B, 0xE71D, 0xE720, 0xE721, 0xE722, 0xE724, 0xE72B, 0xE72D, 0xE72E,
        0xE734, 0xE735, 0xE73E, 0xE740, 0xE74D, 0xE74F, 0xE765, 0xE767, 0xE768, 0xE769, 0xE76C,
        0xE774, 0xE77B, 0xE77F, 0xE783, 0xE785, 0xE787, 0xE790, 0xE7B3, 0xE7B8, 0xE7E8, 0xE7F4,
        0xE7F5, 0xE7F6, 0xE7F8, 0xE7FC, 0xE81D, 0xE823, 0xE88E, 0xE894, 0xE895, 0xE896, 0xE8A9,
        0xE8B1, 0xE8B7, 0xE8BD, 0xE8C8, 0xE8D6, 0xE8D7, 0xE8EA, 0xE8ED, 0xE8EE, 0xE8EF, 0xE8FA,
        0xE916, 0xE945, 0xE962, 0xE993, 0xE994, 0xE995, 0xEA8F, 0xEC4F, 0xEC54, 0xEDA2, 0xEDC6,
        0xEF3C, 0xE76E, 0xE7E7, 0xE8D2, 0xE8F2, 0xE8F8, 0xE921, 0xE93E, 0xE95B, 0xEA3B, 0xEB63,
        0xE8A5, 0xE7C2, 0xE9D9,
    ];
    assert_eq!(ICON_CODEPOINTS.len(), 91);

    let holm_icons = BUNDLED_FONT_BLOBS
        .iter()
        .find(|(k, _)| *k == "HolmIcons")
        .unwrap()
        .1;

    for &cp in ICON_CODEPOINTS {
        let ch = char::from_u32(cp).unwrap();
        assert!(
            FontRegistry::bundled_has_glyph(holm_icons, ch),
            "HolmIcons.ttf missing glyph U+{cp:04X}"
        );
    }
}

#[test]
fn unhinted_a8_text_shaping_ellipsis_and_hit_testing() {
    let mut engine = TextEngine::new(false);

    // Shape across Inter, IBM Plex Mono SemiBold, Spectral SemiBold, and Holm Icons
    for (family, weight, sample) in [
        ("sans", 400, "Holm Notch Overlay"),
        ("plex", 600, "00:42:17"),
        ("spectral", 600, "Skokholm Island"),
        ("icons", 400, "\u{E768}\u{E769}"),
    ] {
        let style = TextStyle {
            font_family: family.to_string(),
            font_size: 14.0,
            weight,
            ..TextStyle::default()
        };
        let laid = engine.layout_text(sample, &style, Some(300.0));
        assert!(laid.width > 0.0, "empty width for {family}");
        assert!(laid.height > 0.0, "empty height for {family}");
        assert!(!laid.runs.is_empty(), "no glyph runs for {family}");

        // Confirm greyscale A8 coverage has smooth intermediate alpha values (anti-aliased)
        if family == "sans" {
            let first = &laid.runs[0].glyphs[0];
            let entry = engine.atlas.get(&first.glyph_key).expect("atlas entry");
            assert!(entry.width > 0 && entry.height > 0);
            let mut has_intermediate = false;
            for r in 0..entry.height as usize {
                for c in 0..entry.width as usize {
                    let v = engine.atlas.pixels
                        [(entry.y as usize + r) * engine.atlas.width as usize + entry.x as usize + c];
                    if v > 0 && v < 255 {
                        has_intermediate = true;
                    }
                }
            }
            assert!(has_intermediate, "expected greyscale A8 anti-aliased pixels");
        }
    }

    // 1/4 px subpixel quantization check
    assert_eq!(GlyphAtlas::quantize_subpixel_x_q2(10.0), 0);
    assert_eq!(GlyphAtlas::quantize_subpixel_x_q2(10.26), 1);
    assert_eq!(GlyphAtlas::quantize_subpixel_x_q2(10.51), 2);
    assert_eq!(GlyphAtlas::quantize_subpixel_x_q2(10.76), 3);

    // CharacterEllipsis trimming
    let trim_style = TextStyle {
        font_family: "sans".to_string(),
        font_size: 14.0,
        max_lines: Some(1),
        trimming: TextTrimming::CharacterEllipsis,
        ..TextStyle::default()
    };
    let trimmed = engine.layout_text("A very long song title that overflows", &trim_style, Some(80.0));
    assert!(trimmed.trimmed);
    assert!(trimmed.text.ends_with('…'));
    assert!(trimmed.width <= 80.5, "trimmed width={}", trimmed.width);

    // Cluster hit-testing
    let hit_layout = engine.layout_text("Hello", &TextStyle::default(), None);
    let left_hit = hit_layout.hit_test_point(0.5, 4.0).expect("hit start");
    let right_hit = hit_layout
        .hit_test_point(hit_layout.width + 5.0, 4.0)
        .expect("hit end");
    assert_eq!(left_hit.byte_index, 0);
    assert_eq!(right_hit.byte_index, 5);
}

#[test]
fn display_list_notch_outline_and_affine_inverse() {
    let outline = ClipShape::NotchOutline {
        x: 10.0,
        y: 0.0,
        w: 190.0,
        h: 32.0,
        r: 10.0,
        ear: ClipShape::MAX_EAR,
    };
    let path = ClipShape::notch_outline_path(10.0, 0.0, 190.0, 32.0, 10.0, ClipShape::MAX_EAR);
    let _ = MAX_EAR;
    assert!(path.segments.len() >= 9);
    // Inside center of notch
    assert!(outline.contains(105.0, 16.0));
    // Inside concave top-left flare near y=1
    assert!(outline.contains(5.0, 1.0));
    // Outside bottom-left rounded corner cutout
    assert!(!outline.contains(11.0, 31.0));
    // Outside bottom-right outside body
    assert!(!outline.contains(205.0, 20.0));

    let ts = Affine2D::translate(40.0, 20.0)
        * Affine2D::rotate_deg(15.0)
        * Affine2D::scale(1.5, 0.75)
        * Affine2D::skew_x_deg(8.0);
    let inv = ts.inverse().expect("invertible");
    let p = ts.transform_point(12.0, 34.0);
    let back = inv.transform_point(p[0], p[1]);
    assert!((back[0] - 12.0).abs() < 1e-4);
    assert!((back[1] - 34.0).abs() < 1e-4);
}

#[test]
fn scene_taffy_hidden_display_none_hit_testing_capture_and_hover() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(560.0),
                height: length(200.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    let entered = Arc::new(AtomicUsize::new(0));
    let exited = Arc::new(AtomicUsize::new(0));
    let down_count = Arc::new(AtomicUsize::new(0));
    let move_count = Arc::new(AtomicUsize::new(0));

    let compact = scene.add_node(
        scene.root,
        Style {
            size: Size {
                width: length(190.0),
                height: length(32.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::BLACK)),
            border: None,
            radii: [0.0, 0.0, 10.0, 10.0],
            shadow: None,
        },
    );
    {
        let e = entered.clone();
        let x = exited.clone();
        let d = down_count.clone();
        let m = move_count.clone();
        let node = &mut scene.nodes[compact];
        node.handlers.on_pointer_enter = Some(Arc::new(move |_| {
            e.fetch_add(1, Ordering::SeqCst);
        }));
        node.handlers.on_pointer_exit = Some(Arc::new(move |_| {
            x.fetch_add(1, Ordering::SeqCst);
        }));
        node.handlers.on_pointer_down = Some(Arc::new(move |_, ev| {
            d.fetch_add(1, Ordering::SeqCst);
            ev.handled = true;
        }));
        node.handlers.on_pointer_move = Some(Arc::new(move |_, _| {
            m.fetch_add(1, Ordering::SeqCst);
        }));
    }

    let expanded = scene.add_node(
        scene.root,
        Style {
            size: Size {
                width: length(520.0),
                height: length(150.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::from_argb(255, 20, 20, 24))),
            border: None,
            radii: [16.0; 4],
            shadow: None,
        },
    );
    let expanded_label = scene.add_node(
        expanded,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::new(
            "Expanded Content",
            TextStyle::default(),
        ))),
    );

    // Closed notch invariant: hidden expanded view uses Display::None and has zero layout
    scene.set_visible(expanded, false);
    assert_eq!(scene.nodes[expanded].style.display, Display::None);
    scene.layout(560.0, 200.0, &mut text);
    assert_eq!(scene.nodes[compact].layout, Rect::new(0.0, 0.0, 190.0, 32.0));
    assert_eq!(scene.nodes[expanded].layout, Rect::ZERO);
    assert_eq!(scene.nodes[expanded_label].layout, Rect::ZERO);

    // Paint should only include compact container, not expanded_label
    let dl_closed = scene.paint(&mut text);
    assert!(!dl_closed
        .commands
        .iter()
        .any(|c| matches!(c, DisplayCommand::DrawGlyphRun { .. })));

    // Hover enter + exit diffing
    assert_eq!(scene.dispatch_pointer_move(50.0, 10.0), Some(compact));
    assert_eq!(entered.load(Ordering::SeqCst), 1);
    assert_eq!(exited.load(Ordering::SeqCst), 0);

    assert_eq!(scene.dispatch_pointer_move(400.0, 10.0), Some(scene.root));
    assert_eq!(exited.load(Ordering::SeqCst), 1);

    // Pointer capture delivers events even outside node bounds
    scene.set_pointer_capture(Some(compact));
    assert_eq!(
        scene.dispatch_pointer_down(450.0, 180.0, PointerButton::Left),
        Some(compact)
    );
    assert_eq!(down_count.load(Ordering::SeqCst), 1);
    assert_eq!(scene.dispatch_pointer_move(500.0, 190.0), Some(compact));
    assert!(move_count.load(Ordering::SeqCst) >= 2);
    scene.set_pointer_capture(None);

    // Re-showing expanded restores Display::Flex and lays out text
    scene.set_visible(expanded, true);
    scene.layout(560.0, 200.0, &mut text);
    assert!(scene.nodes[expanded].layout.height >= 149.0);
    assert!(scene.nodes[expanded_label].layout.width > 0.0);

    // Transform dirty flag updates without dirtying taffy layout
    scene.set_transform(
        compact,
        NodeTransform {
            translate: [100.0, 10.0],
            scale: [1.0, 1.0],
            ..Default::default()
        },
    );
    assert!(!scene.is_layout_dirty());
    assert!(scene.nodes[compact].dirty.contains(DirtyFlags::TRANSFORM));
    assert_eq!(scene.hit_test(150.0, 20.0), Some(compact));
    assert_eq!(scene.hit_test(10.0, 10.0), Some(scene.root));
}

#[test]
fn render_backend_env_and_software_adapter_rejection() {
    assert_eq!(
        RenderBackend::resolve(None, None, None),
        RenderBackend::AutoGpuWithCpuFallback
    );
    assert_eq!(
        RenderBackend::resolve(None, Some("1"), None),
        RenderBackend::ForceCpu
    );
    assert_eq!(
        RenderBackend::resolve(None, None, Some("selftest")),
        RenderBackend::ForceCpu
    );
    assert_eq!(
        RenderBackend::resolve(None, None, Some("")),
        RenderBackend::AutoGpuWithCpuFallback
    );
    assert_eq!(
        RenderBackend::resolve(Some("1"), Some("1"), Some("selftest")),
        RenderBackend::AutoGpuWithCpuFallback
    );

    assert!(is_software_adapter_info(
        wgpu::DeviceType::Cpu,
        "Some Device",
        ""
    ));
    for sw in [
        "llvmpipe (LLVM 19.1.0, 256 bits)",
        "Lavapipe",
        "softpipe",
        "swrast",
        "Google SwiftShader",
        "Microsoft Basic Render Driver",
        "WARP",
    ] {
        assert!(
            is_software_adapter_info(wgpu::DeviceType::Other, sw, ""),
            "expected rejection for {sw}"
        );
    }
    assert!(!is_software_adapter_info(
        wgpu::DeviceType::DiscreteGpu,
        "NVIDIA GeForce RTX 4070",
        "560.35.03"
    ));
    assert!(!is_software_adapter_info(
        wgpu::DeviceType::IntegratedGpu,
        "AMD Radeon Graphics",
        "radv"
    ));
}

#[test]
fn wgsl_shaders_validate_and_headless_gpu_falls_back_to_cpu() {
    WgpuRenderer::validate_wgsl_shaders().expect("all 4 WGSL shaders must parse & validate");

    let err = WgpuRenderer::new(NativeWindow::Headless, 560, 120, 2.0)
        .err()
        .expect("headless must fail GPU creation");
    assert!(matches!(err, RenderError::NoHardwareAdapter));

    let active = ActiveRenderer::new_for_window(
        RenderBackend::AutoGpuWithCpuFallback,
        NativeWindow::Headless,
        560,
        120,
        2.0,
    )
    .expect("fallback succeeds");
    assert!(!active.is_gpu());
}

#[test]
fn cpu_renderer_renders_all_primitives_and_deterministic_offscreen_png() {
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);

    // Upload a 4x4 checkerboard texture
    let mut tex_px = Vec::with_capacity(4 * 4 * 4);
    for y in 0..4 {
        for x in 0..4 {
            let on = (x + y) % 2 == 0;
            if on {
                tex_px.extend_from_slice(&[255, 80, 120, 255]);
            } else {
                tex_px.extend_from_slice(&[30, 180, 240, 255]);
            }
        }
    }
    engine
        .textures
        .insert_rgba_straight(TextureId(1), 4, 4, &tex_px);

    // Build a comprehensive DisplayList covering all primitive & brush types
    let mut list = DisplayList::new();

    // 1. Notch outline clip + Conic gradient backdrop (Aurora style)
    list.push(DisplayCommand::PushClip(ClipShape::NotchOutline {
        x: 185.0,
        y: 0.0,
        w: 190.0,
        h: 32.0,
        r: 10.0,
        ear: 10.0,
    }));
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(175.0, 0.0, 210.0, 32.0),
        radii: [0.0, 0.0, 10.0, 10.0],
        brush: Brush::ConicGradient {
            center: [0.5, 0.15],
            angle_deg: 200.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32::from_argb(255, 16, 40, 90),
                },
                GradientStop {
                    offset: 0.5,
                    color: Color32::from_argb(255, 30, 130, 120),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32::from_argb(255, 16, 40, 90),
                },
            ],
        },
        shadow: None,
    });
    list.push(DisplayCommand::PopClip);

    // 2. Hard & soft BoxShadow + LinearGradient + PatternTile + StrokeRoundedRect
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(40.0, 44.0, 110.0, 56.0),
        radii: [12.0; 4],
        brush: Brush::LinearGradient {
            start: [0.0, 0.0],
            end: [1.0, 1.0],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32::from_argb(255, 25, 35, 65),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32::from_argb(255, 70, 50, 110),
                },
            ],
        },
        shadow: Some(BoxShadow {
            offset: [4.0, 4.0],
            blur_radius: 0.0,
            spread: 0.0,
            color: Color32::from_argb(200, 0, 0, 0),
        }),
    });
    list.push(DisplayCommand::FillRoundedRect {
        rect: Rect::new(40.0, 44.0, 110.0, 56.0),
        radii: [12.0; 4],
        brush: Brush::PatternTile {
            key: PatternKey::BlueprintGrid,
            width: 16.0,
            height: 16.0,
            color: Color32::from_argb(90, 200, 225, 255),
        },
        shadow: None,
    });
    list.push(DisplayCommand::StrokeRoundedRect {
        rect: Rect::new(40.0, 44.0, 110.0, 56.0),
        radii: [12.0; 4],
        brush: Brush::Solid(Color32::from_argb(255, 120, 200, 255)),
        width: 1.5,
    });

    // 3. Elliptical RadialGradient + StrokeEllipse + DrawLine + PushLayer opacity
    list.push(DisplayCommand::PushLayer {
        opacity: 0.85,
        transform: Affine2D::IDENTITY,
    });
    list.push(DisplayCommand::FillEllipse {
        center: [230.0, 72.0],
        rx: 48.0,
        ry: 24.0,
        brush: Brush::RadialGradient {
            center: [0.5, 0.5],
            origin: [0.4, 0.4],
            radius: [0.5, 0.5],
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color32::from_argb(255, 255, 210, 90),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color32::from_argb(255, 220, 60, 110),
                },
            ],
        },
    });
    list.push(DisplayCommand::StrokeEllipse {
        center: [230.0, 72.0],
        rx: 48.0,
        ry: 24.0,
        brush: Brush::Solid(Color32::WHITE),
        width: 1.5,
    });
    list.push(DisplayCommand::DrawLine {
        p0: [170.0, 108.0],
        p1: [290.0, 108.0],
        brush: Brush::Solid(Color32::from_argb(255, 90, 240, 180)),
        width: 3.0,
        cap: LineCap::Round,
    });
    list.push(DisplayCommand::PopLayer);

    // 4. FillPath + StrokePath w/ neon glow + DrawTexturedQuad
    let mut pb = VectorPathBuilder::new();
    pb.move_to([310.0, 50.0])
        .line_to([355.0, 50.0])
        .line_to([332.0, 96.0])
        .close();
    let tri = pb.build();
    list.push(DisplayCommand::FillPath {
        path: tri.clone(),
        brush: Brush::Solid(Color32::from_argb(220, 40, 200, 180)),
        even_odd: false,
    });
    list.push(DisplayCommand::StrokePath {
        path: tri,
        brush: Brush::Solid(Color32::from_argb(255, 180, 255, 240)),
        width: 2.0,
        cap: LineCap::Round,
        join: LineJoin::Round,
        glow: Some((Color32::from_argb(180, 0, 255, 220), 6.0)),
    });
    list.push(DisplayCommand::DrawTexturedQuad {
        dst: Rect::new(380.0, 50.0, 44.0, 44.0),
        uv: Rect::new(0.0, 0.0, 1.0, 1.0),
        texture: TextureId(1),
        tint: Color32::WHITE,
        filter: TextureFilter::Nearest,
        radii: [8.0; 4],
    });

    // 5. Shaped Inter text + HolmIcons
    let title = engine.text_engine.layout_text(
        "Holm",
        &TextStyle {
            font_family: "sans".to_string(),
            font_size: 16.0,
            weight: 600,
            color: Color32::WHITE,
            align: TextAlign::Start,
            ..TextStyle::default()
        },
        None,
    );
    for batch in &title.runs {
        let glyphs = batch
            .glyphs
            .iter()
            .map(|g| holm_ui::PositionedGlyph {
                glyph_key: g.glyph_key,
                x: 205.0 + g.x,
                y: 20.0 + g.y,
            })
            .collect();
        list.push(DisplayCommand::DrawGlyphRun {
            color: batch.color,
            glyphs,
        });
    }

    let png1 = CpuRenderer::render_offscreen_png(
        &list,
        &engine.text_engine.atlas,
        &engine.textures,
        560,
        120,
        2.0,
    )
    .expect("png1");
    let png2 = CpuRenderer::render_offscreen_png(
        &list,
        &engine.text_engine.atlas,
        &engine.textures,
        560,
        120,
        2.0,
    )
    .expect("png2");

    // Deterministic PNG output
    assert_eq!(png1, png2);
    assert!(png1.starts_with(b"\x89PNG"));

    let decoder = png::Decoder::new(Cursor::new(&png1));
    let mut reader = decoder.read_info().expect("png header");
    let mut img = vec![0u8; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut img).expect("png frame");
    assert_eq!(info.width, 1120);
    assert_eq!(info.height, 240);

    // Outer top-left corner (0, 0) must be completely transparent
    assert_eq!(&img[0..4], &[0, 0, 0, 0]);
    // Outer top-right corner (1119, 0) must be completely transparent
    let tr = (1119 * 4) as usize;
    assert_eq!(&img[tr..tr + 4], &[0, 0, 0, 0]);

    // Inside notch body at logical (280, 16) -> physical (560, 32) must be non-transparent
    let mid = (32 * 1120 + 560) * 4;
    assert!(img[mid + 3] > 200, "notch interior alpha={}", img[mid + 3]);

    // Textured quad pixel at logical (390, 60) -> physical (780, 120) must be non-transparent
    let q_idx = (120 * 1120 + 780) * 4;
    assert_eq!(img[q_idx + 3], 255);

    // Also test UiEngine::render_offscreen_png through Scene
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(560.0),
                height: length(120.0),
            },
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::FLEX_START,
            ..Default::default()
        },
    );
    let _pill = scene.add_node(
        scene.root,
        Style {
            size: Size {
                width: length(190.0),
                height: length(32.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::from_argb(255, 10, 10, 12))),
            border: None,
            radii: [0.0, 0.0, 10.0, 10.0],
            shadow: None,
        },
    );
    let scene_png = engine
        .render_offscreen_png(&mut scene, 560, 120, 2.0)
        .expect("scene offscreen png");
    assert!(scene_png.starts_with(b"\x89PNG"));
}

struct MockLease(Arc<AtomicBool>);
impl AnimationTimingLease for MockLease {}
impl Drop for MockLease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct MockPlatform {
    lease_held: Arc<AtomicBool>,
    overlay_calls: AtomicUsize,
    hit_regions_count: AtomicUsize,
}

impl NotchWindowPlatform for MockPlatform {
    fn make_overlay(&self, _window: NativeWindow) {
        self.overlay_calls.fetch_add(1, Ordering::SeqCst);
    }
    fn set_hit_region(&self, _window: NativeWindow, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn set_hit_regions(&self, _window: NativeWindow, rects: &[HitRect]) {
        self.hit_regions_count.store(rects.len(), Ordering::SeqCst);
    }
    fn set_keyboard(&self, _window: NativeWindow, _take: bool) {}
    fn begin_animation_timing(&self) -> Option<Box<dyn AnimationTimingLease>> {
        self.lease_held.store(true, Ordering::SeqCst);
        Some(Box::new(MockLease(self.lease_held.clone())))
    }
}

#[test]
fn motion_scheduler_and_ui_engine_idle_cpu_zero_settlement() {
    let lease_held = Arc::new(AtomicBool::new(false));
    let platform = Arc::new(MockPlatform {
        lease_held: lease_held.clone(),
        overlay_calls: AtomicUsize::new(0),
        hit_regions_count: AtomicUsize::new(0),
    });

    let mut engine = UiEngine::new(
        RenderBackend::ForceCpu,
        platform.clone(),
        Arc::new(holm_ui::QueueUiDispatcher::new()),
    );

    // All 6 SurfaceRoles attach cleanly
    for role in [
        SurfaceRole::OverlayNotch,
        SurfaceRole::HubWindow,
        SurfaceRole::ColorPickerOverlay,
        SurfaceRole::StreamViewer,
        SurfaceRole::StreamBadge,
        SurfaceRole::CallWindow,
    ] {
        engine.attach_headless_surface(role, 560, 200, 2.0);
        engine.render_surface(role).expect("render surface");
    }
    engine.set_hit_regions(
        SurfaceRole::OverlayNotch,
        &[HitRect {
            x: 175,
            y: 0,
            width: 210,
            height: 32,
        }],
    );
    assert_eq!(platform.hit_regions_count.load(Ordering::SeqCst), 1);

    // Initially settled -> zero timing lease, zero animation frame loop
    engine.sync_animation_lease();
    assert!(!engine.animation_frame_active);
    assert!(!engine.has_timing_lease());
    assert!(!lease_held.load(Ordering::SeqCst));

    // Retarget 6 NotchWindow springs + 2 Jelly springs + Tween
    let cfg = SpringConfig::new(1.0, false);
    engine.motion.retarget_notch(
        NotchShapeTarget {
            w: 520.0,
            h: 260.0,
            r: 22.0,
            ear: 10.0,
            scale: 1.0,
        },
        0.36,
        0.64,
        cfg,
    );
    engine.motion.drag_lean.retarget_with(12.0, 0.3, 0.65, cfg);
    engine.motion.jelly_lean.retarget_with(8.0, 0.3, 0.6, cfg);
    engine
        .motion
        .jelly_squash
        .retarget_with(1.08, 0.3, 0.6, cfg);

    let tween_val = Arc::new(std::sync::Mutex::new(0.0f64));
    let tween_done = Arc::new(AtomicBool::new(false));
    {
        let tv = tween_val.clone();
        let td = tween_done.clone();
        engine.motion.start_tween(
            1,
            "opacity",
            TweenSpec {
                from: 0.0,
                to: 1.0,
                start_s: 0.0,
                delay_s: 0.0,
                duration_s: 0.22,
                ease: TweenEase::QuadOut,
            },
            Box::new(move |v| {
                *tv.lock().unwrap() = v;
            }),
            Some(Box::new(move || {
                td.store(true, Ordering::SeqCst);
            })),
        );
    }

    engine.sync_animation_lease();
    assert!(engine.animation_frame_active);
    assert!(engine.has_timing_lease());
    assert!(lease_held.load(Ordering::SeqCst));

    // Step at 60 Hz until settled
    let mut now = 0.0;
    let mut settled = false;
    for _ in 0..600 {
        now += 1.0 / 60.0;
        let step = engine.step_motion(1.0 / 60.0, now);
        if step.settled_this_frame {
            settled = true;
            break;
        }
    }
    assert!(settled, "springs and tweens must settle within 10s");
    assert!(!engine.motion.needs_animation_frames());
    assert!(!engine.animation_frame_active);
    assert!(!engine.has_timing_lease());
    assert!(!lease_held.load(Ordering::SeqCst));
    assert!(tween_done.load(Ordering::SeqCst));
    assert_eq!(*tween_val.lock().unwrap(), 1.0);
    assert_eq!(engine.motion.w.value, 520.0);
    assert_eq!(engine.motion.h.value, 260.0);

    // Even-pixel width snap & NeededWindowHeight
    for dpr in [1.0, 1.25, 1.5, 2.0] {
        let snapped = MotionScheduler::snap_even_width(191.3, dpr);
        let phys = (snapped * dpr).round() as i32;
        assert_eq!(phys % 2, 0, "expected even physical width at dpr={dpr}, got {phys}");
    }
    assert_eq!(MotionScheduler::needed_window_height(260.0, 1.0), 301);

    // Gated timer enable/disable
    engine.motion.set_timer(42, 0.5, false, 10.0);
    assert_eq!(engine.motion.next_timer_deadline_s(), None);
    engine.motion.set_timer_enabled(42, true, 10.0);
    assert_eq!(engine.motion.next_timer_deadline_s(), Some(10.5));
    assert!(engine.motion.fire_due_timers(10.2).is_empty());
    assert_eq!(engine.motion.fire_due_timers(10.5), vec![42]);
    assert_eq!(engine.motion.next_timer_deadline_s(), Some(11.0));
}
