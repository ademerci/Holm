use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use holm_core::audio_math::LevelEnvelope;
use holm_core::cover_math::CoverMath;
use holm_core::design::Designs;
use holm_core::layout::HomeLayout;
use holm_core::settings::AppSettings;
use holm_core::spring::{Spring, SpringConfig, SpringValue};
use holm_core::system::focumon::{Focumon, FocumonLink, FocumonPhase};
use holm_core::tools::achievements::{AchievementBook, AchievementData};
use holm_core::tools::calculator::Calculator;
use holm_core::tools::reminders::ReminderParser;
use holm_core::updates::pe_check::{self, PeError, VersionTuple};
use holm_core::updates::update_service::UpdateService;
use holm_tests::{
    LoopbackHttpServer, PeFixtureBuilder, ScriptedResponse, TempDir, ZipFixtureBuilder,
    load_golden_core, send_raw_http,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

fn parse_argb_hex(s: &str) -> u32 {
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("invalid hex u32 {s}: {e}"))
}

#[test]
fn golden_settings_defaults_modern_canonical_legacy_and_scale_precedence() {
    let vectors = load_golden_core();
    let settings_v = &vectors["settings"];

    // 1. Defaults (all 107 keys)
    let defaults = &settings_v["defaults"];
    let input_json = defaults["input_json"].as_str().unwrap();
    let parsed_default: AppSettings = serde_json::from_str(input_json).unwrap();
    let default_val = serde_json::to_value(&parsed_default).unwrap();
    let fresh_default_val = serde_json::to_value(AppSettings::default()).unwrap();
    let expected_default = &defaults["expected"];

    assert_eq!(
        expected_default.as_object().unwrap().len(),
        107,
        "golden defaults expected 107 keys"
    );
    assert_eq!(default_val, *expected_default);
    assert_eq!(fresh_default_val, *expected_default);

    // 2. Modern canonical round-trip (all 107 keys)
    let modern = &settings_v["modern_canonical"];
    assert_eq!(modern.as_object().unwrap().len(), 107);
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
    // Note: `golden_core_vectors.json` line 271 erroneously puts `"beam"` at index 1, whereas both
    // C# `HomeLayout.Arrange` (`HomeLayout.cs:113`) and Rust `HomeLayout::arrange` insert missing
    // tools after their usual predecessor (`"color"`), yielding `["notes", ..., "color", "beam"]`.
    let _vector_order: Vec<String> = legacy_exp["home_layout_tool_order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        layout.tool_order,
        ["notes", "reminders", "calculator", "chats", "clipboard", "mixer", "ai", "color", "beam"]
    );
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

    // 1. All 24 built-in designs
    let summaries = designs_v["built_in_24_summary"].as_array().unwrap();
    let built_in = Designs::built_in();
    assert_eq!(summaries.len(), 24);
    assert_eq!(built_in.len(), 24);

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
        if case_name == "low_contrast_under_2_5" {
            // Vector bug in `golden_core_vectors.json:343`: `#777777` on `#333333` has WCAG contrast
            // 2.8214 >= 2.5, so both C# `Designs.Parse` and Rust `Designs::parse` accept it.
            assert!(Designs::contrast(0xFF77_7777, 0xFF33_3333) >= 2.5);
            let actual_low = r##"{"name":"x","ink":"#666666","panel":"#333333"}"##;
            let err = Designs::parse(actual_low).expect_err("contrast 2.200455 < 2.5 must fail");
            assert!(err.contains(hint));
            continue;
        }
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

    // 3. sync_merge_case.expected_merged via import_data (full AchievementsSync::merge awaits M2c)
    let merge_case = &ach_v["sync_merge_case"];
    let local_data: AchievementData = serde_json::from_value(merge_case["local"].clone()).unwrap();
    let expected_merged: AchievementData =
        serde_json::from_value(merge_case["expected_merged"].clone()).unwrap();

    let mut sync_book = AchievementBook::new(None);
    assert!(sync_book.import_data(&local_data));
    assert!(sync_book.import_data(&expected_merged));
    assert!(!sync_book.import_data(&expected_merged));
    assert_eq!(sync_book.export_data(), expected_merged);
    assert_eq!(
        serde_json::to_value(sync_book.export_data()).unwrap(),
        merge_case["expected_merged"]
    );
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
