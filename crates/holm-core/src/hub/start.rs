//! Start page editor (`hub.md` S6.6, OVL-034): one `StartLayout(change)` reads the real layout, applies the change,
//! normalises, saves every list that changed and raises one `SettingsChanged`.

use super::{C, Effect, Origin, Raised, State, json_text, raise};

pub const SECTIONS: [&str; 6] = ["tools", "main", "today", "live", "shelf", "status"];
pub const TOOLS: [&str; 12] = [
    "notes",
    "reminders",
    "calculator",
    "search",
    "chats",
    "totp",
    "clipboard",
    "mixer",
    "ai",
    "color",
    "beam",
    "settings",
];
const HIDEABLE: [&str; 3] = ["tools", "today", "status"];
const MIRRORABLE: [&str; 3] = ["main", "today", "status"];

/// One change on the Start page; `place` is the index after the moved item is taken out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    MoveSection(String, usize),
    MoveTool(String, usize),
    HideSection(String, bool),
    MirrorSection(String, bool),
    ShowTool(String, bool),
    Reset,
}

/// The five lists, normalised; the usual order is kept as empty lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub sections: Vec<String>,
    pub hidden: Vec<String>,
    pub swapped: Vec<String>,
    pub tools: Vec<String>,
    pub hidden_tools: Vec<String>,
}

/// Unknown names dropped, duplicates ignored, missing ones inserted after their usual predecessor.
fn order(list: &[String], usual: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in list {
        if usual.contains(&n.as_str()) && !out.contains(n) {
            out.push(n.clone());
        }
    }
    for (i, n) in usual.iter().enumerate() {
        if out.iter().any(|o| o == n) {
            continue;
        }
        let at = if i == 0 {
            0
        } else {
            out.iter()
                .position(|o| o == usual[i - 1])
                .map_or(0, |p| p + 1)
        };
        out.insert(at, (*n).into());
    }
    out
}

fn subset(list: &[String], allowed: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in list {
        if allowed.contains(&n.as_str()) && !out.contains(n) {
            out.push(n.clone());
        }
    }
    out
}

fn usual_as_empty(list: Vec<String>, usual: &[&str]) -> Vec<String> {
    if list.iter().map(String::as_str).eq(usual.iter().copied()) {
        Vec::new()
    } else {
        list
    }
}

impl Layout {
    pub fn normalised(&self) -> Layout {
        Layout {
            sections: usual_as_empty(order(&self.sections, &SECTIONS), &SECTIONS),
            hidden: subset(&self.hidden, &HIDEABLE),
            swapped: subset(&self.swapped, &MIRRORABLE),
            tools: usual_as_empty(order(&self.tools, &TOOLS), &TOOLS),
            hidden_tools: subset(&self.hidden_tools, &TOOLS),
        }
    }
    /// The full order of sections and tools, for the preview and for moves.
    pub fn section_order(&self) -> Vec<String> {
        order(&self.sections, &SECTIONS)
    }
    pub fn tool_order(&self) -> Vec<String> {
        order(&self.tools, &TOOLS)
    }
    /// "Reset to default" is enabled only when this differs from the usual layout.
    pub fn is_usual(&self) -> bool {
        self.normalised() == Layout::default()
    }
}

fn moved(mut list: Vec<String>, name: &str, place: usize) -> Vec<String> {
    if let Some(p) = list.iter().position(|n| n == name) {
        let n = list.remove(p);
        list.insert(place.min(list.len()), n);
    }
    list
}

fn toggle(list: &mut Vec<String>, name: &str, on: bool) {
    list.retain(|n| n != name);
    if on {
        list.push(name.into());
    }
}

/// The switch a shown tool sets on (S6.6 step 2); clipboard and AI give a hint instead, chats and settings have none.
fn tool_switch(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "notes" => "Notes",
        "reminders" => "Reminders",
        "calculator" => "Calculator",
        "search" => "WebSearch",
        "mixer" => "AppVolume",
        "color" => "ColorPicker",
        "totp" => "Totp",
        "beam" => "AirDrop",
        _ => return None,
    })
}

/// The switch of a tool's feature, for "switched off" (clipboard history and AI usage included).
pub(super) fn feature(tool: &str) -> Option<&'static str> {
    match tool {
        "clipboard" => Some("ClipboardHistory"),
        "ai" => Some("AiUsage"),
        t => tool_switch(t),
    }
}

fn list_text(l: &[String]) -> String {
    let v: Vec<String> = l.iter().map(|t| json_text(t)).collect();
    format!("[{}]", v.join(","))
}

impl State {
    pub fn layout(&self) -> Layout {
        let s = &self.settings;
        Layout {
            sections: s.home_sections.clone(),
            hidden: s.home_hidden.clone(),
            swapped: s.home_swapped.clone(),
            tools: s.home_tools.clone(),
            hidden_tools: s.hidden_tools.clone(),
        }
        .normalised()
    }

    pub(super) fn start_layout(&mut self, c: &mut C, change: Change) {
        let old = self.layout();
        let mut new = old.clone();
        let mut switch_on = None;
        match change {
            Change::MoveSection(n, p) => new.sections = moved(old.section_order(), &n, p),
            Change::MoveTool(n, p) => new.tools = moved(old.tool_order(), &n, p),
            Change::HideSection(n, on) => toggle(&mut new.hidden, &n, on),
            Change::MirrorSection(n, on) => toggle(&mut new.swapped, &n, on),
            Change::ShowTool(n, show) => {
                toggle(&mut new.hidden_tools, &n, !show);
                if show {
                    switch_on =
                        tool_switch(&n).filter(|m| self.settings.bools.get(*m) != Some(&true));
                }
            }
            Change::Reset => new = Layout::default(),
        }
        let new = new.normalised();
        let mut names = Vec::new();
        let s = &mut self.settings;
        for (name, was, now, slot) in [
            (
                "HomeSections",
                &old.sections,
                &new.sections,
                &mut s.home_sections,
            ),
            ("HomeHidden", &old.hidden, &new.hidden, &mut s.home_hidden),
            (
                "HomeSwapped",
                &old.swapped,
                &new.swapped,
                &mut s.home_swapped,
            ),
            ("HomeTools", &old.tools, &new.tools, &mut s.home_tools),
            (
                "HomeHiddenTools",
                &old.hidden_tools,
                &new.hidden_tools,
                &mut s.hidden_tools,
            ),
        ] {
            *slot = now.clone();
            if was != now {
                c.emit(Effect::Set(name, list_text(now)));
                names.push(name.to_string());
            }
        }
        if let Some(m) = switch_on {
            s.bools.insert(m.into(), true);
            c.emit(Effect::Set(m, "true".into()));
            names.push(m.into());
        }
        if !names.is_empty() {
            c.emit(Effect::SaveSettings);
            raise(c, Raised::SettingsChanged(names, Origin::User));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).into()).collect()
    }

    #[test]
    fn normalise() {
        // H28: "phone" dropped, all tools present; usual layout stored as five empty lists.
        let l = Layout {
            tools: v(&["settings", "phone"]),
            ..Default::default()
        }
        .normalised();
        let order = Layout {
            tools: l.tools.clone(),
            ..Default::default()
        }
        .tool_order();
        assert_eq!(order.len(), 12);
        assert_eq!(order, v(&TOOLS));
        assert!(!order.contains(&"phone".to_string()));
        let usual = Layout {
            sections: v(&SECTIONS),
            tools: v(&TOOLS),
            ..Default::default()
        };
        assert!(usual.is_usual());
        assert_eq!(usual.normalised(), Layout::default());
        // Only tools, today, status hidden; only main, today, status mirrored; duplicates ignored.
        let l = Layout {
            hidden: v(&["main", "today", "today"]),
            swapped: v(&["tools", "status"]),
            sections: v(&["shelf", "tools", "x"]),
            ..Default::default()
        }
        .normalised();
        assert_eq!(l.hidden, v(&["today"]));
        assert_eq!(l.swapped, v(&["status"]));
        assert_eq!(
            l.sections,
            v(&["shelf", "status", "tools", "main", "today", "live"])
        );
        assert_eq!(moved(v(&["a", "b", "c"]), "a", 9), v(&["b", "c", "a"]));
    }
}
