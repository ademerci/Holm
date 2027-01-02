//! The screen reader bridge (6.1, 6.5, 6.6): one `accesskit_winit` adapter per window the program creates itself,
//! attached before the window is first shown. The tree is built only while a reader is connected.
//! Linux: `accesskit_unix` is off (crates.md), so the adapter there is inert until it moves to `zbus` 6.

use std::collections::{HashMap, HashSet};

use accesskit::TreeUpdate;
use accesskit_winit::{Adapter, Event, WindowEvent};
use winit::event::WindowEvent as WinitWindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::a11y::{Control, ReaderIntent, reader_action};

/// What the program does after an adapter event.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// A reader connected: build the window's whole tree now and hand it to `update`.
    SendTree,
    /// The reader acted on a control: the same intent as a click (6.6).
    Act(ReaderIntent),
    Nothing,
}

/// Which windows a reader is reading; without a reader no tree exists (6.1).
#[derive(Debug, Default)]
pub struct Readers {
    active: HashSet<WindowId>,
}

impl Readers {
    pub fn is_active(&self, id: WindowId) -> bool {
        self.active.contains(&id)
    }

    /// One adapter event of window `id`; `controls` are that window's controls in focus order.
    pub fn handle(&mut self, id: WindowId, ev: &WindowEvent, controls: &[Control]) -> Reply {
        match ev {
            WindowEvent::InitialTreeRequested => {
                self.active.insert(id);
                Reply::SendTree
            }
            WindowEvent::AccessibilityDeactivated => {
                self.active.remove(&id);
                Reply::Nothing
            }
            WindowEvent::ActionRequested(req) => {
                reader_action(req, controls).map_or(Reply::Nothing, Reply::Act)
            }
        }
    }

    /// The window is gone.
    pub fn forget(&mut self, id: WindowId) {
        self.active.remove(&id);
    }
}

/// The adapters of the program's windows plus their reader state.
#[derive(Default)]
pub struct Bridge {
    adapters: HashMap<WindowId, Adapter>,
    pub readers: Readers,
}

impl Bridge {
    /// `add_window` of the interface table: call before the window is first shown; adapter events come back
    /// through `proxy` as `T::from(Event)`.
    pub fn add_window<T: From<Event> + Send + 'static>(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: &Window,
        proxy: EventLoopProxy<T>,
    ) {
        let adapter = Adapter::with_event_loop_proxy(event_loop, window, proxy);
        self.adapters.insert(window.id(), adapter);
    }

    pub fn has_window(&self, id: WindowId) -> bool {
        self.adapters.contains_key(&id)
    }

    /// Every winit event of a window goes through here first (focus and size for the adapter).
    pub fn process_event(&mut self, window: &Window, event: &WinitWindowEvent) {
        if let Some(a) = self.adapters.get_mut(&window.id()) {
            a.process_event(window, event);
        }
        if matches!(event, WinitWindowEvent::Destroyed) {
            self.adapters.remove(&window.id());
            self.readers.forget(window.id());
        }
    }

    /// One adapter event; see `Readers::handle`.
    pub fn handle(&mut self, ev: &Event, controls: &[Control]) -> Reply {
        self.readers
            .handle(ev.window_id, &ev.window_event, controls)
    }

    /// Sends a tree (whole or changed nodes, 6.5); `build` runs only while a reader reads the window.
    pub fn update(&mut self, id: WindowId, build: impl FnOnce() -> TreeUpdate) {
        if !self.readers.is_active(id) {
            return;
        }
        if let Some(a) = self.adapters.get_mut(&id) {
            a.update_if_active(build);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::Kind;
    use accesskit::{Action, ActionData, ActionRequest, NodeId, TreeId};

    fn wid() -> WindowId {
        WindowId::dummy()
    }

    fn slider() -> Vec<Control> {
        vec![Control {
            id: 7,
            kind: Some(Kind::Slider),
            fixed: Some("Volume".into()),
            value: Some(0.5),
            ..Default::default()
        }]
    }

    fn req(action: Action, data: Option<ActionData>) -> WindowEvent {
        // Node ids are the control id + 1 (0 is the window).
        WindowEvent::ActionRequested(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(8),
            data,
        })
    }

    #[test]
    fn tree_only_while_a_reader_reads() {
        let mut r = Readers::default();
        assert!(!r.is_active(wid()));
        assert_eq!(
            r.handle(wid(), &WindowEvent::InitialTreeRequested, &[]),
            Reply::SendTree
        );
        assert!(r.is_active(wid()));
        assert_eq!(
            r.handle(wid(), &WindowEvent::AccessibilityDeactivated, &[]),
            Reply::Nothing
        );
        assert!(!r.is_active(wid()));
    }

    #[test]
    fn reader_actions_become_click_intents() {
        let mut r = Readers::default();
        let c = slider();
        assert_eq!(
            r.handle(wid(), &req(Action::Click, None), &c),
            Reply::Act(ReaderIntent::Click(7))
        );
        assert_eq!(
            r.handle(
                wid(),
                &req(Action::SetValue, Some(ActionData::NumericValue(3.0))),
                &c
            ),
            Reply::Act(ReaderIntent::Value(7, 1.0))
        );
        let mut off = c.clone();
        off[0].disabled = true;
        assert_eq!(
            r.handle(wid(), &req(Action::Click, None), &off),
            Reply::Nothing
        );
    }
}
