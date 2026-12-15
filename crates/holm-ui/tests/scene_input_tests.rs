use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use holm_ui::{
    Brush, ClipShape, ClipboardBridge, Color32, CursorKind, DirtyFlags, DisplayCommand, KeyCode,
    Modifiers, NoClipboardBridge, NodeKind, NodeTransform, PointerButton, Rect, Scene, ScrollData,
    TextEngine, TextInputState, TextStyle,
};
use taffy::prelude::*;

#[derive(Default)]
struct MockClipboard {
    content: Option<String>,
    set_calls: usize,
}

impl ClipboardBridge for MockClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.content.clone()
    }

    fn set_text(&mut self, text: &str) {
        self.content = Some(text.to_string());
        self.set_calls += 1;
    }
}

fn fixed_style(w: f32, h: f32) -> Style {
    Style {
        size: Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Default::default()
    }
}

fn find_glyph_keys(commands: &[DisplayCommand]) -> Vec<u16> {
    let mut keys = Vec::new();
    for cmd in commands {
        if let DisplayCommand::DrawGlyphRun { glyphs, .. } = cmd {
            for g in glyphs {
                keys.push(g.glyph_key.glyph_id);
            }
        }
    }
    keys
}

#[test]
fn wheel_dispatch_on_wheel_handler_scroll_clamping_and_nesting() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(400.0),
                height: length(400.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    // Outer ScrollView: viewport (200x100), explicit content (300x260)
    let outer_sv = scene.add_node(
        scene.root,
        fixed_style(200.0, 100.0),
        NodeKind::ScrollView(ScrollData {
            offset_x: 0.0,
            offset_y: 0.0,
            content_width: 300.0,
            content_height: 260.0,
        }),
    );

    // Child inside outer_sv at (0, 0) size (120x80)
    let outer_child = scene.add_node(
        outer_sv,
        fixed_style(120.0, 80.0),
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::WHITE)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );

    // Inner ScrollView inside outer_child: viewport (100x50), auto content from tall child (100x120)
    let inner_sv = scene.add_node(
        outer_child,
        fixed_style(100.0, 50.0),
        NodeKind::ScrollView(ScrollData::default()),
    );
    let inner_tall = scene.add_node(
        inner_sv,
        fixed_style(100.0, 120.0),
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::BLACK)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[inner_sv].style.flex_direction = FlexDirection::Column;
    let taffy_inner = scene.nodes[inner_sv].taffy_node;
    let style_inner = scene.nodes[inner_sv].style.clone();
    let _ = scene.taffy.set_style(taffy_inner, style_inner);

    // Custom on_wheel interceptor inside inner_tall
    let wheel_delta_seen = Arc::new(Mutex::new([0.0f32; 2]));
    let wheel_rect_seen = Arc::new(Mutex::new(Rect::ZERO));
    let block_wheel = Arc::new(AtomicBool::new(true));
    {
        let wd = wheel_delta_seen.clone();
        let wr = wheel_rect_seen.clone();
        let blk = block_wheel.clone();
        scene.nodes[inner_tall].handlers.on_wheel = Some(Arc::new(move |_, ev| {
            *wd.lock().unwrap() = ev.wheel_delta;
            *wr.lock().unwrap() = ev.target_rect;
            if blk.load(Ordering::SeqCst) {
                ev.handled = true;
            }
        }));
    }

    scene.layout(400.0, 400.0, &mut text);
    assert!(!scene.is_layout_dirty());

    // Auto content size calculated from inner_tall
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert_eq!(s.content_width, 100.0);
        assert_eq!(s.content_height, 120.0);
    } else {
        panic!("expected ScrollView");
    }

    // 1. Custom on_wheel handles event and blocks ScrollView scrolling
    assert!(scene.dispatch_wheel(20.0, 20.0, 5.0, 15.0));
    assert_eq!(*wheel_delta_seen.lock().unwrap(), [5.0, 15.0]);
    assert_eq!(*wheel_rect_seen.lock().unwrap(), Rect::new(0.0, 0.0, 100.0, 120.0));
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert_eq!(s.offset_y, 0.0);
    }

    // 2. Non-finite and zero-delta guards
    assert!(!scene.dispatch_wheel(f32::NAN, 20.0, 0.0, 10.0));
    assert!(!scene.dispatch_wheel(20.0, f32::INFINITY, 0.0, 10.0));
    assert!(!scene.dispatch_wheel(20.0, 20.0, f32::NAN, 10.0));
    assert!(!scene.dispatch_wheel(20.0, 20.0, 0.0, f32::NEG_INFINITY));
    assert!(!scene.dispatch_wheel(20.0, 20.0, 0.0, 0.0));

    // 3. Unblock custom on_wheel -> inner_sv scrolls first up to max_y (120 - 50 = 70), then bubbles to outer_sv
    block_wheel.store(false, Ordering::SeqCst);
    assert!(scene.dispatch_wheel(20.0, 20.0, 0.0, 40.0));
    assert!(!scene.is_layout_dirty(), "wheel scroll must only dirty PAINT, not LAYOUT");
    assert!(scene.nodes[inner_sv].dirty.contains(DirtyFlags::PAINT));
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert!((s.offset_y - 40.0).abs() < 1e-5);
    }
    assert!((scene.nodes[inner_tall].window_rect.y - (-40.0)).abs() < 1e-5);

    // Scroll inner_sv to its bottom boundary (70.0)
    assert!(scene.dispatch_wheel(20.0, 20.0, 0.0, 100.0));
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert!((s.offset_y - 70.0).abs() < 1e-5);
    }
    if let NodeKind::ScrollView(s) = scene.nodes[outer_sv].kind {
        assert_eq!(s.offset_y, 0.0, "inner consumed partial scroll without double-scrolling outer");
    }

    // Subsequent scroll at inner boundary bubbles to outer_sv
    assert!(scene.dispatch_wheel(20.0, 20.0, 25.0, 40.0));
    if let NodeKind::ScrollView(s) = scene.nodes[outer_sv].kind {
        assert!((s.offset_x - 25.0).abs() < 1e-5);
        assert!((s.offset_y - 40.0).abs() < 1e-5);
    }
    assert!((scene.nodes[outer_child].window_rect.x - (-25.0)).abs() < 1e-5);
    assert!((scene.nodes[outer_child].window_rect.y - (-40.0)).abs() < 1e-5);

    // Paint shifts child coordinates by (-25, -40)
    let dl = scene.paint(&mut text);
    let has_shifted_outer_child = dl.commands.iter().any(|c| {
        matches!(
            c,
            DisplayCommand::FillRoundedRect { rect, .. }
            if (rect.x - (-25.0)).abs() < 1e-4 && (rect.y - (-40.0)).abs() < 1e-4 && (rect.width - 120.0).abs() < 1e-4
        )
    });
    assert!(has_shifted_outer_child, "paint must shift child by (-25, -40)");

    // Over-scroll clamps outer_sv to [0, 100] x [0, 160] and negative clamps to 0
    assert!(scene.dispatch_wheel(150.0, 50.0, 1000.0, 1000.0));
    if let NodeKind::ScrollView(s) = scene.nodes[outer_sv].kind {
        assert!((s.offset_x - 100.0).abs() < 1e-5);
        assert!((s.offset_y - 160.0).abs() < 1e-5);
    }
    assert!(scene.dispatch_wheel(150.0, 50.0, -1000.0, -1000.0));
    if let NodeKind::ScrollView(s) = scene.nodes[outer_sv].kind {
        assert_eq!(s.offset_x, 0.0);
        assert_eq!(s.offset_y, 0.0);
    }
    // Scrolling further up at 0.0 returns false (nothing left to scroll)
    assert!(!scene.dispatch_wheel(150.0, 50.0, -10.0, -10.0));

    // Dynamic child shrink during layout clamps stale inner_sv offset_y (was 70.0)
    scene.set_style(inner_tall, fixed_style(100.0, 60.0));
    scene.layout(400.0, 400.0, &mut text);
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert_eq!(s.content_height, 60.0);
        assert!((s.offset_y - 10.0).abs() < 1e-5, "clamped to 60 - 50 = 10");
    }

    // Zero-overflow clamps to 0.0 and bubbles
    scene.set_style(inner_tall, fixed_style(100.0, 40.0));
    scene.layout(400.0, 400.0, &mut text);
    if let NodeKind::ScrollView(s) = scene.nodes[inner_sv].kind {
        assert_eq!(s.content_height, 40.0);
        assert_eq!(s.offset_y, 0.0);
    }
}

#[test]
fn scroll_view_clipping_in_hit_test_and_check_reminder_list_scrolls() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(300.0),
                height: length(300.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    // Reminders-like ScrollView: MaxHeight = 168, 8 rows * 30px = 240px, clip_to_bounds == false
    let sv = scene.add_node(
        scene.root,
        Style {
            size: Size {
                width: length(220.0),
                height: length(168.0),
            },
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::ScrollView(ScrollData::default()),
    );
    assert!(!scene.nodes[sv].clip_to_bounds);

    let mut rows = Vec::new();
    for _ in 0..8 {
        let row = scene.add_node(
            sv,
            fixed_style(220.0, 30.0),
            NodeKind::Container {
                bg: Some(Brush::Solid(Color32::WHITE)),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        scene.nodes[row].cursor = CursorKind::Pointer;
        rows.push(row);
    }

    scene.layout(300.0, 300.0, &mut text);

    // Out-of-viewport row (row 7 is at y=210..240, outside ScrollView 0..168) MUST NOT be hit even when clip_to_bounds == false
    assert_eq!(scene.hit_test(50.0, 220.0), Some(scene.root));
    assert_eq!(scene.resolve_cursor(50.0, 220.0), CursorKind::Default);

    // Inside viewport hits row 0
    assert_eq!(scene.hit_test(50.0, 15.0), Some(rows[0]));
    assert_eq!(scene.resolve_cursor(50.0, 15.0), CursorKind::Pointer);

    // CheckReminderListScrolls invariant
    let (content_h, viewport_h) = match scene.nodes[sv].kind {
        NodeKind::ScrollView(s) => (s.content_height, scene.nodes[sv].layout.height),
        _ => panic!("expected ScrollView"),
    };
    assert!(content_h > viewport_h, "content_h={content_h}, viewport_h={viewport_h}");
    assert!(scene.set_scroll_offset(sv, 0.0, content_h));
    if let NodeKind::ScrollView(s) = scene.nodes[sv].kind {
        assert!(s.offset_y > 0.0 && s.offset_y <= content_h - viewport_h + 1e-5);
        assert!((s.offset_y - (240.0 - 168.0)).abs() < 1e-5);
    }

    // Now row 7 (210..240 shifted by -72 -> 138..168) is hit at y=150, while row 0 (-72..-42) is clipped!
    assert_eq!(scene.hit_test(50.0, 150.0), Some(rows[7]));

    // Zero-viewport ScrollView clamps offsets to 0.0
    let zero_sv = scene.add_node(
        scene.root,
        fixed_style(0.0, 0.0),
        NodeKind::ScrollView(ScrollData {
            offset_x: 10.0,
            offset_y: 20.0,
            content_width: 0.0,
            content_height: 0.0,
        }),
    );
    scene.layout(300.0, 300.0, &mut text);
    if let NodeKind::ScrollView(s) = scene.nodes[zero_sv].kind {
        assert_eq!(s.offset_x, 0.0);
        assert_eq!(s.offset_y, 0.0);
    }
}

#[test]
fn pointer_down_focus_transfer_blur_and_click() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(400.0),
                height: length(200.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    let input1 = scene.add_node(
        scene.root,
        fixed_style(200.0, 30.0),
        NodeKind::TextInput(TextInputState {
            placeholder: "Type here...".to_string(),
            caret_index: 5, // must reset to 0 when empty on click
            ..Default::default()
        }),
    );
    assert!(scene.nodes[input1].focusable, "TextInput auto-sets focusable");

    let input2 = scene.add_node(
        scene.root,
        fixed_style(200.0, 30.0),
        NodeKind::TextInput(TextInputState {
            text: "Hello".to_string(),
            ..Default::default()
        }),
    );

    // Nested Button -> Text child
    let button = scene.add_node(
        scene.root,
        fixed_style(120.0, 32.0),
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::from_argb(255, 50, 100, 200))),
            border: None,
            radii: [6.0; 4],
            shadow: None,
        },
    );
    let btn_label = scene.add_node(
        button,
        fixed_style(80.0, 20.0),
        NodeKind::Text(Box::new(holm_ui::TextNodeData::new(
            "Save",
            TextStyle::default(),
        ))),
    );

    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    {
        let evs = events.clone();
        scene.nodes[input1].handlers.on_focus = Some(Arc::new(move |_| {
            evs.lock().unwrap().push("focus1".to_string());
        }));
        let evs = events.clone();
        scene.nodes[input1].handlers.on_blur = Some(Arc::new(move |_| {
            evs.lock().unwrap().push("blur1".to_string());
        }));
        let evs = events.clone();
        scene.nodes[input2].handlers.on_focus = Some(Arc::new(move |_| {
            evs.lock().unwrap().push("focus2".to_string());
        }));
        let evs = events.clone();
        scene.nodes[input2].handlers.on_blur = Some(Arc::new(move |_| {
            evs.lock().unwrap().push("blur2".to_string());
        }));
    }

    let clicks = Arc::new(AtomicUsize::new(0));
    {
        let c = clicks.clone();
        scene.nodes[button].handlers.on_click = Some(Arc::new(move |_, ev| {
            c.fetch_add(1, Ordering::SeqCst);
            ev.handled = true;
        }));
    }

    scene.layout(400.0, 200.0, &mut text);
    // Paint once so input2 populates cached_layout (and input1 keeps cached_layout = None)
    let _ = scene.paint(&mut text);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input1].kind {
        assert!(inp.cached_layout.is_none());
    }
    if let NodeKind::TextInput(ref inp) = scene.nodes[input2].kind {
        assert!(inp.cached_layout.is_some());
    }

    // 1. Click empty input1 (even toward the right over placeholder) -> caret_index == 0
    scene.dispatch_pointer_down(100.0, 15.0, PointerButton::Left);
    scene.dispatch_pointer_up(100.0, 15.0, PointerButton::Left);
    assert_eq!(scene.focused_node, Some(input1));
    if let NodeKind::TextInput(ref inp) = scene.nodes[input1].kind {
        assert!(inp.focused);
        assert_eq!(inp.caret_index, 0);
    }

    // 2. Click input2 toward the right -> transfers focus, blurs input1, places caret at end of "Hello"
    scene.dispatch_pointer_down(150.0, 45.0, PointerButton::Left);
    scene.dispatch_pointer_up(150.0, 45.0, PointerButton::Left);
    assert_eq!(scene.focused_node, Some(input2));
    if let NodeKind::TextInput(ref inp) = scene.nodes[input1].kind {
        assert!(!inp.focused);
    }
    if let NodeKind::TextInput(ref inp) = scene.nodes[input2].kind {
        assert!(inp.focused);
        assert_eq!(inp.caret_index, 5);
    }

    // 3. Click background -> blurs input2
    scene.dispatch_pointer_down(350.0, 150.0, PointerButton::Left);
    scene.dispatch_pointer_up(350.0, 150.0, PointerButton::Left);
    assert_eq!(scene.focused_node, None);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input2].kind {
        assert!(!inp.focused);
    }

    // 4. Hiding focused ancestor/node blurs and clears focus
    assert!(scene.set_focus(Some(input2)));
    assert_eq!(scene.focused_node, Some(input2));
    scene.set_visible(input2, false);
    assert_eq!(scene.focused_node, None);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input2].kind {
        assert!(!inp.focused);
    }
    scene.set_visible(input2, true);

    assert_eq!(
        *events.lock().unwrap(),
        vec!["focus1", "blur1", "focus2", "blur2", "focus2", "blur2"]
    );

    // 5. Nested Button + Text click: press on btn_label (10, 70), release on button outside label (100, 85) -> fires on_click!
    assert_eq!(scene.hit_test(10.0, 70.0), Some(btn_label));
    assert_eq!(scene.hit_test(100.0, 85.0), Some(button));
    scene.dispatch_pointer_down(10.0, 70.0, PointerButton::Left);
    scene.dispatch_pointer_up(100.0, 85.0, PointerButton::Left);
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    // 6. Press on button, release outside -> does NOT fire on_click
    scene.dispatch_pointer_down(10.0, 70.0, PointerButton::Left);
    scene.dispatch_pointer_up(350.0, 150.0, PointerButton::Left);
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    // 7. Removing focused node clears focused_node
    assert!(scene.set_focus(Some(input1)));
    scene.remove_node(input1);
    assert_eq!(scene.focused_node, None);
}

#[test]
fn text_input_utf8_cursor_selection_editing_and_callbacks() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(300.0),
                height: length(200.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    let input = scene.add_node(
        scene.root,
        fixed_style(80.0, 28.0),
        NodeKind::TextInput(TextInputState {
            style: TextStyle {
                font_size: 13.0,
                ..Default::default()
            },
            ..Default::default()
        }),
    );

    let changed_log = Arc::new(Mutex::new(Vec::<String>::new()));
    let submitted_log = Arc::new(Mutex::new(Vec::<String>::new()));
    let escaped_count = Arc::new(AtomicUsize::new(0));
    {
        let cl = changed_log.clone();
        scene.nodes[input].handlers.on_change = Some(Arc::new(move |_, s| {
            cl.lock().unwrap().push(s.to_string());
        }));
        let sl = submitted_log.clone();
        scene.nodes[input].handlers.on_submit = Some(Arc::new(move |_, s| {
            sl.lock().unwrap().push(s.to_string());
        }));
        let ec = escaped_count.clone();
        scene.nodes[input].handlers.on_escape = Some(Arc::new(move |_| {
            ec.fetch_add(1, Ordering::SeqCst);
        }));
    }

    scene.layout(300.0, 200.0, &mut text);
    assert!(scene.set_focus(Some(input)));

    let mut cb = NoClipboardBridge;

    // Empty Ctrl+A does not set non-empty selection
    let res = scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut cb);
    assert!(res.handled);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert_eq!(inp.selection_range(), None);
    }

    // Multi-byte UTF-8 + combining mark + skin tone + ZWJ
    assert!(scene.dispatch_text_input("aé🦀b"));
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert_eq!(inp.text, "aé🦀b");
        assert_eq!(inp.caret_index, "aé🦀b".len());
        assert!(inp.text.is_char_boundary(inp.caret_index));
    }

    // Left steps over 'b', then '🦀' (4 bytes), then 'é' (2 bytes)
    scene.dispatch_key_down(KeyCode::Left, Modifiers::empty(), &mut cb);
    scene.dispatch_key_down(KeyCode::Left, Modifiers::empty(), &mut cb);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert_eq!(inp.caret_index, "aé".len());
        assert!(inp.text.is_char_boundary(inp.caret_index));
    }

    // Backspace removes 'é', Delete removes '🦀'
    let r_bs = scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut cb);
    assert!(r_bs.text_changed);
    let r_del = scene.dispatch_key_down(KeyCode::Delete, Modifiers::empty(), &mut cb);
    assert!(r_del.text_changed);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert_eq!(inp.text, "ab");
        assert_eq!(inp.caret_index, 1);
    }

    // Complex Unicode sequences: combining mark, skin tone, ZWJ, 2/3/4-byte scalars
    scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut cb);
    assert!(scene.dispatch_text_input("e\u{0301}👋🏽👨‍👩‍👧ä•😀"));
    for _ in 0..20 {
        scene.dispatch_key_down(KeyCode::Left, Modifiers::SHIFT, &mut cb);
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert!(inp.text.is_char_boundary(inp.caret_index));
        }
    }
    // Non-Shift Right collapses selection to end without stepping further
    scene.dispatch_key_down(KeyCode::Right, Modifiers::empty(), &mut cb);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert_eq!(inp.selection_range(), None);
        assert_eq!(inp.caret_index, inp.text.len());
    }

    // Home, Shift+Right, replace selection
    scene.dispatch_key_down(KeyCode::Home, Modifiers::empty(), &mut cb);
    scene.dispatch_key_down(KeyCode::Right, Modifiers::SHIFT, &mut cb);
    scene.dispatch_key_down(KeyCode::End, Modifiers::SHIFT, &mut cb);
    assert!(scene.dispatch_text_input("hello "));

    // Single-line Enter submits without inserting '\n'
    let r_enter = scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut cb);
    assert!(r_enter.handled && r_enter.submitted && !r_enter.text_changed);
    assert_eq!(submitted_log.lock().unwrap().last().map(String::as_str), Some("hello "));

    // Escape fires on_escape
    let r_esc = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut cb);
    assert!(r_esc.handled && r_esc.escaped);
    assert_eq!(escaped_count.load(Ordering::SeqCst), 1);

    // Trailing space caret measurement & single-line non-wrapping paint
    scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut cb);
    assert!(scene.dispatch_text_input("hello "));
    let dl_trailing = scene.paint(&mut text);
    let caret_x_after_space = dl_trailing
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::FillRoundedRect { rect, .. } if (rect.width - 1.5).abs() < 1e-4 => {
                Some(rect.x)
            }
            _ => None,
        })
        .next_back()
        .expect("caret FillRoundedRect");

    scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut cb);
    let dl_no_space = scene.paint(&mut text);
    let caret_x_before_space = dl_no_space
        .commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::FillRoundedRect { rect, .. } if (rect.width - 1.5).abs() < 1e-4 => {
                Some(rect.x)
            }
            _ => None,
        })
        .next_back()
        .expect("caret FillRoundedRect");
    assert!(
        caret_x_after_space > caret_x_before_space + 1.0,
        "trailing space must advance caret: after={caret_x_after_space}, before={caret_x_before_space}"
    );

    // Single-line horizontal scroll when text exceeds rect.width (80px) and selection FillRoundedRect
    assert!(scene.dispatch_text_input(" world very long single line input"));
    scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut cb);
    let dl_scrolled = scene.paint(&mut text);
    if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
        assert!(inp.scroll_offset_x > 0.0, "expected horizontal scroll offset");
        if let Some(ref laid) = inp.cached_layout {
            assert_eq!(laid.line_count, 1, "single-line input must never wrap");
        }
    }
    let has_selection_rect = dl_scrolled.commands.iter().any(|c| {
        matches!(
            c,
            DisplayCommand::FillRoundedRect { rect, .. } if rect.width > 10.0
        )
    });
    assert!(has_selection_rect, "focused selection must emit FillRoundedRect");
    assert!(
        dl_scrolled
            .commands
            .iter()
            .any(|c| matches!(c, DisplayCommand::PushClip(ClipShape::Rect(_)))),
        "TextInput paint must emit PushClip(Rect)"
    );
    assert!(
        !changed_log.lock().unwrap().is_empty(),
        "on_change callback must record text mutations"
    );

    // Multiline vs submit_on_enter behavior
    let multi = scene.add_node(
        scene.root,
        fixed_style(200.0, 100.0),
        NodeKind::TextInput(TextInputState {
            multiline: true,
            submit_on_enter: false,
            max_length: Some(6),
            ..Default::default()
        }),
    );
    let multi_submits = Arc::new(AtomicUsize::new(0));
    {
        let ms = multi_submits.clone();
        scene.nodes[multi].handlers.on_submit = Some(Arc::new(move |_, _| {
            ms.fetch_add(1, Ordering::SeqCst);
        }));
    }
    scene.layout(300.0, 200.0, &mut text);
    scene.set_focus(Some(multi));
    assert!(scene.dispatch_text_input("ab"));
    // Plain Enter inserts '\n' when submit_on_enter == false
    let r_nl = scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut cb);
    assert!(r_nl.text_changed && !r_nl.submitted);
    assert!(scene.dispatch_text_input("cd"));
    // Up moves to first line ("ab"), Down returns to second line ("cd")
    scene.dispatch_key_down(KeyCode::Up, Modifiers::empty(), &mut cb);
    if let NodeKind::TextInput(ref inp) = scene.nodes[multi].kind {
        assert_eq!(inp.caret_index, 2);
    }
    scene.dispatch_key_down(KeyCode::Down, Modifiers::empty(), &mut cb);
    if let NodeKind::TextInput(ref inp) = scene.nodes[multi].kind {
        assert_eq!(inp.caret_index, 5);
    }
    // Ctrl+Enter submits in multiline
    let r_ctrl_enter = scene.dispatch_key_down(KeyCode::Enter, Modifiers::CTRL, &mut cb);
    assert!(r_ctrl_enter.submitted);
    assert_eq!(multi_submits.load(Ordering::SeqCst), 1);

    // max_length = 6 ("ab\ncd" is 5 chars; typing "xyz" only takes "x")
    assert!(scene.dispatch_text_input("xyz"));
    if let NodeKind::TextInput(ref inp) = scene.nodes[multi].kind {
        assert_eq!(inp.text, "ab\ncdx");
    }
    assert!(!scene.dispatch_text_input("more"));

    // submit_on_enter == true (ChatPage._input mode): plain Enter submits, Shift+Enter inserts '\n'
    if let NodeKind::TextInput(ref mut inp) = scene.nodes[multi].kind {
        inp.submit_on_enter = true;
        inp.max_length = None;
    }
    let r_shift_enter = scene.dispatch_key_down(KeyCode::Enter, Modifiers::SHIFT, &mut cb);
    assert!(r_shift_enter.text_changed && !r_shift_enter.submitted);
    let r_plain_enter = scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut cb);
    assert!(r_plain_enter.submitted && !r_plain_enter.text_changed);
    assert_eq!(multi_submits.load(Ordering::SeqCst), 2);
}

#[test]
fn text_input_clipboard_hooks_and_password_masking() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(300.0),
                height: length(200.0),
            },
            flex_direction: FlexDirection::Column,
            ..Default::default()
        },
    );

    let plain = scene.add_node(
        scene.root,
        fixed_style(200.0, 28.0),
        NodeKind::TextInput(TextInputState::default()),
    );
    let password = scene.add_node(
        scene.root,
        fixed_style(200.0, 28.0),
        NodeKind::TextInput(TextInputState {
            password_char: Some('•'),
            ..Default::default()
        }),
    );

    scene.layout(300.0, 200.0, &mut text);
    let mut clip = MockClipboard::default();

    // Plain input: Ctrl+C, Ctrl+X, Ctrl+V (with \r\n stripped in single-line)
    scene.set_focus(Some(plain));
    assert!(scene.dispatch_text_input("hello world"));
    scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut clip);
    scene.dispatch_key_down(KeyCode::C, Modifiers::CTRL, &mut clip);
    assert_eq!(clip.content.as_deref(), Some("hello world"));

    scene.dispatch_key_down(KeyCode::X, Modifiers::CTRL, &mut clip);
    if let NodeKind::TextInput(ref inp) = scene.nodes[plain].kind {
        assert_eq!(inp.text, "");
    }

    clip.content = Some("line1\r\nline2".to_string());
    let r_paste = scene.dispatch_key_down(KeyCode::V, Modifiers::CTRL, &mut clip);
    assert!(r_paste.text_changed);
    if let NodeKind::TextInput(ref inp) = scene.nodes[plain].kind {
        assert_eq!(inp.text, "line1line2");
    }

    // Password input: text remains plaintext, Ctrl+C/X blocked, Ctrl+A/V work, masked measurement & glyphs
    scene.set_focus(Some(password));
    assert!(scene.dispatch_text_input("secret"));
    clip.content = Some("existing".to_string());
    let prev_set_calls = clip.set_calls;

    scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut clip);
    scene.dispatch_key_down(KeyCode::C, Modifiers::CTRL, &mut clip);
    assert_eq!(clip.content.as_deref(), Some("existing"));
    assert_eq!(clip.set_calls, prev_set_calls);

    let r_cut = scene.dispatch_key_down(KeyCode::X, Modifiers::CTRL, &mut clip);
    assert!(r_cut.handled && !r_cut.text_changed);
    assert_eq!(clip.content.as_deref(), Some("existing"));
    assert_eq!(clip.set_calls, prev_set_calls);
    if let NodeKind::TextInput(ref inp) = scene.nodes[password].kind {
        assert_eq!(inp.text, "secret");
    }

    // Ctrl+V replaces selected "secret" with "a😀b" (1-byte + 4-byte + 1-byte -> masked "•••")
    clip.content = Some("a😀b".to_string());
    let r_pw_paste = scene.dispatch_key_down(KeyCode::V, Modifiers::CTRL, &mut clip);
    assert!(r_pw_paste.text_changed);
    if let NodeKind::TextInput(ref inp) = scene.nodes[password].kind {
        assert_eq!(inp.text, "a😀b");
        assert_eq!(inp.display_string(), "•••");
    }

    scene.layout(300.0, 200.0, &mut text);
    let dl = scene.paint(&mut text);

    // Confirm glyph IDs match "•••" and NOT "a😀b" or "secret"
    let expected_bullets = text.layout_text("•••", &TextStyle::default(), None);
    let expected_ids: Vec<u16> = expected_bullets
        .runs
        .iter()
        .flat_map(|r| r.glyphs.iter().map(|g| g.glyph_key.glyph_id))
        .collect();
    assert!(!expected_ids.is_empty(), "bullet U+2022 must render glyphs");

    // Verify the password node's layout width matches "•••"
    let bullet_w = text.measure_text("•••", &TextStyle::default(), None).0.ceil();
    if let NodeKind::TextInput(ref inp) = scene.nodes[password].kind {
        let laid = inp.cached_layout.as_ref().expect("cached password layout");
        assert_eq!(laid.text, "•••");
        assert!((laid.width - bullet_w).abs() < 0.5);
    }
    let rendered_ids = find_glyph_keys(&dl.commands);
    assert!(
        rendered_ids.windows(expected_ids.len()).any(|w| w == expected_ids.as_slice()),
        "rendered glyphs must contain bullet mask"
    );

    // Pointer click on multi-byte masked password maps scalar offset safely without panicking
    let pw_rect = scene.nodes[password].window_rect;
    scene.dispatch_pointer_down(pw_rect.x + bullet_w * 0.5, pw_rect.y + 10.0, PointerButton::Left);
    if let NodeKind::TextInput(ref inp) = scene.nodes[password].kind {
        assert!(inp.text.is_char_boundary(inp.caret_index));
    }

    // on_key_down / on_text_input interception and bubbling from focused node to root
    let bubble_order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
    let intercept_key = Arc::new(AtomicBool::new(true));
    {
        let bo = bubble_order.clone();
        let ik = intercept_key.clone();
        scene.nodes[password].handlers.on_key_down = Some(Arc::new(move |_, ev| {
            bo.lock().unwrap().push("child_key");
            if ik.load(Ordering::SeqCst) {
                ev.handled = true;
            }
        }));
        let bo = bubble_order.clone();
        scene.nodes[scene.root].handlers.on_key_down = Some(Arc::new(move |_, ev| {
            bo.lock().unwrap().push("root_key");
            ev.handled = true;
        }));
    }

    let r_intercept = scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut clip);
    assert!(r_intercept.handled && !r_intercept.text_changed);
    assert_eq!(*bubble_order.lock().unwrap(), vec!["child_key"]);

    intercept_key.store(false, Ordering::SeqCst);
    let r_bubbled = scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut clip);
    assert!(r_bubbled.handled && !r_bubbled.text_changed);
    assert_eq!(*bubble_order.lock().unwrap(), vec!["child_key", "child_key", "root_key"]);

    // on_text_input interception
    scene.nodes[scene.root].handlers.on_text_input = Some(Arc::new(|_, ev| {
        ev.handled = true;
    }));
    assert!(scene.dispatch_text_input("z"));
    if let NodeKind::TextInput(ref inp) = scene.nodes[password].kind {
        assert_eq!(inp.text, "a😀b", "intercepted text input must not mutate field");
    }
}

#[test]
fn cursor_resolution_from_hit_test_path_and_capture() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(
        scene.root,
        Style {
            size: Size {
                width: length(500.0),
                height: length(300.0),
            },
            ..Default::default()
        },
    );

    // 1. Pointer button with a transparent_to_hit child label
    let btn = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(10.0),
                top: length(10.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(100.0),
                height: length(40.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::WHITE)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[btn].cursor = CursorKind::Pointer;

    let trans_child = scene.add_node(
        btn,
        fixed_style(80.0, 20.0),
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[trans_child].handlers.transparent_to_hit = true;
    scene.nodes[trans_child].cursor = CursorKind::Crosshair;

    // 2. TextInput defaults to CursorKind::Text, or explicit override
    let ti_default = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(130.0),
                top: length(10.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(100.0),
                height: length(30.0),
            },
            ..Default::default()
        },
        NodeKind::TextInput(TextInputState::default()),
    );
    let ti_override = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(130.0),
                top: length(50.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(100.0),
                height: length(30.0),
            },
            ..Default::default()
        },
        NodeKind::TextInput(TextInputState::default()),
    );
    scene.nodes[ti_override].cursor = CursorKind::Grab;

    // 3. Transformed node (translated by +50, +100) + singular transform node
    let moved = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(10.0),
                top: length(100.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(60.0),
                height: length(30.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::WHITE)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[moved].cursor = CursorKind::EwResize;
    scene.set_transform(
        moved,
        NodeTransform {
            translate: [50.0, 0.0],
            ..Default::default()
        },
    );

    let singular = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(10.0),
                top: length(150.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(60.0),
                height: length(30.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[singular].cursor = CursorKind::NsResize;
    scene.set_transform(
        singular,
        NodeTransform {
            scale: [0.0, 0.0],
            ..Default::default()
        },
    );

    // 4. Hidden / !hit_test_visible / NotchOutline clipped node
    let clipped = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(260.0),
                top: length(0.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(190.0),
                height: length(32.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );
    scene.nodes[clipped].cursor = CursorKind::Move;
    scene.nodes[clipped].custom_clip = Some(ClipShape::NotchOutline {
        x: 0.0,
        y: 0.0,
        w: 190.0,
        h: 32.0,
        r: 10.0,
        ear: 10.0,
    });

    // 5. Captured node with CursorKind::Default isolated from background TextInput
    let cap_default = scene.add_node(
        scene.root,
        Style {
            position: Position::Absolute,
            inset: taffy::Rect {
                left: length(300.0),
                top: length(100.0),
                right: auto(),
                bottom: auto(),
            },
            size: Size {
                width: length(40.0),
                height: length(40.0),
            },
            ..Default::default()
        },
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );

    scene.layout(500.0, 300.0, &mut text);

    // Background -> Default, non-finite -> Default
    assert_eq!(scene.resolve_cursor(480.0, 280.0), CursorKind::Default);
    assert_eq!(scene.resolve_cursor(f32::NAN, 10.0), CursorKind::Default);

    // transparent_to_hit child ignored, parent btn resolves Pointer
    assert_eq!(scene.resolve_cursor(20.0, 20.0), CursorKind::Pointer);

    // TextInput default vs explicit Grab override
    assert_eq!(scene.resolve_cursor(150.0, 20.0), CursorKind::Text);
    assert_eq!(scene.resolve_cursor(150.0, 60.0), CursorKind::Grab);

    // Transformed hit
    assert_eq!(scene.resolve_cursor(20.0, 110.0), CursorKind::Default);
    assert_eq!(scene.resolve_cursor(70.0, 110.0), CursorKind::EwResize);

    // Singular scale=0 node does not hit
    assert_eq!(scene.resolve_cursor(20.0, 160.0), CursorKind::Default);

    // NotchOutline clip: center hits Move, bottom-left corner cutout (261, 31) misses -> Default
    assert_eq!(scene.resolve_cursor(350.0, 16.0), CursorKind::Move);
    assert_eq!(scene.resolve_cursor(261.0, 31.0), CursorKind::Default);

    // !hit_test_visible / !visible
    scene.nodes[btn].hit_test_visible = false;
    assert_eq!(scene.resolve_cursor(20.0, 20.0), CursorKind::Default);
    scene.nodes[btn].hit_test_visible = true;
    scene.set_visible(btn, false);
    assert_eq!(scene.resolve_cursor(20.0, 20.0), CursorKind::Default);

    // Capture preserves Grabbing even outside bounds
    scene.nodes[ti_override].cursor = CursorKind::Grabbing;
    scene.set_pointer_capture(Some(ti_override));
    assert_eq!(scene.resolve_cursor(480.0, 280.0), CursorKind::Grabbing);

    // Capture on Default node does NOT fall through to underlying TextInput
    scene.set_pointer_capture(Some(cap_default));
    assert_eq!(scene.resolve_cursor(150.0, 20.0), CursorKind::Default);

    // Hiding captured node clears capture and resumes normal hit-test resolution
    scene.set_visible(cap_default, false);
    assert_eq!(scene.captured_node, None);
    assert_eq!(scene.resolve_cursor(150.0, 20.0), CursorKind::Text);
    let _ = ti_default;
}

fn positioned_style(left: f32, top: f32, w: f32, h: f32) -> Style {
    Style {
        position: Position::Absolute,
        inset: taffy::Rect {
            left: length(left),
            top: length(top),
            right: auto(),
            bottom: auto(),
        },
        size: Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Default::default()
    }
}

fn collect_glyph_xs(commands: &[DisplayCommand]) -> Vec<f32> {
    let mut xs = Vec::new();
    for cmd in commands {
        if let DisplayCommand::DrawGlyphRun { glyphs, .. } = cmd {
            for g in glyphs {
                xs.push(g.x);
            }
        }
    }
    xs
}

#[test]
fn text_input_scroll_offset_x_clamps_on_ctrl_a_replace_backspace_and_widen() {
    let mut text = TextEngine::new(false);
    let mut cb = NoClipboardBridge;

    // 1. probe_1b: scroll right with 40 'a's -> Ctrl+A -> "hi" -> paint()
    {
        let mut scene = Scene::new();
        scene.set_style(scene.root, fixed_style(400.0, 200.0));
        let input = scene.add_node(
            scene.root,
            positioned_style(10.0, 10.0, 80.0, 28.0),
            NodeKind::TextInput(TextInputState {
                style: TextStyle {
                    font_size: 13.0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        scene.layout(400.0, 200.0, &mut text);
        assert!(scene.set_focus(Some(input)));

        assert!(scene.dispatch_text_input(&"a".repeat(40)));
        let _ = scene.paint(&mut text);
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert!(inp.scroll_offset_x > 0.0, "expected scrolled right state");
        }

        scene.dispatch_key_down(KeyCode::A, Modifiers::CTRL, &mut cb);
        assert!(scene.dispatch_text_input("hi"));
        let dl = scene.paint(&mut text);
        let rect = scene.nodes[input].window_rect;
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert_eq!(
                inp.scroll_offset_x, 0.0,
                "shortening text via Ctrl+A replace must clamp scroll_offset_x to 0.0"
            );
        }
        let glyph_xs = collect_glyph_xs(&dl.commands);
        assert_eq!(glyph_xs.len(), 2, "expected 2 glyphs for 'hi'");
        assert!(
            glyph_xs.iter().all(|&x| x >= rect.x && x < rect.x + rect.width),
            "all glyphs must be visible inside rect ({rect:?}): {glyph_xs:?}"
        );
    }

    // 2. probe_1d: scroll right with 25 'a's -> 20 Backspaces with paint() on every frame
    {
        let mut scene = Scene::new();
        scene.set_style(scene.root, fixed_style(400.0, 200.0));
        let input = scene.add_node(
            scene.root,
            positioned_style(10.0, 10.0, 80.0, 28.0),
            NodeKind::TextInput(TextInputState {
                style: TextStyle {
                    font_size: 13.0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        scene.layout(400.0, 200.0, &mut text);
        assert!(scene.set_focus(Some(input)));

        assert!(scene.dispatch_text_input(&"a".repeat(25)));
        let _ = scene.paint(&mut text);
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert!(inp.scroll_offset_x > 0.0);
        }

        let mut last_dl = None;
        for _ in 0..20 {
            let res = scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut cb);
            assert!(res.text_changed);
            last_dl = Some(scene.paint(&mut text));
        }

        let dl = last_dl.expect("last frame display list");
        let rect = scene.nodes[input].window_rect;
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert_eq!(inp.text.len(), 5);
            assert_eq!(
                inp.scroll_offset_x, 0.0,
                "backspacing below visible width must clamp scroll_offset_x to 0.0"
            );
        }
        let glyph_xs = collect_glyph_xs(&dl.commands);
        assert_eq!(glyph_xs.len(), 5, "all 5 remaining glyphs must render");
        assert!(
            glyph_xs.iter().all(|&x| x >= rect.x && x < rect.x + rect.width),
            "all remaining glyphs must be inside rect ({rect:?}): {glyph_xs:?}"
        );
    }

    // 3. probe_1e: scroll right in 80x28 TextInput -> widen to 350x28 -> layout() -> paint()
    {
        let mut scene = Scene::new();
        scene.set_style(scene.root, fixed_style(400.0, 200.0));
        let input = scene.add_node(
            scene.root,
            positioned_style(10.0, 10.0, 80.0, 28.0),
            NodeKind::TextInput(TextInputState {
                style: TextStyle {
                    font_size: 13.0,
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
        scene.layout(400.0, 200.0, &mut text);
        assert!(scene.set_focus(Some(input)));

        assert!(scene.dispatch_text_input("hello world hello world"));
        let _ = scene.paint(&mut text);
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert!(inp.scroll_offset_x > 0.0);
        }

        scene.set_style(input, positioned_style(10.0, 10.0, 350.0, 28.0));
        scene.layout(400.0, 200.0, &mut text);
        let dl = scene.paint(&mut text);
        let rect = scene.nodes[input].window_rect;
        if let NodeKind::TextInput(ref inp) = scene.nodes[input].kind {
            assert_eq!(
                inp.scroll_offset_x, 0.0,
                "widening TextInput beyond text width must clamp scroll_offset_x to 0.0"
            );
        }
        let glyph_xs = collect_glyph_xs(&dl.commands);
        assert!(!glyph_xs.is_empty());
        let min_x = glyph_xs.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(
            min_x >= rect.x && min_x < rect.x + 10.0,
            "glyphs must start visibly from rect.x ({}): min_x={min_x}",
            rect.x
        );
    }
}

#[test]
fn scroll_view_prevents_subepsilon_wheel_and_setter_drift() {
    let mut text = TextEngine::new(false);
    let mut scene = Scene::new();
    scene.set_style(scene.root, fixed_style(400.0, 400.0));

    let sv = scene.add_node(
        scene.root,
        Style {
            size: Size {
                width: length(200.0),
                height: length(100.0),
            },
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::ScrollView(ScrollData::default()),
    );
    let child = scene.add_node(
        sv,
        fixed_style(200.0, 300.0),
        NodeKind::Container {
            bg: Some(Brush::Solid(Color32::WHITE)),
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    );

    scene.layout(400.0, 400.0, &mut text);
    // Clear initial PAINT dirty flags from layout
    let _ = scene.paint(&mut text);
    assert!(!scene.nodes[sv].dirty.contains(DirtyFlags::PAINT));

    // probe_3c: 5,000 sub-epsilon wheel events must not accumulate ScrollData drift
    let mut any_true = false;
    for _ in 0..5_000 {
        any_true |= scene.dispatch_wheel(50.0, 50.0, 0.0, 9e-6);
    }
    assert!(!any_true, "sub-epsilon wheel deltas must not report handled");
    assert!(
        !scene.nodes[sv].dirty.contains(DirtyFlags::PAINT),
        "sub-epsilon wheel deltas must not dirty PAINT"
    );
    if let NodeKind::ScrollView(s) = scene.nodes[sv].kind {
        assert_eq!(s.offset_x, 0.0);
        assert_eq!(s.offset_y, 0.0, "sub-epsilon wheel deltas must not drift offset_y");
    } else {
        panic!("expected ScrollView");
    }
    assert_eq!(scene.nodes[child].window_rect.y, 0.0);

    // Same sub-epsilon guard for set_scroll_offset
    assert!(!scene.set_scroll_offset(sv, 5e-6, 9e-6));
    if let NodeKind::ScrollView(s) = scene.nodes[sv].kind {
        assert_eq!(s.offset_x, 0.0);
        assert_eq!(s.offset_y, 0.0);
    }
}

fn input_state(scene: &Scene, id: holm_ui::NodeId) -> &TextInputState {
    match &scene.nodes[id].kind {
        NodeKind::TextInput(inp) => inp,
        _ => panic!("not a text input"),
    }
}

fn editing_scene(w: f32, h: f32, multiline: bool) -> (Scene, holm_ui::NodeId) {
    let mut scene = Scene::new();
    scene.set_style(scene.root, fixed_style(400.0, 300.0));
    let input = scene.add_node(
        scene.root,
        positioned_style(10.0, 10.0, w, h),
        NodeKind::TextInput(TextInputState {
            multiline,
            style: TextStyle {
                font_size: 13.0,
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    (scene, input)
}

#[test]
fn text_input_undo_redo_groups_typing_and_deleting() {
    let mut text = TextEngine::new(false);
    let mut cb = NoClipboardBridge;
    let (mut scene, input) = editing_scene(200.0, 28.0, false);
    scene.layout(400.0, 300.0, &mut text);
    assert!(scene.set_focus(Some(input)));

    for ch in ["h", "e", "l", "l", "o"] {
        assert!(scene.dispatch_text_input(ch));
    }
    scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut cb);
    scene.dispatch_key_down(KeyCode::Backspace, Modifiers::empty(), &mut cb);
    assert_eq!(input_state(&scene, input).text, "hel");

    // The two Backspaces undo as one step, then the typed word as one.
    let r = scene.dispatch_key_down(KeyCode::Char('z'), Modifiers::CTRL, &mut cb);
    assert!(r.text_changed);
    assert_eq!(input_state(&scene, input).text, "hello");
    scene.dispatch_key_down(KeyCode::Char('z'), Modifiers::CTRL, &mut cb);
    assert_eq!(input_state(&scene, input).text, "");
    let r = scene.dispatch_key_down(KeyCode::Char('z'), Modifiers::CTRL, &mut cb);
    assert!(!r.text_changed, "nothing left to undo");

    scene.dispatch_key_down(KeyCode::Char('y'), Modifiers::CTRL, &mut cb);
    assert_eq!(input_state(&scene, input).text, "hello");
    scene.dispatch_key_down(KeyCode::Char('z'), Modifiers::CTRL | Modifiers::SHIFT, &mut cb);
    assert_eq!(input_state(&scene, input).text, "hel");
    assert_eq!(input_state(&scene, input).caret_index, 3);

    // A new edit drops the redo history.
    scene.dispatch_key_down(KeyCode::Char('z'), Modifiers::CTRL, &mut cb);
    assert!(scene.dispatch_text_input("!"));
    let r = scene.dispatch_key_down(KeyCode::Char('y'), Modifiers::CTRL, &mut cb);
    assert!(!r.text_changed);
    assert_eq!(input_state(&scene, input).text, "hello!");
}

#[test]
fn text_input_word_moves_and_deletes_and_shift_insert_pastes() {
    let mut text = TextEngine::new(false);
    let mut clip = MockClipboard::default();
    let (mut scene, input) = editing_scene(300.0, 28.0, false);
    scene.layout(400.0, 300.0, &mut text);
    assert!(scene.set_focus(Some(input)));
    assert!(scene.dispatch_text_input("one two  three"));

    scene.dispatch_key_down(KeyCode::Left, Modifiers::CTRL, &mut clip);
    assert_eq!(input_state(&scene, input).caret_index, 9);
    scene.dispatch_key_down(KeyCode::Left, Modifiers::CTRL, &mut clip);
    assert_eq!(input_state(&scene, input).caret_index, 4);
    scene.dispatch_key_down(KeyCode::Right, Modifiers::CTRL | Modifiers::SHIFT, &mut clip);
    assert_eq!(input_state(&scene, input).selection_range(), Some((4, 9)));

    scene.dispatch_key_down(KeyCode::End, Modifiers::empty(), &mut clip);
    scene.dispatch_key_down(KeyCode::Backspace, Modifiers::CTRL, &mut clip);
    assert_eq!(input_state(&scene, input).text, "one two  ");
    scene.dispatch_key_down(KeyCode::Home, Modifiers::empty(), &mut clip);
    scene.dispatch_key_down(KeyCode::Delete, Modifiers::CTRL, &mut clip);
    assert_eq!(input_state(&scene, input).text, "two  ");

    clip.content = Some("X".to_string());
    let r = scene.dispatch_key_down(KeyCode::Insert, Modifiers::SHIFT, &mut clip);
    assert!(r.text_changed);
    assert_eq!(input_state(&scene, input).text, "Xtwo  ");
}

#[test]
fn wrapped_multiline_input_moves_by_laid_out_lines_and_keeps_caret_in_view() {
    let mut text = TextEngine::new(false);
    let mut cb = NoClipboardBridge;
    let (mut scene, input) = editing_scene(90.0, 40.0, true);
    scene.layout(400.0, 300.0, &mut text);
    assert!(scene.set_focus(Some(input)));
    let long = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
    assert!(scene.dispatch_text_input(long));
    scene.layout(400.0, 300.0, &mut text);
    let _ = scene.paint(&mut text);
    {
        let inp = input_state(&scene, input);
        let laid = inp.cached_layout.as_ref().expect("laid out");
        assert!(laid.line_count > 2, "text must wrap: {}", laid.line_count);
        assert!(inp.scroll_offset_y > 0.0, "caret at the end must scroll into view");
    }

    // No '\n' in the text: Up still moves one wrapped line, not to the start.
    scene.dispatch_key_down(KeyCode::Up, Modifiers::empty(), &mut cb);
    let up = input_state(&scene, input).caret_index;
    assert!(up > 0 && up < long.len(), "Up moved to {up}");
    scene.dispatch_key_down(KeyCode::Down, Modifiers::empty(), &mut cb);
    assert_eq!(input_state(&scene, input).caret_index, long.len());

    // The caret sits on the last laid-out line, below the first.
    let inp = input_state(&scene, input);
    let laid = inp.cached_layout.as_ref().unwrap();
    assert!(laid.caret_rect(long.len(), 1.0).y > laid.caret_rect(0, 1.0).y);
    assert!(laid.selection_rects(0, long.len()).len() >= 2);
}

#[test]
fn double_and_triple_click_select_and_drag_extends() {
    let mut text = TextEngine::new(false);
    let (mut scene, input) = editing_scene(300.0, 28.0, false);
    scene.layout(400.0, 300.0, &mut text);
    assert!(scene.set_focus(Some(input)));
    assert!(scene.dispatch_text_input("hello world"));
    let _ = scene.paint(&mut text);
    let rect = scene.nodes[input].window_rect;
    let y = rect.y + rect.height / 2.0;

    scene.dispatch_pointer_down_ex(rect.x + 3.0, y, PointerButton::Left, 2, false);
    scene.dispatch_pointer_up(rect.x + 3.0, y, PointerButton::Left);
    assert_eq!(input_state(&scene, input).selection_range(), Some((0, 5)));

    scene.dispatch_pointer_down_ex(rect.x + 3.0, y, PointerButton::Left, 3, false);
    scene.dispatch_pointer_up(rect.x + 3.0, y, PointerButton::Left);
    assert_eq!(input_state(&scene, input).selection_range(), Some((0, 11)));

    // Press at the start, drag to the end, release: all selected.
    scene.dispatch_pointer_down_ex(rect.x + 0.5, y, PointerButton::Left, 1, false);
    assert_eq!(input_state(&scene, input).selection_range(), None);
    scene.dispatch_pointer_move(rect.x + 290.0, y);
    scene.dispatch_pointer_up(rect.x + 290.0, y, PointerButton::Left);
    assert_eq!(input_state(&scene, input).selection_range(), Some((0, 11)));

    // Shift+click extends from the caret.
    scene.dispatch_pointer_down_ex(rect.x + 0.5, y, PointerButton::Left, 1, false);
    scene.dispatch_pointer_up(rect.x + 0.5, y, PointerButton::Left);
    scene.dispatch_pointer_down_ex(rect.x + 290.0, y, PointerButton::Left, 1, true);
    assert_eq!(input_state(&scene, input).selection_range(), Some((0, 11)));
}
