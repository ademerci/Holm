//! Integration tests for M5b-3 (`social/chat_ui.rs`):
//! - `ChatUiState` M5b-1 contract & M5b-5 lifecycle APIs
//! - `ChatPage` split layout (`272, 1, *`), `ScrollView` host sizing, sorting, search, unread `"99+"`, `ListTime`
//! - `FaceWithDot`, `AvatarColors`, `Friend::picture` base64 texture upload
//! - Pagination (`ShownAtFirst = 80`, `+160`) + scroll-from-end preservation + `CatchUp`
//! - `900s`/date-change `TimeLabel`, `180s` bubble grouping, `IsBigEmoji` (`40pt`), `MyBubble`/`TheirBubble`
//! - Double-click `❤️`, hover react button, bubble right-click menu (`React…`, `Copy`, `Copy GIF link`), reaction pill
//! - `ChatExtras` (`ReactionBar`, 64-emoji `EmojiPicker` + Customize/Reset, `GifPicker` w/ `400ms` debounce & 401 fallback)
//! - Composer (`Enter`, `Shift+Enter`, multi-part counter, `from_typed_gif_url`, `PickFiles` -> `on_files_picked`)
//! - `SendChat` / `RetryChat` / `DeliverReaction` 2-attempt retry / `RemoveFriend` / `WaveAt` via real loopback server
//! - `GifPlayer` frame-0 upload, `hover_only`, `set_hub_active`, `on_hub_closed` + `GifCache::release_decoded`
//! - PUA icon compliance vs `tools/icon-font/icons.txt` & `CpuRenderer` offscreen PNG renders (`Classic`, `Instrument`, `Paper`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_app::host::headless::HeadlessHostDriver;
use holm_app::host::HostEventLoop;
use holm_app::social::SocialContext;
use holm_app::social::chat_ui::{
    ChatPageController, ChatUiState, SHOWN_AT_FIRST, SHOW_MORE_STEP, WaveOutcome, avatar_color,
    bubble_corner_radii, clamp_gif_tile_height, conversation_back_color, format_list_time,
    format_time_header, is_big_emoji, messages_group_together, pick_initial_friend,
    reaction_pill_emojis, remember_gif_in_settings, sort_friends_for_list,
};
use holm_app::state::{AppContext, SocialCommand};
use holm_app::windows::AppUiDispatcher;
use holm_core::design::Designs;
use holm_core::settings::{AppSettings, Friend};
use holm_core::sharing::{
    ChatReaction, ChatState, FriendIdentity, FriendMessage, FriendsCallbacks, FriendsService,
    InboxEndpoints,
};
use holm_core::tools::achievements::AchievementBook;
use holm_gif::{GifCache, GifDecoder};
use holm_platform::{PlatformServices, UnixIdentityPlatform};
use holm_ui::{
    Color32, GifPlayer, HubTheme, KeyCode, Modifiers, NoClipboardBridge, NodeId, NodeKind,
    PointerButton, RenderBackend, Scene, ScrollData, TextureStore, UiEngine,
};
use image::{ImageBuffer, Rgba};
use jiff::tz::TimeZone;
use taffy::prelude::*;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

static INIT_READ_ONLY: Once = Once::new();

fn ensure_read_only_settings() {
    INIT_READ_ONLY.call_once(|| {
        AppSettings::set_read_only(true);
    });
}

fn two_frame_gif_bytes() -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', // Header
        2, 0, 2, 0, // 2x2 logical screen
        0x80, 0, 0, // GCT flag, 2 colors
        0xFF, 0x00, 0x00, // Color 0: red
        0x00, 0xFF, 0x00, // Color 1: green
        // Netscape 2.0 application extension
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 3, 1,
        0, 0, 0, // Frame 0 GCE (50ms)
        0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, // Frame 0 image
        0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0x44, 0x01, 0, // Frame 1 GCE (50ms)
        0x21, 0xF9, 4, 0x04, 5, 0, 0, 0, // Frame 1 image
        0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0x4C, 0x01, 0, // Trailer
        0x3B,
    ]
}

fn tiny_png_base64() -> String {
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
        ImageBuffer::from_pixel(4, 4, Rgba([0x2E, 0x7B, 0xFF, 0xFF]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    STANDARD.encode(buf.into_inner())
}

fn make_friend(name: &str, key: &str, status: Option<&str>, color: Option<&str>) -> Friend {
    Friend {
        name: name.to_string(),
        topic: format!("wnf-{key}"),
        key: key.to_string(),
        server: None,
        added_by_request_id: None,
        picture: None,
        status: status.map(str::to_string),
        color: color.map(str::to_string),
        profile_sent: None,
        verified_safety_number: None,
        key_pinned_at: None,
    }
}

fn make_msg(
    id: &str,
    mine: bool,
    text: &str,
    sent: i64,
    state: ChatState,
    gif: Option<&str>,
) -> FriendMessage {
    FriendMessage {
        id: id.to_string(),
        mine,
        text: text.to_string(),
        sent,
        state,
        my_reaction: None,
        their_reaction: None,
        gif: gif.map(str::to_string),
    }
}

fn build_social_ctx(
    dir: &TempDir,
    rt: Option<tokio::runtime::Handle>,
    friends: Vec<Friend>,
) -> (HostEventLoop, Arc<SocialContext>) {
    ensure_read_only_settings();
    let ev_loop = HostEventLoop::new(Box::new(HeadlessHostDriver::new()));
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut platform = PlatformServices::none();
    platform.identity = Arc::new(UnixIdentityPlatform::new(dir.path()));

    let mut ctx = AppContext::new(platform, dispatcher);
    ctx.runtime_handle = rt;
    ctx.gif_cache = Arc::new(GifCache::with_folder(dir.path().join("gifs")));
    ctx.settings.beam = false;
    ctx.settings.friends = friends;

    let social = SocialContext::new_in_folder(&ctx, Some(dir.path().to_path_buf()));
    (ev_loop, social)
}

fn find_text_node(scene: &Scene, id: NodeId, target: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text == target
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_node(scene, ch, target) {
            return Some(found);
        }
    }
    None
}

fn find_text_containing(scene: &Scene, id: NodeId, needle: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text.contains(needle)
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_containing(scene, ch, needle) {
            return Some(found);
        }
    }
    None
}

fn collect_texts(scene: &Scene, id: NodeId, out: &mut Vec<String>) {
    let Some(node) = scene.nodes.get(id) else {
        return;
    };
    if !node.visible {
        return;
    }
    if let NodeKind::Text(ref td) = node.kind {
        out.push(td.text.clone());
    }
    for &ch in &node.children {
        collect_texts(scene, ch, out);
    }
}

fn collect_text_inputs(scene: &Scene, id: NodeId, out: &mut Vec<(NodeId, String)>) {
    let Some(node) = scene.nodes.get(id) else {
        return;
    };
    if !node.visible {
        return;
    }
    if let NodeKind::TextInput(ref ti) = node.kind {
        out.push((id, ti.placeholder.clone()));
    }
    for &ch in &node.children {
        collect_text_inputs(scene, ch, out);
    }
}

fn click_node_at(scene: &mut Scene, node_id: NodeId, button: PointerButton) {
    let rect = scene.nodes.get(node_id).unwrap().window_rect;
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    scene.dispatch_pointer_down(cx, cy, button);
    scene.dispatch_pointer_up(cx, cy, button);
}

fn click_parent_of(scene: &mut Scene, child_id: NodeId, button: PointerButton) {
    let parent_id = scene.nodes.get(child_id).unwrap().parent.unwrap();
    click_node_at(scene, parent_id, button);
}

fn layout_and_paint(engine: &mut UiEngine, scene: &mut Scene, w: f32, h: f32) {
    scene.layout(w, h, &mut engine.text_engine);
    let _ = scene.paint(&mut engine.text_engine);
}

#[test]
fn m5b1_contract_preserved_and_empty_friends_state() {
    let dir = TempDir::new().unwrap();
    let (_ev_loop, social) = build_social_ctx(&dir, None, Vec::new());

    // 1. Standalone ChatUiState M5b-1 contract
    let mut state = ChatUiState::default();
    let anim = GifDecoder::decode(&two_frame_gif_bytes(), 32, 8).unwrap();
    let p = GifPlayer::new(24.0, 16.0, 4.0, Color32::BLACK, Color32::WHITE);
    p.set_animation(Some(Arc::new(anim)), 0);
    p.set_attached(true, 0);
    p.set_visible(true, 0);
    state.register_player(p.clone());
    assert_eq!(state.active_gif_players().len(), 1);
    state.set_hub_active(true, 0);
    let mut tex = TextureStore::new();
    assert!(state.tick_gifs(0, &mut tex)); // uploads frame 0
    assert_eq!(p.uploaded_frame_count(), 1);
    assert!(state.tick_gifs(60, &mut tex)); // advances to frame 1
    state.on_hub_closed();
    assert!(state.active_gif_players().is_empty());

    // 2. Empty friends state renders EmptyWithAdd and Add a friend button emits OpenHubPage("add")
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let root = scene.root;
    state.build_with_social(Arc::clone(&social), &mut scene, root, &theme, None);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    assert!(find_text_node(&scene, scene.root, "No friends yet").is_some());
    assert!(
        find_text_node(
            &scene,
            scene.root,
            "Send a friend your invite code, or type in theirs. Then chat here."
        )
        .is_some()
    );
    let add_btn = find_text_node(&scene, scene.root, "Add a friend").unwrap();
    let btn_container = scene.nodes.get(add_btn).unwrap().parent.unwrap();
    click_node_at(&mut scene, btn_container, PointerButton::Left);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 10);

    let cmds = social.drain_commands();
    assert!(cmds.contains(&SocialCommand::OpenHubPage("add".to_string())));
}

#[test]
fn split_layout_scroll_host_fix_sorting_search_unread_99_plus_and_list_time() {
    let dir = TempDir::new().unwrap();
    let mut alice = make_friend("Alice", "k_alice", Some("Building Rust"), Some("#FF2D55"));
    alice.picture = Some(tiny_png_base64());
    let bob = make_friend("Bob", "k_bob", None, None);
    let cara = make_friend("Cara", "k_cara", Some("AFK"), None);

    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone(), alice.clone(), cara.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        // Alice: older message, 120 unread -> "99+"
        for i in 0..120 {
            chats.add(
                &alice.key,
                make_msg(&format!("a{i}"), false, "hello", 1_700_000_100 + i, ChatState::Received, None),
                true,
            );
        }
        // Bob: newer message -> should sort FIRST in left list!
        chats.add(
            &bob.key,
            make_msg(
                "b1",
                true,
                "https://media.giphy.com/media/abc/giphy.gif",
                1_700_005_000,
                ChatState::Sent,
                Some("https://media.giphy.com/media/abc/giphy.gif"),
            ),
            false,
        );
    }

    // Verify sorting & initial friend helpers
    {
        let chats = social.chats.lock().unwrap();
        let mut sorted = vec![alice.clone(), bob.clone(), cara.clone()];
        sort_friends_for_list(&mut sorted, &chats);
        assert_eq!(sorted[0].key, "k_bob");
        assert_eq!(sorted[1].key, "k_alice");
        assert_eq!(sorted[2].key, "k_cara");
        // Initial friend picks Alice because she has highest unread (120)
        assert_eq!(pick_initial_friend(&sorted, &chats).unwrap().key, "k_alice");
    }

    // Verify ListTime & TimeHeader formatting
    let tz = TimeZone::UTC;
    let now_ts = 1_700_050_000; // 2023-11-15T12:06:40Z (Wed)
    assert_eq!(format_list_time(now_ts - 300, now_ts, &tz), "12:01");
    assert_eq!(format_list_time(now_ts - 2 * 86_400, now_ts, &tz), "Mon");
    assert_eq!(format_list_time(now_ts - 14 * 86_400, now_ts, &tz), "1 Nov");
    assert_eq!(format_time_header(now_ts - 300, now_ts, &tz), "Today 12:01");
    assert_eq!(
        format_time_header(now_ts - 86_400, now_ts, &tz),
        "Yesterday 12:06"
    );

    // Nest inside a ScrollView + auto() host just like social_shell.rs:650-666
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(720.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let page_host = scene.add_node(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: percent(1.0),
            },
            ..Default::default()
        },
        NodeKind::ScrollView(ScrollData::default()),
    );
    let host = scene.add_node(
        page_host,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: percent(1.0),
                height: auto(),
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

    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(Arc::clone(&social), &mut scene, host, &theme, None, None);
    // Host must have been upgraded from auto() to percent(1.0)
    assert_eq!(scene.nodes.get(host).unwrap().style.size.height, percent(1.0));

    // Step sync_scene to upload Alice's base64 avatar texture
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 720.0, 620.0);

    // Left pane width == 272, split fills height
    let list_scroll_rect = scene.nodes.get(ctrl.list_scroll).unwrap().layout;
    let msg_scroll_rect = scene.nodes.get(ctrl.messages_scroll).unwrap().layout;
    assert!((list_scroll_rect.width - 262.0).abs() <= 2.0);
    assert!(msg_scroll_rect.width > 300.0);
    assert!(list_scroll_rect.height > 400.0 && list_scroll_rect.height < 620.0);
    assert!(msg_scroll_rect.height > 300.0 && msg_scroll_rect.height < 620.0);

    // Unread "99+" badge + "You: GIF" preview present
    assert!(find_text_node(&scene, ctrl.list_container, "99+").is_some());
    assert!(find_text_node(&scene, ctrl.list_container, "You: GIF").is_some());
    assert!(find_text_containing(&scene, ctrl.header_status, "Building Rust").is_some());

    // Avatar color deterministic + custom override
    assert_eq!(avatar_color("Alice", Some("#FF2D55")), Color32(0xFFFF_2D55));
    assert_eq!(avatar_color("Alice", None), avatar_color("Alice", None));

    // Search filter + empty search state
    scene.set_focus(Some(ctrl.search_input));
    scene.dispatch_text_input("zzznomatch");
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    layout_and_paint(&mut engine, &mut scene, 720.0, 620.0);
    assert!(find_text_node(&scene, ctrl.list_container, "No one called “zzznomatch”").is_some());

    // seen() / set_hub_active(true) marks selected friend's messages read
    assert_eq!(social.chats.lock().unwrap().unread(&alice.key), 120);
    ctrl.set_hub_active(true, 30);
    assert_eq!(social.chats.lock().unwrap().unread(&alice.key), 0);
}

#[test]
fn pagination_scroll_preservation_grouping_big_emoji_and_catch_up() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);

    {
        let mut chats = social.chats.lock().unwrap();
        let base = 1_700_000_000_i64;
        for i in 0..120 {
            let sent = base + i * 30;
            chats.add(
                &bob.key,
                make_msg(
                    &format!("m{i}"),
                    i % 3 == 0,
                    &format!("Message #{i}"),
                    sent,
                    ChatState::Sent,
                    None,
                ),
                false,
            );
        }
        // Add big emoji + grouped messages with 900s gap
        chats.add(
            &bob.key,
            make_msg("big1", true, "❤️ 👍🏽", base + 20_000, ChatState::Sent, None),
            false,
        );
        chats.add(
            &bob.key,
            make_msg("g1", false, "First", base + 25_000, ChatState::Received, None),
            false,
        );
        chats.add(
            &bob.key,
            make_msg("g2", false, "Second", base + 25_030, ChatState::Received, None),
            false,
        );
    }

    // Verify Big Emoji & grouping rules directly
    assert!(is_big_emoji("❤️"));
    assert!(is_big_emoji("😀 👍🏽 👨‍👩‍👧‍👦"));
    assert!(is_big_emoji("  🎉✨  "));
    assert!(!is_big_emoji("😀😁😂😄"));
    assert!(!is_big_emoji("hi 👋"));
    assert!(!is_big_emoji("1️⃣"));
    assert!(!is_big_emoji(""));

    let mut m_a = make_msg("1", true, "a", 1000, ChatState::Sent, None);
    let m_b = make_msg("2", true, "b", 1100, ChatState::Sent, None);
    assert!(messages_group_together(&m_a, &m_b));
    m_a.my_reaction = Some("❤️".to_string());
    assert!(!messages_group_together(&m_a, &m_b));
    assert_eq!(bubble_corner_radii(true, true, false), [18.0, 5.0, 18.0, 18.0]);
    assert_eq!(bubble_corner_radii(false, false, true), [18.0, 18.0, 18.0, 5.0]);

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl =
        ChatPageController::build(Arc::clone(&social), &mut scene, root, &theme, Some(bob.clone()), None);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Initially shows last 80 (out of 123) + "Show earlier messages" chip, hiding m0..m42
    assert_eq!(ctrl.shown_count(), SHOWN_AT_FIRST);
    assert!(find_text_node(&scene, ctrl.messages_container, "Show earlier messages").is_some());
    assert!(find_text_node(&scene, ctrl.messages_container, "Message #0").is_none());
    assert!(find_text_node(&scene, ctrl.messages_container, "Message #119").is_some());
    let big_node = find_text_node(&scene, ctrl.messages_container, "❤️ 👍🏽").unwrap();
    match &scene.nodes.get(big_node).unwrap().kind {
        NodeKind::Text(td) => assert_eq!(td.style.font_size, 40.0),
        _ => panic!("expected big emoji text node"),
    }

    // Scroll up to the top so "Show earlier messages" is inside the viewport, record from_end, click it
    let content_before = match scene.nodes.get(ctrl.messages_scroll).unwrap().kind {
        NodeKind::ScrollView(sv) => sv.content_height,
        _ => unreachable!(),
    };
    let scroll_y = 4.0_f32;
    assert!(scene.set_scroll_offset(ctrl.messages_scroll, 0.0, scroll_y));
    let from_end_before = content_before - scroll_y;

    let earlier_txt = find_text_node(&scene, ctrl.messages_container, "Show earlier messages").unwrap();
    let earlier_chip = scene.nodes.get(earlier_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, earlier_chip, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);

    assert_eq!(ctrl.shown_count(), SHOWN_AT_FIRST + SHOW_MORE_STEP);
    assert!(find_text_node(&scene, ctrl.messages_container, "Message #0").is_some());
    assert!(find_text_node(&scene, ctrl.messages_container, "Show earlier messages").is_none());

    let (content_after, offset_after) = match scene.nodes.get(ctrl.messages_scroll).unwrap().kind {
        NodeKind::ScrollView(sv) => (sv.content_height, sv.offset_y),
        _ => unreachable!(),
    };
    assert!(content_after > content_before);
    assert!(
        ((content_after - offset_after) - from_end_before).abs() <= 2.0,
        "scroll distance from end should be preserved: before={from_end_before}, after={}",
        content_after - offset_after
    );

    // Light design contrast check
    let paper_theme = HubTheme::from_design(Designs::find(Some("paper"), &[]));
    assert_ne!(conversation_back_color(&paper_theme), Color32::from_argb(0x40, 0, 0, 0));
    assert_eq!(conversation_back_color(&theme), Color32::from_argb(0x40, 0, 0, 0));

    // CatchUp auto-scroll behavior: when scrolled up (>24px from bottom), offset_y stays preserved;
    // when near bottom, new incoming message auto-scrolls to end.
    assert!(scene.set_scroll_offset(ctrl.messages_scroll, 0.0, 50.0));
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &bob.key,
            make_msg("cu1", false, "While scrolled up", 1_700_030_000, ChatState::Received, None),
            false,
        );
    }
    ctrl.catch_up(&mut scene);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let offset_while_up = match scene.nodes.get(ctrl.messages_scroll).unwrap().kind {
        NodeKind::ScrollView(sv) => sv.offset_y,
        _ => unreachable!(),
    };
    assert!((offset_while_up - 50.0).abs() <= 1.0);

    let (ch_now, vh_now) = match scene.nodes.get(ctrl.messages_scroll).unwrap().kind {
        NodeKind::ScrollView(sv) => (
            sv.content_height,
            scene.nodes.get(ctrl.messages_scroll).unwrap().layout.height,
        ),
        _ => unreachable!(),
    };
    assert!(scene.set_scroll_offset(ctrl.messages_scroll, 0.0, (ch_now - vh_now).max(0.0)));
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &bob.key,
            make_msg("cu2", false, "At bottom catchup", 1_700_030_100, ChatState::Received, None),
            false,
        );
    }
    ctrl.catch_up(&mut scene);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 30);
    let (ch_end, vh_end, off_end) = match scene.nodes.get(ctrl.messages_scroll).unwrap().kind {
        NodeKind::ScrollView(sv) => (
            sv.content_height,
            scene.nodes.get(ctrl.messages_scroll).unwrap().layout.height,
            sv.offset_y,
        ),
        _ => unreachable!(),
    };
    assert!((off_end - (ch_end - vh_end).max(0.0)).abs() <= 2.0);
}

#[test]
fn double_click_heart_hover_react_pill_emoji_customize_reset_and_copy_menu() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        let mut msg = make_msg("m1", false, "Hello world", 1_700_000_000, ChatState::Received, None);
        msg.their_reaction = Some("😂".to_string());
        chats.add(&bob.key, msg, false);
        chats.add(
            &bob.key,
            make_msg(
                "m2",
                true,
                "https://media.giphy.com/media/xyz/giphy.gif",
                1_700_000_010,
                ChatState::Sent,
                Some("https://media.giphy.com/media/xyz/giphy.gif"),
            ),
            false,
        );
    }

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl =
        ChatPageController::build(Arc::clone(&social), &mut scene, root, &theme, Some(bob.clone()), None);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 100);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 1. Two clicks > 450ms apart do NOT trigger ❤️
    let m1_txt = find_text_node(&scene, ctrl.messages_container, "Hello world").unwrap();
    let m1_bubble = scene.nodes.get(m1_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, m1_bubble, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 100);
    click_node_at(&mut scene, m1_bubble, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 700);
    assert_eq!(
        social.chats.lock().unwrap().find(&bob.key, "m1").unwrap().my_reaction,
        None
    );

    // 2. Click within <= 450ms toggles ❤️ on
    click_node_at(&mut scene, m1_bubble, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 900);
    assert_eq!(
        social.chats.lock().unwrap().find(&bob.key, "m1").unwrap().my_reaction.as_deref(),
        Some("❤️")
    );
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Pill shows distinct ["😂", "❤️"] + count "2"
    let (distinct, count) = reaction_pill_emojis(Some("❤️"), Some("😂"));
    assert_eq!(distinct, vec!["😂", "❤️"]);
    assert_eq!(count, 2);
    assert!(find_text_node(&scene, ctrl.messages_container, "2").is_some());

    // Clicking pill removes own reaction while keeping theirs
    let count_node = find_text_node(&scene, ctrl.messages_container, "2").unwrap();
    let pill_node = scene.nodes.get(count_node).unwrap().parent.unwrap();
    click_node_at(&mut scene, pill_node, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 950);
    assert_eq!(
        social.chats.lock().unwrap().find(&bob.key, "m1").unwrap().my_reaction,
        None
    );
    assert_eq!(
        social.chats.lock().unwrap().find(&bob.key, "m1").unwrap().their_reaction.as_deref(),
        Some("😂")
    );
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 3. Right-click text bubble -> "React…" & "Copy"
    let m1_txt = find_text_node(&scene, ctrl.messages_container, "Hello world").unwrap();
    let m1_bubble = scene.nodes.get(m1_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1000);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "bubble_menu");
    assert!(find_text_node(&scene, ctrl.overlay_host, "React…").is_some());
    let copy_txt = find_text_node(&scene, ctrl.overlay_host, "Copy").unwrap();
    click_parent_of(&mut scene, copy_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1010);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");
    assert!(
        social
            .drain_commands()
            .contains(&SocialCommand::CopyToClipboard("Hello world".to_string()))
    );

    // 4. Right-click text bubble -> "React…" -> ReactionBar -> "+" -> 64-emoji picker -> Customize -> Reset
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1020);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1030);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "reaction_bar");

    // Click '+' icon inside ReactionBar to open 64-emoji Picker
    fn find_icon_node(scene: &Scene, id: NodeId, cp: char) -> Option<NodeId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if matches!(n.kind, NodeKind::Icon { codepoint, .. } if codepoint == cp) {
            return Some(id);
        }
        n.children.iter().find_map(|&c| find_icon_node(scene, c, cp))
    }
    let plus_ic = find_icon_node(&scene, ctrl.overlay_host, '\u{E710}').unwrap();
    click_parent_of(&mut scene, plus_ic, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1040);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "emoji_picker");

    // Verify all 64 picker emojis are rendered
    let mut texts = Vec::new();
    collect_texts(&scene, ctrl.overlay_host, &mut texts);
    for &e in ChatReaction::PICKER {
        assert!(texts.iter().any(|t| t == e), "missing picker emoji {e}");
    }

    // Customize reactions -> select slot 0 -> pick 🔥 -> persisted + SettingsMutated
    let cust_txt = find_text_node(&scene, ctrl.overlay_host, "Customize reactions").unwrap();
    click_parent_of(&mut scene, cust_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1050);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert!(find_text_node(&scene, ctrl.overlay_host, "Tap a reaction to change it").is_some());

    let slot0_txt = find_text_node(&scene, ctrl.overlay_host, "❤️").unwrap();
    click_parent_of(&mut scene, slot0_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1060);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert!(find_text_node(&scene, ctrl.overlay_host, "Choose its new emoji").is_some());

    let fire_txt = find_text_node(&scene, ctrl.overlay_host, "🔥").unwrap();
    click_parent_of(&mut scene, fire_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1070);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(social.settings.lock().unwrap().quick_reactions[0], "🔥");
    assert!(social.drain_commands().contains(&SocialCommand::SettingsMutated));

    // Reset restores ChatReaction::DEFAULTS
    let reset_txt = find_text_node(&scene, ctrl.overlay_host, "Reset").unwrap();
    click_parent_of(&mut scene, reset_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1080);
    let expected: Vec<String> = ChatReaction::DEFAULTS.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(social.settings.lock().unwrap().quick_reactions, expected);
    assert!(social.drain_commands().contains(&SocialCommand::SettingsMutated));

    // Esc dismisses overlay naturally without artificial set_focus
    let mut clip = NoClipboardBridge;
    let res = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip);
    assert!(res.handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 1090);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");
}

#[test]
fn composer_multipart_shift_enter_typed_gif_url_and_file_pick() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);

    let mut state = ChatUiState::default();
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let root = scene.root;
    state.build_with_social_and_friend(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    state.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    let composer_id = state.controller().unwrap().composer_input;
    let counter_id = state.controller().unwrap().counter_label;
    let attach_id = state.controller().unwrap().attach_btn;

    // 1. Shift+Enter inserts newline without submitting
    let mut clip = NoClipboardBridge;
    scene.set_focus(Some(composer_id));
    scene.dispatch_text_input("line1");
    let res = scene.dispatch_key_down(KeyCode::Enter, Modifiers::SHIFT, &mut clip);
    assert!(!res.submitted);
    scene.dispatch_text_input("line2");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    let res2 = scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut clip);
    assert!(res2.submitted);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    {
        let chats = social.chats.lock().unwrap();
        let msgs = chats.with(&bob.key);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].text, "line1\nline2");
    }

    // 2. Multi-part >1500 bytes shows "2 messages" counter and splits on Enter
    let long_msg = format!("{} {}", "hello".repeat(250), "world".repeat(250));
    scene.set_focus(Some(composer_id));
    scene.dispatch_text_input(&long_msg);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 30);
    assert!(scene.nodes.get(counter_id).unwrap().visible);
    if let NodeKind::Text(ref td) = scene.nodes.get(counter_id).unwrap().kind {
        assert_eq!(td.text, "2 messages");
    }
    scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut clip);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 40);
    assert_eq!(social.chats.lock().unwrap().with(&bob.key).len(), 3);
    assert!(!scene.nodes.get(counter_id).unwrap().visible);

    // 3. Typing a giphy.com/gifs/...-<id> URL sends a GIF message & updates recent_gifs
    scene.set_focus(Some(composer_id));
    scene.dispatch_text_input("https://giphy.com/gifs/funny-cat-abc123XYZ");
    scene.dispatch_key_down(KeyCode::Enter, Modifiers::empty(), &mut clip);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 50);
    {
        let chats = social.chats.lock().unwrap();
        let last = chats.last(&bob.key).unwrap();
        assert_eq!(
            last.gif.as_deref(),
            Some("https://media.giphy.com/media/abc123XYZ/giphy.gif")
        );
    }
    assert_eq!(
        social.settings.lock().unwrap().recent_gifs.first().map(String::as_str),
        Some("https://media.giphy.com/media/abc123XYZ/giphy.gif")
    );

    // 4. Attach button emits PickFiles, and on_files_picked queues files
    let _ = social.drain_commands();
    click_node_at(&mut scene, attach_id, PointerButton::Left);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 60);
    let cmds = social.drain_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        SocialCommand::PickFiles { tag, multiple: true, .. } if tag == "chat:k_bob"
    )));
    state.on_files_picked("chat:k_bob", vec![PathBuf::from("/tmp/sample.txt")]);
    assert_eq!(state.controller().unwrap().sent_files_log().len(), 1);
    // The Beam task card says what happens next; like C# `SendChatFiles`, no extra peek.
    assert!(
        !social
            .drain_commands()
            .iter()
            .any(|c| matches!(c, SocialCommand::ShowPeek { .. }))
    );
}

#[test]
fn giphy_picker_debounce_mock_http_401_fallback_recent_24_cap_and_gif_player_lifecycle() {
    // Verify 24-cap remember_gif_in_settings + clamp_gif_tile_height
    let mut settings = AppSettings::default();
    for i in 0..30 {
        assert!(remember_gif_in_settings(
            &mut settings,
            &format!("https://media.giphy.com/media/g{i}/giphy.gif")
        ));
    }
    assert_eq!(settings.recent_gifs.len(), 24);
    assert_eq!(settings.recent_gifs[0], "https://media.giphy.com/media/g29/giphy.gif");
    // Dedup moves existing to front
    assert!(remember_gif_in_settings(
        &mut settings,
        "https://media.giphy.com/media/g10/giphy.gif"
    ));
    assert_eq!(settings.recent_gifs.len(), 24);
    assert_eq!(settings.recent_gifs[0], "https://media.giphy.com/media/g10/giphy.gif");
    assert_eq!(clamp_gif_tile_height(100.0, 200.0), 160.0);
    assert_eq!(clamp_gif_tile_height(300.0, 50.0), 60.0);

    // Mock GIPHY HTTP server
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let recorded_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let reject_key = Arc::new(AtomicBool::new(false));
    let (base_url, _server_handle) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let paths = Arc::clone(&recorded_paths);
        let rej = Arc::clone(&reject_key);
        let h = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let paths = Arc::clone(&paths);
                let rej = Arc::clone(&rej);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if let Some(target) = req.lines().next().and_then(|l| l.split_whitespace().nth(1))
                    {
                        paths.lock().unwrap().push(target.to_string());
                    }
                    let (status, body) = if rej.load(Ordering::SeqCst) {
                        ("HTTP/1.1 401 Unauthorized", "{}")
                    } else {
                        (
                            "HTTP/1.1 200 OK",
                            r#"{"data":[{"images":{"fixed_height":{"url":"https://media.giphy.com/media/ok1/giphy.gif"},"fixed_height_small":{"url":"https://media.giphy.com/media/ok1/100.gif","width":"117","height":"90"}}}]}"#,
                        )
                    };
                    let resp = format!(
                        "{status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), h)
    });

    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, Some(rt.handle().clone()), vec![bob.clone()]);

    // Seed valid disk cache file for preview URL so GifCache::load succeeds offline!
    let preview_url = "https://media.giphy.com/media/ok1/100.gif";
    std::fs::create_dir_all(social.gif_cache.folder()).unwrap();
    std::fs::write(social.gif_cache.file_for(preview_url), two_frame_gif_bytes()).unwrap();

    let mut state = ChatUiState::default();
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let root = scene.root;
    state.build_with_social_and_friend(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    state
        .controller_mut()
        .unwrap()
        .set_gif_search_base_url(Some(base_url));
    state.set_hub_active(true, 0);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 1. Open GIF picker without key -> shows API key prompt
    let gif_chip = state.controller().unwrap().gif_btn;
    click_node_at(&mut scene, gif_chip, PointerButton::Left);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(state.controller().unwrap().overlay_kind(), "gif_picker");
    assert!(find_text_containing(&scene, state.controller().unwrap().overlay_host, "developers.giphy.com").is_some());

    // 2. Enter API key and click "Save" -> triggers /v1/gifs/trending
    let mut inputs = Vec::new();
    collect_text_inputs(&scene, state.controller().unwrap().overlay_host, &mut inputs);
    let key_inp = inputs
        .iter()
        .find(|(_, ph)| ph == "GIPHY API key")
        .unwrap()
        .0;
    scene.set_focus(Some(key_inp));
    scene.dispatch_text_input("valid-key-123");
    let save_txt = find_text_node(&scene, state.controller().unwrap().overlay_host, "Save").unwrap();
    click_parent_of(&mut scene, save_txt, PointerButton::Left);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 20);

    // Wait briefly for mock HTTP + disk GifCache decode
    for step in 0..40 {
        std::thread::sleep(Duration::from_millis(20));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 30 + step * 10);
        if !recorded_paths.lock().unwrap().is_empty()
            && !state.active_gif_players().is_empty()
            && state.active_gif_players()[0].uploaded_frame_count() > 0
        {
            break;
        }
    }
    assert!(
        recorded_paths
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.starts_with("/v1/gifs/trending?") && p.contains("api_key=valid-key-123"))
    );

    // 3. Verify hover_only tile uploaded frame 0, and animates only when hovered
    state.tick_gifs(500, &mut engine.textures);
    let players = state.active_gif_players();
    assert_eq!(players.len(), 1);
    assert_eq!(players[0].uploaded_frame_count(), 1);
    assert!(!players[0].is_timer_active());
    players[0].set_hovered(true, 510);
    assert!(players[0].is_timer_active());
    assert!(state.tick_gifs(560, &mut engine.textures));
    assert_eq!(players[0].current_frame_index(), 1);

    // 4. Typing in "Search GIPHY" debounces 400ms before firing /v1/gifs/search
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let mut inputs2 = Vec::new();
    collect_text_inputs(&scene, state.controller().unwrap().overlay_host, &mut inputs2);
    let search_inp = inputs2
        .iter()
        .find(|(_, ph)| ph == "Search GIPHY")
        .unwrap()
        .0;
    let count_before_search = recorded_paths.lock().unwrap().len();
    scene.set_focus(Some(search_inp));
    scene.dispatch_text_input("cats");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 600);
    // At +200ms (600 -> 800), debounce NOT fired yet
    state.sync_scene(&mut scene, Some(&mut engine.textures), 800);
    assert_eq!(recorded_paths.lock().unwrap().len(), count_before_search);
    // At +400ms (1000), debounce fires /v1/gifs/search
    state.sync_scene(&mut scene, Some(&mut engine.textures), 1000);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 1050);
        if recorded_paths.lock().unwrap().len() > count_before_search {
            break;
        }
    }
    assert!(
        recorded_paths
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.starts_with("/v1/gifs/search?") && p.contains("q=cats"))
    );

    // 5. 401 InvalidKey clears gif_search_key and re-shows API key prompt
    reject_key.store(true, Ordering::SeqCst);
    scene.set_focus(Some(search_inp));
    scene.dispatch_text_input("2");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 1100);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 1500);
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(20));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 1550);
        if social.settings.lock().unwrap().gif_search_key.is_none() {
            break;
        }
    }
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert!(social.settings.lock().unwrap().gif_search_key.is_none());
    assert!(
        find_text_node(
            &scene,
            state.controller().unwrap().overlay_host,
            "GIPHY didn't accept the key."
        )
        .is_some()
    );

    // 6. Hub close releases decoded GIF textures & cache
    let refs: Vec<&GifPlayer> = players.iter().collect();
    GifPlayer::release_decoded(&social.gif_cache, &refs, &mut engine.textures);
    state.on_hub_closed();
    assert!(state.active_gif_players().is_empty());
    assert_eq!(players[0].uploaded_frame_count(), 0);
}

#[test]
fn real_loopback_delivery_retry_reaction_two_attempts_wave_cooldown_and_remove_friend() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let post_hits = Arc::new(AtomicUsize::new(0));
    let fail_next_posts = Arc::new(AtomicUsize::new(1)); // fail 1st post -> Failed -> Retry succeeds
    let bob_topic_filter: Arc<std::sync::OnceLock<String>> = Arc::new(std::sync::OnceLock::new());
    let (base_url, _) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::clone(&post_hits);
        let fail_rem = Arc::clone(&fail_next_posts);
        let topic_filter = Arc::clone(&bob_topic_filter);
        let h = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let hits = Arc::clone(&hits);
                let fail_rem = Arc::clone(&fail_rem);
                let topic_filter = Arc::clone(&topic_filter);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req_head = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req_head.lines().next().unwrap_or("");
                    let is_bob_post = first_line.starts_with("POST ")
                        && topic_filter
                            .get()
                            .is_some_and(|t| first_line.contains(t.as_str()));
                    let status = if is_bob_post {
                        hits.fetch_add(1, Ordering::SeqCst);
                        let prev_fail = fail_rem.try_update(Ordering::SeqCst, Ordering::SeqCst, |v| {
                            Some(v.saturating_sub(1))
                        });
                        if prev_fail.unwrap_or(0) > 0 {
                            "HTTP/1.1 500 Internal Server Error"
                        } else {
                            "HTTP/1.1 200 OK"
                        }
                    } else {
                        // Own-device echo POSTs and background polls share base_url; don't let them
                        // consume Bob's failure budget or inflate retry counts.
                        "HTTP/1.1 200 OK"
                    };
                    let resp = format!("{status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), h)
    });

    let dir = TempDir::new().unwrap();
    let bob_id = FriendIdentity::create("Bob", Some(&base_url)).unwrap();
    let mut bob = bob_id.as_friend();
    bob.server = Some(base_url.clone());
    let _ = bob_topic_filter.set(bob.topic.clone());

    let (_ev_loop, social) = build_social_ctx(&dir, Some(rt.handle().clone()), vec![bob.clone()]);
    let endpoints = InboxEndpoints {
        default_server: base_url.clone(),
        relay_server: "https://relay.invalid".to_string(),
    };
    let loopback_friends = FriendsService::new_with_endpoints(
        Arc::clone(&social.settings),
        social.seal.clone(),
        None,
        endpoints,
        true,
        FriendsCallbacks::default(),
    );
    // Ensure our own identity is created in settings
    rt.block_on(async {
        let _ = loopback_friends.ensure_me();
    });

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    ctrl.set_friends_override(Some(loopback_friends));
    ctrl.set_reaction_retry_delay_ms(20);
    ctrl.set_hub_active(true, 0);

    // 1. Send message -> 1st HTTP post fails -> ChatState::Failed -> click Retry -> ChatState::Sent
    ctrl.send_chat(&bob, "Hello encrypted world");
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(20));
        ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);
        let chats = social.chats.lock().unwrap();
        if chats.last(&bob.key).is_some_and(|m| m.state == ChatState::Failed) {
            break;
        }
    }
    assert_eq!(
        social.chats.lock().unwrap().last(&bob.key).unwrap().state,
        ChatState::Failed
    );
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let retry_node =
        find_text_node(&scene, ctrl.messages_container, "Not sent · Click to try again").unwrap();
    click_node_at(&mut scene, retry_node, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 30);

    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(20));
        ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 40);
        let chats = social.chats.lock().unwrap();
        if chats.last(&bob.key).is_some_and(|m| m.state == ChatState::Sent) {
            break;
        }
    }
    assert_eq!(
        social.chats.lock().unwrap().last(&bob.key).unwrap().state,
        ChatState::Sent
    );
    assert!(
        social
            .achievements
            .lock()
            .unwrap()
            .value(AchievementBook::MESSAGES)
            >= 1
    );

    // 2. DeliverReaction retries twice when attempt 0 fails (HTTP 500 -> sleep 20ms -> HTTP 200)
    let hits_before = post_hits.load(Ordering::SeqCst);
    fail_next_posts.store(1, Ordering::SeqCst);
    let msg_id = social.chats.lock().unwrap().last(&bob.key).unwrap().id.clone();
    ctrl.react_to(&bob, &msg_id, Some("🔥"));
    // Generous window: under a parallel `cargo test` the retry thread can be descheduled.
    for _ in 0..250 {
        std::thread::sleep(Duration::from_millis(20));
        if post_hits.load(Ordering::SeqCst) >= hits_before + 2 {
            break;
        }
    }
    assert_eq!(post_hits.load(Ordering::SeqCst), hits_before + 2);

    // 3. Wave cooldown
    assert_eq!(ctrl.wave_at(&bob), WaveOutcome::Sent);
    assert!(matches!(ctrl.wave_at(&bob), WaveOutcome::CooldownSeconds(_)));
    assert!(
        social
            .drain_commands()
            .iter()
            .any(|c| matches!(c, SocialCommand::ShowPeek { title, .. } if title == "Easy there"))
    );

    // 4. Right-click friend -> Remove friend... -> Confirm -> fails notify -> shows "Couldn't notify Bob"
    fail_next_posts.store(5, Ordering::SeqCst);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let bob_row_txt = find_text_node(&scene, ctrl.list_container, "Bob").unwrap();
    click_node_at(&mut scene, bob_row_txt, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 50);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let rem_menu = find_text_node(&scene, ctrl.overlay_host, "Remove friend…").unwrap();
    click_parent_of(&mut scene, rem_menu, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 60);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "remove_confirm");

    let confirm_btn = find_text_node(&scene, ctrl.overlay_host, "Remove friend").unwrap();
    click_parent_of(&mut scene, confirm_btn, PointerButton::Left);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(20));
        ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 70);
        if ctrl.overlay_kind() == "remove_failed_info" {
            break;
        }
    }
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert!(find_text_node(&scene, ctrl.overlay_host, "Couldn't notify Bob").is_some());
    assert!(social.chats.lock().unwrap().with(&bob.key).is_empty());
}

#[test]
fn pua_icons_exist_in_icons_txt_and_offscreen_cpu_png_renders_all_layouts() {
    // 1. Check all PUA codepoints in chat_ui.rs exist in tools/icon-font/icons.txt
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let icons_txt =
        std::fs::read_to_string(manifest_dir.join("../../tools/icon-font/icons.txt")).unwrap();
    let valid_codes: HashSet<u32> = icons_txt
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let tok = line.split_whitespace().next()?;
            u32::from_str_radix(tok, 16).ok()
        })
        .collect();

    let chat_src = std::fs::read_to_string(manifest_dir.join("src/social/chat_ui.rs")).unwrap();
    let mut scan = chat_src.as_str();
    while let Some(idx) = scan.find("\\u{") {
        let rest = &scan[idx + 3..];
        if let Some(end) = rest.find('}') {
            let hex = &rest[..end];
            if let Ok(cp) = u32::from_str_radix(hex, 16)
                && (0xE000..=0xF8FF).contains(&cp)
            {
                assert!(
                    valid_codes.contains(&cp),
                    "PUA U+{cp:04X} in chat_ui.rs missing from tools/icon-font/icons.txt"
                );
            }
            scan = &rest[end + 1..];
        } else {
            break;
        }
    }

    // 2. Render offscreen PNGs in Classic (dark), Instrument (dark), and Paper (light)
    let dir = TempDir::new().unwrap();
    let alice = make_friend("Alice", "k_alice", Some("Shipping M5b-3"), None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![alice.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        let mut m1 = make_msg("1", false, "Hey! Ready to check the UI?", 1_700_000_000, ChatState::Received, None);
        m1.my_reaction = Some("❤️".to_string());
        chats.add(&alice.key, m1, false);
        chats.add(
            &alice.key,
            make_msg("2", true, "🎉", 1_700_000_020, ChatState::Sent, None),
            false,
        );
        chats.add(
            &alice.key,
            make_msg("3", true, "Looks crisp across Classic, Instrument & Paper.", 1_700_000_040, ChatState::Sent, None),
            false,
        );
    }

    for design_id in ["classic", "instrument", "paper"] {
        let design = Designs::find(Some(design_id), &[]);
        let theme = HubTheme::from_design(design);
        let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
        let mut scene = Scene::new();
        if let Some(root) = scene.nodes.get_mut(scene.root) {
            root.kind = NodeKind::Container {
                bg: Some(theme.panel.clone()),
                border: None,
                radii: [0.0; 4],
                shadow: None,
            };
        }
        let root = scene.root;
        let mut ctrl = ChatPageController::build(
            Arc::clone(&social),
            &mut scene,
            root,
            &theme,
            Some(alice.clone()),
            None,
        );
        ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 0);
        let png = engine.render_offscreen_png(&mut scene, 740, 620, 1.0).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 4000, "unexpectedly tiny PNG for {design_id}");

        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (740, 620));
        let unique_px: HashSet<[u8; 4]> = decoded.pixels().take(25_000).map(|p| p.0).collect();
        assert!(unique_px.len() > 10, "{design_id} render looks blank");
    }
}

#[test]
fn friend_menu_blocks_a_friend_after_asking() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &bob.key,
            make_msg("m1", false, "Hello", 1_700_000_000, ChatState::Received, None),
            false,
        );
    }

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Right-click the friend -> Block friend… -> the question -> Block
    let bob_txt = find_text_node(&scene, ctrl.list_container, "Bob").unwrap();
    click_node_at(&mut scene, bob_txt, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let block_item = find_text_node(&scene, ctrl.overlay_host, "Block friend…").unwrap();
    click_parent_of(&mut scene, block_item, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "block_confirm");
    assert!(find_text_node(&scene, ctrl.overlay_host, "Block Bob?").is_some());
    assert!(social.friends.find(&bob.key).is_some());

    let block_btn = find_text_node(&scene, ctrl.overlay_host, "Block").unwrap();
    click_parent_of(&mut scene, block_btn, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 30);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");
    assert!(social.friends.find(&bob.key).is_none());
    assert!(social.friends.is_blocked(Some(&bob.key)));
    assert!(social.chats.lock().unwrap().with(&bob.key).is_empty());
}

#[test]
fn overlay_dismiss_all_kinds_then_layout_and_paint_does_not_panic_taffy() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &bob.key,
            make_msg("m1", false, "Hello", 1_700_000_000, ChatState::Received, None),
            false,
        );
    }

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 1. BubbleMenu -> click Copy -> layout_and_paint
    let m1_txt = find_text_node(&scene, ctrl.messages_container, "Hello").unwrap();
    let m1_bubble = scene.nodes.get(m1_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "bubble_menu");
    let copy_txt = find_text_node(&scene, ctrl.overlay_host, "Copy").unwrap();
    click_parent_of(&mut scene, copy_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 2. FriendMenu -> click scrim -> layout_and_paint
    let bob_txt = find_text_node(&scene, ctrl.list_container, "Bob").unwrap();
    click_node_at(&mut scene, bob_txt, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 30);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "friend_menu");
    scene.dispatch_pointer_down(10.0, 580.0, PointerButton::Left);
    scene.dispatch_pointer_up(10.0, 580.0, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 40);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 3. ReactionBar -> pick emoji -> layout_and_paint
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 50);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 60);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "reaction_bar");
    let heart_txt = find_text_node(&scene, ctrl.overlay_host, "❤️").unwrap();
    click_parent_of(&mut scene, heart_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 70);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 4. EmojiPicker -> Esc -> layout_and_paint
    let m1_txt = find_text_node(&scene, ctrl.messages_container, "Hello").unwrap();
    let m1_bubble = scene.nodes.get(m1_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 80);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 90);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    fn find_plus(scene: &Scene, id: NodeId) -> Option<NodeId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if matches!(n.kind, NodeKind::Icon { codepoint: '\u{E710}', .. }) {
            return Some(id);
        }
        n.children.iter().find_map(|&c| find_plus(scene, c))
    }
    let plus_ic = find_plus(&scene, ctrl.overlay_host).unwrap();
    click_parent_of(&mut scene, plus_ic, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 100);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "emoji_picker");
    let mut clip = NoClipboardBridge;
    assert!(scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip).handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 110);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 5. GifPicker -> Esc -> layout_and_paint
    click_node_at(&mut scene, ctrl.gif_btn, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 120);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "gif_picker");
    assert!(scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip).handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 130);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 6. RemoveConfirm -> click Cancel -> layout_and_paint
    let bob_txt = find_text_node(&scene, ctrl.list_container, "Bob").unwrap();
    click_node_at(&mut scene, bob_txt, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 140);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let rem_txt = find_text_node(&scene, ctrl.overlay_host, "Remove friend…").unwrap();
    click_parent_of(&mut scene, rem_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 150);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "remove_confirm");
    let cancel_txt = find_text_node(&scene, ctrl.overlay_host, "Cancel").unwrap();
    click_parent_of(&mut scene, cancel_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 160);
    assert_eq!(ctrl.overlay_kind(), "none");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
}

#[test]
fn open_chat_switches_active_conversation_when_friend_already_selected() {
    let dir = TempDir::new().unwrap();
    let alice = make_friend("Alice", "k_alice", Some("Online"), None);
    let bob = make_friend("Bob", "k_bob", Some("Ready"), None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![alice.clone(), bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &alice.key,
            make_msg("a1", false, "From Alice", 1_700_000_100, ChatState::Received, None),
            true,
        );
        chats.add(
            &bob.key,
            make_msg("b1", false, "From Bob", 1_700_000_200, ChatState::Received, None),
            true,
        );
    }

    let mut state = ChatUiState::default();
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let root = scene.root;
    state.build_with_social_and_friend(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(alice.clone()),
        None,
    );
    state.set_hub_active(true, 0);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    assert_eq!(
        state.controller().unwrap().selected_friend().unwrap().key,
        "k_alice"
    );
    assert!(
        find_text_node(&scene, state.controller().unwrap().messages_container, "From Alice")
            .is_some()
    );
    assert_eq!(social.chats.lock().unwrap().unread("k_bob"), 1);

    // Switch from Alice -> Bob via ChatUiState::open_chat while Alice is selected
    state.open_chat(Some("k_bob"));
    state.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    let ctrl = state.controller().unwrap();
    assert_eq!(ctrl.selected_friend().unwrap().key, "k_bob");
    assert!(find_text_node(&scene, ctrl.header_name, "Bob").is_some());
    assert!(find_text_node(&scene, ctrl.messages_container, "From Bob").is_some());
    assert!(find_text_node(&scene, ctrl.messages_container, "From Alice").is_none());
    assert_eq!(social.chats.lock().unwrap().unread("k_bob"), 0);
    assert_eq!(scene.focused_node, Some(ctrl.composer_input));

    // And switch back Bob -> Alice
    state.open_chat(Some("k_alice"));
    state.sync_scene(&mut scene, Some(&mut engine.textures), 40);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(
        state.controller().unwrap().selected_friend().unwrap().key,
        "k_alice"
    );
    assert!(
        find_text_node(&scene, state.controller().unwrap().messages_container, "From Alice")
            .is_some()
    );
}

#[test]
fn esc_dismisses_pointer_opened_overlays_without_artificial_focus_and_passes_through_when_closed() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &bob.key,
            make_msg("m1", false, "Hello", 1_700_000_000, ChatState::Received, None),
            false,
        );
    }

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob),
        None,
    );
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    let mut clip = NoClipboardBridge;

    // When no overlay is open, Esc must NOT be consumed by chat_ui
    scene.set_focus(None);
    let res_closed = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip);
    assert!(!res_closed.handled);

    // 1. Left-click bubble (clears focus to None), right-click bubble -> Esc without set_focus
    let m1_txt = find_text_node(&scene, ctrl.messages_container, "Hello").unwrap();
    let m1_bubble = scene.nodes.get(m1_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, m1_bubble, PointerButton::Left);
    assert_eq!(scene.focused_node, None);
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "bubble_menu");
    let res_menu = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip);
    assert!(res_menu.handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 20);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");

    // 2. Open ReactionBar via pointer clicks -> Esc without artificial set_focus
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 30);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 40);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "reaction_bar");
    let res_bar = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip);
    assert!(res_bar.handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 50);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");

    // 3. Open EmojiPicker -> click "Customize reactions" -> click a slot -> Esc STILL dismisses
    click_node_at(&mut scene, m1_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 60);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 70);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    fn find_plus(scene: &Scene, id: NodeId) -> Option<NodeId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if matches!(n.kind, NodeKind::Icon { codepoint: '\u{E710}', .. }) {
            return Some(id);
        }
        n.children.iter().find_map(|&c| find_plus(scene, c))
    }
    let plus_ic = find_plus(&scene, ctrl.overlay_host).unwrap();
    click_parent_of(&mut scene, plus_ic, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 80);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let cust_txt = find_text_node(&scene, ctrl.overlay_host, "Customize reactions").unwrap();
    click_parent_of(&mut scene, cust_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 90);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let slot0_txt = find_text_node(&scene, ctrl.overlay_host, "❤️").unwrap();
    click_parent_of(&mut scene, slot0_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 100);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let res_picker = scene.dispatch_key_down(KeyCode::Escape, Modifiers::empty(), &mut clip);
    assert!(res_picker.handled);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 110);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");
}

#[test]
fn gif_picker_preserves_search_caret_across_debounce_and_results_and_key_input_focus() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();

    let reject_key = Arc::new(AtomicBool::new(false));
    let req_count = Arc::new(AtomicUsize::new(0));
    let (base_url, _server) = rt.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let rej = Arc::clone(&reject_key);
        let cnt = Arc::clone(&req_count);
        let h = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let rej = Arc::clone(&rej);
                let cnt = Arc::clone(&cnt);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    cnt.fetch_add(1, Ordering::SeqCst);
                    let (status, body) = if rej.load(Ordering::SeqCst) {
                        ("HTTP/1.1 401 Unauthorized", "{}")
                    } else {
                        (
                            "HTTP/1.1 200 OK",
                            r#"{"data":[{"images":{"fixed_height":{"url":"https://media.giphy.com/media/ok1/giphy.gif"},"fixed_height_small":{"url":"https://media.giphy.com/media/ok1/100.gif","width":"117","height":"90"}}}]}"#,
                        )
                    };
                    let resp = format!(
                        "{status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), h)
    });

    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, Some(rt.handle().clone()), vec![bob.clone()]);
    social.settings.lock().unwrap().gif_search_key = Some("good-key".to_string());

    let preview_url = "https://media.giphy.com/media/ok1/100.gif";
    std::fs::create_dir_all(social.gif_cache.folder()).unwrap();
    std::fs::write(social.gif_cache.file_for(preview_url), two_frame_gif_bytes()).unwrap();

    let mut state = ChatUiState::default();
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let root = scene.root;
    state.build_with_social_and_friend(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob),
        None,
    );
    state
        .controller_mut()
        .unwrap()
        .set_gif_search_base_url(Some(base_url));
    state.set_hub_active(true, 0);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 0);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Open GIF picker (with valid key -> search_inp auto-focused)
    let gif_chip = state.controller().unwrap().gif_btn;
    click_node_at(&mut scene, gif_chip, PointerButton::Left);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 10);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Wait for initial trending response
    for i in 0..30 {
        std::thread::sleep(Duration::from_millis(15));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 20 + i * 5);
        if req_count.load(Ordering::SeqCst) >= 1 {
            break;
        }
    }
    let mut inputs = Vec::new();
    collect_text_inputs(&scene, state.controller().unwrap().overlay_host, &mut inputs);
    let search_inp = inputs.iter().find(|(_, ph)| ph == "Search GIPHY").unwrap().0;
    assert_eq!(scene.focused_node, Some(search_inp));

    // Type "cats" without calling set_focus again, let 400ms debounce fire + mock result arrive
    let before_search = req_count.load(Ordering::SeqCst);
    scene.dispatch_text_input("cats");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 300);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 750);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(15));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 800);
        if req_count.load(Ordering::SeqCst) > before_search
            && find_text_node(&scene, state.controller().unwrap().overlay_host, "Searching…").is_none()
        {
            break;
        }
    }
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Continue typing "2" WITHOUT re-focusing -> must produce "cats2", NOT "2cats"!
    assert_eq!(scene.focused_node, Some(search_inp));
    scene.dispatch_text_input("2");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 850);
    let (actual_text, actual_caret) = match &scene.nodes.get(search_inp).unwrap().kind {
        NodeKind::TextInput(ti) => (ti.text.clone(), ti.caret_index),
        _ => panic!("expected TextInput"),
    };
    assert_eq!(actual_text, "cats2");
    assert_eq!(actual_caret, "cats2".len());

    // Hovering a tile at now_ms=900 uses non-zero timestamp & advances frame
    state.tick_gifs(900, &mut engine.textures);
    let players = state.active_gif_players();
    assert!(!players.is_empty());
    let tile_node = scene
        .nodes
        .iter()
        .find(|(_, n)| n.visible && matches!(n.kind, NodeKind::Custom(_)))
        .map(|(id, _)| id)
        .unwrap();
    let tile_rect = scene.nodes.get(tile_node).unwrap().window_rect;
    scene.dispatch_pointer_move(tile_rect.x + tile_rect.width * 0.5, tile_rect.y + tile_rect.height * 0.5);
    // The GIF itself loads and decodes in the background; under a busy test run it can lag the results.
    for _ in 0..100 {
        if players[0].is_timer_active() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        state.tick_gifs(900, &mut engine.textures);
    }
    assert!(players[0].is_timer_active());

    // Trigger 401 -> ask_key becomes visible; typing in search_inp while ask_key==true does NOT show "Searching…"
    // and focusing key_inp keeps focus even across further typing/ticks.
    reject_key.store(true, Ordering::SeqCst);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 1400);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(15));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 1450);
        if social.settings.lock().unwrap().gif_search_key.is_none() {
            break;
        }
    }
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let mut inputs_after_401 = Vec::new();
    collect_text_inputs(&scene, state.controller().unwrap().overlay_host, &mut inputs_after_401);
    let key_inp = inputs_after_401
        .iter()
        .find(|(_, ph)| ph == "GIPHY API key")
        .unwrap()
        .0;
    scene.set_focus(Some(key_inp));
    scene.dispatch_text_input("my-new-key");
    state.sync_scene(&mut scene, Some(&mut engine.textures), 1500);
    state.on_tick(2500);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 2500);
    assert_eq!(scene.focused_node, Some(key_inp));
    assert!(find_text_node(&scene, state.controller().unwrap().overlay_host, "Searching…").is_none());
}

#[test]
fn build_with_social_retires_prior_avatar_and_gif_textures_and_hover_feedback() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = TempDir::new().unwrap();
    let mut alice = make_friend("Alice", "k_alice", Some("Online"), None);
    alice.picture = Some(tiny_png_base64());
    let (_ev_loop, social) =
        build_social_ctx(&dir, Some(rt.handle().clone()), vec![alice.clone()]);
    let gif_url = "https://media.giphy.com/media/leak1/giphy.gif";
    std::fs::create_dir_all(social.gif_cache.folder()).unwrap();
    std::fs::write(social.gif_cache.file_for(gif_url), two_frame_gif_bytes()).unwrap();
    {
        let mut chats = social.chats.lock().unwrap();
        chats.add(
            &alice.key,
            make_msg("g1", false, gif_url, 1_700_000_000, ChatState::Received, Some(gif_url)),
            false,
        );
    }

    let mut state = ChatUiState::default();
    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));

    // 1. First build -> uploads Alice's avatar texture & GIF frame 0
    state.build_with_social(Arc::clone(&social), &mut scene, root, &theme, None);
    state.set_hub_active(true, 100);
    for step in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        state.sync_scene(&mut scene, Some(&mut engine.textures), 100 + step);
        state.tick_gifs(100 + step, &mut engine.textures);
        if state
            .active_gif_players()
            .iter()
            .any(|p| p.uploaded_frame_count() > 0)
        {
            break;
        }
    }
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let p1 = state
        .active_gif_players()
        .into_iter()
        .find(|p| p.uploaded_frame_count() > 0)
        .expect("expected first controller GIF player to upload frame 0");

    let header_avatar = state.controller().unwrap().header_avatar;
    fn find_visible_image_tex(scene: &Scene, id: NodeId) -> Option<holm_ui::TextureId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if let NodeKind::Image(ref img) = n.kind {
            return Some(img.texture);
        }
        for &c in &n.children {
            if let Some(t) = find_visible_image_tex(scene, c) {
                return Some(t);
            }
        }
        None
    }
    let tex1 = find_visible_image_tex(&scene, header_avatar).unwrap();
    assert!(engine.textures.get(tex1).is_some());

    // Also verify hover feedback on add_friend_btn, wave_btn, gif_btn, and context menu item
    let add_btn = state.controller().unwrap().add_friend_btn;
    let wave_btn = state.controller().unwrap().wave_btn;
    let gif_btn = state.controller().unwrap().gif_btn;
    let add_rect = scene.nodes.get(add_btn).unwrap().window_rect;
    scene.dispatch_pointer_move(add_rect.x + add_rect.width * 0.5, add_rect.y + add_rect.height * 0.5);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 140);
    let hovered_bg = match &scene.nodes.get(add_btn).unwrap().kind {
        NodeKind::Container { bg, .. } => bg.clone(),
        _ => None,
    };
    assert_eq!(hovered_bg, Some(theme.selected.clone()));

    let wave_rect = scene.nodes.get(wave_btn).unwrap().window_rect;
    scene.dispatch_pointer_move(wave_rect.x + wave_rect.width * 0.5, wave_rect.y + wave_rect.height * 0.5);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 150);
    let add_restored_bg = match &scene.nodes.get(add_btn).unwrap().kind {
        NodeKind::Container { bg, .. } => bg.clone(),
        _ => None,
    };
    assert_eq!(add_restored_bg, Some(theme.card.clone()));
    let wave_hovered_bg = match &scene.nodes.get(wave_btn).unwrap().kind {
        NodeKind::Container { bg, .. } => bg.clone(),
        _ => None,
    };
    assert_eq!(wave_hovered_bg, Some(holm_ui::Brush::Solid(theme.card_strong)));

    let gif_rect = scene.nodes.get(gif_btn).unwrap().window_rect;
    scene.dispatch_pointer_move(gif_rect.x + gif_rect.width * 0.5, gif_rect.y + gif_rect.height * 0.5);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 160);
    let gif_hovered_bg = match &scene.nodes.get(gif_btn).unwrap().kind {
        NodeKind::Container { bg, .. } => bg.clone(),
        _ => None,
    };
    assert_eq!(gif_hovered_bg, Some(holm_ui::Brush::Solid(theme.card_strong)));

    // Context menu item hover feedback
    let bob_row_txt = find_text_node(&scene, state.controller().unwrap().list_container, "Alice").unwrap();
    click_node_at(&mut scene, bob_row_txt, PointerButton::Right);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 170);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let rem_txt = find_text_node(&scene, state.controller().unwrap().overlay_host, "Remove friend…").unwrap();
    let rem_item = scene.nodes.get(rem_txt).unwrap().parent.unwrap();
    let rem_rect = scene.nodes.get(rem_item).unwrap().window_rect;
    scene.dispatch_pointer_move(rem_rect.x + rem_rect.width * 0.5, rem_rect.y + rem_rect.height * 0.5);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 180);
    let rem_hovered_bg = match &scene.nodes.get(rem_item).unwrap().kind {
        NodeKind::Container { bg, .. } => bg.clone(),
        _ => None,
    };
    assert_eq!(rem_hovered_bg, Some(holm_ui::Brush::Solid(theme.hover)));

    // 2. Rebuild Chat page inside same ChatUiState (simulating Hub page navigation)
    let children = scene.nodes.get(root).unwrap().children.clone();
    for ch in children {
        scene.remove_node(ch);
    }
    state.build_with_social(Arc::clone(&social), &mut scene, root, &theme, None);
    // Before sync_scene/tick_gifs drains retired_players, active_gif_players() includes p1
    assert!(state.active_gif_players().len() >= 2);
    state.sync_scene(&mut scene, Some(&mut engine.textures), 200);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Prior controller's avatar texture tex1 and GIF player p1 textures must have been released!
    assert!(
        engine.textures.get(tex1).is_none(),
        "prior controller's avatar texture {tex1:?} leaked after rebuild"
    );
    assert_eq!(p1.uploaded_frame_count(), 0);

    let tex2 = find_visible_image_tex(&scene, state.controller().unwrap().header_avatar).unwrap();
    assert_ne!(tex1, tex2);
    assert!(engine.textures.get(tex2).is_some());

    // 3. Rebuild once more then close Hub immediately -> tex2 also retired & removed on next sync_scene/tick_gifs
    let children2 = scene.nodes.get(root).unwrap().children.clone();
    for ch in children2 {
        scene.remove_node(ch);
    }
    state.build_with_social(Arc::clone(&social), &mut scene, root, &theme, None);
    state.on_hub_closed();
    state.tick_gifs(300, &mut engine.textures);
    assert!(engine.textures.get(tex2).is_none());
}

#[test]
fn emoji_picker_scrolls_all_64_emojis_and_customize_clamps_within_bottom_edge() {
    let dir = TempDir::new().unwrap();
    let bob = make_friend("Bob", "k_bob", None, None);
    let (_ev_loop, social) = build_social_ctx(&dir, None, vec![bob.clone()]);
    {
        let mut chats = social.chats.lock().unwrap();
        let base = 1_700_000_000_i64;
        for i in 0..24 {
            chats.add(
                &bob.key,
                make_msg(
                    &format!("m{i}"),
                    i % 2 == 0,
                    &format!("Earlier message #{i}"),
                    base + i * 30,
                    ChatState::Sent,
                    None,
                ),
                false,
            );
        }
        chats.add(
            &bob.key,
            make_msg(
                "m_bottom",
                false,
                "Bottom message",
                base + 24 * 30,
                ChatState::Received,
                None,
            ),
            false,
        );
    }

    let mut engine = UiEngine::new_headless(RenderBackend::ForceCpu);
    let mut scene = Scene::new();
    let root = scene.root;
    scene.set_style(
        root,
        Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(740.0),
                height: length(620.0),
            },
            ..Default::default()
        },
    );
    let theme = HubTheme::from_design(Designs::find(Some("classic"), &[]));
    let mut ctrl = ChatPageController::build(
        Arc::clone(&social),
        &mut scene,
        root,
        &theme,
        Some(bob.clone()),
        None,
    );
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 100);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // Open EmojiPicker from the bottom message near the bottom of the 740x620 chat pane.
    let bottom_txt = find_text_node(&scene, ctrl.messages_container, "Bottom message").unwrap();
    let bottom_bubble = scene.nodes.get(bottom_txt).unwrap().parent.unwrap();
    click_node_at(&mut scene, bottom_bubble, PointerButton::Right);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 110);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    let react_txt = find_text_node(&scene, ctrl.overlay_host, "React…").unwrap();
    click_parent_of(&mut scene, react_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 120);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    fn find_icon(scene: &Scene, id: NodeId, cp: char) -> Option<NodeId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if matches!(n.kind, NodeKind::Icon { codepoint, .. } if codepoint == cp) {
            return Some(id);
        }
        n.children.iter().find_map(|&c| find_icon(scene, c, cp))
    }
    let plus_ic = find_icon(&scene, ctrl.overlay_host, '\u{E710}').unwrap();
    click_parent_of(&mut scene, plus_ic, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 130);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "emoji_picker");

    // 1. Toggle "Customize reactions" near the bottom of the 740x620 pane and assert card stays inside pane bounds.
    let cust_txt = find_text_node(&scene, ctrl.overlay_host, "Customize reactions").unwrap();
    click_parent_of(&mut scene, cust_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 140);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert!(find_text_node(&scene, ctrl.overlay_host, "Tap a reaction to change it").is_some());

    let pane_rect = scene.nodes.get(ctrl.root).unwrap().window_rect;
    let card_id = scene.nodes.get(ctrl.overlay_host).unwrap().children[0];
    let card_rect = scene.nodes.get(card_id).unwrap().window_rect;
    assert!(
        card_rect.x >= pane_rect.x
            && card_rect.y >= pane_rect.y
            && card_rect.x + card_rect.width <= pane_rect.x + pane_rect.width
            && card_rect.y + card_rect.height <= pane_rect.y + pane_rect.height,
        "EmojiPicker(customizing) overflowed pane: card={card_rect:?} pane={pane_rect:?}"
    );

    // Return to reaction picking mode ("Done")
    let done_txt = find_text_node(&scene, ctrl.overlay_host, "Done").unwrap();
    click_parent_of(&mut scene, done_txt, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 150);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    // 2. Verify EmojiPicker's ScrollView has content_height > 220.0, scrolls down via dispatch_wheel,
    //    and clicking the 64th emoji (ChatReaction::PICKER[63]) applies that reaction.
    fn find_scroll_view(scene: &Scene, id: NodeId) -> Option<NodeId> {
        let n = scene.nodes.get(id)?;
        if !n.visible {
            return None;
        }
        if matches!(n.kind, NodeKind::ScrollView(_)) {
            return Some(id);
        }
        n.children.iter().find_map(|&c| find_scroll_view(scene, c))
    }
    let scroll_id = find_scroll_view(&scene, ctrl.overlay_host).unwrap();
    let (scroll_rect, content_height) = match scene.nodes.get(scroll_id).unwrap().kind {
        NodeKind::ScrollView(sv) => (scene.nodes.get(scroll_id).unwrap().window_rect, sv.content_height),
        _ => unreachable!(),
    };
    assert!(
        content_height > 220.0,
        "EmojiPicker ScrollView content_height must exceed 220.0 (got {content_height})"
    );

    let scrolled = scene.dispatch_wheel(
        scroll_rect.x + scroll_rect.width * 0.5,
        scroll_rect.y + scroll_rect.height * 0.5,
        0.0,
        200.0,
    );
    assert!(scrolled, "dispatch_wheel should scroll EmojiPicker down");
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);

    let offset_after_wheel = match scene.nodes.get(scroll_id).unwrap().kind {
        NodeKind::ScrollView(sv) => sv.offset_y,
        _ => unreachable!(),
    };
    assert!(
        offset_after_wheel > 0.0,
        "EmojiPicker ScrollView offset_y should increase after wheel down"
    );

    let last_emoji = ChatReaction::PICKER[63];
    let last_txt = find_text_node(&scene, ctrl.overlay_host, last_emoji).unwrap();
    let last_btn = scene.nodes.get(last_txt).unwrap().parent.unwrap();
    let last_btn_rect = scene.nodes.get(last_btn).unwrap().window_rect;
    assert!(
        last_btn_rect.y >= scroll_rect.y
            && last_btn_rect.y + last_btn_rect.height <= scroll_rect.y + scroll_rect.height + 0.5,
        "64th emoji button {last_btn_rect:?} should be visible inside scroll viewport {scroll_rect:?}"
    );
    assert_eq!(
        scene.hit_test(
            last_btn_rect.x + last_btn_rect.width * 0.5,
            last_btn_rect.y + last_btn_rect.height * 0.5
        ),
        Some(last_btn),
        "hit_test on 64th emoji should target the button, not the scrim"
    );

    click_node_at(&mut scene, last_btn, PointerButton::Left);
    ctrl.sync_scene(&mut scene, Some(&mut engine.textures), 160);
    layout_and_paint(&mut engine, &mut scene, 740.0, 620.0);
    assert_eq!(ctrl.overlay_kind(), "none");
    assert_eq!(
        social
            .chats
            .lock()
            .unwrap()
            .find(&bob.key, "m_bottom")
            .unwrap()
            .my_reaction
            .as_deref(),
        Some(last_emoji)
    );
}
