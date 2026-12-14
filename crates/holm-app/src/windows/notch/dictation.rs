//! Dictation with Handy (github.com/cjpais/Handy, free, offline, MIT-licensed by CJ Pais), as
//! `NotchWindow.Dictation.cs`: while Handy listens, the notch says so. Holm hooks into Handy if it
//! is installed, and otherwise offers to fetch its official installer (Windows) or opens its
//! release page (Linux).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use holm_core::system::sensor_use::{Sensor, SensorUse};
use holm_platform::{PlatformServices, Subscription, UiDispatcher};
use holm_ui::UiEngine;

use super::NotchWindow;
use crate::state::AppState;

const HANDY_RELEASE: &str = "https://github.com/cjpais/Handy/releases/latest";
const MIC_GLYPH: char = '\u{E720}';
/// The card that offers to get Handy.
const TASK_OFFER: &str = "handy-offer";
/// The card that shows while Handy's installer is fetched.
const TASK_GET: &str = "handy-get";

pub struct DictationState {
    /// A (re)start is due: at start-up and when the switch changes. The next frame does it.
    restart: bool,
    /// The switch as it was last applied.
    applied: bool,
    /// What the backend last said about Handy listening, until the next frame reads it.
    heard: Arc<Mutex<Option<bool>>>,
    _heard_sub: Subscription,
    /// The fetch of Handy's installer that runs now: its cancel flag and its answer (installer opened).
    install: Option<(Arc<AtomicBool>, Receiver<bool>)>,
}

impl DictationState {
    pub fn new(platform: &PlatformServices, dispatcher: &Arc<dyn UiDispatcher>) -> Self {
        let heard = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&heard);
        let wake = Arc::clone(dispatcher);
        let sub = platform.dictation.subscribe_listening_changed(Arc::new(move |on| {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(on);
            wake.post(Box::new(|| {}));
        }));
        Self {
            restart: false,
            applied: false,
            heard,
            _heard_sub: sub,
            install: None,
        }
    }
}

/// Where the backend can't see Handy's overlay: Handy recording from the microphone means it listens.
pub fn handy_records(sensor_use: &SensorUse) -> bool {
    sensor_use.sensor == Sensor::Microphone
        && (sensor_use.name.eq_ignore_ascii_case("handy")
            || sensor_use.key.eq_ignore_ascii_case("handy")
            || sensor_use.key.to_ascii_lowercase().ends_with("handy.exe"))
}

impl NotchWindow {
    /// Asks for a (re)start of dictation when the switch is not what was last applied.
    pub(super) fn request_dictation(&mut self, switch: bool, at_start: bool) {
        if at_start || switch != self.dictation.applied {
            self.dictation.restart = true;
        }
    }

    /// Does what is due for dictation in this frame; true when the notch must be laid out again.
    pub(super) fn step_dictation(
        &mut self,
        engine: &mut UiEngine,
        state: &AppState,
        platform: &PlatformServices,
        now_s: f64,
    ) -> bool {
        let mut changed = false;
        if std::mem::take(&mut self.dictation.restart) {
            changed |= self.start_dictation(engine, state, platform, now_s);
        }
        let heard = self.dictation.heard.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(on) = heard {
            let on = on && self.dictation.applied;
            changed |= std::mem::replace(&mut self.notify.dictation_listening, on) != on;
        }
        changed | self.step_handy_install(engine, state, platform, now_s)
    }

    fn start_dictation(
        &mut self,
        engine: &mut UiEngine,
        state: &AppState,
        platform: &PlatformServices,
        now_s: f64,
    ) -> bool {
        platform.dictation.stop();
        let mut changed = std::mem::take(&mut self.notify.dictation_listening);
        self.dictation.applied = state.settings.dictation;
        if !state.settings.dictation {
            return changed;
        }
        let Some(program) = platform.dictation.find_handy() else {
            return self.offer_handy(engine, now_s) || changed;
        };
        // The backends keep their own time: the ticker they ask for has nothing to do here.
        platform.dictation.start(
            Arc::clone(&self.dispatcher),
            Arc::new(|_tick: Arc<dyn Fn() + Send + Sync>| |_running: bool| {}),
        );
        // Without its overlay Handy shows nothing a window can see, so the notch couldn't either.
        if platform.dictation.overlay_off() {
            self.notify.show_peek(
                "Turn Handy's overlay on",
                "Handy › Settings",
                5.0,
                now_s,
                &mut engine.motion,
            );
            changed = true;
        }
        // Handy runs in the tray; start it (hidden) if it isn't running yet.
        platform.dictation.launch(&program);
        changed
    }

    /// Handy isn't on this computer: offer its official installer (the person installs it, Holm
    /// only fetches it).
    fn offer_handy(&mut self, engine: &mut UiEngine, now_s: f64) -> bool {
        if self.notify.is_task_active() {
            return false;
        }
        self.notify.show_task_card(
            TASK_OFFER,
            "Dictation needs Handy",
            "Free and offline, by CJ Pais (MIT). Get it from its GitHub releases?",
            Some("Get Handy"),
            Some("Not now"),
            None,
            None,
            None,
            None,
            Some(MIC_GLYPH),
            Some(15.0),
            now_s,
            &mut engine.motion,
            Arc::new(|_, _| {}),
        );
        true
    }

    /// A button of one of the Handy cards; false when the card that shows is another one.
    pub(super) fn handy_task_button(
        &mut self,
        idx: usize,
        engine: &mut UiEngine,
        platform: &PlatformServices,
        now_s: f64,
    ) -> bool {
        let get = match self.notify.active_task_tag() {
            Some(TASK_OFFER) => idx == 0,
            Some(TASK_GET) => {
                if let Some((cancel, _)) = self.dictation.install.take() {
                    cancel.store(true, Ordering::Relaxed);
                }
                false
            }
            _ => return false,
        };
        self.notify.hide_task_with_motion(now_s, &mut engine.motion);
        if get {
            self.get_handy(engine, platform, now_s);
        }
        true
    }

    fn get_handy(&mut self, engine: &mut UiEngine, platform: &PlatformServices, now_s: f64) {
        let cancel = Arc::new(AtomicBool::new(false));
        let (done, answer) = channel();
        if let Some(rt) = self.runtime_handle.as_ref() {
            let dictation = Arc::clone(&platform.dictation);
            let stop = Arc::clone(&cancel);
            let wake = Arc::clone(&self.dispatcher);
            rt.spawn(async move {
                let _ = done.send(dictation.install_async(stop).await);
                wake.post(Box::new(|| {}));
            });
        }
        // Without a runtime `done` is gone already and the next frame opens the release page.
        self.dictation.install = Some((cancel, answer));
        self.notify.show_task_card(
            TASK_GET,
            "Getting Handy…",
            "From github.com/cjpais/Handy",
            None,
            Some("Cancel"),
            None,
            None,
            None,
            None,
            Some(MIC_GLYPH),
            None,
            now_s,
            &mut engine.motion,
            Arc::new(|_, _| {}),
        );
    }

    fn step_handy_install(
        &mut self,
        engine: &mut UiEngine,
        state: &AppState,
        platform: &PlatformServices,
        now_s: f64,
    ) -> bool {
        let Some((_, answer)) = self.dictation.install.as_ref() else {
            return false;
        };
        let installer_open = match answer.try_recv() {
            Ok(open) => open,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => false,
        };
        self.dictation.install = None;
        if self.notify.active_task_tag() == Some(TASK_GET) {
            self.notify.hide_task_with_motion(now_s, &mut engine.motion);
        }
        let title = if installer_open {
            "Handy's installer is open"
        } else {
            // Linux, or the installer could not be fetched: a package or an AppImage, the person
            // picks on the release page.
            platform.shell.open(Path::new(HANDY_RELEASE));
            "Handy's release page is open"
        };
        self.notify.show_peek(
            title,
            "Holm hooks in once it's installed",
            4.0,
            now_s,
            &mut engine.motion,
        );
        if installer_open && state.settings.dictation && platform.dictation.find_handy().is_some() {
            self.dictation.restart = true;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;

    #[test]
    fn handy_listens_only_while_it_records_from_the_microphone() {
        let since = Timestamp::UNIX_EPOCH;
        let mic = |name: &str, key: &str| SensorUse::new(Sensor::Microphone, name, key, since);
        assert!(handy_records(&mic("Handy", "")));
        assert!(handy_records(&mic("", "handy")));
        assert!(handy_records(&mic("", r"C:\Program Files\Handy\Handy.exe")));
        assert!(!handy_records(&mic("Discord", "discord.exe")));
        assert!(!handy_records(&SensorUse::new(Sensor::Camera, "Handy", "handy", since)));
    }
}
