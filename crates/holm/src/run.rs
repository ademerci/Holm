//! The program side of `overlay-window.md`: carrying out the area `Overlay`'s effects in list order before the batch's
//! view updates (the order rule), turning backend answers into core events with their `OpId`, and the present loop
//! (three `Failed` in a row give `PresentFailed`; `NotYet` tried again every 10 ms, the 50th counts as `Failed`).

use std::collections::{HashMap, VecDeque};

use holm_core::overlay::{Effect, Event};
use holm_platform::{
    Keyboard, OverlayWindow, PlatformEvent, Rect, Topic, Topics, WindowId, WindowKind,
};

/// What a presenter answers (*The presenter is not an effect*).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    Done,
    /// Only X11 answers it; the Windows presenter never does.
    #[cfg_attr(windows, allow(dead_code))]
    NotYet,
    Failed,
}

/// The windows the program makes with `winit` and hands to the backend (`attach` or `adopt_window`).
pub trait Windows {
    fn create(&mut self, id: WindowId, kind: WindowKind) -> Result<(), &'static str>;
    fn destroy(&mut self, id: WindowId);
    fn present(&mut self, id: WindowId, buffer: &[u8], area: Rect, changed: &[Rect]) -> Presented;
}

/// What the present loop asks of the main loop after a present.
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    Nothing,
    /// Present the same buffer again in 10 ms (or at the toolkit's resize event, whichever comes first).
    Retry,
    /// Hand this to the core.
    Event(Event),
}

pub const FAILS: u8 = 3;
pub const NOT_YET_TRIES: u8 = 50;

#[derive(Default)]
pub struct Runner {
    fails: HashMap<WindowId, u8>,
    not_yet: HashMap<WindowId, u8>,
    hit_ops: VecDeque<(WindowId, holm_base::msg::OpId)>,
    kb_ops: VecDeque<(WindowId, holm_base::msg::OpId)>,
    cap_ops: VecDeque<(WindowId, holm_base::msg::OpId)>,
}

impl Runner {
    /// The order rule: the window effects of one batch, in list order, on the main thread; returns the view updates,
    /// which the caller hands to the UI only after this, and the events the program itself answers (`WindowCreated`).
    pub fn carry_out<P: OverlayWindow + Keyboard + Topics + ?Sized>(
        &mut self,
        batch: Vec<Effect>,
        w: &mut impl Windows,
        p: &P,
    ) -> (Vec<Effect>, Vec<Event>) {
        let mut views = Vec::new();
        let mut back = Vec::new();
        // shortcut: backend refusals (`Unsupported`, capability missing) are dropped here; the core learns of them
        // through `Capability` events.
        for e in batch {
            match e {
                Effect::WantFront => drop(p.want(Topic::Front, true)),
                Effect::Create(op, id, kind) => {
                    back.push(Event::WindowCreated(op, id, w.create(id, kind)))
                }
                Effect::Destroy(id) => {
                    w.destroy(id);
                    self.fails.remove(&id);
                    self.not_yet.remove(&id);
                }
                Effect::Activate(id) => drop(p.activate(id)),
                Effect::Show(id) => drop(p.show(id)),
                Effect::Hide(id) => drop(p.hide(id)),
                Effect::ReassertKinds(_) => drop(p.reassert_kinds()),
                Effect::Place(id, r) => drop(p.place(id, r)),
                Effect::SetHitRect(op, id, r) => {
                    self.hit_ops.push_back((id, op));
                    if p.set_hit_rect(id, r).is_err() {
                        self.hit_ops.pop_back();
                        back.push(Event::HitAreaSet(op, false));
                    }
                }
                Effect::TakeKeyboard(op, id) => {
                    self.kb_ops.push_back((id, op));
                    if p.take_keyboard(id).is_err() {
                        self.kb_ops.pop_back();
                        back.push(Event::KeyboardGranted(op, false));
                    }
                }
                Effect::GiveKeyboard(id) => drop(p.give_keyboard(id)),
                Effect::Raise(id) => drop(p.raise(id)),
                Effect::CheckFront => drop(p.check_front()),
                Effect::WatchClicks(on) => drop(p.watch_clicks(on)),
                Effect::GrabEscape(on) => drop(p.grab_escape(on)),
                Effect::RegisterHotKey(op, c) => {
                    if p.register_hot_key(op, c).is_err() {
                        back.push(Event::HotKeyResult(op, false));
                    }
                }
                Effect::UnregisterHotKey => drop(p.unregister_hot_key()),
                Effect::ExcludeFromCapture(op, id, on) => {
                    if on {
                        self.cap_ops.push_back((id, op));
                    }
                    if p.exclude_from_capture(id, on).is_err() && on {
                        self.cap_ops.pop_back();
                        back.push(Event::CaptureResult(op, id, false));
                    }
                }
                // View updates, and the effects for the program and the disk, after the window effects.
                later @ (Effect::Frame(_)
                | Effect::Fade { .. }
                | Effect::Dialog(_)
                | Effect::CloseMenu
                | Effect::NotchStartFailed { .. }
                | Effect::Set(_)
                | Effect::Cards(_)) => views.push(later),
            }
        }
        (views, back)
    }

    /// One present of a window's buffer and what follows from its answer.
    pub fn present(
        &mut self,
        w: &mut impl Windows,
        id: WindowId,
        buffer: &[u8],
        area: Rect,
        changed: &[Rect],
    ) -> After {
        match w.present(id, buffer, area, changed) {
            Presented::Done => {
                self.fails.remove(&id);
                self.not_yet.remove(&id);
                After::Nothing
            }
            Presented::NotYet => {
                let n = self.not_yet.entry(id).or_default();
                *n += 1;
                if *n < NOT_YET_TRIES {
                    return After::Retry;
                }
                self.not_yet.remove(&id);
                self.failed(id)
            }
            Presented::Failed => self.failed(id),
        }
    }

    fn failed(&mut self, id: WindowId) -> After {
        let n = self.fails.entry(id).or_default();
        *n += 1;
        if *n >= FAILS {
            self.fails.remove(&id);
            After::Event(Event::PresentFailed(id))
        } else {
            // A failed present keeps the last picture; the loop presents the same buffer again at once.
            After::Retry
        }
    }

    /// A backend event for the area `Overlay`, with the `OpId` of the effect it answers where the backend gives none.
    pub fn translate(&mut self, e: PlatformEvent) -> Option<Event> {
        let take = |q: &mut VecDeque<(WindowId, holm_base::msg::OpId)>, id: WindowId| {
            let i = q.iter().position(|(w, _)| *w == id)?;
            q.remove(i).map(|(_, op)| op)
        };
        Some(match e {
            PlatformEvent::Capability(c, v) => Event::Capability(c, v),
            PlatformEvent::ScreensChanged(s) => Event::ScreensChanged(s),
            PlatformEvent::WindowCreated(op, id, r) => Event::WindowCreated(op, id, r),
            PlatformEvent::WindowLost(id) => Event::WindowLost(id),
            PlatformEvent::WindowBounds(id, r) => Event::WindowBounds(id, r),
            PlatformEvent::HitAreaSet(id, ok) => {
                Event::HitAreaSet(take(&mut self.hit_ops, id)?, ok)
            }
            PlatformEvent::KeyboardGranted(id, ok) => {
                Event::KeyboardGranted(take(&mut self.kb_ops, id)?, ok)
            }
            PlatformEvent::KeyboardGone(_) => Event::KeyboardGone,
            PlatformEvent::PointerPressed {
                button,
                x,
                y,
                in_holm,
            } => Event::PointerPressed {
                button,
                x,
                y,
                in_holm,
            },
            PlatformEvent::EscapePressed => Event::EscapePressed,
            PlatformEvent::HotKeyPressed => Event::HotKeyPressed,
            PlatformEvent::HotKeyResult(op, ok) => Event::HotKeyResult(op, ok),
            PlatformEvent::HotKeyLost => Event::HotKeyLost,
            PlatformEvent::CaptureResult(id, ok) => {
                Event::CaptureResult(take(&mut self.cap_ops, id)?, id, ok)
            }
            PlatformEvent::FrontWindow {
                fullscreen,
                covers_notch,
                program,
                maximized,
                on_notch_display,
            } => Event::FrontWindow {
                fullscreen,
                covers_notch,
                program: Some(program),
                maximized,
                on_notch_display,
            },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
