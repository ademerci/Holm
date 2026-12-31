//! WIN-001 / T1 (pure half), LNX-001 "switches offered", and the contract test of architecture 6.4 point 4.

use crate::traits::every_call;
use crate::*;
use holm_base::msg::{OpId, WorkerId};

/// Calls a missing capability still carries out (`platform-windows.md` A.4), plus the two accepted no-ops (rule R9).
const ALWAYS: &[&str] = &[
    "high_res_timer",
    "read_outputs",
    "read_power",
    "read_bluetooth",
    "read_text",
    "find_handy",
    "start_handy",
    "trim_memory",
];

#[test]
fn empty_platform_refuses_every_call_and_reports_all_missing() {
    let p = EmptyPlatform;
    for (name, done) in every_call(&p) {
        assert_eq!(done, Err(Unsupported), "{name}");
    }
    assert!(
        p.capabilities()
            .iter()
            .all(|(_, c)| matches!(c, Capability::Missing(_)))
    );
    assert_eq!(p.seal(b"p", b"x"), Err(SealError::NoSystemSeal));
}

#[test]
fn scripted_with_every_capability_missing_refuses_all_but_the_always_calls() {
    let p = ScriptedPlatform::new(Capabilities::all(Capability::Missing("forced")));
    let calls = every_call(&p);
    for (name, done) in &calls {
        let want = if ALWAYS.contains(name) {
            Ok(None)
        } else {
            Err(Unsupported)
        };
        assert_eq!(*done, want, "{name}");
    }
    // Every refused call is still recorded, so a test sees what the core tried.
    assert_eq!(p.take_calls().len(), calls.len());
}

#[test]
fn contract_every_call_with_every_capability_available_or_limited() {
    for value in [Capability::Available, Capability::Limited("some")] {
        let p = ScriptedPlatform::new(Capabilities::all(value));
        p.answer_with(Some(WorkerId::Job));
        for (name, done) in every_call(&p) {
            assert_eq!(done, Ok(Some(WorkerId::Job)), "{name}");
        }
    }
}

#[test]
fn one_missing_capability_refuses_only_its_calls() {
    let p = ScriptedPlatform::default();
    p.set_capability(Cap::Volume, Capability::Missing("libpulse was not found"));
    assert_eq!(p.set_volume(0.5), Err(Unsupported));
    assert_eq!(p.read_outputs(), Ok(None));
    assert_eq!(p.want(Topic::Volume, true), Err(Unsupported));
    assert_eq!(p.want(Topic::Dictation, true), Ok(None));
    assert_eq!(p.read_cover(OpId(7), "spotify".into()), Ok(None));
    let calls = p.take_calls();
    assert_eq!(
        calls.last().unwrap(),
        &Call {
            name: "read_cover",
            args: "(OpId(7), \"spotify\")".into()
        }
    );
}

#[test]
fn scripted_hands_out_its_events_in_order() {
    let p = ScriptedPlatform::default();
    p.push_event(PlatformEvent::Capability(
        Cap::Battery,
        Capability::Missing("no battery"),
    ));
    p.push_event(PlatformEvent::CapsLock(true));
    assert_eq!(
        p.take_events(),
        vec![
            PlatformEvent::Capability(Cap::Battery, Capability::Missing("no battery")),
            PlatformEvent::CapsLock(true)
        ]
    );
    assert!(p.take_events().is_empty());
}

/// Architecture 6.2: the capability list is itself a test file, so a change must be deliberate.
#[test]
fn capability_list_matches_the_file() {
    let file = include_str!("../tests/data/capabilities.txt");
    let listed: Vec<&str> = file
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let names: Vec<&str> = Cap::ALL.iter().map(|c| c.name()).collect();
    assert_eq!(listed, names);
    // LNX-001: the switches for media keys and place are offered.
    assert!(listed.contains(&"MediaKeys") && listed.contains(&"Location"));
}

#[test]
fn unchecked_capabilities_count_as_available() {
    assert!(
        Capabilities::default()
            .iter()
            .all(|(_, c)| c == Capability::Available)
    );
}

#[test]
fn wanted_events_and_key_sets_hold_each_member() {
    let w = Topic::ALL
        .iter()
        .fold(WantedEvents::default(), |w, &t| w.with(t, true))
        .with(Topic::Media, false);
    assert!(Topic::ALL.iter().all(|&t| w.has(t) == (t != Topic::Media)));
    let k = KeySet::default().with(MediaKey::PlayPause);
    assert!(k.has(MediaKey::PlayPause) && !k.has(MediaKey::Stop));
}
