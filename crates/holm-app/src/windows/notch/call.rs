//! A call as a live activity (`NotchWindow.Call.cs`): the closed pill with the app's logo, the
//! running time in green and a red mark while the microphone is muted; open, a row with the logo,
//! the call's title, its time and a Mute button. Below it, who uses the camera or the microphone
//! (`NotchWindow.Privacy.cs` `RefreshPrivacyRows`), one row per sensor with its own Mute button.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::notify::Messengers;
use holm_core::system::{Calls, SensorUse};
use holm_platform::SensorActivity;
use holm_ui::display_list::Brush;
use holm_ui::text::{TextStyle, TextTrimming};
use holm_ui::{Color32, Look, NodeId, NodeKind, NotchButton, Scene, TextNodeData};
use jiff::Timestamp;
use taffy::prelude::*;

use super::ai_wings::{FittedPill, wire_notch_button};
use super::home::clear_children;
use super::notify_center::NotifyAction;
use crate::l10n::L10n;
use crate::social::call_window::format_elapsed;

const PHONE_GLYPH: char = '\u{E717}';
const MUTED_MIC_GLYPH: char = '\u{EC54}';
const MIC_GLYPH: char = '\u{E720}';
const CAMERA_GLYPH: char = '\u{E714}';
const GREEN: Color32 = Color32(0xFF30_D158);
const RED: Color32 = Color32(0xFFFF_453A);
const MIC_ORANGE: Color32 = Color32(0xFFFF_9F0A);

type Actions = Arc<Mutex<Vec<NotifyAction>>>;

/// The closed call pill's parts.
#[derive(Debug, Clone, Copy)]
pub struct CallPill {
    pub logo: NodeId,
    pub muted: NodeId,
    pub time: NodeId,
}

fn container(scene: &mut Scene, parent: NodeId, style: Style) -> NodeId {
    scene.add_node(
        parent,
        style,
        NodeKind::Container {
            bg: None,
            border: None,
            radii: [0.0; 4],
            shadow: None,
        },
    )
}

fn line(look: &Look, size: f32, weight: u16, color: Color32) -> TextStyle {
    TextStyle {
        font_family: look.font_key().to_string(),
        font_size: size,
        weight,
        color,
        max_lines: Some(1),
        trimming: TextTrimming::CharacterEllipsis,
        ..TextStyle::default()
    }
}

fn icon(scene: &mut Scene, parent: NodeId, glyph: char, size: f32, color: Color32, gap: f32) -> NodeId {
    scene.add_node(
        parent,
        Style {
            margin: taffy::Rect {
                left: length(0.0),
                right: length(gap),
                top: length(0.0),
                bottom: length(0.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Icon {
            codepoint: glyph,
            size,
            color,
        },
    )
}

/// Fills the (empty) call view: the logo on the left, the muted mark and the time on the right.
pub fn build_call_pill(scene: &mut Scene, call_view: NodeId, look: &Look) -> CallPill {
    if let Some(n) = scene.nodes.get_mut(call_view) {
        n.style.padding.left = length(9.0);
        n.style.padding.right = length(14.0);
    }
    let logo = container(
        scene,
        call_view,
        Style {
            size: Size {
                width: length(20.0),
                height: length(20.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
    );
    let right = container(
        scene,
        call_view,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            ..Default::default()
        },
    );
    let muted = icon(scene, right, MUTED_MIC_GLYPH, 12.0, RED, 8.0);
    scene.set_visible(muted, false);
    let time = scene.add_node(
        right,
        Style::default(),
        NodeKind::Text(Box::new(TextNodeData::verbatim("0:00", line(look, 13.0, 600, GREEN)))),
    );
    CallPill { logo, muted, time }
}

/// The messenger's colour and glyph when Holm knows the app (Discord, WhatsApp, …), a green
/// phone otherwise (`CallLogo`).
pub fn set_call_logo(scene: &mut Scene, host: NodeId, call: &SensorUse, size: f32) {
    clear_children(scene, host);
    let messenger =
        Messengers::for_process(Some(&call.key)).or_else(|| Messengers::for_app(Some(&call.key), None));
    let (bg, radius, glyph) = match messenger {
        Some(m) => (
            Color32(m.color),
            size * 0.28,
            m.glyph.chars().next().unwrap_or(PHONE_GLYPH),
        ),
        None => (GREEN, size / 2.0, PHONE_GLYPH),
    };
    let disc = scene.add_node(
        host,
        Style {
            size: Size {
                width: length(size),
                height: length(size),
            },
            align_items: AlignItems::CENTER,
            justify_content: JustifyContent::CENTER,
            ..Default::default()
        },
        NodeKind::Container {
            bg: Some(Brush::Solid(bg)),
            border: None,
            radii: [radius; 4],
            shadow: None,
        },
    );
    icon(scene, disc, glyph, size * 0.5, Color32::WHITE, 0.0);
}

/// How long the call runs: "4:07", "1:02:09".
pub fn call_time(call: &SensorUse, now: Timestamp) -> String {
    let span = now.duration_since(call.since);
    format_elapsed(Duration::try_from(span).unwrap_or_default())
}

/// `Since`: "just now", "for 12 min", "for 1 h 5 min".
pub fn since_text(start: Timestamp, now: Timestamp) -> String {
    let minutes = now.duration_since(start).as_secs().max(0) / 60;
    if minutes < 1 {
        L10n::t("just now")
    } else if minutes < 60 {
        L10n::format_str("for {0} min", &[&minutes.to_string()])
    } else {
        L10n::format_str(
            "for {0} h {1} min",
            &[&(minutes / 60).to_string(), &(minutes % 60).to_string()],
        )
    }
}

/// One row per sensor in first-seen order: is it the camera, the apps (each once) and since when
/// the first started. The call's microphone is in the call row, so it is left out.
pub fn privacy_groups(
    uses: &[SensorActivity],
    call: Option<&SensorUse>,
) -> Vec<(bool, String, Timestamp)> {
    let mut groups: Vec<(bool, Vec<String>, Timestamp)> = Vec::new();
    for u in uses {
        if !u.camera && call.is_some_and(|c| c.key == u.key) {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == u.camera) {
            Some(g) => {
                if !g.1.contains(&u.name) {
                    g.1.push(u.name.clone());
                }
                g.2 = g.2.min(u.since);
            }
            None => groups.push((u.camera, vec![u.name.clone()], u.since)),
        }
    }
    groups
        .into_iter()
        .map(|(camera, names, since)| (camera, names.join(", "), since))
        .collect()
}

#[derive(Clone, PartialEq)]
struct RowsKey {
    call: Option<(String, String, Timestamp)>,
    privacy: Vec<(bool, String, String)>,
    muted: Option<bool>,
    ink: u32,
    instrument: bool,
}

/// The call row and the privacy rows at the top of the open notch's live section.
pub struct StatusRows {
    pub host: NodeId,
    key: Option<RowsKey>,
    call_time: Option<NodeId>,
}

fn row(scene: &mut Scene, parent: NodeId, min_h: f32) -> NodeId {
    container(
        scene,
        parent,
        Style {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::CENTER,
            size: Size {
                width: percent(1.0),
                height: auto(),
            },
            min_size: Size {
                width: auto(),
                height: length(min_h),
            },
            gap: Size {
                width: length(10.0),
                height: length(0.0),
            },
            ..Default::default()
        },
    )
}

fn grow(scene: &mut Scene, parent: NodeId) -> NodeId {
    container(
        scene,
        parent,
        Style {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_size: Size {
                width: length(0.0),
                height: auto(),
            },
            ..Default::default()
        },
    )
}

/// Mute / Unmute for every app, red while muted (`_callMuteBtn`, the privacy row's button).
fn mute_pill(scene: &mut Scene, parent: NodeId, look: &Look, muted: bool, tip: &str, actions: &Actions) {
    let (label, rest) = if muted {
        ("Unmute", Some(Brush::Solid(RED)))
    } else {
        ("Mute", None)
    };
    let btn = NotchButton::pill(look, label, rest);
    let acts = Arc::clone(actions);
    btn.set_on_click(Some(Arc::new(move || {
        acts.lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(NotifyAction::ToggleMicMute);
    })));
    let node = scene.add_node(
        parent,
        Style {
            size: Size {
                width: auto(),
                height: length(24.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        NodeKind::Custom(Box::new(FittedPill(btn.clone()))),
    );
    wire_notch_button(scene, node, &btn);
    scene.set_tooltip(node, Some(tip));
}

impl StatusRows {
    pub fn build(scene: &mut Scene, parent: NodeId) -> Self {
        let host = container(
            scene,
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                gap: Size {
                    width: length(0.0),
                    height: length(6.0),
                },
                ..Default::default()
            },
        );
        Self {
            host,
            key: None,
            call_time: None,
        }
    }

    /// Rebuilds the rows when the call, the apps, the minute or the mute changed; else only the
    /// call's time moves on.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        call: Option<&SensorUse>,
        uses: &[SensorActivity],
        muted: Option<bool>,
        actions: &Actions,
        now: Timestamp,
    ) {
        let groups = privacy_groups(uses, call);
        let key = RowsKey {
            call: call.map(|c| (c.key.clone(), Calls::title(c), c.since)),
            privacy: groups
                .iter()
                .map(|(camera, names, since)| (*camera, names.clone(), since_text(*since, now)))
                .collect(),
            muted,
            ink: look.ink.0,
            instrument: look.instrument,
        };
        if self.key.as_ref() != Some(&key) {
            self.rebuild(scene, look, call, &key, muted, actions);
            self.key = Some(key);
        }
        self.tick(scene, call, now);
    }

    /// Only the call's time moves on.
    pub fn tick(&self, scene: &mut Scene, call: Option<&SensorUse>, now: Timestamp) {
        if let (Some(node), Some(c)) = (self.call_time, call) {
            scene.set_text(node, call_time(c, now));
        }
    }

    fn rebuild(
        &mut self,
        scene: &mut Scene,
        look: &Look,
        call: Option<&SensorUse>,
        key: &RowsKey,
        muted: Option<bool>,
        actions: &Actions,
    ) {
        clear_children(scene, self.host);
        scene.set_visible(self.host, call.is_some() || !key.privacy.is_empty());
        self.call_time = None;
        if let Some(c) = call {
            let r = row(scene, self.host, 32.0);
            let logo = container(
                scene,
                r,
                Style {
                    size: Size {
                        width: length(28.0),
                        height: length(28.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
            );
            set_call_logo(scene, logo, c, 28.0);
            let texts = grow(scene, r);
            scene.add_node(
                texts,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::verbatim(
                    Calls::title(c),
                    line(look, 13.0, 600, look.ink),
                ))),
            );
            self.call_time = Some(scene.add_node(
                texts,
                Style::default(),
                NodeKind::Text(Box::new(TextNodeData::verbatim(
                    "0:00",
                    line(look, 12.0, 400, GREEN),
                ))),
            ));
            let muted = muted.unwrap_or(false);
            let tip = if muted {
                "Your microphone is muted for every app"
            } else {
                "Mute your microphone for every app"
            };
            mute_pill(scene, r, look, muted, tip, actions);
        }
        for (camera, names, since) in &key.privacy {
            let r = row(scene, self.host, 26.0);
            let (glyph, color) = if *camera {
                (CAMERA_GLYPH, GREEN)
            } else {
                (MIC_GLYPH, MIC_ORANGE)
            };
            icon(scene, r, glyph, 14.0, color, 0.0);
            let texts = container(
                scene,
                r,
                Style {
                    flex_direction: FlexDirection::Row,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
            );
            scene.add_node(
                texts,
                Style {
                    flex_shrink: 1.0,
                    min_size: Size {
                        width: length(0.0),
                        height: auto(),
                    },
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::verbatim(
                    names.clone(),
                    line(look, 12.0, 600, look.ink),
                ))),
            );
            let word = if *camera { "camera" } else { "microphone" };
            scene.add_node(
                texts,
                Style {
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                NodeKind::Text(Box::new(TextNodeData::verbatim(
                    format!(" · {} · {since}", L10n::t(word)),
                    line(look, 12.0, 400, look.dim_notch),
                ))),
            );
            if !*camera && let Some(muted) = muted {
                let tip = if muted {
                    "The microphone is muted for every app"
                } else {
                    "Mute the microphone for every app"
                };
                mute_pill(scene, r, look, muted, tip, actions);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_core::system::Sensor;

    fn act(camera: bool, name: &str, key: &str, since_s: i64) -> SensorActivity {
        SensorActivity {
            camera,
            name: name.to_string(),
            key: key.to_string(),
            since: Timestamp::from_second(since_s).unwrap(),
        }
    }

    #[test]
    fn privacy_rows_group_by_sensor_and_leave_out_the_calls_microphone() {
        let uses = [
            act(false, "Discord", "discord", 100),
            act(true, "Zoom", "zoom", 300),
            act(false, "Zoom", "zoom", 200),
            act(false, "Zoom", "zoom2", 50),
        ];
        let call = SensorUse::new(
            Sensor::Microphone,
            "Discord",
            "discord",
            Timestamp::from_second(100).unwrap(),
        );
        let groups = privacy_groups(&uses, Some(&call));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0], (true, "Zoom".to_string(), Timestamp::from_second(300).unwrap()));
        assert_eq!(groups[1], (false, "Zoom".to_string(), Timestamp::from_second(50).unwrap()));
        let all = privacy_groups(&uses, None);
        assert_eq!(all[0].1, "Discord, Zoom");
    }

    #[test]
    fn since_says_minutes_then_hours() {
        let t = |s| Timestamp::from_second(s).unwrap();
        assert_eq!(since_text(t(0), t(59)), L10n::t("just now"));
        assert_eq!(since_text(t(0), t(12 * 60 + 5)), L10n::format_str("for {0} min", &["12"]));
        assert_eq!(
            since_text(t(0), t(65 * 60)),
            L10n::format_str("for {0} h {1} min", &["1", "5"])
        );
    }
}
