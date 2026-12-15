//! What the mouse does to the notch itself (`NotchWindow.Motion.cs` `InitMotion`): a click opens
//! it at once, a click where nothing answers in the open notch jiggles it (Jelly), and a card's
//! buttons stay clickable because the pointer over a card doesn't open the notch.

use holm_ui::{SurfaceRole, UiEngine};

use super::NotchWindow;
use crate::host::HostSession;
use crate::state::{AppState, NotchState, SharingHooks};

impl NotchWindow {
    /// A card waits for a click (task, share, phone) or a colour is being picked: the pointer
    /// over it doesn't open the notch (`_taskVisible || _sharing || _picking || PhoneShowing`).
    pub(super) fn card_up(&self, sharing: &dyn SharingHooks) -> bool {
        self.notify.is_task_active()
            || self.dragging_files
            || sharing.has_active_share()
            || sharing.has_pending_phone()
            || self.tools.picking_color
    }

    /// Something under the pointer takes the click itself (a button, a field, a row).
    pub(super) fn click_answered(&self, engine: &UiEngine, x: f64, y: f64) -> bool {
        let Some(surf) = engine.surfaces.get(&SurfaceRole::OverlayNotch) else {
            return false;
        };
        let scene = &surf.scene;
        scene
            .hit_test_path(x as f32, y as f32)
            .into_iter()
            .filter_map(|id| scene.nodes.get(id))
            .any(|n| {
                let h = &n.handlers;
                h.on_click.is_some()
                    || h.on_pointer_up.is_some()
                    || h.on_pointer_down.is_some()
                    || h.on_text_input.is_some()
            })
    }

    /// A left click on the island that nothing else took (`_island.PointerReleased`).
    pub(super) fn click_on_island(
        &mut self,
        engine: &mut UiEngine,
        state: &AppState,
        sharing: &dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        now_s: f64,
    ) {
        let open = self.expanded_request || state.notch_state == NotchState::Expanded;
        if open {
            if state.settings.jelly {
                let popup_rects = self.context_menu.popup_rects();
                let popup_bottom = self.context_menu.popup_bottom();
                self.motion.jiggle(
                    engine,
                    &mut self.shape,
                    session,
                    &state.settings,
                    self.last_resolved.width,
                    self.last_resolved.height,
                    self.last_resolved.scale,
                    &popup_rects,
                    popup_bottom,
                );
            }
            return;
        }
        if self.card_up(sharing) {
            return;
        }
        self.motion.disarm_expand_140ms(&mut engine.motion, now_s);
        self.motion.stay_closed = false;
        self.expanded_request = true;
    }
}
