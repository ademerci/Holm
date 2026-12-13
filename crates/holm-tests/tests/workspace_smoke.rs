use holm_core::CRATE_VERSION;
use holm_core::audio_math::LevelEnvelope;
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::layout::{BigClock, HomeLayout, NotchPlacement, Sky};
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::spring::{Spring, SpringValue};

#[test]
fn workspace_crates_link_and_core_apis_work_cross_crate() {
    assert!(!CRATE_VERSION.is_empty());

    let settings: AppSettings = serde_json::from_str("{}").unwrap();
    let design = Designs::current(&settings);
    assert_eq!(design.id, "classic");

    let layout = HomeLayout::read(&settings);
    assert!(layout.is_usual());

    assert!(SecurityGuards::is_public_ip(Some("1.1.1.1".parse().unwrap())));
    assert!(!SecurityGuards::is_public_ip(Some("127.0.0.1".parse().unwrap())));

    let mut s = SpringValue::new(0.0);
    s.retarget(10.0, 0.3, 1.0);
    assert!(!s.step(1.0 / 60.0));
    assert_eq!(Spring::smooth().ease(1.0), 1.0);

    let env = LevelEnvelope::new();
    env.push(0.25);
    assert!(env.bar(0, 1) > 0.0);

    assert_eq!(CoverMath::BACKDROP_SIZE, 24);
    assert_eq!(NotchPlacement::left(0, 1920, 560, None), 680);
    assert_eq!(Sky::greeting(9, Some("Ada")), "Good morning, Ada");
    assert_eq!(BigClock::normalize_style(None), "light");
}
