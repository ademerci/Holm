use crate::hotkey::*;

fn c(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> HotKeyCombo {
    HotKeyCombo {
        ctrl,
        alt,
        shift,
        win,
        key: key.into(),
    }
}

#[test]
fn ovl_039_reads_shift_control_k() {
    assert_eq!(read("shift+control+k"), c(true, false, true, false, "K"));
    assert_eq!(write(&read("shift+control+k")), "Ctrl+Shift+K");
}

#[test]
fn aliases_order_case_and_spaces() {
    assert_eq!(
        read(" super + ALT + f5 "),
        c(false, true, false, true, "F5")
    );
    assert_eq!(read("meta+space"), c(false, false, false, true, "Space"));
    assert_eq!(read("cmd+1"), c(false, false, false, true, "1"));
    assert_eq!(read("Ctrl++Ctrl+H"), c(true, false, false, false, "H"));
    // Of several other words the last one is the key.
    assert_eq!(read("Ctrl+A+B"), c(true, false, false, false, "B"));
    assert_eq!(read("F12"), c(false, false, false, false, "F12"));
}

#[test]
fn unreadable_texts_give_ctrl_h() {
    for t in [
        "",
        "H",
        "Shift+H",
        "Ctrl+Escape",
        "Ctrl+F13",
        "Ctrl+Alt",
        "Ctrl+F0",
        "Ctrl+F01",
        "Ctrl+ä",
        "Ctrl+AB",
    ] {
        assert_eq!(read(t), default_combo(), "{t:?}");
    }
}

#[test]
fn written_form_order() {
    assert_eq!(
        write(&c(true, true, true, true, "Space")),
        "Ctrl+Alt+Shift+Win+Space"
    );
    assert_eq!(write(&default_combo()), "Ctrl+H");
}

#[test]
fn ovl_039_recorder_refuses_only_k() {
    assert_eq!(
        record(false, false, false, false, Some("K")),
        Recorded::Refused("K".into())
    );
    assert_eq!(
        record(false, false, true, false, Some("K")),
        Recorded::Refused("Shift+K".into())
    );
    assert_eq!(
        record(true, false, false, false, None),
        Recorded::Partial("Ctrl+…".into())
    );
    assert_eq!(
        record(false, false, false, false, Some("Escape")),
        Recorded::Partial("…".into())
    );
    assert_eq!(
        record(false, true, false, false, Some("k")),
        Recorded::Accepted(c(false, true, false, false, "K"))
    );
    assert_eq!(
        record(false, false, false, false, Some("F3")),
        Recorded::Accepted(c(false, false, false, false, "F3"))
    );
}
