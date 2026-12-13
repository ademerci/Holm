use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use holm_core::account::{
    AccountFile, AccountJson, AccountKeys, AccountService, AccountVault, AchievementsSync,
    IdentityPayload, ProfilePayload,
};
use holm_core::audio_math::LevelEnvelope;
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::sharing::nearby::{compute_sas, derive_lan_key_and_sas};
use holm_core::sharing::{
    CancelToken, ChatState, ChatStore, FileTransfer, FriendIdentity, FriendInvite, FriendNoteKind,
    FriendNotes, InboxEndpoints, NearbyService, PhoneShare, RelayLink, SecureChannel, ShareCode,
    StreamProtocol, export_p256_spki_der, import_p256_private_pkcs8, import_p256_private_raw,
};
use holm_core::spring::{Spring, SpringConfig, SpringValue};
use holm_core::system::focumon::{Focumon, FocumonLink, FocumonPhase};
use holm_core::tools::achievements::{AchievementBook, AchievementData};
use holm_core::tools::calculator::Calculator;
use holm_core::tools::reminders::ReminderParser;
use holm_core::updates::pe_check::{self, PeError, VersionTuple};
use holm_core::updates::update_service::UpdateService;
use holm_gif::{GifCache, GifDecoder, GifInspector, GifPlaybackState};
use holm_platform::{IdentityPlatform, UnixIdentityPlatform};
use holm_tests::{
    LoopbackGuard, LoopbackHttpServer, LoopbackTcpServer, PeFixtureBuilder, ScriptedResponse, TempDir,
    UnixIdentitySeal, ZipFixtureBuilder, load_golden_core, load_golden_crypto, send_raw_http,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use zip::ZipArchive;

fn parse_argb_hex(s: &str) -> u32 {
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("invalid hex u32 {s}: {e}"))
}

#[test]
fn golden_settings_defaults_modern_canonical_legacy_and_scale_precedence() {
    let vectors = load_golden_core();
    let settings_v = &vectors["settings"];

    // 1. Defaults (all 128 keys)
    let defaults = &settings_v["defaults"];
    let input_json = defaults["input_json"].as_str().unwrap();
    let parsed_default: AppSettings = serde_json::from_str(input_json).unwrap();
    let default_val = serde_json::to_value(&parsed_default).unwrap();
    let fresh_default_val = serde_json::to_value(AppSettings::default()).unwrap();
    let expected_default = &defaults["expected"];

    assert_eq!(
        expected_default.as_object().unwrap().len(),
        128,
        "golden defaults expected 128 keys"
    );
    assert_eq!(default_val, *expected_default);
    assert_eq!(fresh_default_val, *expected_default);

    // 2. Modern canonical round-trip (all 128 keys)
    let modern = &settings_v["modern_canonical"];
    assert_eq!(modern.as_object().unwrap().len(), 128);
    let modern_str = serde_json::to_string(modern).unwrap();
    let roundtrip_settings: AppSettings = serde_json::from_str(&modern_str).unwrap();
    let roundtrip_val = serde_json::to_value(&roundtrip_settings).unwrap();
    assert_eq!(roundtrip_val, *modern);

    // 3. Legacy WinNotch payload migration & HomeLayout handling
    let legacy = &settings_v["legacy_winnotch_payload"];
    let legacy_input = legacy["input_json"].as_str().unwrap();
    let legacy_exp = &legacy["expected"];
    let legacy_settings: AppSettings = serde_json::from_str(legacy_input).unwrap();

    assert_eq!(legacy_settings.animations, legacy_exp["Animations"].as_bool().unwrap());
    assert_eq!(legacy_settings.messages, legacy_exp["Messages"].as_bool().unwrap());
    assert_eq!(legacy_settings.beam, legacy_exp["Beam"].as_bool().unwrap());
    assert!(
        (legacy_settings.collapsed_scale - legacy_exp["CollapsedScale"].as_f64().unwrap()).abs()
            < 1e-12
    );
    assert!(
        (legacy_settings.expanded_scale - legacy_exp["ExpandedScale"].as_f64().unwrap()).abs()
            < 1e-12
    );
    assert_eq!(legacy_settings.show_verity, legacy_exp["ShowVerity"].as_bool().unwrap());

    let reserialized = serde_json::to_value(&legacy_settings).unwrap();
    let re_obj = reserialized.as_object().unwrap();
    let must_not = legacy_exp["must_not_serialize_key"].as_str().unwrap();
    assert!(!re_obj.contains_key(must_not), "must not serialize {must_not}");
    for k in legacy_exp["must_serialize_keys"].as_array().unwrap() {
        let key = k.as_str().unwrap();
        assert!(re_obj.contains_key(key), "missing serialized key {key}");
    }

    let layout = HomeLayout::read(&legacy_settings);
    let expected_order: Vec<String> = legacy_exp["home_layout_tool_order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(layout.tool_order, expected_order);
    let expected_hidden: Vec<String> = legacy_exp["home_layout_hidden_tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(layout.hidden_tools, expected_hidden);

    // 4. All 9 scale_precedence_cases
    let cases = settings_v["scale_precedence_cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9);
    for case in cases {
        let json = case["json"].as_str().unwrap();
        let exp_collapsed = case["collapsed"].as_f64().unwrap();
        let exp_expanded = case["expanded"].as_f64().unwrap();
        let s: AppSettings = serde_json::from_str(json).unwrap();
        assert!(
            (s.collapsed_scale - exp_collapsed).abs() < 1e-12,
            "collapsed mismatch for {json}: got {}, expected {exp_collapsed}",
            s.collapsed_scale
        );
        assert!(
            (s.expanded_scale - exp_expanded).abs() < 1e-12,
            "expanded mismatch for {json}: got {}, expected {exp_expanded}",
            s.expanded_scale
        );
    }
}

#[test]
fn golden_designs_built_in_custom_invalid_colors_and_on_color() {
    let vectors = load_golden_core();
    let designs_v = &vectors["designs"];

    // 1. All 25 built-in designs (including Festive)
    let summaries = designs_v["built_in_25_summary"].as_array().unwrap();
    let built_in = Designs::built_in();
    assert_eq!(summaries.len(), 25);
    assert_eq!(built_in.len(), 25);

    for (idx, exp) in summaries.iter().enumerate() {
        let d = &built_in[idx];
        assert_eq!(d.id, exp["id"].as_str().unwrap(), "id at {idx}");
        assert_eq!(d.name, exp["name"].as_str().unwrap(), "name for {}", d.id);
        assert_eq!(
            d.instrument,
            exp["instrument"].as_bool().unwrap(),
            "instrument for {}",
            d.id
        );
        assert_eq!(d.wash, exp["wash"].as_bool().unwrap(), "wash for {}", d.id);
        assert!(
            (d.shade - exp["shade"].as_f64().unwrap()).abs() < 1e-12,
            "shade for {}",
            d.id
        );
        assert_eq!(
            d.ink,
            parse_argb_hex(exp["ink"].as_str().unwrap()),
            "ink for {}",
            d.id
        );
        assert_eq!(
            d.panel,
            parse_argb_hex(exp["panel"].as_str().unwrap()),
            "panel for {}",
            d.id
        );
        assert_eq!(
            d.accent,
            parse_argb_hex(exp["accent"].as_str().unwrap()),
            "accent for {}",
            d.id
        );
        let exp_toggle = exp["toggle"].as_str().map(parse_argb_hex);
        assert_eq!(d.toggle, exp_toggle, "toggle for {}", d.id);
        assert_eq!(d.font, exp["font"].as_str().unwrap(), "font for {}", d.id);
        assert!(
            (d.corners - exp["corners"].as_f64().unwrap()).abs() < 1e-12,
            "corners for {}",
            d.id
        );
        assert_eq!(d.glass, exp["glass"].as_bool().unwrap(), "glass for {}", d.id);
    }

    // 2. valid_custom_ocean_night
    let ocean = &designs_v["valid_custom_ocean_night"];
    let parsed_ocean = Designs::parse(ocean["raw_json"].as_str().unwrap()).unwrap();
    let ocean_exp = &ocean["expected"];
    assert_eq!(parsed_ocean.id, ocean_exp["id"].as_str().unwrap());
    assert_eq!(parsed_ocean.name, ocean_exp["name"].as_str().unwrap());
    assert_eq!(
        parsed_ocean.description,
        ocean_exp["description"].as_str().unwrap()
    );
    assert_eq!(
        parsed_ocean.instrument,
        ocean_exp["instrument"].as_bool().unwrap()
    );
    let exp_fills: Vec<u32> = ocean_exp["fill_argb"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| parse_argb_hex(v.as_str().unwrap()))
        .collect();
    assert_eq!(parsed_ocean.fill, exp_fills);
    assert_eq!(
        parsed_ocean.fill_kind,
        ocean_exp["fillKind"].as_str().unwrap()
    );
    assert_eq!(
        parsed_ocean.accent,
        parse_argb_hex(ocean_exp["accent_argb"].as_str().unwrap())
    );
    assert!((parsed_ocean.corners - ocean_exp["corners"].as_f64().unwrap()).abs() < 1e-12);
    assert!((parsed_ocean.edge_width - ocean_exp["edgeWidth"].as_f64().unwrap()).abs() < 1e-12);
    assert_eq!(parsed_ocean.font, ocean_exp["font"].as_str().unwrap());

    // 3. valid_custom_clamped
    let clamped = &designs_v["valid_custom_clamped"];
    let parsed_clamped = Designs::parse(clamped["raw_json"].as_str().unwrap()).unwrap();
    let clamped_exp = &clamped["expected"];
    assert_eq!(parsed_clamped.id, clamped_exp["id"].as_str().unwrap());
    assert_eq!(
        parsed_clamped.accent,
        parse_argb_hex(clamped_exp["accent_argb"].as_str().unwrap())
    );
    assert!((parsed_clamped.shade - clamped_exp["shade"].as_f64().unwrap()).abs() < 1e-12);

    // 4. All 9 invalid_fixtures
    let invalid = designs_v["invalid_fixtures"].as_array().unwrap();
    assert_eq!(invalid.len(), 9);
    for fix in invalid {
        let case_name = fix["case"].as_str().unwrap();
        let raw = fix["raw_json"].as_str().unwrap();
        let hint = fix["error_hint"].as_str().unwrap();
        let err = Designs::parse(raw)
            .expect_err(&format!("expected Designs::parse error for {case_name}"));
        assert!(
            err.contains(hint),
            "error for {case_name} ({err:?}) should contain hint {hint:?}"
        );
    }

    // 5. color_parsing
    for case in designs_v["color_parsing"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let expected = parse_argb_hex(case["argb"].as_str().unwrap());
        assert_eq!(Designs::try_color(input), Some(expected), "input={input}");
    }

    // 6. on_color
    for case in designs_v["on_color"].as_array().unwrap() {
        let bg = parse_argb_hex(case["bg"].as_str().unwrap());
        let expected_fg = parse_argb_hex(case["expected_fg"].as_str().unwrap());
        assert_eq!(Designs::on_color(bg), expected_fg, "bg=0x{bg:08X}");
    }
}

#[test]
fn golden_achievements_definitions_round_trip_and_import_data() {
    let vectors = load_golden_core();
    let ach_v = &vectors["achievements"];

    // 1. All 22 definitions
    let defs = ach_v["all_22_definitions"].as_array().unwrap();
    assert_eq!(defs.len(), 22);
    assert_eq!(AchievementBook::ALL.len(), 22);
    for (idx, exp) in defs.iter().enumerate() {
        let actual = &AchievementBook::ALL[idx];
        assert_eq!(actual.id, exp["id"].as_str().unwrap());
        assert_eq!(actual.title, exp["title"].as_str().unwrap());
        assert_eq!(actual.counter, exp["counter"].as_str().unwrap());
        assert_eq!(actual.goal, exp["goal"].as_i64().unwrap());
    }

    // 2. golden_achievements_json file round-trip
    let tmp = TempDir::new_private("golden-ach");
    let path = tmp.join("achievements.json");
    let golden_json = &ach_v["golden_achievements_json"];
    fs::write(&path, serde_json::to_string_pretty(golden_json).unwrap()).unwrap();

    let book = AchievementBook::new(Some(path));
    for (k, v) in golden_json["Counters"].as_object().unwrap() {
        assert_eq!(book.value(k), v.as_i64().unwrap(), "counter {k}");
    }
    for (id, ts_val) in golden_json["Unlocked"].as_object().unwrap() {
        assert!(book.is_unlocked_id(id), "expected {id} unlocked");
        let ach = AchievementBook::ALL.iter().find(|a| a.id == id).unwrap();
        assert_eq!(
            book.unlocked_at(ach),
            Some(Timestamp::from_second(ts_val.as_i64().unwrap()).unwrap())
        );
    }
    assert_eq!(
        book.streak_day(),
        golden_json["StreakDay"].as_str()
    );
    assert_eq!(serde_json::to_value(book.export_data()).unwrap(), *golden_json);

    // 3. sync_merge_case schema deserialization, AchievementsSync::merge & AchievementBook::import_data
    let merge_case = &ach_v["sync_merge_case"];
    let local_data: AchievementData = serde_json::from_value(merge_case["local"].clone()).unwrap();
    let remote_data: AchievementData = serde_json::from_value(merge_case["remote"].clone()).unwrap();
    let expected_merged: AchievementData =
        serde_json::from_value(merge_case["expected_merged"].clone()).unwrap();
    let actual_merged = AchievementsSync::merge(&local_data, Some(&remote_data));
    assert_eq!(actual_merged, expected_merged);
    assert_eq!(AchievementsSync::merge(&local_data, None), local_data);

    assert_eq!(local_data.counters.get("songs").copied(), Some(45));
    assert_eq!(local_data.counters.get("timers").copied(), Some(10));
    assert_eq!(local_data.unlocked.get("timer-10").copied(), Some(1761550000));
    assert_eq!(local_data.streak_day.as_deref(), Some("2026-10-27"));

    assert_eq!(remote_data.counters.get("songs").copied(), Some(102));
    assert_eq!(remote_data.counters.get("timers").copied(), Some(4));
    assert_eq!(remote_data.unlocked.get("timer-10").copied(), Some(1761540000));
    assert_eq!(remote_data.unlocked.get("songs-100").copied(), Some(1761560000));
    assert_eq!(remote_data.streak_day.as_deref(), Some("2026-10-28"));

    assert_ne!(local_data, remote_data);
    assert_eq!(serde_json::to_value(&expected_merged).unwrap(), merge_case["expected_merged"]);

    let mut local_book = AchievementBook::new(None);
    assert!(local_book.import_data(&local_data));
    assert!(!local_book.import_data(&local_data));
    assert_eq!(local_book.value("songs"), 45);
    assert_eq!(local_book.value("timers"), 10);
    assert!(local_book.is_unlocked_id("timer-10"));
    assert_eq!(local_book.streak_day(), Some("2026-10-27"));
    assert_eq!(local_book.export_data(), local_data);
    assert_eq!(serde_json::to_value(local_book.export_data()).unwrap(), merge_case["local"]);

    let mut remote_book = AchievementBook::new(None);
    assert!(remote_book.import_data(&remote_data));
    assert!(!remote_book.import_data(&remote_data));
    assert_eq!(remote_book.value("songs"), 102);
    assert_eq!(remote_book.value("timers"), 4);
    assert!(remote_book.is_unlocked_id("songs-100"));
    assert_eq!(remote_book.streak_day(), Some("2026-10-28"));
    assert_eq!(remote_book.export_data(), remote_data);
    assert_eq!(serde_json::to_value(remote_book.export_data()).unwrap(), merge_case["remote"]);

    assert!(local_book.import_data(&expected_merged));
    assert_eq!(local_book.export_data(), expected_merged);
}

#[test]
fn golden_calculator_valid_invalid_and_format() {
    let vectors = load_golden_core();
    let calc_v = &vectors["calculator"];

    let valid = calc_v["valid"].as_array().unwrap();
    assert_eq!(valid.len(), 32);
    for case in valid {
        let input = case["input"].as_str().unwrap();
        let expected = case["expected"].as_f64().unwrap();
        let tol = case["tolerance"].as_f64().unwrap_or(1e-12);
        let actual = Calculator::evaluate(Some(input))
            .unwrap_or_else(|| panic!("expected valid result for {input:?}"));
        assert!(
            (actual - expected).abs() <= tol,
            "input={input:?}: got {actual}, expected {expected} (tol={tol})"
        );
    }

    let invalid = calc_v["invalid"].as_array().unwrap();
    assert_eq!(invalid.len(), 10);
    for case in invalid {
        let input = case.as_str().unwrap();
        assert_eq!(
            Calculator::evaluate(Some(input)),
            None,
            "expected None for invalid input {input:?}"
        );
    }

    let format_cases = calc_v["format"].as_array().unwrap();
    assert_eq!(format_cases.len(), 7);
    for case in format_cases {
        let val = case["value"].as_f64().unwrap();
        let expected = case["expected"].as_str().unwrap();
        assert_eq!(Calculator::format(val), expected, "value={val}");
    }
}

#[test]
fn golden_reminders_en_de_clock_invalid_dst_and_describe() {
    let vectors = load_golden_core();
    let rem_v = &vectors["reminders"];
    let now_utc: Timestamp = rem_v["now_utc"].as_str().unwrap().parse().unwrap();
    let utc = TimeZone::UTC;
    let zurich = TimeZone::get("Europe/Zurich").unwrap();

    // 1. relative_en_de (10)
    let rel = rem_v["relative_en_de"].as_array().unwrap();
    assert_eq!(rel.len(), 10);
    for case in rel {
        let input = case["input"].as_str().unwrap();
        let exp_due: Timestamp = case["due_utc"].as_str().unwrap().parse().unwrap();
        let exp_text = case["text"].as_str().unwrap();
        let parsed = ReminderParser::try_parse(Some(input), now_utc, &utc)
            .unwrap_or_else(|| panic!("failed to parse relative reminder {input:?}"));
        assert_eq!(parsed.due, exp_due, "due mismatch for {input:?}");
        assert_eq!(parsed.text, exp_text, "text mismatch for {input:?}");
    }

    // 2. clock_en_de (13)
    let clock = rem_v["clock_en_de"].as_array().unwrap();
    assert_eq!(clock.len(), 13);
    for case in clock {
        let input = case["input"].as_str().unwrap();
        let exp_due: Timestamp = case["due_utc"].as_str().unwrap().parse().unwrap();
        let exp_text = case["text"].as_str().unwrap();
        let parsed = ReminderParser::try_parse(Some(input), now_utc, &utc)
            .unwrap_or_else(|| panic!("failed to parse clock reminder {input:?}"));
        assert_eq!(parsed.due, exp_due, "due mismatch for {input:?}");
        assert_eq!(parsed.text, exp_text, "text mismatch for {input:?}");
    }

    // 3. invalid (12)
    let invalid = rem_v["invalid"].as_array().unwrap();
    assert_eq!(invalid.len(), 12);
    for case in invalid {
        let input = case.as_str().unwrap();
        assert_eq!(
            ReminderParser::try_parse(Some(input), now_utc, &utc),
            None,
            "expected None for invalid reminder {input:?}"
        );
    }

    // 4. dst_europe_zurich (2)
    let dst = rem_v["dst_europe_zurich"].as_array().unwrap();
    assert_eq!(dst.len(), 2);
    for case in dst {
        let case_now: Timestamp = case["now_utc"].as_str().unwrap().parse().unwrap();
        let input = case["input"].as_str().unwrap();
        let exp_due: Timestamp = case["expected_due_utc"].as_str().unwrap().parse().unwrap();
        let parsed = ReminderParser::try_parse(Some(input), case_now, &zurich)
            .unwrap_or_else(|| panic!("failed DST case {input:?} at {case_now}"));
        assert_eq!(parsed.due, exp_due, "DST due mismatch for {input:?}");
    }

    // 5. describe_utc (5)
    let describe = rem_v["describe_utc"].as_array().unwrap();
    assert_eq!(describe.len(), 5);
    for case in describe {
        let mins = case["minutes_ahead"].as_i64().unwrap();
        let expected = case["expected"].as_str().unwrap();
        let due = now_utc + SignedDuration::from_mins(mins);
        assert_eq!(
            ReminderParser::describe(due, now_utc, &utc),
            expected,
            "minutes_ahead={mins}"
        );
    }
}

#[test]
fn golden_motion_and_audio_springs_cover_math_and_level_envelope() {
    let vectors = load_golden_core();
    let ma_v = &vectors["motion_and_audio"];

    // 1. spring_ease (5 curves)
    let ease_v = ma_v["spring_ease"].as_object().unwrap();
    assert_eq!(ease_v.len(), 5);
    for (name, points_val) in ease_v {
        let spring = match name.as_str() {
            "Bouncy" => Spring::bouncy_with(SpringConfig::default()),
            "Snappy" => Spring::snappy_with(SpringConfig::default()),
            "Smooth" => Spring::smooth(),
            "Bounce0_Bouncy" => Spring::bouncy_with(SpringConfig::new(0.0, false)),
            "Jelly_Bouncy" => Spring::bouncy_with(SpringConfig::new(1.0, true)),
            other => panic!("unexpected spring_ease curve {other}"),
        };
        for (t_str, exp_val) in points_val.as_object().unwrap() {
            let t: f64 = t_str.parse().unwrap();
            let exp = exp_val.as_f64().unwrap();
            let got = spring.ease(t);
            assert!(
                (got - exp).abs() < 1e-9,
                "curve {name} at t={t}: got {got}, expected {exp}"
            );
        }
    }

    // 2. spring_value_trajectories (4 cases)
    let traj_v = &ma_v["spring_value_trajectories"];
    let dt = traj_v["dt"].as_f64().unwrap();
    let initial = traj_v["initial"].as_f64().unwrap();
    let target = traj_v["target"].as_f64().unwrap();
    let response = traj_v["response"].as_f64().unwrap();
    let cases = traj_v["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 4);

    for case in cases {
        let name = case["name"].as_str().unwrap();
        let damping = case["damping"].as_f64().unwrap();
        let bounce = case["bounce"].as_f64().unwrap();
        let jelly = case["jelly"].as_bool().unwrap();
        let expected_settled_step = case["settled_step"].as_u64().unwrap() as usize;
        let expected_settled_secs = case["settled_seconds"].as_f64().unwrap();
        let expected_peak = case["peak"].as_f64().unwrap();

        let checkpoints: BTreeMap<usize, (f64, f64, bool)> = case["checkpoints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["step"].as_u64().unwrap() as usize,
                    (
                        c["value"].as_f64().unwrap(),
                        c["velocity"].as_f64().unwrap(),
                        c["settled"].as_bool().unwrap(),
                    ),
                )
            })
            .collect();

        let mut sv = SpringValue::new(initial);
        sv.retarget_with(target, response, damping, SpringConfig::new(bounce, jelly));

        let mut peak = sv.value;
        let mut first_settled_step = None;
        for step in 1..=500 {
            let settled = sv.step(dt);
            peak = peak.max(sv.value);
            if settled && first_settled_step.is_none() {
                first_settled_step = Some(step);
            }
            if let Some(&(exp_val, exp_vel, exp_settled)) = checkpoints.get(&step) {
                assert!(
                    (sv.value - exp_val).abs() < 1e-6,
                    "{name} step {step} value: got {}, exp {exp_val}",
                    sv.value
                );
                assert!(
                    (sv.velocity - exp_vel).abs() < 1e-6,
                    "{name} step {step} velocity: got {}, exp {exp_vel}",
                    sv.velocity
                );
                assert_eq!(
                    sv.is_settled, exp_settled,
                    "{name} step {step} settled mismatch"
                );
            }
            if first_settled_step.is_some()
                && step >= *checkpoints.keys().max().unwrap_or(&0)
            {
                break;
            }
        }

        let got_settled_step = first_settled_step.expect("spring did not settle");
        assert_eq!(got_settled_step, expected_settled_step, "{name} settled_step");
        assert!(
            (got_settled_step as f64 * dt - expected_settled_secs).abs() < 1e-5,
            "{name} settled_seconds"
        );
        assert!(
            (peak - expected_peak).abs() < 1e-6,
            "{name} peak: got {peak}, exp {expected_peak}"
        );
    }

    // 3. cover_math
    let cm_v = &ma_v["cover_math"];
    let mut grad = Vec::with_capacity(24 * 24 * 4);
    for y in 0..24 {
        for x in 0..24 {
            grad.push(((x * 10 + y * 2) % 256) as u8);
            grad.push(((y * 10) % 256) as u8);
            grad.push((((23 - x) * 10) % 256) as u8);
            grad.push(255u8);
        }
    }
    let grad_orig = grad.clone();
    let lum = CoverMath::backdrop(&mut grad);
    let gexp = &cm_v["gradient_expected"];
    assert!((lum - gexp["luminance"].as_f64().unwrap()).abs() < 1e-9);
    assert!((CoverMath::shade_for(lum) - gexp["shade"].as_f64().unwrap()).abs() < 1e-9);

    let exp_first4: Vec<u8> = gexp["first_4_pixels_bgra"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    assert_eq!(&grad[..16], exp_first4.as_slice());

    let exp_12_12: Vec<u8> = gexp["pixel_12_12_bgra"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let idx_12_12 = (12 * 24 + 12) * 4;
    assert_eq!(&grad[idx_12_12..idx_12_12 + 4], exp_12_12.as_slice());

    let exp_accent: Vec<u8> = gexp["accent_rgb"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let (ar, ag, ab) = CoverMath::accent(&grad_orig);
    assert_eq!([ar, ag, ab], exp_accent.as_slice());

    // solid red
    let red_px: Vec<u8> = cm_v["solid_red_bgra"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let mut red_buf = red_px.repeat(24 * 24);
    let red_lum = CoverMath::backdrop(&mut red_buf);
    let red_exp = &cm_v["solid_red_expected"];
    assert!((red_lum - red_exp["luminance"].as_f64().unwrap()).abs() < 1e-9);
    assert!((CoverMath::shade_for(red_lum) - red_exp["shade"].as_f64().unwrap()).abs() < 1e-9);
    let exp_red_acc: Vec<u8> = red_exp["accent_rgb"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let (rr, rg, rb) = CoverMath::accent(&red_px.repeat(24 * 24));
    assert_eq!([rr, rg, rb], exp_red_acc.as_slice());

    // neutral grey
    let grey_px: Vec<u8> = cm_v["neutral_grey_bgra"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let exp_grey_acc: Vec<u8> = cm_v["neutral_grey_expected"]["accent_rgb"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let (gr, gg, gb) = CoverMath::accent(&grey_px.repeat(24 * 24));
    assert_eq!([gr, gg, gb], exp_grey_acc.as_slice());

    // 4. level_envelope (LevelEnvelope has no public peak() getter; verify expected_bars_4)
    let le_v = &ma_v["level_envelope"];
    let env = LevelEnvelope::new();
    for rms in le_v["rms_sequence"].as_array().unwrap() {
        env.push(rms.as_f64().unwrap() as f32);
    }
    let exp_bars = le_v["expected_bars_4"].as_array().unwrap();
    assert_eq!(exp_bars.len(), 4);
    for (bar_idx, exp_v) in exp_bars.iter().enumerate() {
        let got = env.bar(bar_idx, 4);
        let exp = exp_v.as_f64().unwrap() as f32;
        assert!(
            (got - exp).abs() < 1e-5,
            "bar {bar_idx}: got {got}, expected {exp}"
        );
    }
}

#[tokio::test]
async fn golden_focumon_link_valid_rejected_and_safe_image() {
    let vectors = load_golden_core();
    let fl_v = &vectors["focumon_link"];
    assert_eq!(fl_v["port_default"].as_u64().unwrap(), FocumonLink::DEFAULT_PORT as u64);
    assert_eq!(fl_v["route_path"].as_str().unwrap(), FocumonLink::ROUTE_PATH);
    assert_eq!(
        fl_v["required_header"].as_str().unwrap(),
        format!("{}: 1", FocumonLink::HEADER)
    );

    // 1. safe_image_cases (11)
    let safe_cases = fl_v["safe_image_cases"].as_array().unwrap();
    assert_eq!(safe_cases.len(), 11);
    for case in safe_cases {
        let url = case["url"].as_str().unwrap();
        let allowed = case["allowed"].as_bool().unwrap();
        assert_eq!(
            Focumon::safe_image(Some(url)).is_some(),
            allowed,
            "safe_image mismatch for {url}"
        );
    }

    // 2. Live FocumonLink::try_start(0) for valid_cases + rejected_cases
    let link = FocumonLink::try_start(0).expect("start FocumonLink on ephemeral port");
    let port = link.port();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    link.on_updated(move |st| {
        let _ = tx.send(st);
    });
    let gone_flag = Arc::new(AtomicBool::new(false));
    let gf = Arc::clone(&gone_flag);
    link.on_gone(move || {
        gf.store(true, Ordering::SeqCst);
    });

    for case in fl_v["valid_cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let method = case["method"].as_str().unwrap();
        let target = case["target"].as_str().unwrap();
        let host = case["host"]
            .as_str()
            .unwrap()
            .replace(":47631", &format!(":{port}"));
        let origin = case["origin"].as_str().unwrap();
        let mark = case["x_holm_focumon"].as_str().unwrap();
        let body = serde_json::to_string(&case["body"]).unwrap();
        let raw = format!(
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nX-Holm-Focumon: {mark}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let resp = send_raw_http(port, raw.as_bytes()).await;
        let status_line = String::from_utf8_lossy(&resp)
            .split("\r\n")
            .next()
            .unwrap_or("")
            .to_string();
        let expected_status = case["expected_http_status"].as_u64().unwrap();
        assert!(
            status_line.starts_with(&format!("HTTP/1.1 {expected_status}")),
            "{name}: got {status_line:?}, expected {expected_status}"
        );

        if case.get("expected_gone").and_then(|v| v.as_bool()) == Some(true) {
            assert!(gone_flag.load(Ordering::SeqCst), "{name}: expected on_gone");
        } else {
            let st = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
                .await
                .expect("on_updated timeout")
                .expect("on_updated channel closed");
            let expected_phase = match case["expected_phase"].as_str().unwrap() {
                "Focus" => FocumonPhase::Focus,
                "Break" => FocumonPhase::Break,
                "Idle" => FocumonPhase::Idle,
                other => panic!("unexpected phase {other}"),
            };
            assert_eq!(st.phase, expected_phase, "{name}");
            assert_eq!(
                st.counts_down,
                case["expected_counts_down"].as_bool().unwrap(),
                "{name}"
            );
            assert_eq!(
                st.monster,
                case["expected_monster"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(
                st.image_url.as_deref(),
                case["expected_image_url"].as_str(),
                "{name}"
            );
        }
    }

    let rejected = fl_v["rejected_cases"].as_array().unwrap();
    assert_eq!(rejected.len(), 8);
    for case in rejected {
        let name = case["name"].as_str().unwrap();
        let method = case["method"].as_str().unwrap();
        let target = case["target"].as_str().unwrap();
        let host = case["host"]
            .as_str()
            .unwrap()
            .replace(":47631", &format!(":{port}"));
        let mut raw = format!("{method} {target} HTTP/1.1\r\nHost: {host}\r\n");
        if let Some(origin) = case["origin"].as_str() {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(mark) = case["x_holm_focumon"].as_str() {
            raw.push_str(&format!("X-Holm-Focumon: {mark}\r\n"));
        }
        if let Some(cl) = case.get("content_length").and_then(|v| v.as_u64()) {
            raw.push_str(&format!("Content-Length: {cl}\r\n\r\n"));
            raw.push_str(&"x".repeat(cl as usize));
        } else {
            let body = case["body"].as_str().unwrap_or("");
            if !body.is_empty() || method == "POST" {
                raw.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
            } else {
                raw.push_str("\r\n");
            }
        }
        let resp = send_raw_http(port, raw.as_bytes()).await;
        let status_line = String::from_utf8_lossy(&resp)
            .split("\r\n")
            .next()
            .unwrap_or("")
            .to_string();
        let expected_status = case["expected_http_status"].as_u64().unwrap();
        assert!(
            status_line.starts_with(&format!("HTTP/1.1 {expected_status}")),
            "{name}: got {status_line:?}, expected {expected_status}"
        );
    }

    link.stop();
}

#[tokio::test]
async fn golden_updates_release_json_and_pe_zip_expectations() {
    let vectors = load_golden_core();
    let upd_v = &vectors["updates"];

    // 1. valid_github_release_json vs valid_expected_release
    let raw_json = serde_json::to_vec(&upd_v["valid_github_release_json"]).unwrap();
    let svc = UpdateService::new();
    let current = VersionTuple::new(2, 4, 2, 0);
    let release = svc
        .parse_release_json(&raw_json, &current)
        .unwrap()
        .expect("expected update release");

    let exp = &upd_v["valid_expected_release"];
    assert_eq!(
        release.version,
        VersionTuple::parse(exp["Version"].as_str().unwrap()).unwrap()
    );
    assert_eq!(release.tag, exp["Tag"].as_str().unwrap());
    assert_eq!(release.release_url, exp["ReleaseUrl"].as_str().unwrap());
    assert_eq!(release.download_url, exp["DownloadUrl"].as_str().unwrap());
    assert_eq!(release.size, exp["Size"].as_i64().unwrap());
    assert_eq!(release.sha256, exp["Sha256"].as_str().unwrap());

    // 2. End-to-end loopback check + download using PeFixtureBuilder & ZipFixtureBuilder
    let pe_exp = &upd_v["pe_validation_expectations"];
    let target_ver = release.version;
    let valid_pe = PeFixtureBuilder::new(
        target_ver,
        pe_exp["version_info_product_name"].as_str().unwrap(),
    )
    .machine(
        u16::from_str_radix(
            pe_exp["coff_machine_amd64"]
                .as_str()
                .unwrap()
                .trim_start_matches("0x"),
            16,
        )
        .unwrap(),
    )
    .subsystem(pe_exp["optional_header_subsystem_windows_gui"].as_u64().unwrap() as u16)
    .build();
    let zip_bytes = ZipFixtureBuilder::valid_holm_zip(&valid_pe);
    let sha_hex: String = Sha256::digest(&zip_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    let rel_template = upd_v["valid_github_release_json"].clone();
    let server = LoopbackHttpServer::start_with_handler({
        let zip_c = zip_bytes.clone();
        let sha_c = sha_hex.clone();
        move |req| {
            let host = req.header("Host").unwrap_or("127.0.0.1");
            if req.path == "/latest" {
                let mut rel_json = rel_template.clone();
                let dl = format!(
                    "http://{host}/releases/download/v2.5.0/Holm-2.5.0-win-x64.zip"
                );
                let asset = &mut rel_json["assets"][0];
                asset["size"] = Value::from(zip_c.len() as u64);
                asset["digest"] = Value::from(format!("sha256:{sha_c}"));
                asset["browser_download_url"] = Value::from(dl);
                ScriptedResponse::json(200, rel_json.to_string())
            } else {
                ScriptedResponse::ok(zip_c.clone())
                    .with_header("Content-Type", "application/zip")
            }
        }
    })
    .await;

    let loopback_svc = UpdateService::with_endpoints(server.base_url(), server.url("/latest"));
    let checked = loopback_svc
        .check_async(&current)
        .await
        .unwrap()
        .expect("loopback release");
    let staging = TempDir::new("golden-upd-stage");
    let exe_path = loopback_svc
        .download_async(&checked, staging.path(), None)
        .await
        .unwrap();
    assert!(pe_check::validate_holm_executable(&exe_path, &target_ver).is_ok());

    // 3. PE expectations negative cases via PeFixtureBuilder
    let dll_flag = u16::from_str_radix(
        pe_exp["coff_characteristics_must_exclude_dll"]
            .as_str()
            .unwrap()
            .trim_start_matches("0x"),
        16,
    )
    .unwrap();
    assert!(matches!(
        pe_check::inspect_pe_bytes(
            &PeFixtureBuilder::for_holm(target_ver)
                .characteristics(dll_flag)
                .build()
        ),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&PeFixtureBuilder::for_holm(target_ver).x86().build()),
        Err(PeError::NotWin64Gui)
    ));
    assert!(matches!(
        pe_check::inspect_pe_bytes(&PeFixtureBuilder::for_holm(target_ver).console().build()),
        Err(PeError::NotWin64Gui)
    ));
    let info = pe_check::inspect_pe_bytes(&valid_pe).unwrap();
    assert_eq!(info.file_version, target_ver);
    assert_eq!(info.product_name.as_deref(), Some("Holm"));

    // 4. ZIP limit expectations via ZipFixtureBuilder
    let zip_limits = &pe_exp["zip_limits"];
    assert_eq!(
        UpdateService::MAX_DOWNLOAD_BYTES,
        zip_limits["max_download_bytes"].as_i64().unwrap()
    );
    assert_eq!(
        UpdateService::MAX_EXECUTABLE_BYTES,
        zip_limits["max_executable_bytes"].as_u64().unwrap()
    );
    assert_eq!(
        UpdateService::MAX_ENTRIES,
        zip_limits["max_entries"].as_u64().unwrap() as usize
    );
    assert_eq!(
        UpdateService::MAX_EXTRA_ENTRY_BYTES,
        zip_limits["max_extra_entry_bytes"].as_u64().unwrap()
    );

    let sym = ZipFixtureBuilder::symlink_zip("Holm.exe", "/etc/passwd");
    assert!(
        UpdateService::validate_zip_archive(&mut ZipArchive::new(Cursor::new(&sym)).unwrap())
            .is_err()
    );
    let slip = ZipFixtureBuilder::zip_slip(&valid_pe);
    assert!(
        UpdateService::validate_zip_archive(&mut ZipArchive::new(Cursor::new(&slip)).unwrap())
            .is_err()
    );
    let too_many = ZipFixtureBuilder::too_many_entries(
        &valid_pe,
        zip_limits["max_entries"].as_u64().unwrap() as usize + 1,
    );
    assert!(
        UpdateService::validate_zip_archive(&mut ZipArchive::new(Cursor::new(&too_many)).unwrap())
            .is_err()
    );
    let dup = ZipFixtureBuilder::new()
        .add_file("Holm.exe", valid_pe.clone())
        .add_duplicate_entry("Holm.exe", valid_pe)
        .build();
    assert!(
        UpdateService::validate_zip_archive(&mut ZipArchive::new(Cursor::new(&dup)).unwrap())
            .is_err()
    );
}


// ============================================================================
// E2E-M3 Golden Crypto & Sharing Interop (`golden_crypto_vectors.json`)
// ============================================================================

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn golden_crypto_share_code_relay_link_and_secure_channel() {
    let vectors = load_golden_crypto();

    // 1. ShareCode (3 cases)
    let sc_cases = vectors["share_code"]["cases"].as_array().unwrap();
    assert_eq!(sc_cases.len(), 3);
    for case in sc_cases {
        let name = case["name"].as_str().unwrap();
        let secret = hex::decode(case["secret_hex"].as_str().unwrap()).unwrap();
        let formatted = ShareCode::format(&secret).unwrap();
        assert_eq!(formatted, case["formatted_code"].as_str().unwrap(), "{name}");
        assert_eq!(
            hex::encode(ShareCode::key(&secret).unwrap().as_slice()),
            case["transfer_key_hex"].as_str().unwrap(),
            "{name} key"
        );
        assert_eq!(
            hex::encode(ShareCode::relay_token(&secret).unwrap()),
            case["relay_token_hex"].as_str().unwrap(),
            "{name} relay_token"
        );
        if let Some(try_in) = case.get("try_find_input").and_then(|v| v.as_str()) {
            let (found_secret, found_code) = ShareCode::try_find(Some(try_in)).unwrap();
            assert_eq!(found_secret.as_slice(), secret.as_slice());
            assert_eq!(found_code, formatted);
        }
    }

    // 2. RelayLink constants and loopback handshake wire format
    let rl_v = &vectors["relay_link"];
    assert_eq!(RelayLink::DEFAULT_HOST, rl_v["default_host"].as_str().unwrap());
    assert_eq!(RelayLink::DEFAULT_PORT, rl_v["default_port"].as_u64().unwrap() as u16);
    assert_eq!(
        RelayLink::MAX_REPLY_BYTES,
        rl_v["max_reply_line_chars"].as_u64().unwrap() as usize
    );

    let rl_token = hex::decode(rl_v["token_hex"].as_str().unwrap()).unwrap();
    let expected_wire_prefix = format!("please relay {} for side ", rl_v["token_hex"].as_str().unwrap());
    assert!(
        rl_v["handshake_wire_ascii"]
            .as_str()
            .unwrap()
            .starts_with(&expected_wire_prefix)
    );
    assert_eq!(
        hex::decode(rl_v["handshake_wire_hex"].as_str().unwrap()).unwrap(),
        rl_v["handshake_wire_ascii"].as_str().unwrap().as_bytes()
    );

    let srv = LoopbackTcpServer::bind().await.unwrap();
    let port = srv.port();
    let reply_bytes = rl_v["expected_reply_ascii"].as_str().unwrap().as_bytes().to_vec();
    let srv_task = tokio::spawn(async move { srv.accept_and_exchange(&reply_bytes).await.unwrap() });
    let cancel = CancelToken::new();
    let _lg = LoopbackGuard::enabled();
    let stream = RelayLink::connect("127.0.0.1", port, &rl_token, &cancel)
        .await
        .expect("RelayLink loopback handshake");
    drop(stream);
    let captured_wire = srv_task.await.unwrap();
    let captured_str = String::from_utf8(captured_wire).unwrap();
    assert!(captured_str.starts_with(&expected_wire_prefix));
    assert!(captured_str.ends_with('\n'));
    let side_part = captured_str
        .strip_prefix(&expected_wire_prefix)
        .unwrap()
        .strip_suffix('\n')
        .unwrap();
    assert_eq!(side_part.len(), 16);
    assert!(side_part.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

    // 3. SecureChannel constants, decryption of golden wire frames, and deterministic encryption
    let chan_v = &vectors["secure_channel"];
    assert_eq!(
        SecureChannel::MAX_PLAINTEXT,
        chan_v["max_plaintext"].as_u64().unwrap() as usize
    );
    assert_eq!(
        SecureChannel::TAG_SIZE,
        chan_v["tag_size"].as_u64().unwrap() as usize
    );
    let key = hex::decode(chan_v["key_hex"].as_str().unwrap()).unwrap();
    let frames = chan_v["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 3);

    // Direction 1 (initiator -> responder): frames 0 and 1
    let (init_io, mut init_raw) = tokio::io::duplex(4096);
    let init_chan = SecureChannel::new(init_io, &key, true, None, true).unwrap();
    let (resp_io, mut resp_raw) = tokio::io::duplex(4096);
    let resp_chan = SecureChannel::new(resp_io, &key, false, None, true).unwrap();

    for frame in frames {
        let dir = frame["direction"].as_u64().unwrap();
        let pt_expected = hex::decode(frame["plaintext_hex"].as_str().unwrap()).unwrap();
        let wire_expected = hex::decode(frame["wire_frame_hex"].as_str().unwrap()).unwrap();

        if dir == 1 {
            // Verify initiator encrypts to exact golden wire_frame_hex
            init_chan.send(&pt_expected).await.unwrap();
            let mut got_wire = vec![0u8; wire_expected.len()];
            init_raw.read_exact(&mut got_wire).await.unwrap();
            assert_eq!(got_wire, wire_expected, "initiator encrypt dir=1");

            // Verify responder decrypts golden wire_frame_hex to exact plaintext
            resp_raw.write_all(&wire_expected).await.unwrap();
            let got_pt = resp_chan.receive().await.unwrap();
            assert_eq!(got_pt, pt_expected, "responder decrypt dir=1");
            assert_eq!(
                String::from_utf8(got_pt).unwrap(),
                frame["plaintext_utf8"].as_str().unwrap()
            );
        } else {
            assert_eq!(dir, 2);
            // Verify responder encrypts to exact golden wire_frame_hex
            resp_chan.send(&pt_expected).await.unwrap();
            let mut got_wire = vec![0u8; wire_expected.len()];
            resp_raw.read_exact(&mut got_wire).await.unwrap();
            assert_eq!(got_wire, wire_expected, "responder encrypt dir=2");

            // Verify initiator decrypts golden wire_frame_hex to exact plaintext
            init_raw.write_all(&wire_expected).await.unwrap();
            let got_pt = init_chan.receive().await.unwrap();
            assert_eq!(got_pt, pt_expected, "initiator decrypt dir=2");
            assert_eq!(
                String::from_utf8(got_pt).unwrap(),
                frame["plaintext_utf8"].as_str().unwrap()
            );
        }
    }
}

#[test]
fn golden_crypto_nearby_service_ecdh_sas_and_spki() {
    let vectors = load_golden_crypto();
    let nb = &vectors["nearby_service"];

    assert_eq!(
        NearbyService::DEFAULT_DISCOVERY_PORT,
        nb["default_discovery_port"].as_u64().unwrap() as u16
    );
    let pkt: Value = serde_json::from_str(nb["discovery_packet_json"].as_str().unwrap()).unwrap();
    assert_eq!(pkt["App"].as_str(), Some(NearbyService::APP_NAME));
    assert_eq!(pkt["V"].as_i64(), Some(1));
    assert_eq!(pkt["T"].as_str(), Some("query"));
    assert_eq!(pkt["Id"].as_str(), Some("11111111-2222-3333-4444-555555555555"));
    assert_eq!(pkt["Name"].as_str(), Some("Alice-PC"));
    assert_eq!(pkt["Port"].as_i64(), Some(51234));

    let init_d = hex::decode(nb["initiator_d_hex"].as_str().unwrap()).unwrap();
    let resp_d = hex::decode(nb["responder_d_hex"].as_str().unwrap()).unwrap();
    let init_key = import_p256_private_raw(&init_d).unwrap();
    let resp_key = import_p256_private_raw(&resp_d).unwrap();

    let init_spki = export_p256_spki_der(&init_key).unwrap();
    let resp_spki = export_p256_spki_der(&resp_key).unwrap();
    assert_eq!(hex::encode(&init_spki), nb["initiator_spki_der_hex"].as_str().unwrap());
    assert_eq!(hex::encode(&resp_spki), nb["responder_spki_der_hex"].as_str().unwrap());

    let mut init_wire = (init_spki.len() as u16).to_be_bytes().to_vec();
    init_wire.extend_from_slice(&init_spki);
    assert_eq!(hex::encode(&init_wire), nb["initiator_wire_frame_hex"].as_str().unwrap());

    let mut resp_wire = (resp_spki.len() as u16).to_be_bytes().to_vec();
    resp_wire.extend_from_slice(&resp_spki);
    assert_eq!(hex::encode(&resp_wire), nb["responder_wire_frame_hex"].as_str().unwrap());

    let (shared_init, transcript_init, sas_init) =
        derive_lan_key_and_sas(&init_key, &init_spki, &resp_spki, true).unwrap();
    let (shared_resp, transcript_resp, sas_resp) =
        derive_lan_key_and_sas(&resp_key, &resp_spki, &init_spki, false).unwrap();

    assert_eq!(transcript_init, transcript_resp);
    assert_eq!(
        hex::encode(&transcript_init),
        nb["transcript_sha256_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(shared_init.as_slice()),
        nb["shared_key_hex"].as_str().unwrap()
    );
    assert_eq!(shared_init.as_slice(), shared_resp.as_slice());
    assert_eq!(sas_init, nb["sas_code"].as_str().unwrap());
    assert_eq!(sas_resp, nb["sas_code"].as_str().unwrap());
    assert_eq!(compute_sas(&transcript_init), nb["sas_code"].as_str().unwrap());

    for bad_key in [
        "secp256k1_spki_hex",
        "p256_with_trailing_byte_hex",
        "truncated_spki_hex",
    ] {
        let bad_bytes = hex::decode(nb["malformed_spki"][bad_key].as_str().unwrap()).unwrap();
        assert!(!SecurityGuards::is_p256_spki(&bad_bytes), "{bad_key}");
        assert!(
            SecurityGuards::import_p256_public_key(&bad_bytes).is_err(),
            "{bad_key}"
        );
    }
}

#[test]
fn golden_crypto_friends_identity_notes_and_invite() {
    let vectors = load_golden_crypto();
    let fr = &vectors["friends"];

    // 1. inbox_for_43_o_test
    let o_test = &fr["inbox_for_43_o_test"];
    assert_eq!(
        FriendIdentity::inbox_for(o_test["read_token"].as_str().unwrap()),
        o_test["topic"].as_str().unwrap()
    );

    // 2. Alice & Bob identities (v2 & legacy v1 read tokens, topics, friend_codes)
    let endpoints = InboxEndpoints::default();
    let alice_v = &fr["alice"];
    let alice_raw = import_p256_private_raw(&hex::decode(alice_v["d_hex"].as_str().unwrap()).unwrap()).unwrap();
    let alice_pkcs8 =
        import_p256_private_pkcs8(&hex::decode(alice_v["pkcs8_der_hex"].as_str().unwrap()).unwrap())
            .unwrap();
    assert_eq!(
        hex::encode(export_p256_spki_der(&alice_raw).unwrap()),
        alice_v["spki_der_hex"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(export_p256_spki_der(&alice_pkcs8).unwrap()),
        alice_v["spki_der_hex"].as_str().unwrap()
    );

    let alice = FriendIdentity::new_in(
        "Alice",
        alice_v["topic_v2"].as_str().unwrap(),
        Some(FriendIdentity::RELAY_SERVER),
        alice_pkcs8,
        endpoints.clone(),
    )
    .unwrap();
    assert_eq!(alice.public_key, alice_v["public_key_b64url"].as_str().unwrap());
    assert_eq!(alice.relay_read_token, alice_v["read_token_v2"].as_str().unwrap());
    assert_eq!(alice.topic, alice_v["topic_v2"].as_str().unwrap());
    assert_eq!(alice.friend_code(), alice_v["friend_code"].as_str().unwrap());

    let alice_legacy = FriendIdentity::new_in(
        "Alice",
        alice_v["legacy_topic_example"].as_str().unwrap(),
        Some(FriendIdentity::RELAY_SERVER),
        alice_raw,
        endpoints.clone(),
    )
    .unwrap();
    assert_eq!(
        alice_legacy.relay_read_token,
        alice_v["read_token_v1_for_legacy_topic"].as_str().unwrap()
    );

    let bob_v = &fr["bob"];
    let bob_pkcs8 =
        import_p256_private_pkcs8(&hex::decode(bob_v["pkcs8_der_hex"].as_str().unwrap()).unwrap())
            .unwrap();
    let bob = FriendIdentity::new_in(
        "Bob",
        bob_v["topic_v2"].as_str().unwrap(),
        None,
        bob_pkcs8,
        endpoints.clone(),
    )
    .unwrap();
    assert_eq!(bob.public_key, bob_v["public_key_b64url"].as_str().unwrap());
    assert_eq!(bob.relay_read_token, bob_v["read_token_v2"].as_str().unwrap());
    assert_eq!(bob.topic, bob_v["topic_v2"].as_str().unwrap());
    assert_eq!(bob.friend_code(), bob_v["friend_code"].as_str().unwrap());

    let parsed_alice = FriendIdentity::parse_friend_code_in(
        Some(alice_v["friend_code"].as_str().unwrap()),
        &endpoints,
        false,
    )
    .unwrap();
    assert_eq!(parsed_alice.name, "Alice");
    assert_eq!(parsed_alice.topic, alice.topic);
    assert_eq!(parsed_alice.key, alice.public_key);
    assert_eq!(parsed_alice.server.as_deref(), Some(FriendIdentity::RELAY_SERVER));

    // 3. FriendNotes::open_in on C#-produced wnf1 wire_text
    let fn_v = &fr["friend_notes"];
    let (opened_note, sender_key) = FriendNotes::open_in(
        &bob,
        fn_v["wire_text"].as_str().unwrap(),
        &endpoints,
        false,
    )
    .expect("open golden wnf1 note");
    assert_eq!(sender_key, alice.public_key);
    assert_eq!(opened_note.kind, FriendNoteKind::Chat);
    assert_eq!(opened_note.from, "Alice");
    assert_eq!(opened_note.sent, 1_764_280_000);
    assert_eq!(opened_note.text.as_deref(), Some("Hello Bob 👋"));
    assert_eq!(
        opened_note.message_id.as_deref(),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert_eq!(opened_note.nonce.as_deref(), Some("AQIDBAUGBwgJCgsM"));

    // 4. FriendInvite normalization, PBKDF2/HKDF derivation, deterministic seal_with_nonce & open
    let inv_v = &fr["friend_invite"];
    let canonical = inv_v["canonical_code"].as_str().unwrap();
    for norm in inv_v["ambiguous_normalization"].as_array().unwrap() {
        let input = norm["input"].as_str().unwrap();
        let expected = norm["normalized"].as_str().unwrap();
        assert_eq!(FriendInvite::find(Some(input)).as_deref(), Some(expected));
    }
    assert_eq!(FriendInvite::topic(canonical), inv_v["topic"].as_str().unwrap());
    assert_eq!(FriendInvite::proof(canonical), inv_v["proof_hex"].as_str().unwrap());

    let nonce_vec = hex::decode(inv_v["nonce_hex"].as_str().unwrap()).unwrap();
    let nonce: [u8; 12] = nonce_vec.try_into().unwrap();
    let expires = inv_v["expires_unix"].as_i64().unwrap();
    let sealed_invite =
        FriendInvite::seal_with_nonce(canonical, &alice.friend_code(), expires, nonce).unwrap();
    assert_eq!(sealed_invite, inv_v["sealed_card_wire"].as_str().unwrap());

    let opened_friend = FriendInvite::open(
        canonical,
        Some(&sealed_invite),
        expires - 10,
        &endpoints,
        false,
    )
    .expect("open golden hinv1 invite");
    assert_eq!(opened_friend, parsed_alice);
}

#[test]
fn golden_crypto_account_keys_vault_sync_and_chats() {
    let vectors = load_golden_crypto();
    let acc = &vectors["account"];

    // 1. Email normalization + NFD/NFC PBKDF2 equivalence
    let norm = AccountKeys::normalize_email(acc["email_raw"].as_str().unwrap());
    assert_eq!(norm, acc["email_normalized"].as_str().unwrap());

    let keys_nfd = AccountKeys::derive(
        acc["email_raw"].as_str().unwrap(),
        acc["password_nfd"].as_str().unwrap(),
    );
    let keys_nfc = AccountKeys::derive(
        acc["email_normalized"].as_str().unwrap(),
        acc["password_nfc"].as_str().unwrap(),
    );
    assert_eq!(keys_nfd.sign_in_secret(), acc["sign_in_secret"].as_str().unwrap());
    assert_eq!(keys_nfc.sign_in_secret(), acc["sign_in_secret"].as_str().unwrap());

    // 2. AccountVault unwrap_data_key, seal_with_nonce, open_section
    let uid = acc["uid"].as_str().unwrap();
    let unwrapped_dk =
        AccountVault::unwrap_data_key(&keys_nfd, uid, acc["wrapped_data_key"].as_str().unwrap())
            .unwrap();
    assert_eq!(
        hex::encode(unwrapped_dk.as_slice()),
        acc["data_key_hex"].as_str().unwrap()
    );

    let section = acc["section"].as_str().unwrap();
    let sec_nonce: [u8; 12] = hex::decode(acc["section_nonce_hex"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let plain_utf8 = acc["section_plaintext_utf8"].as_str().unwrap();
    let sealed_sec = AccountVault::seal_with_nonce(
        unwrapped_dk.as_slice(),
        plain_utf8.as_bytes(),
        &format!("data:{uid}/{section}"),
        sec_nonce,
    )
    .unwrap();
    assert_eq!(sealed_sec, acc["sealed_section"].as_str().unwrap());

    let opened_sec = AccountVault::open_section(
        &unwrapped_dk,
        uid,
        section,
        acc["sealed_section"].as_str().unwrap(),
    )
    .unwrap();
    assert_eq!(String::from_utf8(opened_sec).unwrap(), plain_utf8);

    // 3. ProfilePayload AccountJson::to_bytes parity
    let profile = ProfilePayload {
        name: Some("Léna".to_string()),
        status: Some("🎧 in focus".to_string()),
        color: Some("#0A84FF".to_string()),
        picture: None,
        stamp: 1_764_280_000,
    };
    assert_eq!(
        String::from_utf8(AccountJson::to_bytes(&profile).unwrap()).unwrap(),
        plain_utf8
    );

    // 4. IdentityPayload::fingerprint parity
    let alice_v = &vectors["friends"]["alice"];
    let alice_pkcs8_bytes = hex::decode(alice_v["pkcs8_der_hex"].as_str().unwrap()).unwrap();
    let id_payload = IdentityPayload {
        topic: alice_v["topic_v2"].as_str().unwrap().to_string(),
        server: Some(FriendIdentity::RELAY_SERVER.to_string()),
        key: STANDARD.encode(&alice_pkcs8_bytes),
        stamp: 0,
    };
    assert_eq!(
        id_payload.fingerprint().unwrap(),
        format!(
            "{}|{}",
            alice_v["topic_v2"].as_str().unwrap(),
            alice_v["public_key_b64url"].as_str().unwrap()
        )
    );

    // 5. account.json & chats.json sample round-trips
    let tmp = TempDir::new_private("golden-acc-chats");
    let acc_path = tmp.join("account.json");
    let acc_sample = acc["account_json_sample"].as_str().unwrap();
    fs::write(&acc_path, acc_sample).unwrap();
    let acc_file = AccountFile::load(&acc_path);
    assert_eq!(acc_file.email.as_deref(), Some("léna@example.com"));
    assert_eq!(acc_file.uid.as_deref(), Some(uid));
    assert_eq!(acc_file.last_sync, Some(1_764_280_000));
    let roundtrip_val: Value =
        serde_json::from_str(&serde_json::to_string(&acc_file).unwrap()).unwrap();
    let sample_val: Value = serde_json::from_str(acc_sample).unwrap();
    assert_eq!(roundtrip_val, sample_val);

    let chats_path = tmp.join("chats.json");
    let chats_sample = acc["chats_json_sample"].as_str().unwrap();
    fs::write(&chats_path, chats_sample).unwrap();
    let store = ChatStore::open(Some(&chats_path));
    let bob_key = vectors["friends"]["bob"]["public_key_b64url"].as_str().unwrap();
    let msgs = store.with(bob_key);
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].id, "0123456789abcdef0123456789abcdef");
    assert!(msgs[0].mine);
    assert_eq!(msgs[0].text, "Hello Bob 👋");
    assert_eq!(msgs[0].sent, 1_764_280_000);
    assert_eq!(msgs[0].state, ChatState::Sent);
    assert_eq!(msgs[0].my_reaction.as_deref(), Some("❤️"));
    assert_eq!(msgs[0].their_reaction, None);
    assert_eq!(msgs[0].gif, None);
    assert_eq!(store.unread(bob_key), 0);
}

#[test]
fn golden_crypto_unix_identity_platform_envelopes() {
    let vectors = load_golden_crypto();
    let uip = &vectors["unix_identity_platform"];

    let tmp = TempDir::new_private("golden-uip");
    let key_bytes = hex::decode(uip["secret_key_hex"].as_str().unwrap()).unwrap();
    let key_path = tmp.join("secret.key");
    fs::write(&key_path, &key_bytes).unwrap();
    SecurityGuards::set_private_permissions(&key_path);

    let plat = UnixIdentityPlatform::new(tmp.path());
    assert_eq!(plat.key_file(), key_path);

    // 1. friends_key_wrap
    let fk = &uip["friends_key_wrap"];
    assert_eq!(
        fk["entropy_ascii"].as_str().unwrap(),
        uip["dpapi_entropies"]["friends_key"].as_str().unwrap()
    );
    let fk_env = STANDARD.decode(fk["envelope_base64"].as_str().unwrap()).unwrap();
    let fk_plain = plat
        .unprotect(&fk_env, fk["entropy_ascii"].as_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(hex::encode(&fk_plain), fk["plaintext_pkcs8_hex"].as_str().unwrap());

    // 2. refresh_token_wrap
    let rt = &uip["refresh_token_wrap"];
    assert_eq!(
        rt["entropy_ascii"].as_str().unwrap(),
        uip["dpapi_entropies"]["account"].as_str().unwrap()
    );
    let rt_env = STANDARD.decode(rt["envelope_base64"].as_str().unwrap()).unwrap();
    let rt_plain = plat
        .unprotect(&rt_env, rt["entropy_ascii"].as_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(String::from_utf8(rt_plain).unwrap(), rt["plaintext_utf8"].as_str().unwrap());

    // 3. data_key_wrap
    let dk = &uip["data_key_wrap"];
    let dk_env = STANDARD.decode(dk["envelope_base64"].as_str().unwrap()).unwrap();
    let dk_plain = plat
        .unprotect(&dk_env, dk["entropy_ascii"].as_str().unwrap().as_bytes())
        .unwrap();
    assert_eq!(hex::encode(&dk_plain), dk["plaintext_hex"].as_str().unwrap());

    // 4. Unprotect account_json_sample fields via UnixIdentitySeal
    let acc_sample = vectors["account"]["account_json_sample"].as_str().unwrap();
    let acc_file: AccountFile = serde_json::from_str(acc_sample).unwrap();
    let seal = UnixIdentitySeal::new(tmp.path());
    use holm_core::sharing::IdentitySeal as _;
    let sealed_rt = STANDARD.decode(acc_file.refresh_token.unwrap()).unwrap();
    let sealed_dk = STANDARD.decode(acc_file.data_key.unwrap()).unwrap();
    assert_eq!(
        String::from_utf8(seal.unprotect(&sealed_rt, AccountService::ENTROPY).unwrap()).unwrap(),
        rt["plaintext_utf8"].as_str().unwrap()
    );
    assert_eq!(
        hex::encode(seal.unprotect(&sealed_dk, AccountService::ENTROPY).unwrap()),
        dk["plaintext_hex"].as_str().unwrap()
    );
}

#[test]
fn golden_crypto_gif_inspector_and_decoder_vectors() {
    let vectors = load_golden_crypto();
    let gif_v = &vectors["gif"];

    // 1. Limits parity
    let limits = &gif_v["limits"];
    // Holm 2.9.2 tightened the inspector (C# SecurityGuards.GifMaxSide / GifMaxWork). The vector
    // file was made from 2.9.1 and still lists 2048 and 120000000, so these two are checked here.
    assert_eq!(GifInspector::MAX_SIDE, 1024);
    assert_eq!(
        GifInspector::MAX_FRAMES as u64,
        limits["inspector_max_frames"].as_u64().unwrap()
    );
    assert_eq!(GifInspector::MAX_WORK, 40_000_000);
    assert_eq!(
        GifDecoder::MAX_FRAMES as u64,
        limits["decoder_max_frames"].as_u64().unwrap()
    );
    assert_eq!(
        GifDecoder::MAX_BYTES as u64,
        limits["decoder_max_bytes"].as_u64().unwrap()
    );
    assert_eq!(
        GifCache::MAX_DOWNLOAD as u64,
        limits["cache_max_download_bytes"].as_u64().unwrap()
    );
    assert_eq!(
        GifPlaybackState::MIN_FRAME_DELAY_MS as u64,
        limits["player_min_frame_delay_ms"].as_u64().unwrap()
    );

    // 2. Valid GIF87a & GIF89a
    for case in gif_v["valid"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = hex::decode(case["hex"].as_str().unwrap()).unwrap();
        let inspected = GifInspector::check(&bytes).unwrap_or_else(|| panic!("{name} check"));
        assert_eq!(inspected.width as u64, case["width"].as_u64().unwrap(), "{name}");
        assert_eq!(inspected.height as u64, case["height"].as_u64().unwrap(), "{name}");
        assert_eq!(inspected.frames as u64, case["frames"].as_u64().unwrap(), "{name}");

        let anim = GifDecoder::decode(&bytes, 320, 120).unwrap_or_else(|| panic!("{name} decode"));
        assert_eq!(anim.width as u64, case["width"].as_u64().unwrap(), "{name}");
        assert_eq!(anim.height as u64, case["height"].as_u64().unwrap(), "{name}");
        assert_eq!(anim.frames.len() as u64, case["frames"].as_u64().unwrap(), "{name}");
        if let Some(delays) = case.get("expected_delays_ms").and_then(|v| v.as_array()) {
            let exp: Vec<u32> = delays.iter().map(|d| d.as_u64().unwrap() as u32).collect();
            assert_eq!(anim.delays_ms, exp, "{name} delays");
        }
    }

    // 3. Trimmed / capped cases
    for case in gif_v["trimmed_or_capped"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = hex::decode(case["input_hex"].as_str().unwrap()).unwrap();
        if name == "pixel_work_bomb_2048x2048x35_caps_at_29_frames" {
            // Since 2.9.2 a 2048x2048 canvas is over the limit: refused, no longer capped.
            assert!(GifInspector::check(&bytes).is_none(), "{name}");
            assert!(GifDecoder::decode(&bytes, 320, 120).is_none(), "{name}");
            continue;
        }
        let inspected = GifInspector::check(&bytes).unwrap_or_else(|| panic!("{name} check"));
        if let Some(exp_frames) = case.get("expected_frames").and_then(|v| v.as_u64()) {
            assert_eq!(inspected.frames as u64, exp_frames, "{name}");
        }
        if case.get("expected_trimmed_ends_with_3b").and_then(|v| v.as_bool()) == Some(true) {
            assert_eq!(inspected.data.last().copied(), Some(0x3B), "{name} 0x3B");
        }
        if let Some(exp_insp) = case.get("expected_inspector_frames").and_then(|v| v.as_u64()) {
            assert_eq!(inspected.frames as u64, exp_insp, "{name} insp");
        }
        let anim = GifDecoder::decode(&bytes, 320, 120).unwrap_or_else(|| panic!("{name} decode"));
        if let Some(exp_dec) = case.get("expected_decoder_max_frames").and_then(|v| v.as_u64()) {
            assert!(anim.frames.len() <= exp_dec as usize, "{name} dec");
        }
        assert!(anim.bytes <= GifDecoder::MAX_BYTES, "{name} byte budget");
    }

    // 4. Rejected cases
    for case in gif_v["rejected"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let bytes = hex::decode(case["hex"].as_str().unwrap()).unwrap();
        assert!(GifInspector::check(&bytes).is_none(), "{name} should fail check");
        assert!(GifDecoder::decode(&bytes, 320, 120).is_none(), "{name} should fail decode");
    }
}

#[test]
fn golden_crypto_file_transfer_screen_stream_and_phone_share() {
    let vectors = load_golden_crypto();

    // 1. FileTransfer
    let ft_v = &vectors["file_transfer"];
    let ft_limits = &ft_v["limits"];
    assert_eq!(FileTransfer::MAX_FILES as u64, ft_limits["max_files"].as_u64().unwrap());
    assert_eq!(
        FileTransfer::MAX_TOTAL_BYTES as u64,
        ft_limits["max_total_bytes"].as_u64().unwrap()
    );
    assert_eq!(
        FileTransfer::MAX_TEXT_BYTES as u64,
        ft_limits["max_text_bytes"].as_u64().unwrap()
    );
    assert_eq!(
        FileTransfer::CHUNK_SIZE as u64,
        ft_limits["chunk_size"].as_u64().unwrap()
    );

    let offer_frame = hex::decode(ft_v["frames"]["offer_hex"].as_str().unwrap()).unwrap();
    assert_eq!(offer_frame[0], FileTransfer::OFFER);
    let offer = FileTransfer::parse_offer(&offer_frame[1..]).unwrap();
    assert_eq!(offer.sender, "Lena");
    assert!(!offer.is_text);
    assert_eq!(offer.files.len(), 2);
    assert_eq!(offer.files[0].name, "photo.jpg");
    assert_eq!(offer.files[0].size, 5);
    assert_eq!(offer.files[1].name, "empty.txt");
    assert_eq!(offer.files[1].size, 0);

    let text_frame = hex::decode(ft_v["frames"]["text_offer_hex"].as_str().unwrap()).unwrap();
    let text_offer = FileTransfer::parse_offer(&text_frame[1..]).unwrap();
    assert!(text_offer.is_text);
    assert_eq!(text_offer.files.len(), 1);
    assert_eq!(text_offer.files[0].name, "Beamed text.txt");
    assert_eq!(text_offer.files[0].size, 12);

    assert_eq!(
        hex::decode(ft_v["frames"]["answer_accept_hex"].as_str().unwrap()).unwrap(),
        vec![FileTransfer::ANSWER, 1]
    );
    assert_eq!(
        hex::decode(ft_v["frames"]["answer_decline_hex"].as_str().unwrap()).unwrap(),
        vec![FileTransfer::ANSWER, 0]
    );
    assert_eq!(
        hex::decode(ft_v["frames"]["data_hello_hex"].as_str().unwrap()).unwrap(),
        b"\x03hello".to_vec()
    );
    assert_eq!(
        hex::decode(ft_v["frames"]["done_hex"].as_str().unwrap()).unwrap(),
        vec![FileTransfer::DONE]
    );
    assert_eq!(
        hex::decode(ft_v["frames"]["received_hex"].as_str().unwrap()).unwrap(),
        vec![FileTransfer::RECEIVED]
    );
    assert_eq!(
        hex::decode(ft_v["frames"]["cancelled_hex"].as_str().unwrap()).unwrap(),
        vec![FileTransfer::CANCELLED]
    );

    for case in ft_v["safe_file_name"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let expected = case["expected"].as_str().unwrap();
        assert_eq!(FileTransfer::safe_file_name(Some(input)), expected, "input={input:?}");
    }

    // 2. ScreenStream
    let ss_v = &vectors["screen_stream"];
    let ss_frames = &ss_v["frames"];
    assert_eq!(
        hex::decode(ss_frames["watch_legacy_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::WATCH]
    );
    assert_eq!(
        hex::decode(ss_frames["watch_paced_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::WATCH, StreamProtocol::RECEIPTS]
    );
    assert_eq!(
        hex::decode(ss_frames["decline_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::NO]
    );
    assert_eq!(
        hex::decode(ss_frames["paced_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::PACED]
    );
    assert_eq!(
        hex::decode(ss_frames["ack_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::ACK]
    );
    assert_eq!(
        hex::decode(ss_frames["alive_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::ALIVE]
    );
    assert_eq!(
        hex::decode(ss_frames["end_hex"].as_str().unwrap()).unwrap(),
        vec![StreamProtocol::END]
    );
    assert_eq!(
        StreamProtocol::frame_message(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(),
        hex::decode(ss_frames["frame_sample_hex"].as_str().unwrap()).unwrap()
    );

    for case in ss_v["next_quality"].as_array().unwrap() {
        let q = case["quality"].as_i64().unwrap() as i32;
        let rtt = case["rtt_ms"].as_f64().unwrap();
        let exp = case["expected"].as_i64().unwrap() as i32;
        assert_eq!(StreamProtocol::next_quality(q, rtt), exp, "q={q}, rtt={rtt}");
    }

    // 3. PhoneShare
    let ps_v = &vectors["phone_share"];
    for case in ps_v["range_cases"].as_array().unwrap() {
        let header = case["header"].as_str().unwrap();
        let len = case["length"].as_u64().unwrap();
        let valid = case["valid"].as_bool().unwrap();
        let got = PhoneShare::try_parse_range(header, len);
        if valid {
            let from = case["from"].as_u64().unwrap();
            let to = case["to"].as_u64().unwrap();
            assert_eq!(got, Some((from, to)), "header={header}");
        } else {
            assert_eq!(got, None, "header={header}");
        }
    }
    for case in ps_v["disposition_cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let inline = case["inline"].as_bool().unwrap();
        let expected = case["expected"].as_str().unwrap();
        assert_eq!(PhoneShare::disposition(name, inline), expected, "name={name}");
    }
}
