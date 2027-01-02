//! Screen reader (step 6): names of controls, the `accesskit` tree of a window as data, and reader actions.
//! Texts go through `tr`, the catalogue lookup of `holm-view`; `{0}` and `{1}` are filled after the lookup.

use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo,
    TreeUpdate,
};

use crate::pointer::READER_STEP;

/// What kind of control a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Button,
    Slider,
    Switch,
    Progress,
    Row,
    SidebarEntry,
    Bubble,
    TextField,
}

/// One control as the view update lays it out, in focus order (7.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Control {
    pub id: u32,
    pub kind: Option<Kind>,
    /// A name given by 6.3 or 6.4 (finished text); wins over label and tooltip.
    pub fixed: Option<String>,
    pub label: Option<String>,
    pub tooltip: Option<String>,
    /// A finished name the view model carries (used as it is).
    pub view_name: Option<String>,
    /// Slider or progress value, 0..1.
    pub value: Option<f32>,
    /// Switch state.
    pub on: Option<bool>,
    /// Sidebar entry of the open page.
    pub selected: bool,
    pub disabled: bool,
    /// Description given by 6.3 (badge count of a sidebar entry).
    pub description: Option<String>,
    /// Rectangle in window coordinates: x0, y0, x1, y1.
    pub rect: (f64, f64, f64, f64),
}

/// `{0}` and `{1}` of a catalogue text.
pub fn fill(text: &str, args: &[&str]) -> String {
    args.iter().enumerate().fold(text.to_string(), |t, (i, a)| {
        t.replace(&format!("{{{i}}}"), a)
    })
}

/// The name of a control (6.2): fixed, else label, else tooltip, else the view model's name.
pub fn name(c: &Control) -> Option<&str> {
    [&c.fixed, &c.label, &c.tooltip, &c.view_name]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .find(|s| !s.trim().is_empty())
}

/// Play button name by state (6.3).
pub fn play_name(playing: bool, tr: &dyn Fn(&str) -> String) -> String {
    tr(if playing { "Pause" } else { "Play" })
}

/// Tool button name (and tooltip) and the instrument word, by tool id (6.4).
pub fn tool_name(tool: &str) -> Option<(&'static str, &'static str)> {
    Some(match tool {
        "notes" => ("Notes", "Notes"),
        "reminders" => ("Reminders", "Reminders"),
        "calculator" => ("Calculator", "Calc"),
        "search" => ("Search the web", "Search"),
        "chats" => ("Chats", "Chats"),
        "totp" => ("Authenticator", "2FA"),
        "beam" => ("Beam: send and receive files", "Beam"),
        "clipboard" => ("Clipboard history", "Clipboard"),
        "mixer" => ("Volume per app", "Mixer"),
        "ai" => ("AI usage", "AI"),
        "color" => ("Pick a color from the screen (Esc cancels)", "Color"),
        "settings" => ("Settings", "Settings"),
        _ => return None,
    })
}

fn node_id(id: u32) -> NodeId {
    NodeId(id as u64 + 1)
}

const ROOT: NodeId = NodeId(0);

/// The whole tree of a window, or the ids of the controls without a name (T5: that is a failure, no fallback).
/// Built only while a reader asked for it (6.1); the caller sends it in the frame of the view update (6.5).
pub fn tree(
    window: &str,
    controls: &[Control],
    focused: Option<u32>,
    tr: &dyn Fn(&str) -> String,
) -> Result<TreeUpdate, Vec<u32>> {
    let unnamed: Vec<u32> = controls
        .iter()
        .filter(|c| name(c).is_none())
        .map(|c| c.id)
        .collect();
    if !unnamed.is_empty() {
        return Err(unnamed);
    }
    let mut root = Node::new(Role::Window);
    root.set_label(window);
    root.set_children(controls.iter().map(|c| node_id(c.id)).collect::<Vec<_>>());
    let mut nodes = vec![(ROOT, root)];
    for c in controls {
        nodes.push((node_id(c.id), node(c, tr)));
    }
    Ok(TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(ROOT)),
        tree_id: TreeId::ROOT,
        focus: focused.map_or(ROOT, node_id),
    })
}

fn node(c: &Control, tr: &dyn Fn(&str) -> String) -> Node {
    let role = match c.kind.unwrap_or(Kind::Button) {
        Kind::Button | Kind::Row | Kind::SidebarEntry => Role::Button,
        Kind::Slider => Role::Slider,
        Kind::Switch => Role::Switch,
        Kind::Progress => Role::ProgressIndicator,
        Kind::Bubble => Role::ListItem,
        Kind::TextField => Role::TextInput,
    };
    let mut n = Node::new(role);
    let label = name(c).unwrap_or_default();
    n.set_label(label);
    let description = c
        .description
        .as_deref()
        .or(c.tooltip.as_deref().filter(|t| *t != label));
    if let Some(d) = description {
        n.set_description(d);
    }
    if let Some(v) = c.value {
        n.set_numeric_value(v as f64);
        let pct = format!("{}", (v * 100.0).round() as i32);
        n.set_value(fill(&tr("{0}%"), &[&pct]));
    }
    if let Some(on) = c.on {
        n.set_toggled(if on { Toggled::True } else { Toggled::False });
    }
    if c.selected {
        n.set_selected(true);
    }
    if c.disabled {
        n.set_disabled();
    } else {
        n.add_action(Action::Click);
        n.add_action(Action::Focus);
        if c.kind == Some(Kind::Slider) {
            n.add_action(Action::SetValue);
            n.add_action(Action::Increment);
            n.add_action(Action::Decrement);
        }
    }
    let (x0, y0, x1, y1) = c.rect;
    n.set_bounds(Rect { x0, y0, x1, y1 });
    n
}

/// What a reader action becomes (6.6): the same intents as a click, or one final slider value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReaderIntent {
    /// A click; counts as a button release (intent rule 4).
    Click(u32),
    /// One final slider value, sent as a click without a move.
    Value(u32, f32),
    Focus(u32),
}

/// Maps a reader's request on `controls` to an intent; `None` for unknown or disabled targets.
pub fn reader_action(req: &ActionRequest, controls: &[Control]) -> Option<ReaderIntent> {
    let c = controls.iter().find(|c| node_id(c.id) == req.target_node)?;
    if c.disabled {
        return None;
    }
    let slider = c.kind == Some(Kind::Slider);
    let now = c.value.unwrap_or(0.0);
    Some(match (req.action, &req.data) {
        (Action::Click, _) => ReaderIntent::Click(c.id),
        (Action::Focus, _) => ReaderIntent::Focus(c.id),
        (Action::SetValue, Some(ActionData::NumericValue(v))) if slider => {
            ReaderIntent::Value(c.id, (*v as f32).clamp(0.0, 1.0))
        }
        (Action::Increment, _) if slider => {
            ReaderIntent::Value(c.id, (now + READER_STEP).clamp(0.0, 1.0))
        }
        (Action::Decrement, _) if slider => {
            ReaderIntent::Value(c.id, (now - READER_STEP).clamp(0.0, 1.0))
        }
        _ => return None,
    })
}

/// Space or Enter on the focused control acts once, as one left click (7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActKey {
    Space,
    Enter,
}

/// The control a Space or Enter press acts on, if the focus is on one that acts.
pub fn key_act(focus: &crate::focus::Focus, controls: &[Control], _key: ActKey) -> Option<u32> {
    let (id, _) = focus.current?;
    let c = controls.iter().find(|c| c.id == id)?;
    (!c.disabled && c.kind != Some(Kind::TextField) && c.kind != Some(Kind::Bubble)).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::Focus;

    fn en(s: &str) -> String {
        s.to_string()
    }

    fn de(s: &str) -> String {
        match s {
            "Play" => "Wiedergabe",
            "Pause" => "Pause",
            "Volume" => "Lautstärke",
            "{0}%" => "{0} %",
            other => other,
        }
        .to_string()
    }

    /// The media part of the notch self-test view model: every control as the UI names it.
    fn notch(playing: bool, tr: &dyn Fn(&str) -> String) -> Vec<Control> {
        let mut v: Vec<Control> = [
            "notes",
            "reminders",
            "calculator",
            "search",
            "chats",
            "totp",
            "beam",
            "clipboard",
            "mixer",
            "ai",
            "color",
            "settings",
        ]
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let (n, _) = tool_name(t).unwrap();
            Control {
                id: i as u32,
                fixed: Some(tr(n)),
                tooltip: Some(tr(n)),
                ..Control::default()
            }
        })
        .collect();
        for (id, n) in [
            (20, tr("Previous")),
            (21, play_name(playing, tr)),
            (22, tr("Next")),
            (23, tr("Sleep timer")),
        ] {
            v.push(Control {
                id,
                fixed: Some(n),
                ..Control::default()
            });
        }
        v.push(Control {
            id: 30,
            kind: Some(Kind::Slider),
            fixed: Some(tr("Volume")),
            value: Some(0.42),
            ..Control::default()
        });
        v.push(Control {
            id: 31,
            kind: Some(Kind::Button),
            fixed: Some(tr("Output device")),
            tooltip: Some("Speakers (USB)".into()),
            ..Control::default()
        });
        v
    }

    fn label(t: &TreeUpdate, id: u32) -> &Node {
        &t.nodes.iter().find(|(n, _)| *n == node_id(id)).unwrap().1
    }

    #[test]
    fn t5_every_control_named_play_and_volume() {
        for tr in [&en as &dyn Fn(&str) -> String, &de] {
            for playing in [false, true] {
                let t =
                    tree("Holm", &notch(playing, tr), None, tr).expect("every control has a name");
                let play = label(&t, 21).label().unwrap();
                assert_eq!(play, play_name(playing, tr));
                let vol = label(&t, 30);
                assert_eq!(vol.label(), Some(tr("Volume").as_str()));
                assert_eq!(vol.value(), Some(fill(&tr("{0}%"), &["42"]).as_str()));
            }
        }
        assert_eq!(
            label(&tree("Holm", &notch(true, &en), None, &en).unwrap(), 21).label(),
            Some("Pause")
        );
        assert_eq!(
            label(&tree("Holm", &notch(false, &de), None, &de).unwrap(), 21).label(),
            Some("Wiedergabe")
        );
        // The output button's device name differs from its name, so it is the description.
        let t = tree("Holm", &notch(true, &en), None, &en).unwrap();
        assert_eq!(label(&t, 31).description(), Some("Speakers (USB)"));
        assert_eq!(label(&t, 0).description(), None);
    }

    #[test]
    fn t5_a_control_without_name_fails() {
        let mut v = notch(false, &en);
        v.push(Control {
            id: 99,
            label: Some("  ".into()),
            ..Control::default()
        });
        assert_eq!(tree("Holm", &v, None, &en).unwrap_err(), vec![99]);
    }

    #[test]
    fn t6_space_flips_a_focused_switch_and_the_tree_follows() {
        let mut v = vec![Control {
            id: 5,
            kind: Some(Kind::Switch),
            label: Some("Animations".into()),
            on: Some(false),
            ..Control::default()
        }];
        let order = [5];
        let mut f = Focus::default();
        f.tab(&order, false);
        let before = tree("Holm", &v, Some(5), &en).unwrap();
        assert_eq!(label(&before, 5).toggled(), Some(Toggled::False));
        assert_eq!(label(&before, 5).label(), Some("Animations"));
        assert_eq!(before.focus, node_id(5));
        let hit = key_act(&f, &v, ActKey::Space).unwrap();
        let s = v.iter_mut().find(|c| c.id == hit).unwrap();
        s.on = s.on.map(|o| !o);
        let after = tree("Holm", &v, Some(5), &en).unwrap();
        assert_eq!(label(&after, 5).toggled(), Some(Toggled::True));
        assert_eq!(label(&after, 5).label(), Some("Animations"));
    }

    /// T14, the part that runs without a reader: what Narrator and Orca find under the pointer is the node whose
    /// bounds hold the point (they hit-test the tree), so the notes button must carry its rectangle and its name,
    /// and "Animations" its on/off. The reading itself is checked by hand once per release on both systems.
    #[test]
    fn t14_notes_by_pointer_and_animations_on_off() {
        let v = vec![
            Control {
                id: 0,
                fixed: Some("Notes".into()),
                rect: (10.0, 4.0, 42.0, 36.0),
                ..Control::default()
            },
            Control {
                id: 1,
                fixed: Some("Reminders".into()),
                rect: (46.0, 4.0, 78.0, 36.0),
                ..Control::default()
            },
        ];
        let t = tree("Holm", &v, None, &en).unwrap();
        let under = |x: f64, y: f64| {
            t.nodes.iter().skip(1).find(|(_, n)| {
                n.bounds()
                    .is_some_and(|b| b.x0 <= x && x < b.x1 && b.y0 <= y && y < b.y1)
            })
        };
        let (_, n) = under(20.0, 20.0).expect("the pointer finds the notes button");
        assert_eq!(n.label(), Some("Notes"));
        assert!(
            under(44.0, 20.0).is_none(),
            "the gap between buttons is no button"
        );
        for on in [false, true] {
            let s = [Control {
                id: 5,
                kind: Some(Kind::Switch),
                label: Some("Animations".into()),
                on: Some(on),
                ..Control::default()
            }];
            let n = label(&tree("Holm", &s, None, &en).unwrap(), 5).clone();
            assert_eq!(n.role(), Role::Switch);
            assert_eq!(
                n.toggled(),
                Some(if on { Toggled::True } else { Toggled::False })
            );
        }
    }

    #[test]
    fn t13_notch_by_keyboard_tab_and_enter_open_the_first_tool() {
        let v = notch(false, &en);
        let order: Vec<u32> = v.iter().map(|c| c.id).collect();
        let mut f = Focus::default();
        assert_eq!(
            key_act(&f, &v, ActKey::Enter),
            None,
            "no control has the focus before the first Tab"
        );
        f.tab(&order, false);
        assert_eq!(key_act(&f, &v, ActKey::Enter), Some(0));
        assert_eq!(v[0].fixed.as_deref(), Some("Notes"));
        let mut f = Focus::default();
        f.tab(&order, true);
        assert_eq!(
            f.current.map(|c| c.0),
            Some(31),
            "a first Shift+Tab goes to the last control"
        );
    }

    fn req(action: Action, id: u32, data: Option<ActionData>) -> ActionRequest {
        ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: node_id(id),
            data,
        }
    }

    #[test]
    fn reader_actions_are_click_intents_and_final_values() {
        let mut v = notch(false, &en);
        assert_eq!(
            reader_action(&req(Action::Click, 21, None), &v),
            Some(ReaderIntent::Click(21))
        );
        assert_eq!(
            reader_action(&req(Action::Focus, 3, None), &v),
            Some(ReaderIntent::Focus(3))
        );
        assert_eq!(
            reader_action(
                &req(Action::SetValue, 30, Some(ActionData::NumericValue(1.7))),
                &v
            ),
            Some(ReaderIntent::Value(30, 1.0))
        );
        let Some(ReaderIntent::Value(30, up)) =
            reader_action(&req(Action::Increment, 30, None), &v)
        else {
            panic!()
        };
        assert!((up - 0.47).abs() < 1e-6);
        let Some(ReaderIntent::Value(30, down)) =
            reader_action(&req(Action::Decrement, 30, None), &v)
        else {
            panic!()
        };
        assert!((down - 0.37).abs() < 1e-6);
        assert_eq!(reader_action(&req(Action::Increment, 21, None), &v), None);
        v[0].disabled = true;
        assert_eq!(reader_action(&req(Action::Click, 0, None), &v), None);
    }
}
