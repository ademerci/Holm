//! The traits of architecture 6.1. Each effect is one method named like the effect, its `OpId` first; every method
//! answers `Done`. A default body answers `Unsupported`, so a backend writes only what its system offers.
//! The macro also writes the recording methods of `ScriptedPlatform` and `every_call` for the contract test.

use std::path::PathBuf;

use holm_base::msg::{CallQueues, OpId, WorkerId};

use crate::fakes::{EmptyPlatform, ScriptedPlatform};
use crate::types::*;

/// A value for each argument type, so the contract test can call every method.
#[cfg(test)]
pub(crate) trait Sample {
    fn sample() -> Self;
}

#[cfg(test)]
impl Sample for OpId {
    fn sample() -> Self {
        OpId(1)
    }
}

macro_rules! sample_default {
    ($($t:ty),*) => { $(#[cfg(test)] impl Sample for $t { fn sample() -> Self { Default::default() } })* };
}

sample_default!(
    bool,
    f32,
    u64,
    String,
    PathBuf,
    Vec<PathBuf>,
    Vec<CallDevice>,
    CallQueues,
    Topic,
    WindowId,
    WindowKind,
    Rect,
    ScreenId,
    HotKeyCombo,
    Backdrop,
    KeySet,
    MediaCommand,
    ClipboardAsk,
    ClipboardContent,
    ClipboardMark,
    WatchedFolder,
    SettingsPage,
    Sound,
    AiTarget
);

macro_rules! platform_traits {
    ($(
        $(#[$doc:meta])*
        trait $T:ident { $( fn $m:ident($($a:ident : $t:ty),*) needs $cap:expr; )* }
    )*) => {
        $(
            $(#[$doc])*
            pub trait $T {
                $(
                    fn $m(&self, $($a: $t),*) -> Done {
                        $(let _ = $a;)*
                        Err(Unsupported)
                    }
                )*
            }

            impl $T for EmptyPlatform {}

            impl $T for ScriptedPlatform {
                $(
                    fn $m(&self, $($a: $t),*) -> Done {
                        let needs: Option<Cap> = $cap;
                        self.record(stringify!($m), format!("{:?}", ($(&$a,)*)), needs)
                    }
                )*
            }
        )*

        /// Calls every effect method once with sample arguments (architecture 6.4 point 4).
        #[cfg(test)]
        pub(crate) fn every_call(p: &dyn Platform) -> Vec<(&'static str, Done)> {
            vec![$($( (stringify!($m), {
                $(let $a: $t = Sample::sample();)*
                <dyn Platform as $T>::$m(p, $($a),*)
            }), )*)*]
        }
    };
}

use Cap::*;

platform_traits! {
    /// `Want(topic, bool)` (architecture 6.1 `WantedEvents`).
    trait Topics {
        fn want(topic: Topic, on: bool) needs topic.cap();
    }

    /// `overlay-window.md`; `CheckFront` and `Raise` exist only on Windows.
    trait OverlayWindow {
        fn create(op: OpId, window: WindowId, kind: WindowKind) needs Some(Overlay);
        fn show(window: WindowId) needs Some(Overlay);
        fn hide(window: WindowId) needs Some(Overlay);
        fn reassert_kinds() needs Some(Overlay);
        fn place(window: WindowId, rect: Rect) needs Some(Overlay);
        fn set_hit_rect(window: WindowId, rect: Rect) needs Some(ClickThrough);
        fn take_keyboard(window: WindowId) needs Some(Overlay);
        fn give_keyboard(window: WindowId) needs Some(Overlay);
        fn activate(window: WindowId) needs Some(Overlay);
        fn set_minimized(window: WindowId, on: bool) needs Some(Overlay);
        fn set_maximized(window: WindowId, on: bool) needs Some(Overlay);
        fn set_fullscreen(window: WindowId, on: bool) needs Some(Overlay);
        fn begin_drag(window: WindowId) needs Some(Overlay);
        fn set_corners(window: WindowId, radius: f32) needs Some(Overlay);
        fn set_backdrop(window: WindowId, backdrop: Backdrop) needs Some(Transparency);
        fn exclude_from_capture(window: WindowId, on: bool) needs Some(CaptureExclusion);
        fn destroy(window: WindowId) needs Some(Overlay);
        fn raise(window: WindowId) needs Some(Raise);
        fn check_front() needs Some(Raise);
        fn high_res_timer(on: bool) needs None;
    }

    /// Shortcut, Escape, clicks and media keys.
    trait Keyboard {
        fn register_hot_key(op: OpId, combo: HotKeyCombo) needs Some(HotKey);
        fn unregister_hot_key() needs Some(HotKey);
        fn grab_escape(on: bool) needs Some(Overlay);
        fn watch_clicks(on: bool) needs Some(ClickWatch);
        fn take_keys(keys: KeySet) needs Some(MediaKeys);
    }

    /// `tools.md` clipboard effects.
    trait Clipboard {
        fn read_clipboard_formats(op: OpId) needs Some(Cap::Clipboard);
        fn read_clipboard(op: OpId, ask: ClipboardAsk) needs Some(Cap::Clipboard);
        fn write_clipboard(op: OpId, content: ClipboardContent, mark: ClipboardMark) needs Some(Cap::Clipboard);
        fn clear_clipboard(op: OpId, if_seq: u64) needs Some(Cap::Clipboard);
    }

    trait DragDrop {
        fn start_drag(paths: Vec<PathBuf>) needs Some(Overlay);
    }

    /// `media.md`; `player` is the id of `PlayerSnapshot`.
    trait MediaControl {
        fn media_command(op: OpId, player: String, command: MediaCommand) needs Some(Music);
        fn read_cover(op: OpId, player: String) needs Some(Music);
        fn raise_player(op: OpId, player: String) needs Some(Music);
    }

    /// `ReadOutputs` is always carried out (A.4).
    trait AudioControl {
        fn set_volume(level: f32) needs Some(Volume);
        fn set_mute(on: bool) needs Some(Volume);
        fn set_app_volume(app: String, level: f32) needs Some(AppVolume);
        fn set_app_mute(app: String, on: bool) needs Some(AppVolume);
        fn read_outputs() needs None;
        fn choose_output(op: OpId, id: String) needs Some(ChooseOutput);
        fn mute_mic(op: OpId, on: bool) needs Some(MicMute);
    }

    /// `streams-and-calls.md`: `queues` are the call's queues, made by `holm` (C.22).
    trait AudioStreams {
        fn open_call_devices(op: OpId, devices: Vec<CallDevice>, queues: CallQueues) needs Some(Calls);
        fn close_call_devices(devices: Vec<CallDevice>) needs Some(Calls);
    }

    /// `ReadPower` is always carried out (A.4).
    trait Power {
        fn read_power() needs None;
    }

    /// `ReadBluetooth` is always carried out (A.4).
    trait Bluetooth {
        fn read_bluetooth(op: OpId) needs None;
        fn set_radio(op: OpId, on: bool) needs Some(BluetoothRadio);
        fn connect_device(op: OpId, id: String, on: bool) needs Some(BluetoothBatteries);
    }

    trait Connectivity {
        fn read_link(op: OpId) needs Some(Online);
    }

    trait Location {
        fn ask_position(op: OpId) needs Some(Cap::Location);
    }

    trait Notifications {
        fn ask_notification_access(op: OpId) needs Some(NotificationTexts);
        fn refresh_notifications(op: OpId) needs Some(NotificationTexts);
        fn app_logo(op: OpId, app: String) needs Some(Cap::Notifications);
    }

    /// `ReadText` is always carried out (A.4: a language can be added later).
    trait Capture {
        fn grab_screen(op: OpId, screen: ScreenId) needs Some(ScreenPicture);
        fn read_text(op: OpId, file: PathBuf) needs None;
    }

    trait Drives {
        fn eject(op: OpId, drive: String) needs Some(DiskEject);
        fn free_space(op: OpId, folder: PathBuf) needs Some(Shell);
        fn read_file_facts(op: OpId, paths: Vec<PathBuf>) needs Some(Shell);
        fn read_system_disk(op: OpId) needs Some(Shell);
        fn open_storage(op: OpId) needs Some(Shell);
        fn watch_folder(folder: WatchedFolder, on: bool) needs Some(Shell);
        fn check_paths(op: OpId, paths: Vec<PathBuf>) needs Some(Shell);
    }

    /// Opening, dialogs, sounds and Handy. `FindHandy`, `StartHandy` are always carried out (A.4).
    trait Shell {
        fn open(op: OpId, target: String) needs Some(Open);
        fn show_in_folder(op: OpId, path: PathBuf) needs Some(ShowInFolder);
        fn activate(op: OpId, app_id: String) needs Some(Cap::Shell);
        fn open_target(op: OpId, target: AiTarget) needs Some(Open);
        fn open_settings(page: SettingsPage) needs Some(Cap::Shell);
        fn pick_files(op: OpId) needs Some(FileChooser);
        fn pick_design_file(op: OpId) needs Some(FileChooser);
        fn pick_code_file(op: OpId) needs Some(FileChooser);
        fn pick_program(op: OpId) needs Some(FileChooser);
        fn play(sound: Sound) needs Some(Sounds);
        fn stop_sound() needs Some(Sounds);
        fn find_handy(op: OpId) needs None;
        fn start_handy(path: PathBuf) needs None;
        fn move_handy_bar() needs Some(Dictation);
        fn trim_memory() needs None;
    }

    trait Autostart {
        fn autostart(op: OpId, on: bool) needs Some(Cap::Autostart);
        fn autostart_read() needs Some(Cap::Autostart);
    }
}

/// The plain functions (`platform-windows.md` *Plain functions*): answers at once, no event. The defaults are the
/// answers of a system without the part.
pub trait Plain {
    fn seal(&self, purpose: &[u8], bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        let _ = (purpose, bytes);
        Err(SealError::NoSystemSeal)
    }
    fn open_sealed(&self, purpose: &[u8], bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        let _ = (purpose, bytes);
        Err(SealError::NoSystemSeal)
    }
    fn open_foreign(&self, bytes: &[u8]) -> Result<Vec<u8>, SealError> {
        let _ = bytes;
        Err(SealError::NoSystemSeal)
    }
    fn user_name(&self) -> Option<String> {
        None
    }
    fn computer_name(&self) -> Option<String> {
        None
    }
    fn known_folder(&self, which: KnownFolder) -> Option<PathBuf> {
        let _ = which;
        None
    }
    fn grab_frame(&self, screen: &ScreenId) -> Option<Picture> {
        let _ = screen;
        None
    }
    fn set_chime(&self, wav: &'static [u8]) {
        let _ = wav;
    }
    fn pointer_x(&self) -> Option<i32> {
        None
    }
    fn adapters(&self) -> Vec<Adapter> {
        Vec::new()
    }
}

impl Plain for EmptyPlatform {}
impl Plain for ScriptedPlatform {}

/// A backend value: every trait, the capabilities and the calls of `events-and-effects.md` E.
pub trait Platform:
    Topics
    + OverlayWindow
    + Keyboard
    + Clipboard
    + DragDrop
    + MediaControl
    + AudioControl
    + AudioStreams
    + Power
    + Bluetooth
    + Connectivity
    + Location
    + Notifications
    + Capture
    + Drives
    + Shell
    + Autostart
    + Plain
{
    /// Every name at once, without a system call.
    fn capabilities(&self) -> Capabilities;
    /// Empties the queue of a dead thread (not for `Job` and `Session`).
    fn clear(&self, worker: WorkerId);
    /// Spawns a new body for a dead thread; empties nothing.
    fn restart(&self, worker: WorkerId);
    /// Takes a queued job out or flags a running one.
    fn cancel(&self, op: OpId);
}
