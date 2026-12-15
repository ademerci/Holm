//! Integration tests for M5b-2:
//! - `AccountPageController` (4 states, 10-char password masking, 5-bullet privacy + Read all,
//!   Not now first-start offer, CloseCross `account_hidden`, `Glass && IsDark` card exception,
//!   signed-in dialogs, `sign_out`, `choose_identity`, `release_runtime`)
//! - `ProfilePageController` (`AVATAR_COLORS`, toggle-off to `None` + `avatar_color` hash,
//!   `FriendProfile::clean_text` limits, crop + JPEG encode `<= 1500` B passing `FriendProfile::is_picture`,
//!   GIF frame-0 support, corrupt-image error display, `sync_avatar_texture`, `PROFILE_PICTURE`)
//! - `ActivityPageController` (`YouCard` 3 states, `EmptyWithAdd`, `Active now` / `Online` / `Offline`
//!   grouping & trophy pill & activity strip, `1 min` tick & `3 min` ping, `Wave` cooldown +
//!   `AchievementBook::WAVES`, `Remove` friend)
//! - `AddFriendPageController` (`HOLM-` invite card + QR matrix + `3 s` copy feedback, auto-uppercase
//!   `>= 10` char input + Enter submit + `!beam` guard, `AddBackOffers` / `Incoming` / `Pending` rows,
//!   legacy `WNF1.` long code copy)
//! - `AchievementsPageController` (summary counts + sort order + unlocked vs locked styling)
//! - `NetworkPageController` (`Outage` + `VpnNames` + `NetworkDetails` probing/parsing +
//!   `subscribe_changed` `1.0 s` settle debounce + `detach()` cleanup)
//! - Contrast & dual-layout parity (`Classic`, `Instrument`, `Light`, `Dark Glass`).

use std::ffi::OsString;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::account::AccountFile;
use holm_core::design::Designs;
use holm_core::diag::Diag;
use holm_core::settings::{AppSettings, Friend, OwnInvite, PendingFriendRequest};
use holm_core::sharing::{
    FriendActivity, FriendIdentity, FriendNote, FriendNoteKind, FriendNotes, FriendProfile,
    IdentitySeal,
};
use holm_core::system::network_info::NetworkDetails;
use holm_core::system::speed_test::NetworkLink;
use holm_core::system::vpn_names::{NetAdapter, NetworkInterfaceType};
use holm_core::tools::achievements::AchievementBook;
use holm_platform::{
    ConnectivityPlatform, EventHub, NetworkLinkInfo, PlatformServices, Subscription, UiDispatcher,
};
use holm_ui::{
    Brush, Color32, HubTheme, Look, NodeId, NodeKind, PointerButton, PointerEvent, Scene,
    TextureStore,
};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use jiff::Timestamp;
use tempfile::TempDir;

use holm_app::social::SocialContext;
use holm_app::social::hub_pages::{self, MIN_PASSWORD, PRIVACY};
use holm_app::social::system::PlatformIdentitySeal;
use holm_app::state::{AppContext, NoAccountHooks, SocialCommand};
use holm_app::windows::settings::social_shell::{
    AVATAR_COLORS, NetworkPageController, ProfilePageController, avatar_color,
    compose_connection_rows, encode_profile_picture, parse_linux_resolv_conf,
    parse_linux_route_gateways, parse_mac_colon_hex,
};

struct NoopDispatcher;
impl UiDispatcher for NoopDispatcher {
    fn check_access(&self) -> bool {
        true
    }
    fn post(&self, _task: Box<dyn FnOnce() + Send>) {}
    fn invoke(&self, task: Box<dyn FnOnce() + Send>) {
        task();
    }
}

struct EnvReadOnlyGuard {
    prev_data: Option<OsString>,
    prev_xdg: Option<OsString>,
    prev_ro: bool,
    has_dir_env: bool,
    _lock: MutexGuard<'static, ()>,
}

impl EnvReadOnlyGuard {
    fn read_only() -> Self {
        let lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev_ro = AppSettings::is_read_only();
        AppSettings::set_read_only(true);
        Self {
            prev_data: None,
            prev_xdg: None,
            prev_ro,
            has_dir_env: false,
            _lock: lock,
        }
    }

    fn with_temp_dir(read_only: bool) -> (TempDir, Self) {
        let lock = Diag::test_env_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = TempDir::new().unwrap();
        let prev_data = std::env::var_os("HOLM_DATA");
        let prev_xdg = std::env::var_os("XDG_RUNTIME_DIR");
        let prev_ro = AppSettings::is_read_only();
        AppSettings::set_read_only(read_only);

        let xdg_dir = dir.path().join("xdg_runtime");
        std::fs::create_dir_all(&xdg_dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&xdg_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        }

        unsafe {
            std::env::set_var("HOLM_DATA", dir.path());
            std::env::set_var("XDG_RUNTIME_DIR", &xdg_dir);
        }
        let guard = Self {
            prev_data,
            prev_xdg,
            prev_ro,
            has_dir_env: true,
            _lock: lock,
        };
        (dir, guard)
    }
}

impl Drop for EnvReadOnlyGuard {
    fn drop(&mut self) {
        AppSettings::set_read_only(self.prev_ro);
        if self.has_dir_env {
            unsafe {
                match self.prev_data.take() {
                    Some(v) => std::env::set_var("HOLM_DATA", v),
                    None => std::env::remove_var("HOLM_DATA"),
                }
                match self.prev_xdg.take() {
                    Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
                    None => std::env::remove_var("XDG_RUNTIME_DIR"),
                }
            }
        }
    }
}

fn make_ctx(dir: &TempDir, settings: AppSettings, selftest_mode: bool) -> Arc<SocialContext> {
    holm_core::ensure_rustls_provider();
    let platform = PlatformServices::none_in(dir.path());
    let dispatcher: Arc<dyn UiDispatcher> = Arc::new(NoopDispatcher);
    let mut app_ctx = AppContext::new(platform, dispatcher);
    app_ctx.settings = settings;
    app_ctx.selftest_mode = selftest_mode;
    app_ctx.runtime_handle = tokio::runtime::Handle::try_current().ok();
    SocialContext::new_in_folder(&app_ctx, Some(dir.path().to_path_buf()))
}

fn find_text_node(scene: &Scene, id: NodeId, exact: &str) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Text(ref td) = node.kind
        && td.text == exact
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_text_node(scene, ch, exact) {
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

fn collect_text_nodes(scene: &Scene, id: NodeId, out: &mut Vec<(NodeId, String, Color32)>) {
    let Some(node) = scene.nodes.get(id) else {
        return;
    };
    if !node.visible {
        return;
    }
    if let NodeKind::Text(ref td) = node.kind {
        out.push((id, td.text.clone(), td.style.color));
    }
    for &ch in &node.children {
        collect_text_nodes(scene, ch, out);
    }
}

fn find_icon_node(scene: &Scene, id: NodeId, codepoint: char) -> Option<NodeId> {
    let node = scene.nodes.get(id)?;
    if !node.visible {
        return None;
    }
    if let NodeKind::Icon {
        codepoint: cp, ..
    } = node.kind
        && cp == codepoint
    {
        return Some(id);
    }
    for &ch in &node.children {
        if let Some(found) = find_icon_node(scene, ch, codepoint) {
            return Some(found);
        }
    }
    None
}

fn collect_inputs(scene: &Scene, id: NodeId, out: &mut Vec<NodeId>) {
    let Some(node) = scene.nodes.get(id) else {
        return;
    };
    if !node.visible {
        return;
    }
    if matches!(node.kind, NodeKind::TextInput(_)) {
        out.push(id);
    }
    for &ch in &node.children {
        collect_inputs(scene, ch, out);
    }
}

fn trigger_click(scene: &mut Scene, node_id: NodeId) {
    let mut cur = Some(node_id);
    while let Some(id) = cur {
        let handler = scene
            .nodes
            .get(id)
            .and_then(|n| n.handlers.on_click.clone());
        if let Some(cb) = handler {
            let mut ev = PointerEvent::new(0.0, 0.0);
            ev.button = Some(PointerButton::Left);
            cb(id, &mut ev);
            if ev.handled {
                return;
            }
        }
        cur = scene.nodes.get(id).and_then(|n| n.parent);
    }
    panic!("no on_click handler found from node {node_id:?}");
}

fn type_into_input(scene: &mut Scene, input_id: NodeId, text: &str) {
    scene.set_focus(Some(input_id));
    let _ = scene.dispatch_text_input(text);
}

fn make_png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 255) / width.max(1)) as u8;
            let g = ((y * 255) / height.max(1)) as u8;
            let b = (((x ^ y) * 13) % 255) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

fn make_static_gif_bytes() -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 2, 0, 2, 0, 0x80, 0, 0, 0xFF, 0x40, 0x20, 0x20, 0x80,
        0xFF, 0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0x44, 0x01, 0, 0x3B,
    ]
}

fn make_friend(name: &str, status: Option<&str>, color: Option<&str>) -> (FriendIdentity, Friend) {
    let id = FriendIdentity::create(name, None).unwrap();
    let card = Friend {
        name: name.to_string(),
        topic: id.topic.clone(),
        key: id.public_key.clone(),
        server: Some(id.server.clone()),
        status: status.map(str::to_string),
        color: color.map(str::to_string),
        ..Default::default()
    };
    (id, card)
}

// ---------------------------------------------------------------------------
// 1. AccountPageController: 4 States, Validation, Privacy, Glass Card & Dialogs
// ---------------------------------------------------------------------------

#[test]
fn account_page_unavailable_validation_privacy_hidden_offer_and_glass_card() {
    let (dir, _env) = EnvReadOnlyGuard::with_temp_dir(true);

    // 1. Unavailable (`selftest_mode = true` -> `ctx.account = None`)
    let ctx_unavail = make_ctx(&dir, AppSettings::default(), true);
    assert!(ctx_unavail.account.is_none());
    let mut scene = Scene::new();
    let root = scene.root;
    hub_pages::build_account_page(&ctx_unavail, &mut scene, root);
    assert!(find_text_node(&scene, root, "The Holm account isn't part of this build.").is_some());
    hub_pages::on_hub_closed(&ctx_unavail);

    // 2. Signed-out form (`selftest_mode = false`, `AppSettings::is_read_only = true` -> AccountService created offline)
    // Note: `SocialContext::new_in_folder` sets `account = None` when `AppSettings::is_read_only()` is true,
    // so temporarily allow writable settings for the `TempDir` instance (data stays strictly inside `dir`).
    AppSettings::set_read_only(false);
    let ctx = make_ctx(&dir, AppSettings::default(), false);
    assert!(ctx.account.is_some(), "live TempDir context must create AccountService");

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    hub_pages::build_account_page_with_theme(&ctx, &mut scene, root, &theme);

    assert!(find_text_node(&scene, root, "Your Holm, on every computer").is_some());
    assert!(find_icon_node(&scene, root, '\u{E711}').is_some());

    // Password & repeat inputs must use '•' masking
    let mut inputs = Vec::new();
    collect_inputs(&scene, root, &mut inputs);
    assert_eq!(inputs.len(), 3, "email, password, repeat fields");
    for (idx, &inp) in inputs.iter().enumerate() {
        let NodeKind::TextInput(ref ti) = scene.nodes.get(inp).unwrap().kind else {
            panic!("expected TextInput");
        };
        if idx == 0 {
            assert_eq!(ti.password_char, None);
        } else {
            assert_eq!(ti.password_char, Some('•'));
        }
    }

    // Validation messages
    let create_btn = find_text_node(&scene, root, "Create account").unwrap();
    trigger_click(&mut scene, create_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 100);
    assert!(find_text_node(&scene, root, "Type your email address.").is_some());

    type_into_input(&mut scene, inputs[0], "user@example.com");
    type_into_input(&mut scene, inputs[1], "short");
    hub_pages::drain_and_step(&ctx, &mut scene, 110);
    trigger_click(&mut scene, create_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 120);
    assert!(
        find_text_node(
            &scene,
            root,
            &format!("The password needs at least {MIN_PASSWORD} characters.")
        )
        .is_some()
    );

    type_into_input(&mut scene, inputs[1], "12345"); // now "short12345" (10 chars)
    type_into_input(&mut scene, inputs[2], "different123");
    hub_pages::drain_and_step(&ctx, &mut scene, 130);
    trigger_click(&mut scene, create_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 140);
    assert!(find_text_node(&scene, root, "The two passwords aren't the same.").is_some());

    // Fix repeat password, check agreement missing
    {
        let rt = hub_pages::runtime_for(&ctx);
        let mut g = rt.lock().unwrap();
        g.account.as_mut().unwrap().repeat_draft = "short12345".to_string();
    }
    trigger_click(&mut scene, create_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 150);
    assert!(
        find_text_node(
            &scene,
            root,
            "Tick the box once you've read what the account keeps."
        )
        .is_some()
    );

    // Privacy summary 5 bullets + Read all / Show less toggle
    assert!(find_text_containing(&scene, root, "Stored in Zürich").is_some());
    assert!(find_text_node(&scene, root, PRIVACY).is_none());
    let read_all_btn = find_text_node(&scene, root, "Read all").unwrap();
    trigger_click(&mut scene, read_all_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 160);
    assert!(find_text_node(&scene, root, PRIVACY).is_some());
    let show_less_btn = find_text_node(&scene, root, "Show less").unwrap();
    trigger_click(&mut scene, show_less_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 170);
    assert!(find_text_node(&scene, root, PRIVACY).is_none());

    // CloseCross hover updates background (raised -> edge -> raised) and click hides card
    let cross = find_icon_node(&scene, root, '\u{E711}').unwrap();
    let cross_box = scene.nodes.get(cross).unwrap().parent.unwrap();
    if let Some(cb) = scene.nodes.get(cross_box).and_then(|n| n.handlers.on_pointer_enter.clone()) {
        cb(cross_box);
    }
    hub_pages::drain_and_step(&ctx, &mut scene, 175);
    if let NodeKind::Container { ref bg, .. } = scene.nodes.get(cross_box).unwrap().kind {
        assert_eq!(*bg, Some(Brush::Solid(theme.edge)));
    }
    if let Some(cb) = scene.nodes.get(cross_box).and_then(|n| n.handlers.on_pointer_exit.clone()) {
        cb(cross_box);
    }
    hub_pages::drain_and_step(&ctx, &mut scene, 176);
    if let NodeKind::Container { ref bg, .. } = scene.nodes.get(cross_box).unwrap().kind {
        assert_eq!(*bg, Some(Brush::Solid(theme.raised)));
    }
    trigger_click(&mut scene, cross);
    hub_pages::drain_and_step(&ctx, &mut scene, 180);
    assert!(ctx.settings.lock().unwrap().account_hidden);
    assert!(
        find_text_node(
            &scene,
            root,
            "Holm account: keep your settings and friends on every computer."
        )
        .is_some()
    );
    let show_btn = find_text_node(&scene, root, "Sign in…").unwrap();
    trigger_click(&mut scene, show_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 190);
    assert!(!ctx.settings.lock().unwrap().account_hidden);
    assert!(find_text_node(&scene, root, "Your Holm, on every computer").is_some());

    // First-start offer shows "Not now" even when `account_hidden == true`
    ctx.settings.lock().unwrap().account_hidden = true;
    hub_pages::open_offer_account(&ctx);
    let cmds = ctx.drain_commands();
    assert!(cmds.contains(&SocialCommand::OpenHubPage("profile".to_string())));
    let mut offer_scene = Scene::new();
    let offer_root = offer_scene.root;
    hub_pages::build_account_page_with_theme(&ctx, &mut offer_scene, offer_root, &theme);
    let not_now_btn = find_text_node(&offer_scene, offer_root, "Not now")
        .expect("first-start offer must include Not now button");
    trigger_click(&mut offer_scene, not_now_btn);
    hub_pages::drain_and_step(&ctx, &mut offer_scene, 200);
    assert!(ctx.settings.lock().unwrap().account_hidden);

    // Glass && IsDark card background exception uses theme.raised
    let glass_design = Designs::find(Some("frosted"), &[]);
    assert!(glass_design.glass && glass_design.is_dark());
    let glass_theme = HubTheme::from_design(glass_design);
    assert_eq!(
        hub_pages::account_card_bg(&glass_theme),
        Brush::Solid(glass_theme.raised)
    );
    let mut glass_scene = Scene::new();
    let g_root = glass_scene.root;
    hub_pages::build_account_page_with_theme(&ctx, &mut glass_scene, g_root, &glass_theme);
    let host_id = glass_scene.nodes.get(g_root).unwrap().children[0];
    let first_card_id = glass_scene.nodes.get(host_id).unwrap().children[0];
    if let NodeKind::Container { bg: Some(bg), .. } = &glass_scene.nodes.get(first_card_id).unwrap().kind {
        assert_eq!(*bg, Brush::Solid(glass_theme.raised));
    } else {
        panic!("expected card container");
    }

    hub_pages::on_hub_closed(&ctx);
}

#[test]
fn account_page_signed_in_state_dialogs_and_sign_out() {
    let (dir, _env) = EnvReadOnlyGuard::with_temp_dir(false);

    // Seed an encrypted account.json in `dir` using PlatformIdentitySeal
    let platform = PlatformServices::none_in(dir.path());
    let seal = PlatformIdentitySeal::new(Arc::clone(&platform.identity));
    let entropy = b"Holm account";
    let rt_sealed = STANDARD.encode(seal.protect(b"refresh-tok", entropy).unwrap());
    let dk_sealed = STANDARD.encode(seal.protect(&[0x42u8; 32], entropy).unwrap());
    let acc_file = AccountFile {
        email: Some("alex@holm.example".to_string()),
        uid: Some("uid-123".to_string()),
        refresh_token: Some(rt_sealed),
        data_key: Some(dk_sealed),
        last_sync: Some(1_760_000_000),
        state: Default::default(),
    };
    std::fs::write(
        dir.path().join("account.json"),
        serde_json::to_string(&acc_file).unwrap(),
    )
    .unwrap();

    let ctx = make_ctx(&dir, AppSettings::default(), false);
    assert!(ctx.account.as_ref().is_some_and(|a| a.signed_in()));

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    hub_pages::build_account_page_with_theme(&ctx, &mut scene, root, &theme);

    assert!(find_text_node(&scene, root, "alex@holm.example").is_some());
    assert!(find_text_containing(&scene, root, "Synced ").is_some());
    assert!(find_text_node(&scene, root, "Sync now").is_some());
    let sign_out_btn = find_text_node(&scene, root, "Sign out").unwrap();
    let delete_btn = find_text_node(&scene, root, "Delete account…").unwrap();

    // Delete button text must be theme.red
    if let NodeKind::Text(ref td) = scene.nodes.get(delete_btn).unwrap().kind {
        assert_eq!(td.style.color, theme.red);
    }

    trigger_click(&mut scene, sign_out_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 100);
    let cmds = ctx.drain_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        SocialCommand::ShowHubDialog(req) if req.kind_tag == "SignOut"
    )));

    trigger_click(&mut scene, delete_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 110);
    let cmds2 = ctx.drain_commands();
    assert!(cmds2.iter().any(|c| matches!(
        c,
        SocialCommand::ShowHubDialog(req) if req.kind_tag == "DeleteAccount"
    )));

    // Sign out clears signed-in state and renders signed-out form
    hub_pages::sign_out(&ctx);
    assert!(!ctx.account.as_ref().unwrap().signed_in());
    hub_pages::build_account_page_with_theme(&ctx, &mut scene, root, &theme);
    assert!(find_text_node(&scene, root, "Your Holm, on every computer").is_some());

    hub_pages::on_hub_closed(&ctx);
}

// ---------------------------------------------------------------------------
// 2. ProfilePageController: Picture Encode <= 1500B, Colors & Achievements
// ---------------------------------------------------------------------------

#[test]
fn profile_page_picture_crop_encode_texture_swatch_toggle_and_achievement() {
    let _ro = EnvReadOnlyGuard::read_only();
    assert_eq!(
        AVATAR_COLORS,
        &[
            0xFFFF_7A59,
            0xFF34_C759,
            0xFF5E_5CE6,
            0xFFFF_2D55,
            0xFF32_ADE6,
            0xFFFF_9F0A,
        ]
    );
    // UTF-16 hash parity check for name color determinism
    let c_alice = avatar_color("Alice");
    assert!(AVATAR_COLORS.contains(&c_alice));
    assert_eq!(c_alice, avatar_color("Alice"));

    // Non-square 220x110 PNG encodes to JPEG <= 1500B passing FriendProfile::is_picture
    let big_png = make_png_bytes(220, 110);
    let jpeg = encode_profile_picture(&big_png).expect("valid PNG must encode");
    assert!(jpeg.len() <= FriendProfile::MAX_PICTURE_BYTES);
    assert!(FriendProfile::is_picture(Some(&jpeg)));

    // Static GIF frame 0 also decodes & encodes cleanly
    let gif_bytes = make_static_gif_bytes();
    let gif_jpeg = encode_profile_picture(&gif_bytes).expect("static GIF must encode");
    assert!(FriendProfile::is_picture(Some(&gif_jpeg)));

    // Corrupt input fails with exact C# message
    assert_eq!(
        encode_profile_picture(b"not an image").unwrap_err(),
        "Holm can't read this picture. Try a JPEG or PNG."
    );

    let mut settings = AppSettings {
        profile_name: Some("Alice".to_string()),
        profile_color: Some("#FF7A59".to_string()),
        ..Default::default()
    };
    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&settings);
    let mut acc = NoAccountHooks;
    let mut prof = ProfilePageController::build(&mut scene, root, &theme, &settings, &mut acc);

    // Verify Name is TextInput[0] and Status is TextInput[1]
    let mut inputs = Vec::new();
    collect_inputs(&scene, root, &mut inputs);
    assert_eq!(inputs.len(), 2);
    if let NodeKind::TextInput(ref ti) = scene.nodes.get(inputs[0]).unwrap().kind {
        assert_eq!(ti.text, "Alice");
        assert_eq!(ti.max_length, Some(FriendProfile::MAX_NAME));
    }
    if let NodeKind::TextInput(ref ti) = scene.nodes.get(inputs[1]).unwrap().kind {
        assert_eq!(ti.max_length, Some(FriendProfile::MAX_STATUS * 2));
    }

    // "Choose picture…" button triggers request flag
    let choose_btn = find_text_node(&scene, root, "Choose picture…").unwrap();
    trigger_click(&mut scene, choose_btn);
    let _ = prof.drain_events(&mut scene, &theme);
    assert!(prof.take_choose_picture_requested());
    assert!(!prof.take_choose_picture_requested());

    // Invalid picture shows inline red error
    assert!(prof.set_picture_from_bytes(&mut scene, b"bad").is_err());
    assert_eq!(
        prof.problem_text(),
        Some("Holm can't read this picture. Try a JPEG or PNG.")
    );
    assert!(
        find_text_node(
            &scene,
            root,
            "Holm can't read this picture. Try a JPEG or PNG."
        )
        .is_some()
    );

    // Valid picture from disk file clears error, populates TextureStore, and unlocks PROFILE_PICTURE
    let tmp = TempDir::new().unwrap();
    let pic_path = tmp.path().join("avatar.png");
    std::fs::write(&pic_path, &big_png).unwrap();
    prof.set_picture_from_path(&mut scene, &pic_path).unwrap();
    assert!(prof.problem_text().is_none());
    assert!(prof.has_changes());

    let mut textures = TextureStore::new();
    assert!(prof.sync_avatar_texture(&mut scene, &mut textures));
    assert_eq!(textures.iter().count(), 1);

    // Clicking active swatch toggles color to None (name-hash fallback)
    let color_node = {
        // First swatch inside swatches_node corresponds to #FF7A59
        let mut found = None;
        for (nid, node) in scene.nodes.iter() {
            if let NodeKind::Container {
                bg: Some(Brush::Solid(Color32(0xFFFF_7A59))),
                radii,
                ..
            } = node.kind
                && (radii[0] - 11.0).abs() < 0.1
            {
                found = Some(nid);
                break;
            }
        }
        found.unwrap()
    };
    trigger_click(&mut scene, color_node);
    let (changed, _) = prof.drain_events(&mut scene, &theme);
    assert!(changed);
    assert_eq!(prof.draft_color, None);
    assert_eq!(prof.effective_avatar_color(), avatar_color("Alice"));

    // Apply writes clean settings & unlocks AchievementBook::PROFILE_PICTURE
    prof.apply_to(&mut settings);
    assert_eq!(settings.profile_color, None);
    assert!(settings.profile_picture.is_some());
    assert!(!prof.has_changes());

    let mut book = AchievementBook::new(None);
    assert!(ProfilePageController::award_profile_picture_achievement(
        &settings,
        &mut book
    ));
    assert_eq!(book.value(AchievementBook::PROFILE_PICTURE), 1);
    let pic_ach = AchievementBook::ALL
        .iter()
        .find(|a| a.counter == AchievementBook::PROFILE_PICTURE)
        .unwrap();
    assert!(book.is_unlocked(pic_ach));

    // Remove picture clears draft_picture and removes texture on sync
    let rm_btn = find_text_node(&scene, root, "Remove picture").unwrap();
    trigger_click(&mut scene, rm_btn);
    let (changed2, _) = prof.drain_events(&mut scene, &theme);
    assert!(changed2);
    assert_eq!(prof.draft_picture, None);
    assert!(prof.sync_avatar_texture(&mut scene, &mut textures));
    assert_eq!(textures.iter().count(), 0);
}

// ---------------------------------------------------------------------------
// 3. ActivityPageController: YouCard, Grouping, Trophy Pill, Wave & Timers
// ---------------------------------------------------------------------------

#[test]
fn activity_page_you_card_sections_wave_cooldown_and_remove() {
    let _ro = EnvReadOnlyGuard::read_only();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _guard = rt.enter();
    let dir = TempDir::new().unwrap();

    let (alice_id, alice) = make_friend("Alice", Some("Shipping"), Some("#FF7A59"));
    let (_bob_id, bob) = make_friend("Bob", None, Some("#34C759"));
    let settings = AppSettings {
        share_activity: false,
        friends: vec![alice.clone(), bob.clone()],
        ..Default::default()
    };
    let ctx = make_ctx(&dir, settings, true);
    let me = ctx.friends.ensure_me().unwrap();
    let me_card = Friend {
        name: me.name.clone(),
        topic: me.topic.clone(),
        key: me.public_key.clone(),
        server: Some(me.server.clone()),
        ..Default::default()
    };

    // Inject sealed `Here` note from Alice with music activity & 7 trophies
    let mut here = FriendNote::new(
        FriendNoteKind::Here,
        "Alice",
        Timestamp::now().as_second(),
    );
    here.activity = Some(FriendActivity {
        kind: FriendActivity::MUSIC.to_string(),
        title: "Midnight City".to_string(),
        detail: Some("M83".to_string()),
        since: Timestamp::now().as_second() - 125,
    });
    here.trophies = Some(7);
    let sealed_here = FriendNotes::seal(&alice_id, &me_card, &here).unwrap();
    ctx.friends.handle_note_for_test("note-1", 0, &sealed_here);

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    hub_pages::set_stream_available(&ctx, true);

    // 1. share_activity = false -> "You don't share your activity"
    assert!(hub_pages::build_social_page_with_theme(
        &ctx,
        "activity",
        &mut scene,
        root,
        &theme
    ));
    assert!(find_text_node(&scene, root, "You don't share your activity").is_some());
    assert!(find_text_node(&scene, root, "ACTIVE NOW — 1").is_some());
    assert!(find_text_node(&scene, root, "OFFLINE — 1").is_some());
    assert!(find_text_node(&scene, root, "7").is_some()); // trophy count pill
    assert!(find_text_node(&scene, root, "Midnight City").is_some());
    assert!(find_text_node(&scene, root, "Stream to").is_some());

    // 2. Wave button triggers AchievementBook::WAVES and 2nd click hits cooldown peek
    let wave_btn = find_text_node(&scene, root, "Wave").unwrap();
    trigger_click(&mut scene, wave_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 1_000);
    assert_eq!(ctx.achievements.lock().unwrap().value(AchievementBook::WAVES), 1);
    let cmds = ctx.drain_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        SocialCommand::ShowPeek { title, .. } if title.contains("You waved at Alice")
    )));

    trigger_click(&mut scene, wave_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 2_000);
    let cmds2 = ctx.drain_commands();
    assert!(cmds2.iter().any(|c| matches!(
        c,
        SocialCommand::ShowPeek { title, .. } if title.contains("You just waved at Alice")
    )));

    // 3. 1-minute tick refreshes relative time labels; 3-minute tick calls ping_all safely
    hub_pages::on_tick(&ctx, 60_001);
    assert!(hub_pages::drain_and_step(&ctx, &mut scene, 60_001));
    hub_pages::on_tick(&ctx, 180_001);

    // 4. YouCard with share_activity = true and active media
    ctx.settings.lock().unwrap().share_activity = true;
    hub_pages::set_my_activity(
        &ctx,
        Some(FriendActivity {
            kind: FriendActivity::GAME.to_string(),
            title: "Balatro".to_string(),
            detail: Some("Steam".to_string()),
            since: 100,
        }),
    );
    hub_pages::build_social_page_with_theme(&ctx, "activity", &mut scene, root, &theme);
    assert!(find_text_node(&scene, root, "Friends see: Playing Balatro").is_some());

    // 5. Empty friends shows EmptyWithAdd -> "Add a friend" opens "add"
    ctx.settings.lock().unwrap().friends.clear();
    hub_pages::set_my_activity(&ctx, None);
    hub_pages::build_social_page_with_theme(&ctx, "activity", &mut scene, root, &theme);
    assert!(find_text_node(&scene, root, "Friends see you as online").is_some());
    let add_btn = find_text_node(&scene, root, "Add a friend").unwrap();
    trigger_click(&mut scene, add_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 185_000);
    assert!(
        ctx.drain_commands()
            .contains(&SocialCommand::OpenHubPage("add".to_string()))
    );

    hub_pages::on_hub_closed(&ctx);
}

#[test]
fn activity_page_message_stream_to_remove_and_format_for() {
    let _ro = EnvReadOnlyGuard::read_only();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _guard = rt.enter();
    let dir = TempDir::new().unwrap();

    assert_eq!(hub_pages::format_for(0, 100), "");
    assert_eq!(hub_pages::format_for(200, 100), "");
    assert_eq!(hub_pages::format_for(90, 100), "just now");
    assert_eq!(hub_pages::format_for(100, 100 + 12 * 60), "for 12 min");
    assert_eq!(
        hub_pages::format_for(100, 100 + 2 * 3600 + 5 * 60),
        "for 2 h 5 min"
    );

    let (alice_id, alice) = make_friend("Alice", None, None);
    let (stream_id, streamer) = make_friend("Streamer", None, None);
    let ctx = make_ctx(
        &dir,
        AppSettings {
            friends: vec![alice.clone(), streamer.clone()],
            ..Default::default()
        },
        true,
    );
    let me = ctx.friends.ensure_me().unwrap();
    let me_card = Friend {
        name: me.name.clone(),
        topic: me.topic.clone(),
        key: me.public_key.clone(),
        server: Some(me.server.clone()),
        ..Default::default()
    };

    let mut note_a = FriendNote::new(FriendNoteKind::Here, "Alice", Timestamp::now().as_second());
    note_a.activity = Some(FriendActivity {
        kind: FriendActivity::CALL.to_string(),
        title: "Standup".to_string(),
        detail: None,
        since: Timestamp::now().as_second() - 30,
    });
    ctx.friends
        .handle_note_for_test("na", 0, &FriendNotes::seal(&alice_id, &me_card, &note_a).unwrap());

    let mut note_s = FriendNote::new(
        FriendNoteKind::Here,
        "Streamer",
        Timestamp::now().as_second(),
    );
    note_s.activity = Some(FriendActivity {
        kind: FriendActivity::STREAM.to_string(),
        title: "Live".to_string(),
        detail: None,
        since: Timestamp::now().as_second() - 10,
    });
    ctx.friends
        .handle_note_for_test("ns", 0, &FriendNotes::seal(&stream_id, &me_card, &note_s).unwrap());

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    hub_pages::set_stream_available(&ctx, true);
    hub_pages::build_social_page_with_theme(&ctx, "activity", &mut scene, root, &theme);

    // Exactly one "Stream to" button (Alice has CALL, Streamer has STREAM which omits "Stream to")
    let mut texts = Vec::new();
    collect_text_nodes(&scene, root, &mut texts);
    let stream_btns: Vec<NodeId> = texts
        .iter()
        .filter(|(_, t, _)| t == "Stream to")
        .map(|(id, _, _)| *id)
        .collect();
    assert_eq!(stream_btns.len(), 1);
    trigger_click(&mut scene, stream_btns[0]);
    hub_pages::drain_and_step(&ctx, &mut scene, 100);
    assert_eq!(
        hub_pages::take_pending_stream_targets(&ctx),
        vec![alice.key.clone()]
    );

    // Message button opens chat for that friend
    let msg_btn = find_text_node(&scene, root, "Message").unwrap();
    trigger_click(&mut scene, msg_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 200);
    assert_eq!(hub_pages::take_selected_chat_friend(&ctx), Some(alice.key.clone()));
    assert!(
        ctx.drain_commands()
            .contains(&SocialCommand::OpenHubPage("chat".to_string()))
    );

    // Remove button removes friend
    let rm_btn = find_text_node(&scene, root, "Remove").unwrap();
    trigger_click(&mut scene, rm_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 300);
    rt.block_on(tokio::task::yield_now());
    assert_eq!(ctx.friends.friends().len(), 1);

    hub_pages::on_hub_closed(&ctx);
}

#[test]
fn add_friend_async_guards_add_back_and_on_files_picked_profile_picture() {
    let _ro = EnvReadOnlyGuard::read_only();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _guard = rt.enter();
    let dir = TempDir::new().unwrap();

    let (bob_id, bob) = make_friend("Bob", None, None);
    let (_, dave) = make_friend("Dave", None, None);
    let future = Timestamp::now().as_second() + 7200;
    let ctx = make_ctx(
        &dir,
        AppSettings {
            beam: true,
            friends: vec![bob.clone()],
            friend_invites: vec![OwnInvite {
                code: "HOLM-7KQ2-9XF4-M3NP-8VWZ".to_string(),
                proof: "proof".to_string(),
                expires: future,
            }],
            ..Default::default()
        },
        true,
    );
    let me = ctx.friends.ensure_me().unwrap();

    // AddByCodeAsync guards: own HOLM- code, invalid text, own WNF1. code, already-friend WNF1.
    let (ok_own, msg_own) = rt.block_on(
        hub_pages::AddFriendPageController::add_friend_by_code_async(
            &ctx,
            "HOLM-7KQ2-9XF4-M3NP-8VWZ",
        ),
    );
    assert!(!ok_own);
    assert_eq!(msg_own, "That's your own code: send it to a friend.");

    let (ok_bad, msg_bad) = rt.block_on(
        hub_pages::AddFriendPageController::add_friend_by_code_async(&ctx, "not-a-code-123"),
    );
    assert!(!ok_bad);
    assert!(msg_bad.contains("HOLM-7KQ2-9XF4-M3NP-8VWZ"));

    let (ok_me, msg_me) = rt.block_on(
        hub_pages::AddFriendPageController::add_friend_by_code_async(&ctx, &me.friend_code()),
    );
    assert!(!ok_me);
    assert_eq!(msg_me, "That's your own friend code.");

    let (ok_bob, msg_bob) = rt.block_on(
        hub_pages::AddFriendPageController::add_friend_by_code_async(&ctx, &bob_id.friend_code()),
    );
    // Already a friend counts as done, as in C#.
    assert!(ok_bob);
    assert_eq!(msg_bob, "Bob is already your friend.");

    // AddBack click adds Dave synchronously/asynchronously via FriendsService::add_async
    hub_pages::record_add_back_offer(&ctx, dave.clone());
    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    hub_pages::build_social_page_with_theme(&ctx, "add", &mut scene, root, &theme);

    // Copy invite message + 3s revert
    let copy_msg = find_text_node(&scene, root, "Copy invite message").unwrap();
    trigger_click(&mut scene, copy_msg);
    hub_pages::drain_and_step(&ctx, &mut scene, 100);
    assert!(ctx.drain_commands().contains(&SocialCommand::CopyToClipboard(
        hub_pages::AddFriendPageController::invite_message("HOLM-7KQ2-9XF4-M3NP-8VWZ")
    )));
    assert!(find_text_node(&scene, root, "Message copied: paste it into any chat").is_some());
    assert!(hub_pages::drain_and_step(&ctx, &mut scene, 3_200));

    let add_back = find_text_node(&scene, root, "Add back").unwrap();
    trigger_click(&mut scene, add_back);
    hub_pages::drain_and_step(&ctx, &mut scene, 3_300);
    rt.block_on(tokio::task::yield_now());
    assert!(ctx.friends.find(&dave.key).is_some());

    // on_files_picked("profile-picture", ...) encodes <= 1500B JPEG and unlocks PROFILE_PICTURE
    let png_path = dir.path().join("picked.png");
    std::fs::write(&png_path, make_png_bytes(128, 96)).unwrap();
    hub_pages::on_files_picked(&ctx, "profile-picture", vec![png_path]);
    let saved_b64 = ctx.settings.lock().unwrap().profile_picture.clone().unwrap();
    let raw = STANDARD.decode(saved_b64).unwrap();
    assert!(FriendProfile::is_picture(Some(&raw)));
    assert_eq!(
        ctx.achievements
            .lock()
            .unwrap()
            .value(AchievementBook::PROFILE_PICTURE),
        1
    );

    hub_pages::on_hub_closed(&ctx);
}

// ---------------------------------------------------------------------------
// 4. AddFriendPageController: Invites, QR, 3s Revert, Uppercase, Requests
// ---------------------------------------------------------------------------

#[test]
fn add_friend_page_codes_qr_copy_revert_uppercase_requests_and_long_code() {
    let _ro = EnvReadOnlyGuard::read_only();
    let dir = TempDir::new().unwrap();

    let (_, bob) = make_friend("Bob", None, None);
    let (_, carol) = make_friend("Carol", None, None);
    let (_, dave) = make_friend("Dave", None, None);

    let future = Timestamp::now().as_second() + 7200;
    let settings = AppSettings {
        beam: false,
        friend_invites: vec![OwnInvite {
            code: "HOLM-7KQ2-9XF4-M3NP-8VWZ".to_string(),
            proof: "proof".to_string(),
            expires: future,
        }],
        pending_friend_requests: vec![PendingFriendRequest {
            request_id: "req-out-1".to_string(),
            card: carol,
            sent: Timestamp::now().as_second(),
            by_invite: true,
        }],
        ..Default::default()
    };
    let ctx = make_ctx(&dir, settings, true);
    let _ = ctx.friends.ensure_me().unwrap();
    {
        let mut s = ctx.settings.lock().unwrap();
        s.incoming_friend_requests.push(PendingFriendRequest {
            request_id: "req-in-1".to_string(),
            card: bob,
            sent: Timestamp::now().as_second(),
            by_invite: false,
        });
    }
    hub_pages::record_add_back_offer(&ctx, dave);

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    assert!(hub_pages::build_social_page_with_theme(
        &ctx,
        "add",
        &mut scene,
        root,
        &theme
    ));

    // Invite code, QR vector node, and request rows rendered
    assert!(find_text_node(&scene, root, "HOLM-7KQ2-9XF4-M3NP-8VWZ").is_some());
    assert!(find_text_node(&scene, root, "REQUESTS").is_some());
    assert!(find_text_node(&scene, root, "Add back").is_some());
    assert!(find_text_node(&scene, root, "Accept").is_some());
    assert!(find_text_node(&scene, root, "Decline").is_some());
    assert!(find_text_node(&scene, root, "Withdraw").is_some());
    assert!(find_text_node(&scene, root, "joins as soon as their Holm is on").is_some());

    // Copy code -> CopyToClipboard + "Code copied" -> 3s revert
    let copy_btn = find_text_node(&scene, root, "Copy code").unwrap();
    trigger_click(&mut scene, copy_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 10_000);
    assert!(
        ctx.drain_commands()
            .contains(&SocialCommand::CopyToClipboard("HOLM-7KQ2-9XF4-M3NP-8VWZ".to_string()))
    );
    assert!(find_text_node(&scene, root, "Code copied").is_some());
    assert!(hub_pages::drain_and_step(&ctx, &mut scene, 13_000));
    assert!(find_text_node(&scene, root, "Code copied").is_none());

    // With Beam off there is no long friend code to copy (C# `LongCode` is null).
    let long_btn = find_text_node(&scene, root, "Copy my long friend code").unwrap();
    trigger_click(&mut scene, long_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 14_000);
    let cmds = ctx.drain_commands();
    assert!(!cmds.iter().any(|c| matches!(
        c,
        SocialCommand::CopyToClipboard(s) if s.starts_with("WNF1.")
    )));

    // Lowercase entry auto-uppercases and submits with !beam guard
    let mut inputs = Vec::new();
    collect_inputs(&scene, root, &mut inputs);
    assert_eq!(inputs.len(), 1);
    type_into_input(&mut scene, inputs[0], "holm-abcd-efgh-ijkl-mnop");
    hub_pages::drain_and_step(&ctx, &mut scene, 14_100);
    if let NodeKind::TextInput(ref ti) = scene.nodes.get(inputs[0]).unwrap().kind {
        assert_eq!(ti.text, "HOLM-ABCD-EFGH-IJKL-MNOP");
    }
    let add_btn = find_text_node(&scene, root, "Add friend").unwrap();
    trigger_click(&mut scene, add_btn);
    hub_pages::drain_and_step(&ctx, &mut scene, 14_200);
    assert!(find_text_node(&scene, root, "Turn on Beam in Settings to add friends.").is_some());

    hub_pages::on_hub_closed(&ctx);
}

#[test]
fn add_friend_text_input_preserves_wnf1_long_code_case_and_uppercases_holm_codes() {
    let _ro = EnvReadOnlyGuard::read_only();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _guard = rt.enter();
    let dir = TempDir::new().unwrap();

    let (bob_id, bob_card) = make_friend("Bob", None, None);
    let bob_code = bob_id.friend_code();
    assert!(bob_code.starts_with("WNF1."));
    assert!(
        bob_code[5..].chars().any(|c| c.is_ascii_lowercase()),
        "generated WNF1. friend code must include lowercase Base64url chars"
    );

    let ctx = make_ctx(
        &dir,
        AppSettings {
            beam: true,
            friends: vec![bob_card],
            ..Default::default()
        },
        true,
    );
    let _ = ctx.friends.ensure_me().unwrap();
    let theme = HubTheme::from_settings(&AppSettings::default());

    let paste_and_check = |raw_input: &str, expected_text: &str, now_ms: u64| {
        let mut scene = Scene::new();
        let root = scene.root;
        assert!(hub_pages::build_social_page_with_theme(
            &ctx, "add", &mut scene, root, &theme
        ));
        let mut inputs = Vec::new();
        collect_inputs(&scene, root, &mut inputs);
        assert_eq!(inputs.len(), 1);

        let add_lbl = find_text_node(&scene, root, "Add friend").unwrap();
        let add_btn = scene.nodes.get(add_lbl).unwrap().parent.unwrap();
        let btn_node = scene.nodes.get(add_btn).unwrap();
        assert!(btn_node.handlers.transparent_to_hit);
        assert!((btn_node.transform.opacity - 0.35).abs() < 1e-4);

        scene.set_focus(Some(inputs[0]));
        assert!(scene.dispatch_text_input(raw_input));
        assert!(hub_pages::drain_and_step(&ctx, &mut scene, now_ms));

        let ti_text = match &scene.nodes.get(inputs[0]).unwrap().kind {
            NodeKind::TextInput(ti) => ti.text.clone(),
            _ => panic!("expected TextInput node"),
        };
        assert_eq!(ti_text, expected_text);

        let ctrl_input_text = {
            let rt_arc = hub_pages::runtime_for(&ctx);
            let g = rt_arc.lock().unwrap();
            g.add_friend.as_ref().unwrap().input_text.clone()
        };
        assert_eq!(ctrl_input_text, expected_text);

        let btn_node = scene.nodes.get(add_btn).unwrap();
        assert!(!btn_node.handlers.transparent_to_hit);
        assert!((btn_node.transform.opacity - 1.0).abs() < 1e-4);

        ctrl_input_text
    };

    // 1. Exact WNF1. friend code preserves Base64url case and parses back to Bob
    let pasted_exact = paste_and_check(&bob_code, &bob_code, 100);
    let parsed_exact = FriendIdentity::parse_friend_code(Some(&pasted_exact))
        .expect("WNF1. code must remain parseable after TextInput dispatch");
    assert_eq!(parsed_exact.name, "Bob");
    assert_eq!(parsed_exact.topic, bob_id.topic);
    assert_eq!(parsed_exact.key, bob_id.public_key);
    let (ok_bob, msg_bob) = rt.block_on(
        hub_pages::AddFriendPageController::add_friend_by_code_async(&ctx, &pasted_exact),
    );
    // Already a friend counts as done, as in C#.
    assert!(ok_bob);
    assert_eq!(msg_bob, "Bob is already your friend.");

    // 2. Lowercase wnf1. prefix normalizes prefix to WNF1. while preserving payload case
    let lower_prefix = format!("wnf1.{}", &bob_code[5..]);
    let pasted_lower_prefix = paste_and_check(&lower_prefix, &bob_code, 200);
    let parsed_lower_prefix = FriendIdentity::parse_friend_code(Some(&pasted_lower_prefix))
        .expect("lowercase wnf1. prefix must normalize to WNF1. without corrupting payload");
    assert_eq!(parsed_lower_prefix.key, bob_id.public_key);

    // 3. Leading/trailing whitespace around WNF1. and wnf1. preserves payload case cleanly
    let padded_upper = format!("  {bob_code}  ");
    let pasted_padded_upper = paste_and_check(&padded_upper, &padded_upper, 300);
    let parsed_padded_upper = FriendIdentity::parse_friend_code(Some(&pasted_padded_upper))
        .expect("whitespace-padded WNF1. code must parse cleanly");
    assert_eq!(parsed_padded_upper.key, bob_id.public_key);

    let padded_lower = format!("  wnf1.{}  ", &bob_code[5..]);
    let pasted_padded_lower = paste_and_check(&padded_lower, &padded_upper, 400);
    let parsed_padded_lower = FriendIdentity::parse_friend_code(Some(&pasted_padded_lower))
        .expect("whitespace-padded wnf1. code must normalize prefix and parse cleanly");
    assert_eq!(parsed_padded_lower.key, bob_id.public_key);

    // 4. Non-WNF1. inputs (holm-... and invite messages) still uppercase cleanly
    paste_and_check("holm-abcd-efgh-ijkl-mnop", "HOLM-ABCD-EFGH-IJKL-MNOP", 500);
    paste_and_check(
        "Add me as a friend on Holm: holm-7kq2-9xf4-m3np-8vwz",
        "ADD ME AS A FRIEND ON HOLM: HOLM-7KQ2-9XF4-M3NP-8VWZ",
        600,
    );

    hub_pages::on_hub_closed(&ctx);
}

// ---------------------------------------------------------------------------
// 5. AchievementsPageController: Summary, Sort Order & Card Rendering
// ---------------------------------------------------------------------------

#[test]
fn achievements_page_summary_sort_order_and_locked_unlocked_cards() {
    let _ro = EnvReadOnlyGuard::read_only();
    let dir = TempDir::new().unwrap();
    let ctx = make_ctx(&dir, AppSettings::default(), true);
    {
        let mut book = ctx.achievements.lock().unwrap();
        book.set(AchievementBook::PROFILE_PICTURE, 1);
        book.set(AchievementBook::TIMERS, 2); // partial progress toward goal=5/10
    }

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    assert!(hub_pages::build_social_page_with_theme(
        &ctx,
        "achievements",
        &mut scene,
        root,
        &theme
    ));

    let total = AchievementBook::ALL.len();
    assert!(find_text_node(&scene, root, &format!("1 of {total} unlocked")).is_some());
    assert!(find_text_node(&scene, root, "Your friends see how many you have.").is_some());
    assert!(find_text_containing(&scene, root, "Unlocked ").is_some());

    let sorted = hub_pages::sorted_achievements(&ctx.achievements.lock().unwrap());
    assert_eq!(sorted.len(), total);
    assert_eq!(sorted[0].counter, AchievementBook::PROFILE_PICTURE);

    // Summary trophy tile icon uses theme.look.ink (matching C# Look.Ink across dark & light designs)
    let trophy_node = find_icon_node(&scene, root, '\u{E734}').unwrap();
    match scene.nodes.get(trophy_node).unwrap().kind {
        NodeKind::Icon { color, .. } => assert_eq!(color, theme.look.ink),
        _ => panic!("expected Icon node for trophy"),
    }
    let paper_theme = HubTheme::from_look(Look::from_design(Designs::find(Some("paper"), &[])));
    let mut paper_scene = Scene::new();
    let paper_root = paper_scene.root;
    assert!(hub_pages::build_social_page_with_theme(
        &ctx,
        "achievements",
        &mut paper_scene,
        paper_root,
        &paper_theme
    ));
    let paper_trophy = find_icon_node(&paper_scene, paper_root, '\u{E734}').unwrap();
    match paper_scene.nodes.get(paper_trophy).unwrap().kind {
        NodeKind::Icon { color, .. } => assert_eq!(color, paper_theme.look.ink),
        _ => panic!("expected Icon node for paper trophy"),
    }

    hub_pages::on_hub_closed(&ctx);
}

// ---------------------------------------------------------------------------
// 6. NetworkPageController: Outage, VpnNames, NetworkDetails & 1s Settle
// ---------------------------------------------------------------------------

struct MockConnectivity {
    online: AtomicBool,
    hub: EventHub<bool>,
    link: Mutex<Option<NetworkLinkInfo>>,
}

impl MockConnectivity {
    fn new(online: bool, link: Option<NetworkLinkInfo>) -> Self {
        Self {
            online: AtomicBool::new(online),
            hub: EventHub::new(),
            link: Mutex::new(link),
        }
    }

    fn set_online(&self, online: bool) {
        self.online.store(online, Ordering::Release);
        self.hub.emit(&online);
    }
}

impl ConnectivityPlatform for MockConnectivity {
    fn subscribe_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |&v| cb(v)))
    }
    fn online(&self) -> Option<bool> {
        Some(self.online.load(Ordering::Acquire))
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn current_link(&self) -> Option<NetworkLinkInfo> {
        self.link.lock().unwrap().clone()
    }
}

#[test]
fn network_page_outage_vpn_details_parsers_1s_settle_and_detach() {
    // Pure parser verification
    assert_eq!(
        parse_mac_colon_hex("a4:5e:60:12:ab:cd\n").as_deref(),
        Some("A4-5E-60-12-AB-CD")
    );
    let (dns, suffix) = parse_linux_resolv_conf(
        "# comment\nsearch corp.example\nnameserver 1.1.1.1\nnameserver 9.9.9.9\n",
    );
    assert_eq!(
        dns,
        vec![
            "1.1.1.1".parse::<std::net::IpAddr>().unwrap(),
            "9.9.9.9".parse::<std::net::IpAddr>().unwrap()
        ]
    );
    assert_eq!(suffix.as_deref(), Some("corp.example"));
    let gws = parse_linux_route_gateways(
        "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\neth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n",
        "eth0",
    );
    assert_eq!(gws.len(), 1);

    // Outage + VpnNames row composition
    let link = NetworkLink {
        is_wifi: true,
        ssid: Some("Studio".to_string()),
        signal_bars: Some(4),
        link_bits_per_second: 866_000_000,
        adapter_id: None,
    };
    let details = NetworkDetails {
        adapter: Some("wlan0".to_string()),
        mac: Some("A4-5E-60-12-AB-CD".to_string()),
        addresses: vec!["10.0.0.42".parse().unwrap()],
        gateways: vec!["10.0.0.1".parse().unwrap()],
        dns: vec!["1.1.1.1".parse().unwrap()],
        dhcp: Some(true),
        dns_suffix: None,
    };
    let rows = compose_connection_rows(
        Some(&link),
        Some(&details),
        Some("Mullvad"),
        Some("Online"),
    );
    assert_eq!(rows[0], ("Internet".to_string(), "Online".to_string()));
    assert!(rows.contains(&("VPN".to_string(), "Mullvad".to_string())));
    assert!(rows.contains(&("IPv4 address".to_string(), "10.0.0.42".to_string())));

    // Live ConnectivityPlatform subscribe_changed + 1.0s settle + Outage transition + detach
    let mock_conn = Arc::new(MockConnectivity::new(
        true,
        Some(NetworkLinkInfo {
            is_wifi: true,
            ssid: Some("CafeWiFi".to_string()),
            signal_bars: Some(5),
            link_bits_per_second: 1_000_000_000,
            adapter_id: None,
        }),
    ));
    let mut platform = PlatformServices::none();
    platform.connectivity = Arc::clone(&mock_conn) as Arc<dyn ConnectivityPlatform>;

    let mut scene = Scene::new();
    let root = scene.root;
    let theme = HubTheme::from_settings(&AppSettings::default());
    let mut net = NetworkPageController::build(&mut scene, root, &theme, &platform);
    // The hub reads details on a worker; read them here directly.
    net.refresh_network_info(&mut scene, &theme, Timestamp::now());
    assert_eq!(net.outage_status(), Some("Online"));
    assert!(find_text_node(&scene, root, "CafeWiFi").is_some());

    // Simulate VPN + Outage lifecycle directly via refresh_with_snapshot
    let t0: Timestamp = "2026-12-04T12:00:00Z".parse().unwrap();
    let t0_past_grace: Timestamp = "2026-12-04T12:00:03Z".parse().unwrap();
    let t1: Timestamp = "2026-12-04T12:03:00Z".parse().unwrap();
    let vpn_adapters = vec![NetAdapter::new(
        "wg0",
        "WireGuard Tunnel",
        NetworkInterfaceType::Tunnel,
        true,
    )];
    net.refresh_with_snapshot(
        &mut scene,
        &theme,
        Some(&link),
        Some(&details),
        &vpn_adapters,
        Some(false),
        t0,
    );
    net.refresh_with_snapshot(
        &mut scene,
        &theme,
        Some(&link),
        Some(&details),
        &vpn_adapters,
        Some(false),
        t0_past_grace,
    );
    assert_eq!(net.outage_status(), Some("Offline"));
    assert_eq!(net.vpn_status(), Some("WireGuard"));
    assert!(find_text_node(&scene, root, "Offline").is_some());
    assert!(find_text_node(&scene, root, "WireGuard").is_some());

    net.refresh_with_snapshot(
        &mut scene,
        &theme,
        Some(&link),
        Some(&details),
        &vpn_adapters,
        Some(true),
        t1,
    );
    assert_eq!(net.outage_status(), Some("Online (back after 3 min)"));
    assert!(find_text_node(&scene, root, "Online (back after 3 min)").is_some());

    // Connectivity change event settles after 1.0s
    mock_conn.set_online(false);
    let disp: Arc<dyn UiDispatcher> = Arc::new(NoopDispatcher);
    assert!(!net.drain_and_step(&mut scene, &theme, None, None, Arc::clone(&disp), 10.0));
    assert!(!net.drain_and_step(&mut scene, &theme, None, None, Arc::clone(&disp), 10.9));
    assert!(net.drain_and_step(&mut scene, &theme, None, None, Arc::clone(&disp), 11.0));
    assert_eq!(net.outage_status(), Some("Offline"));

    // After detach(), further connectivity events do nothing
    net.detach();
    assert!(net.is_detached());
    mock_conn.set_online(true);
    assert!(!net.drain_and_step(&mut scene, &theme, None, None, Arc::clone(&disp), 20.0));
    assert_eq!(net.outage_status(), Some("Offline"));
}

// ---------------------------------------------------------------------------
// 7. Contrast & Dual-Layout Compliance Across Classic, Instrument, Light & Glass
// ---------------------------------------------------------------------------

#[test]
fn all_m5b_2_pages_build_with_readable_contrast_across_classic_instrument_light_and_glass() {
    let _ro = EnvReadOnlyGuard::read_only();
    let dir = TempDir::new().unwrap();
    let ctx = make_ctx(&dir, AppSettings::default(), true);
    let platform = PlatformServices::none_in(dir.path());

    for design_id in ["classic", "terminal", "paper", "frosted", "aero"] {
        let design = Designs::find(Some(design_id), &[]);
        let look = Look::from_design(design.clone());
        let theme = HubTheme::from_look(look);

        // Verify primary button & ink contrast on panel
        let panel_argb = design.panel | 0xFF00_0000;
        let ink_contrast = Designs::contrast(panel_argb, theme.look.ink.argb());
        assert!(
            ink_contrast >= 2.5,
            "design {design_id} ink contrast too low: {ink_contrast}"
        );
        let btn_tok = theme.action_tokens(true);
        if let Brush::Solid(btn_bg) = btn_tok.bg {
            let btn_c = Designs::contrast(btn_bg.argb(), btn_tok.fg.argb());
            assert!(
                btn_c >= 2.5,
                "design {design_id} primary button contrast too low: {btn_c}"
            );
        }

        let mut scene = Scene::new();
        let root = scene.root;
        hub_pages::build_account_page_with_theme(&ctx, &mut scene, root, &theme);
        assert!(hub_pages::build_social_page_with_theme(
            &ctx,
            "activity",
            &mut scene,
            root,
            &theme
        ));
        assert!(hub_pages::build_social_page_with_theme(
            &ctx,
            "add",
            &mut scene,
            root,
            &theme
        ));
        assert!(hub_pages::build_social_page_with_theme(
            &ctx,
            "achievements",
            &mut scene,
            root,
            &theme
        ));
        let mut acc = NoAccountHooks;
        let _prof = ProfilePageController::build(
            &mut scene,
            root,
            &theme,
            &AppSettings::default(),
            &mut acc,
        );
        let mut net = NetworkPageController::build(&mut scene, root, &theme, &platform);
        net.detach();

        let mut texts = Vec::new();
        collect_text_nodes(&scene, root, &mut texts);
        assert!(
            !texts.is_empty(),
            "design {design_id} produced empty UI tree"
        );
    }

    hub_pages::on_hub_closed(&ctx);
}
