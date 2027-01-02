//! P. Sound through `libpulse` (LNX-012 to LNX-015, LNX-026, LNX-030) and the Handy listening of F.6.
//!
//! One context on one `pa_threaded_mainloop`. Every call from Holm locks the loop, then the state; callbacks run on the
//! library thread, which already holds the loop lock, and take the state. A callback that finds the state taken runs
//! inside one of our own calls (a state change `libpulse` reports at once): it is skipped and the caller checks the
//! state itself afterwards.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use holm_base::msg::{OpId, Wall};
use holm_platform::*;
use libloading::Library;

use crate::pure::sound as rules;

// --- The hand-declared part of libpulse (architecture 6.3) ---------------------------------------------------------

#[repr(C)]
struct Opaque {
    _p: [u8; 0],
}
type Ml = Opaque;
type Ctx = Opaque;
type Op = Opaque;
type Stream = Opaque;
type Props = Opaque;
type TimeEvent = Opaque;

#[repr(C)]
#[allow(dead_code)]
struct Api {
    userdata: *mut c_void,
    io_new: *const c_void,
    io_enable: *const c_void,
    io_free: *const c_void,
    io_set_destroy: *const c_void,
    time_new: *const c_void,
    time_restart: *const c_void,
    time_free: unsafe extern "C" fn(*mut TimeEvent),
}

#[repr(C)]
#[allow(dead_code)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
#[allow(dead_code)]
struct ChannelMap {
    channels: u8,
    map: [c_int; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CVolume {
    channels: u8,
    values: [u32; 32],
}

impl CVolume {
    fn of(ch: &[u32]) -> CVolume {
        let mut v = CVolume {
            channels: ch.len().min(32) as u8,
            values: [0; 32],
        };
        for (d, s) in v.values.iter_mut().zip(ch) {
            *d = *s;
        }
        v
    }
    fn list(&self) -> Vec<u32> {
        self.values[..(self.channels as usize).min(32)].to_vec()
    }
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct ServerInfo {
    user_name: *const c_char,
    host_name: *const c_char,
    server_version: *const c_char,
    server_name: *const c_char,
    sample_spec: SampleSpec,
    default_sink_name: *const c_char,
    default_source_name: *const c_char,
}

#[repr(C)]
#[allow(dead_code)]
struct PortInfo {
    name: *const c_char,
}

// Only the leading fields Holm reads; the library owns the structures.
#[repr(C)]
#[allow(dead_code)]
struct SinkInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    sample_spec: SampleSpec,
    channel_map: ChannelMap,
    owner_module: u32,
    volume: CVolume,
    mute: c_int,
    monitor_source: u32,
    monitor_source_name: *const c_char,
    latency: u64,
    driver: *const c_char,
    flags: c_int,
    proplist: *mut Props,
    configured_latency: u64,
    base_volume: u32,
    state: c_int,
    n_volume_steps: u32,
    card: u32,
    n_ports: u32,
    ports: *mut *mut PortInfo,
    active_port: *mut PortInfo,
}

#[repr(C)]
#[allow(dead_code)]
struct SinkInputInfo {
    index: u32,
    name: *const c_char,
    owner_module: u32,
    client: u32,
    sink: u32,
    sample_spec: SampleSpec,
    channel_map: ChannelMap,
    volume: CVolume,
    buffer_usec: u64,
    sink_usec: u64,
    resample_method: *const c_char,
    driver: *const c_char,
    mute: c_int,
    proplist: *mut Props,
    corked: c_int,
}

#[repr(C)]
#[allow(dead_code)]
struct SourceInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
    sample_spec: SampleSpec,
    channel_map: ChannelMap,
    owner_module: u32,
    volume: CVolume,
    mute: c_int,
    monitor_of_sink: u32,
}

#[repr(C)]
#[allow(dead_code)]
struct SourceOutputInfo {
    index: u32,
    name: *const c_char,
    owner_module: u32,
    client: u32,
    source: u32,
    sample_spec: SampleSpec,
    channel_map: ChannelMap,
    buffer_usec: u64,
    source_usec: u64,
    resample_method: *const c_char,
    driver: *const c_char,
    proplist: *mut Props,
    corked: c_int,
}

type CtxCb = Option<extern "C" fn(*mut Ctx, *mut c_void)>;
type SubCb = Option<extern "C" fn(*mut Ctx, u32, u32, *mut c_void)>;
type SuccessCb = extern "C" fn(*mut Ctx, c_int, *mut c_void);
type ServerCb = extern "C" fn(*mut Ctx, *const ServerInfo, *mut c_void);
type SinkCb = extern "C" fn(*mut Ctx, *const SinkInfo, c_int, *mut c_void);
type InputCb = extern "C" fn(*mut Ctx, *const SinkInputInfo, c_int, *mut c_void);
type SourceCb = extern "C" fn(*mut Ctx, *const SourceInfo, c_int, *mut c_void);
type OutputCb = extern "C" fn(*mut Ctx, *const SourceOutputInfo, c_int, *mut c_void);
type TimeCb = extern "C" fn(*mut Api, *mut TimeEvent, *const c_void, *mut c_void);
type StreamCb = Option<extern "C" fn(*mut Stream, *mut c_void)>;
type ReadCb = Option<extern "C" fn(*mut Stream, usize, *mut c_void)>;

macro_rules! lib {
    ($($f:ident : fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Fns {
            _lib: Library,
            $($f: unsafe extern "C" fn($($a),*) $(-> $r)?,)*
        }
        impl Fns {
            /// P.1: `libpulse.so.0` with every symbol, or none.
            fn load() -> Option<Fns> {
                // SAFETY: libpulse runs no code at load that depends on our state; each symbol gets the C type of
                // its header.
                unsafe {
                    let lib = Library::new("libpulse.so.0").ok()?;
                    $(let $f = *lib
                        .get::<unsafe extern "C" fn($($a),*) $(-> $r)?>(concat!(stringify!($f), "\0").as_bytes())
                        .ok()?;)*
                    Some(Fns { _lib: lib, $($f,)* })
                }
            }
        }
    };
}

lib! {
    pa_threaded_mainloop_new: fn() -> *mut Ml;
    pa_threaded_mainloop_start: fn(*mut Ml) -> c_int;
    pa_threaded_mainloop_stop: fn(*mut Ml);
    pa_threaded_mainloop_free: fn(*mut Ml);
    pa_threaded_mainloop_lock: fn(*mut Ml);
    pa_threaded_mainloop_unlock: fn(*mut Ml);
    pa_threaded_mainloop_get_api: fn(*mut Ml) -> *mut Api;
    pa_context_new: fn(*mut Api, *const c_char) -> *mut Ctx;
    pa_context_unref: fn(*mut Ctx);
    pa_context_connect: fn(*mut Ctx, *const c_char, c_int, *const c_void) -> c_int;
    pa_context_disconnect: fn(*mut Ctx);
    pa_context_get_state: fn(*mut Ctx) -> c_int;
    pa_context_errno: fn(*mut Ctx) -> c_int;
    pa_context_set_state_callback: fn(*mut Ctx, CtxCb, *mut c_void);
    pa_context_set_subscribe_callback: fn(*mut Ctx, SubCb, *mut c_void);
    pa_context_subscribe: fn(*mut Ctx, u32, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_get_server_info: fn(*mut Ctx, ServerCb, *mut c_void) -> *mut Op;
    pa_context_get_sink_info_list: fn(*mut Ctx, SinkCb, *mut c_void) -> *mut Op;
    pa_context_get_sink_info_by_name: fn(*mut Ctx, *const c_char, SinkCb, *mut c_void) -> *mut Op;
    pa_context_get_sink_input_info_list: fn(*mut Ctx, InputCb, *mut c_void) -> *mut Op;
    pa_context_get_source_info_list: fn(*mut Ctx, SourceCb, *mut c_void) -> *mut Op;
    pa_context_get_source_output_info_list: fn(*mut Ctx, OutputCb, *mut c_void) -> *mut Op;
    pa_context_set_sink_volume_by_name: fn(*mut Ctx, *const c_char, *const CVolume, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_set_sink_mute_by_name: fn(*mut Ctx, *const c_char, c_int, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_set_sink_input_volume: fn(*mut Ctx, u32, *const CVolume, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_set_sink_input_mute: fn(*mut Ctx, u32, c_int, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_set_default_sink: fn(*mut Ctx, *const c_char, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_set_source_mute_by_name: fn(*mut Ctx, *const c_char, c_int, SuccessCb, *mut c_void) -> *mut Op;
    pa_context_rttime_new: fn(*mut Ctx, u64, TimeCb, *mut c_void) -> *mut TimeEvent;
    pa_rtclock_now: fn() -> u64;
    pa_operation_unref: fn(*mut Op);
    pa_proplist_gets: fn(*mut Props, *const c_char) -> *const c_char;
    pa_proplist_new: fn() -> *mut Props;
    pa_proplist_sets: fn(*mut Props, *const c_char, *const c_char) -> c_int;
    pa_proplist_free: fn(*mut Props);
    pa_stream_new_with_proplist: fn(*mut Ctx, *const c_char, *const SampleSpec, *const c_void, *mut Props) -> *mut Stream;
    pa_stream_connect_record: fn(*mut Stream, *const c_char, *const BufferAttr, c_int) -> c_int;
    pa_stream_connect_playback: fn(*mut Stream, *const c_char, *const BufferAttr, c_int, *const CVolume, *mut Stream) -> c_int;
    pa_stream_set_state_callback: fn(*mut Stream, StreamCb, *mut c_void);
    pa_stream_set_read_callback: fn(*mut Stream, ReadCb, *mut c_void);
    pa_stream_get_state: fn(*mut Stream) -> c_int;
    pa_stream_peek: fn(*mut Stream, *mut *const c_void, *mut usize) -> c_int;
    pa_stream_drop: fn(*mut Stream) -> c_int;
    pa_stream_disconnect: fn(*mut Stream) -> c_int;
    pa_stream_unref: fn(*mut Stream);
}

const NOAUTOSPAWN: c_int = 1;
const CTX_READY: c_int = 4;
const CTX_FAILED: c_int = 5;
const CTX_TERMINATED: c_int = 6;
const STREAM_READY: c_int = 2;
const STREAM_FAILED: c_int = 3;
const STREAM_TERMINATED: c_int = 4;
const S16LE: c_int = 3;
const ADJUST_LATENCY: c_int = 0x2000;
const INVALID: u32 = u32::MAX;
// Subscription masks: sink, source, sink input, source output, server.
const SUBSCRIBE: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x80;
const F_SINK: u32 = 0;
const F_SOURCE: u32 = 1;
const F_SINK_INPUT: u32 = 2;
const F_SOURCE_OUTPUT: u32 = 3;
const F_SERVER: u32 = 7;

fn text(p: *const c_char) -> Option<String> {
    // SAFETY: libpulse hands NUL-terminated texts that live for the callback.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

fn now() -> Wall {
    Wall(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64),
    )
}

// --- State ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Unloaded,
    Connecting,
    Ready,
    Backoff,
}

/// One-shot effects (P.3).
#[derive(Clone, Debug)]
enum Shot {
    Volume(f32),
    Mute(bool),
    AppVolume(String, f32),
    AppMute(String, bool),
    ReadOutputs,
    Choose(OpId, String),
    MuteMic(OpId, bool),
}

/// An answer the core waits for; failed when the server goes before it came (P.3).
#[derive(Clone, Copy, Debug)]
enum Answer {
    None,
    Outputs,
    Chosen(OpId),
    Mic(OpId, bool),
}

/// What an operation's callback goes on with.
enum What {
    /// Defaults read; then these.
    Server(Vec<Next>),
    Volume {
        found: bool,
    },
    SetVolume(f32),
    Outputs(Vec<Output>),
    Mixer(Vec<rules::SinkInput>),
    SetApp(String, Option<f32>, Option<bool>),
    Sources(Vec<(u32, String, bool, bool)>),
    Recorders(Vec<rules::SourceOutput>),
    Done(Answer),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    Volume,
    Outputs,
    Privacy,
    Loudness,
}

struct Job {
    sh: *const Shared,
    what: What,
    answer: u64,
}

struct Call {
    op: OpId,
    stream: *mut Stream,
    ud: *mut CallUd,
    answered: bool,
}

struct CallUd {
    sh: *const Shared,
    device: CallDevice,
}

struct State {
    phase: Phase,
    ctx: *mut Ctx,
    marked: bool,
    tries: u32,
    retry: *mut TimeEvent,
    deadline: *mut TimeEvent,
    mixer_timer: *mut TimeEvent,
    wanted: HashSet<Topic>,
    pending: Vec<Shot>,
    busy: u32,
    answers: HashMap<u64, Answer>,
    next_answer: u64,
    default_sink: Option<String>,
    default_source: Option<String>,
    /// The last volume read (channels, mute), and the one Holm expects after its own change (P.4).
    last: Option<(Vec<u32>, bool)>,
    expected: Option<(Vec<u32>, bool)>,
    volume_first: bool,
    sources: Vec<(u32, String, bool, bool)>,
    recording: Option<Vec<(String, String)>>,
    since: HashMap<(String, String), Wall>,
    mic: Option<Option<bool>>,
    handy: bool,
    loud: *mut Stream,
    loud_rest: Vec<i16>,
    calls: HashMap<CallDevice, Call>,
}

struct Shared {
    f: Fns,
    ml: *mut Ml,
    api: *mut Api,
    server: Option<CString>,
    send: EventSender,
    own_pid: u32,
    no_server: AtomicBool,
    st: Mutex<State>,
}

// SAFETY: the raw pointers are only used with the main loop locked (see the module text).
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// The sound client; loads `libpulse` at the first use (state table: `Unloaded`).
pub struct Sound {
    send: EventSender,
    server: Option<String>,
    s: OnceLock<Option<Arc<Shared>>>,
}

/// The rows of *Windows and Linux* that also need a server once a connection was tried.
const SERVER_ROWS: [Cap; 7] = [
    Cap::AppVolume,
    Cap::Loudness,
    Cap::Outputs,
    Cap::ChooseOutput,
    Cap::MicMute,
    Cap::Calls,
    Cap::CallSound,
];

impl Sound {
    /// `server` `None` is the user's default server; tests give a private one.
    pub fn new(send: EventSender, server: Option<String>) -> Sound {
        Sound {
            send,
            server,
            s: OnceLock::new(),
        }
    }

    fn shared(&self) -> Option<&Arc<Shared>> {
        self.s
            .get_or_init(|| Shared::start(self.send.clone(), self.server.as_deref()))
            .as_ref()
    }

    /// Whether a connection was tried and no server answered (capability rows of *Windows and Linux*).
    pub fn no_server(&self) -> bool {
        self.s
            .get()
            .and_then(Option::as_ref)
            .is_some_and(|s| s.no_server.load(Ordering::SeqCst))
    }

    /// The rows of [`SERVER_ROWS`] after a try; the library rows come from the start check.
    pub fn fix_capabilities(&self, c: &mut Capabilities) {
        if self.no_server() {
            for k in SERVER_ROWS {
                if c.get(k) == Capability::Available {
                    c.set(k, Capability::Missing("no sound server"));
                }
            }
        }
    }

    /// `Want(topic, on)` for `Volume`, `AppVolume`, `Loudness`, `Privacy`, `Dictation`.
    pub fn want(&self, topic: Topic, on: bool) {
        let Some(sh) = self.shared() else {
            // P.7: without the library the mixer says so.
            if on && topic == Topic::AppVolume {
                (self.send)(PlatformEvent::AppVolumes(None));
            }
            if on && topic == Topic::Volume {
                (self.send)(PlatformEvent::Volume {
                    level: None,
                    muted: false,
                    cause: VolumeCause::Read,
                });
            }
            return;
        };
        sh.locked(|sh, st| sh.want(st, topic, on));
    }

    /// One-shot effects (P.3): done now when connected, else after connecting, or failed at once.
    fn shot(&self, s: Shot) {
        match self.shared() {
            Some(sh) => sh.locked(|sh, st| sh.shot(st, s)),
            None => fail_shot(&self.send, &s),
        }
    }

    pub fn set_volume(&self, level: f32) {
        self.shot(Shot::Volume(level));
    }
    pub fn set_mute(&self, on: bool) {
        self.shot(Shot::Mute(on));
    }
    pub fn set_app_volume(&self, app: String, level: f32) {
        self.shot(Shot::AppVolume(app, level));
    }
    pub fn set_app_mute(&self, app: String, on: bool) {
        self.shot(Shot::AppMute(app, on));
    }
    pub fn read_outputs(&self) {
        self.shot(Shot::ReadOutputs);
    }
    pub fn choose_output(&self, op: OpId, id: String) {
        self.shot(Shot::Choose(op, id));
    }
    pub fn mute_mic(&self, op: OpId, on: bool) {
        self.shot(Shot::MuteMic(op, on));
    }

    /// P.9: one stream per device; the camera is not part of the sound client.
    pub fn open_calls(&self, op: OpId, devices: Vec<CallDevice>) {
        for d in devices {
            match (d, self.shared()) {
                (CallDevice::Camera, _) | (_, None) => {
                    // shortcut: the camera of a call (C.5) is not built; it answers Missing until it is.
                    (self.send)(PlatformEvent::CallDevice(op, d, CallDeviceResult::Missing))
                }
                (_, Some(sh)) => sh.locked(|sh, st| sh.open_call(st, op, d)),
            }
        }
    }

    pub fn close_calls(&self, devices: Vec<CallDevice>) {
        if let Some(Some(sh)) = self.s.get() {
            sh.locked(|sh, st| {
                for d in devices {
                    if let Some(c) = st.calls.remove(&d) {
                        sh.end_call(c);
                    }
                }
                sh.update(st);
            });
        }
    }
}

impl Drop for Sound {
    /// `Ending`: the context closed, the loop stopped.
    fn drop(&mut self) {
        if let Some(Some(sh)) = self.s.get() {
            sh.locked(|sh, st| {
                st.wanted.clear();
                st.pending.clear();
                for (_, c) in st.calls.drain() {
                    sh.end_call(c);
                }
                sh.close(st);
            });
            // SAFETY: the loop is ours; stop is called unlocked, as the library asks.
            unsafe {
                (sh.f.pa_threaded_mainloop_stop)(sh.ml);
                (sh.f.pa_threaded_mainloop_free)(sh.ml);
            }
        }
    }
}

fn fail_shot(send: &EventSender, s: &Shot) {
    match s {
        Shot::Choose(op, _) => send(PlatformEvent::OutputChosen(*op, false)),
        Shot::ReadOutputs => send(PlatformEvent::OutputsChanged(Vec::new())),
        Shot::MuteMic(op, _) => {
            send(PlatformEvent::MicMuteDone {
                op: *op,
                result: Err(-1),
            });
            send(PlatformEvent::MicMuted(None));
        }
        _ => {}
    }
}

fn fail_answer(send: &EventSender, a: Answer) {
    match a {
        Answer::None => {}
        Answer::Outputs => fail_shot(send, &Shot::ReadOutputs),
        Answer::Chosen(op) => fail_shot(send, &Shot::Choose(op, String::new())),
        Answer::Mic(op, on) => fail_shot(send, &Shot::MuteMic(op, on)),
    }
}

impl Shared {
    fn start(send: EventSender, server: Option<&str>) -> Option<Arc<Shared>> {
        let f = Fns::load()?;
        // SAFETY: plain libpulse calls on a loop we own.
        let (ml, api) = unsafe {
            let ml = (f.pa_threaded_mainloop_new)();
            if ml.is_null() {
                return None;
            }
            if (f.pa_threaded_mainloop_start)(ml) < 0 {
                (f.pa_threaded_mainloop_free)(ml);
                return None;
            }
            (ml, (f.pa_threaded_mainloop_get_api)(ml))
        };
        Some(Arc::new(Shared {
            f,
            ml,
            api,
            server: server.and_then(|s| CString::new(s).ok()),
            send,
            own_pid: std::process::id(),
            no_server: AtomicBool::new(false),
            st: Mutex::new(State {
                phase: Phase::Unloaded,
                ctx: null_mut(),
                marked: false,
                tries: 0,
                retry: null_mut(),
                deadline: null_mut(),
                mixer_timer: null_mut(),
                wanted: HashSet::new(),
                pending: Vec::new(),
                busy: 0,
                answers: HashMap::new(),
                next_answer: 1,
                default_sink: None,
                default_source: None,
                last: None,
                expected: None,
                volume_first: true,
                sources: Vec::new(),
                recording: None,
                since: HashMap::new(),
                mic: None,
                handy: false,
                loud: null_mut(),
                loud_rest: Vec::new(),
                calls: HashMap::new(),
            }),
        }))
    }

    /// Holm's side: loop lock, then state.
    fn locked<R>(&self, f: impl FnOnce(&Shared, &mut State) -> R) -> R {
        // SAFETY: the loop lives as long as `self`.
        unsafe { (self.f.pa_threaded_mainloop_lock)(self.ml) };
        let r = {
            let mut st = self.st.lock().unwrap();
            f(self, &mut st)
        };
        unsafe { (self.f.pa_threaded_mainloop_unlock)(self.ml) };
        r
    }

    fn ud(&self) -> *mut c_void {
        self as *const Shared as *mut c_void
    }

    fn send(&self, e: PlatformEvent) {
        (self.send)(e)
    }

    fn set_no_server(&self, v: bool) {
        if self.no_server.swap(v, Ordering::SeqCst) != v {
            for k in SERVER_ROWS {
                self.send(PlatformEvent::Capability(
                    k,
                    if v {
                        Capability::Missing("no sound server")
                    } else {
                        Capability::Available
                    },
                ));
            }
        }
    }

    fn timer(&self, st: &State, ms: u64, cb: TimeCb) -> *mut TimeEvent {
        if st.ctx.is_null() {
            return null_mut();
        }
        // SAFETY: the context is alive; the timer belongs to the loop.
        unsafe {
            let at = (self.f.pa_rtclock_now)() + ms * 1000;
            (self.f.pa_context_rttime_new)(st.ctx, at, cb, self.ud())
        }
    }

    fn free_timer(&self, t: &mut *mut TimeEvent) {
        if !t.is_null() {
            // SAFETY: a timer of this loop, not freed yet.
            unsafe { ((*self.api).time_free)(*t) };
            *t = null_mut();
        }
    }

    fn uses(&self, st: &State) -> bool {
        !st.wanted.is_empty() || !st.pending.is_empty() || st.busy > 0 || !st.calls.is_empty()
    }

    /// The W and U columns of the sound state table.
    fn update(&self, st: &mut State) {
        let w = self.uses(st);
        match (st.phase, w) {
            (Phase::Unloaded, true) => self.connect(st),
            (Phase::Connecting, w) => st.marked = !w,
            (Phase::Ready, false) => self.close(st),
            (Phase::Backoff, false) => {
                self.free_timer(&mut st.retry);
                self.drop_ctx(st);
                st.phase = Phase::Unloaded;
            }
            _ => {}
        }
    }

    fn drop_ctx(&self, st: &mut State) {
        if !st.ctx.is_null() {
            // SAFETY: our context; callbacks removed before it goes.
            unsafe {
                (self.f.pa_context_set_state_callback)(st.ctx, None, null_mut());
                (self.f.pa_context_set_subscribe_callback)(st.ctx, None, null_mut());
                (self.f.pa_context_disconnect)(st.ctx);
                (self.f.pa_context_unref)(st.ctx);
            }
            st.ctx = null_mut();
        }
    }

    fn connect(&self, st: &mut State) {
        // SAFETY: calls on our loop's API with the loop locked.
        unsafe {
            st.ctx = (self.f.pa_context_new)(self.api, c"Holm".as_ptr());
            if st.ctx.is_null() {
                return;
            }
            (self.f.pa_context_set_state_callback)(st.ctx, Some(ctx_state), self.ud());
            (self.f.pa_context_set_subscribe_callback)(st.ctx, Some(ctx_event), self.ud());
            st.phase = Phase::Connecting;
            st.marked = false;
            st.deadline = self.timer(st, 5000, deadline_cb);
            let server = self
                .server
                .as_ref()
                .map_or(std::ptr::null(), |s| s.as_ptr());
            let r = (self.f.pa_context_connect)(st.ctx, server, NOAUTOSPAWN, std::ptr::null());
            let s = (self.f.pa_context_get_state)(st.ctx);
            if r < 0 || s == CTX_FAILED || s == CTX_TERMINATED {
                self.failed(st);
            }
        }
    }

    /// U in `Ready`, E: streams closed, context closed.
    fn close(&self, st: &mut State) {
        self.close_loudness(st);
        self.free_timer(&mut st.mixer_timer);
        self.free_timer(&mut st.deadline);
        self.free_timer(&mut st.retry);
        for c in st.calls.values_mut() {
            self.drop_stream(&mut c.stream);
        }
        self.drop_ctx(st);
        st.phase = Phase::Unloaded;
        st.busy = 0;
        st.answers.clear();
    }

    /// F and L: the connection failed or the server went away.
    fn failed(&self, st: &mut State) {
        let was_ready = st.phase == Phase::Ready;
        self.free_timer(&mut st.deadline);
        self.free_timer(&mut st.mixer_timer);
        if st.phase == Phase::Connecting && st.marked {
            self.drop_ctx(st);
            st.phase = Phase::Unloaded;
            return;
        }
        self.set_no_server(true);
        // Answers that will not come, and one-shots that wait, end now (P.3).
        st.busy = 0;
        for (_, a) in st.answers.drain() {
            fail_answer(&self.send, a);
        }
        for s in std::mem::take(&mut st.pending) {
            fail_shot(&self.send, &s);
        }
        let had_loud = !st.loud.is_null();
        self.close_loudness(st);
        for c in st.calls.values_mut() {
            self.drop_stream(&mut c.stream);
        }
        // Calls not yet answered are missing; answered ones are opened again after a reconnect.
        let send = self.send.clone();
        st.calls.retain(|d, c| {
            if !c.answered {
                send(PlatformEvent::CallDevice(
                    c.op,
                    *d,
                    CallDeviceResult::Missing,
                ));
                // SAFETY: the box made in `open_call`; its stream is gone.
                drop(unsafe { Box::from_raw(c.ud) });
            }
            c.answered
        });
        if was_ready {
            st.tries = 0;
        }
        // What the topics show without a server, once per outage.
        if st.tries == 0 {
            if had_loud || st.wanted.contains(&Topic::Loudness) {
                self.send(PlatformEvent::LoudnessLost);
            }
            for t in st.wanted.clone() {
                self.send_none(st, t);
            }
        }
        if !self.uses(st) {
            self.drop_ctx(st);
            st.phase = Phase::Unloaded;
            return;
        }
        let pause = rules::reconnect_pause(st.tries) * 1000;
        st.tries += 1;
        st.retry = self.timer(st, pause, retry_cb);
        st.phase = Phase::Backoff;
    }

    /// What a topic shows without a server (P.3, P.7, P.8).
    fn send_none(&self, st: &mut State, t: Topic) {
        match t {
            Topic::Volume => {
                st.last = None;
                st.volume_first = true;
                self.send(PlatformEvent::Volume {
                    level: None,
                    muted: false,
                    cause: VolumeCause::Read,
                });
            }
            Topic::AppVolume => self.send(PlatformEvent::AppVolumes(None)),
            Topic::Privacy if st.mic != Some(None) => {
                st.mic = Some(None);
                self.send(PlatformEvent::MicMuted(None));
            }
            _ => {}
        }
    }

    /// O: connected.
    fn ready(&self, st: &mut State) {
        self.free_timer(&mut st.deadline);
        if st.marked || !self.uses(st) {
            self.close(st);
            return;
        }
        st.phase = Phase::Ready;
        st.tries = 0;
        self.set_no_server(false);
        st.default_sink = None;
        st.default_source = None;
        st.last = None;
        st.expected = None;
        st.volume_first = true;
        st.recording = None;
        st.mic = None;
        // SAFETY: a ready context.
        let op = unsafe {
            (self.f.pa_context_subscribe)(
                st.ctx,
                SUBSCRIBE,
                done_cb,
                self.job(st, What::Done(Answer::None)),
            )
        };
        self.started(st, op);
        self.read_server(st, self.nexts(st, true));
        if st.wanted.contains(&Topic::AppVolume) {
            self.read_mixer(st);
        }
        let devices: Vec<CallDevice> = st.calls.keys().copied().collect();
        for d in devices {
            self.start_call(st, d);
        }
        for s in std::mem::take(&mut st.pending) {
            self.run_shot(st, s);
        }
    }

    fn nexts(&self, st: &State, all: bool) -> Vec<Next> {
        let mut n = Vec::new();
        if st.wanted.contains(&Topic::Volume) {
            n.push(Next::Volume);
        }
        if st.wanted.contains(&Topic::Privacy) || st.wanted.contains(&Topic::Dictation) {
            n.push(Next::Privacy);
        }
        if all && st.wanted.contains(&Topic::Loudness) {
            n.push(Next::Loudness);
        }
        n
    }

    fn want(&self, st: &mut State, topic: Topic, on: bool) {
        if !matches!(
            topic,
            Topic::Volume | Topic::AppVolume | Topic::Loudness | Topic::Privacy | Topic::Dictation
        ) {
            return;
        }
        if !on {
            if !st.wanted.remove(&topic) {
                return;
            }
            match topic {
                Topic::Loudness => self.close_loudness(st),
                Topic::AppVolume => self.free_timer(&mut st.mixer_timer),
                Topic::Dictation => st.handy = false,
                _ => {}
            }
            self.update(st);
            return;
        }
        if !st.wanted.insert(topic) {
            return;
        }
        match st.phase {
            Phase::Ready => match topic {
                Topic::Volume => {
                    st.volume_first = true;
                    st.last = None;
                    self.read_server(st, vec![Next::Volume]);
                }
                Topic::AppVolume => self.read_mixer(st),
                Topic::Loudness => self.read_server(st, vec![Next::Loudness]),
                Topic::Privacy => {
                    st.recording = None;
                    st.mic = None;
                    self.read_server(st, vec![Next::Privacy]);
                }
                _ => {
                    st.handy = false;
                    self.read_server(st, vec![Next::Privacy]);
                }
            },
            Phase::Backoff => self.send_none(st, topic),
            _ => self.update(st),
        }
    }

    fn shot(&self, st: &mut State, s: Shot) {
        match st.phase {
            Phase::Ready => self.run_shot(st, s),
            // P.3: none while the table waits to retry: end at once.
            Phase::Backoff => fail_shot(&self.send, &s),
            _ => {
                st.pending.push(s);
                self.update(st);
            }
        }
    }

    fn job(&self, st: &mut State, what: What) -> *mut c_void {
        self.job_with(st, what, Answer::None)
    }

    fn job_with(&self, st: &mut State, what: What, a: Answer) -> *mut c_void {
        st.busy += 1;
        let answer = if matches!(a, Answer::None) {
            0
        } else {
            st.next_answer += 1;
            st.answers.insert(st.next_answer, a);
            st.next_answer
        };
        Box::into_raw(Box::new(Job {
            sh: self,
            what,
            answer,
        })) as *mut c_void
    }

    /// Every started operation: a null one will not call back, so its job ends here.
    fn started(&self, st: &mut State, op: *mut Op) {
        if op.is_null() {
            st.busy = st.busy.saturating_sub(1);
        } else {
            // SAFETY: the reference the call returned.
            unsafe { (self.f.pa_operation_unref)(op) };
        }
    }

    /// The end of a job's callbacks.
    fn finish(&self, st: &mut State, answer: u64) {
        st.answers.remove(&answer);
        st.busy = st.busy.saturating_sub(1);
        self.update(st);
    }

    fn run_shot(&self, st: &mut State, s: Shot) {
        let ctx = st.ctx;
        let before = st.next_answer;
        // SAFETY: calls on a ready context; each job is freed by its callback.
        let op = unsafe {
            match s {
                Shot::Volume(v) => {
                    let j = self.job(st, What::SetVolume(v));
                    (self.f.pa_context_get_sink_info_by_name)(
                        ctx,
                        c"@DEFAULT_SINK@".as_ptr(),
                        sink_cb,
                        j,
                    )
                }
                Shot::Mute(on) => {
                    let ch = st.expected.clone().or_else(|| st.last.clone());
                    if let Some((ch, _)) = ch {
                        st.expected = Some((ch, on));
                    }
                    let j = self.job(st, What::Done(Answer::None));
                    (self.f.pa_context_set_sink_mute_by_name)(
                        ctx,
                        c"@DEFAULT_SINK@".as_ptr(),
                        on as c_int,
                        done_cb,
                        j,
                    )
                }
                Shot::AppVolume(app, v) => {
                    let j = self.job(st, What::SetApp(app, Some(v), None));
                    (self.f.pa_context_get_sink_input_info_list)(ctx, input_cb, j)
                }
                Shot::AppMute(app, on) => {
                    let j = self.job(st, What::SetApp(app, None, Some(on)));
                    (self.f.pa_context_get_sink_input_info_list)(ctx, input_cb, j)
                }
                Shot::ReadOutputs => {
                    self.read_server(st, vec![Next::Outputs]);
                    return;
                }
                Shot::Choose(op, id) => {
                    let Ok(name) = CString::new(id) else {
                        fail_shot(&self.send, &Shot::Choose(op, String::new()));
                        return;
                    };
                    let j = self.job_with(st, What::Done(Answer::Chosen(op)), Answer::Chosen(op));
                    (self.f.pa_context_set_default_sink)(ctx, name.as_ptr(), done_cb, j)
                }
                Shot::MuteMic(op, on) => {
                    let j = self.job_with(st, What::Done(Answer::Mic(op, on)), Answer::Mic(op, on));
                    (self.f.pa_context_set_source_mute_by_name)(
                        ctx,
                        c"@DEFAULT_SOURCE@".as_ptr(),
                        on as c_int,
                        done_cb,
                        j,
                    )
                }
            }
        };
        if op.is_null() {
            // The library refused the call at once: no callback comes.
            if st.next_answer != before
                && let Some(a) = st.answers.remove(&st.next_answer)
            {
                fail_answer(&self.send, a);
            }
        }
        self.started(st, op);
    }

    fn read_server(&self, st: &mut State, then: Vec<Next>) {
        let a = if then.contains(&Next::Outputs) {
            Answer::Outputs
        } else {
            Answer::None
        };
        let j = self.job_with(st, What::Server(then), a);
        // SAFETY: a ready context.
        let op = unsafe { (self.f.pa_context_get_server_info)(st.ctx, server_cb, j) };
        self.started(st, op);
    }

    fn read_volume(&self, st: &mut State) {
        let Some(name) = st.default_sink.clone().and_then(|n| CString::new(n).ok()) else {
            self.put_volume(st, None);
            return;
        };
        let j = self.job(st, What::Volume { found: false });
        // SAFETY: a ready context.
        let op =
            unsafe { (self.f.pa_context_get_sink_info_by_name)(st.ctx, name.as_ptr(), sink_cb, j) };
        self.started(st, op);
    }

    fn read_outputs(&self, st: &mut State) {
        let j = self.job_with(st, What::Outputs(Vec::new()), Answer::Outputs);
        // SAFETY: a ready context.
        let op = unsafe { (self.f.pa_context_get_sink_info_list)(st.ctx, sink_cb, j) };
        self.started(st, op);
    }

    fn read_mixer(&self, st: &mut State) {
        let j = self.job(st, What::Mixer(Vec::new()));
        // SAFETY: a ready context.
        let op = unsafe { (self.f.pa_context_get_sink_input_info_list)(st.ctx, input_cb, j) };
        self.started(st, op);
    }

    fn read_privacy(&self, st: &mut State) {
        let j = self.job(st, What::Sources(Vec::new()));
        // SAFETY: a ready context.
        let op = unsafe { (self.f.pa_context_get_source_info_list)(st.ctx, source_cb, j) };
        self.started(st, op);
    }

    /// P.4: the volume read, reported by the rules of own changes.
    fn put_volume(&self, st: &mut State, now: Option<(Vec<u32>, bool)>) {
        if !st.wanted.contains(&Topic::Volume) {
            return;
        }
        let Some((ch, mute)) = now else {
            if st.volume_first || st.last.is_some() {
                st.volume_first = false;
                st.last = None;
                self.send(PlatformEvent::Volume {
                    level: None,
                    muted: false,
                    cause: VolumeCause::Read,
                });
            }
            return;
        };
        let cause = if st.volume_first {
            VolumeCause::Read
        } else if st.last.as_ref() == Some(&(ch.clone(), mute)) {
            return;
        } else if st
            .expected
            .as_ref()
            .is_some_and(|(e, em)| rules::is_own_change(e, *em, &ch, mute))
        {
            st.last = Some((ch, mute));
            return;
        } else {
            VolumeCause::Outside
        };
        st.volume_first = false;
        st.expected = None;
        self.send(PlatformEvent::Volume {
            level: Some(rules::level(&ch)),
            muted: mute,
            cause,
        });
        st.last = Some((ch, mute));
    }

    /// P.8 and F.6: the recording programs, the microphone's mute and Handy.
    fn put_privacy(&self, st: &mut State, outs: &[rules::SourceOutput]) {
        let list: Vec<(String, String)> = outs
            .iter()
            .filter_map(|o| rules::recorder(o, self.own_pid))
            .collect();
        if st.wanted.contains(&Topic::Dictation) {
            let handy = list.iter().any(|(_, k)| k.eq_ignore_ascii_case("handy"));
            if handy != st.handy {
                st.handy = handy;
                self.send(PlatformEvent::HandyListening(handy));
            }
        }
        if !st.wanted.contains(&Topic::Privacy) {
            return;
        }
        let t = now();
        st.since.retain(|k, _| list.contains(k));
        for k in &list {
            st.since.entry(k.clone()).or_insert(t);
        }
        if st.recording.as_ref() != Some(&list) {
            let items = list
                .iter()
                .map(|k| InUse {
                    name: k.0.clone(),
                    key: k.1.clone(),
                    since: st.since[k],
                })
                .collect();
            st.recording = Some(list);
            self.send(PlatformEvent::Recording(items));
        }
        let mic = st.default_source.as_ref().and_then(|d| {
            st.sources
                .iter()
                .find(|s| &s.1 == d)
                .filter(|s| !s.3)
                .map(|s| s.2)
        });
        if st.mic != Some(mic) {
            st.mic = Some(mic);
            self.send(PlatformEvent::MicMuted(mic));
        }
    }

    // --- P.5 loudness ---

    fn open_loudness(&self, st: &mut State) {
        self.close_loudness(st);
        let Some(dev) = st
            .default_sink
            .as_ref()
            .and_then(|s| CString::new(format!("{s}.monitor")).ok())
        else {
            self.send(PlatformEvent::LoudnessLost);
            return;
        };
        let ss = SampleSpec {
            format: S16LE,
            rate: 8000,
            channels: 1,
        };
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: 160,
        };
        // SAFETY: a ready context; the stream is ours until `close_loudness`.
        unsafe {
            let s = (self.f.pa_stream_new_with_proplist)(
                st.ctx,
                c"Loudness for the equalizer".as_ptr(),
                &ss,
                std::ptr::null(),
                null_mut(),
            );
            if s.is_null() {
                self.send(PlatformEvent::LoudnessLost);
                return;
            }
            (self.f.pa_stream_set_state_callback)(s, Some(loud_state), self.ud());
            (self.f.pa_stream_set_read_callback)(s, Some(loud_read), self.ud());
            st.loud = s;
            st.loud_rest.clear();
            let r = (self.f.pa_stream_connect_record)(s, dev.as_ptr(), &attr, ADJUST_LATENCY);
            let state = (self.f.pa_stream_get_state)(s);
            if r < 0 || state == STREAM_FAILED || state == STREAM_TERMINATED {
                self.close_loudness(st);
                self.send(PlatformEvent::LoudnessLost);
            }
        }
    }

    fn close_loudness(&self, st: &mut State) {
        let s = std::mem::replace(&mut st.loud, null_mut());
        self.drop_stream_raw(s);
    }

    fn drop_stream(&self, s: &mut *mut Stream) {
        self.drop_stream_raw(std::mem::replace(s, null_mut()));
    }

    fn drop_stream_raw(&self, s: *mut Stream) {
        if s.is_null() {
            return;
        }
        // SAFETY: our stream; callbacks removed before it goes.
        unsafe {
            (self.f.pa_stream_set_state_callback)(s, None, null_mut());
            (self.f.pa_stream_set_read_callback)(s, None, null_mut());
            (self.f.pa_stream_disconnect)(s);
            (self.f.pa_stream_unref)(s);
        }
    }

    /// Reads what the stream has; `each` gets every complete block of `n` samples.
    fn drain(&self, s: *mut Stream, rest: &mut Vec<i16>, n: usize, mut each: impl FnMut(&[i16])) {
        loop {
            let mut data: *const c_void = std::ptr::null();
            let mut len = 0usize;
            // SAFETY: peek and drop in pairs on a ready stream, as the library asks.
            unsafe {
                if (self.f.pa_stream_peek)(s, &mut data, &mut len) < 0 || len == 0 {
                    return;
                }
                if !data.is_null() {
                    let b = std::slice::from_raw_parts(data as *const u8, len);
                    rest.extend(b.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)));
                }
                (self.f.pa_stream_drop)(s);
            }
            while rest.len() >= n {
                each(&rest[..n]);
                rest.drain(..n);
            }
        }
    }

    // --- P.9 call sound ---

    fn open_call(&self, st: &mut State, op: OpId, d: CallDevice) {
        if let Some(old) = st.calls.remove(&d) {
            self.end_call(old);
        }
        if st.phase == Phase::Backoff {
            self.send(PlatformEvent::CallDevice(op, d, CallDeviceResult::Missing));
            return;
        }
        let ud = Box::into_raw(Box::new(CallUd {
            sh: self,
            device: d,
        }));
        st.calls.insert(
            d,
            Call {
                op,
                stream: null_mut(),
                ud,
                answered: false,
            },
        );
        if st.phase == Phase::Ready {
            self.start_call(st, d);
        } else {
            self.update(st);
        }
    }

    fn start_call(&self, st: &mut State, d: CallDevice) {
        let ctx = st.ctx;
        let Some(c) = st.calls.get_mut(&d) else {
            return;
        };
        let ss = SampleSpec {
            format: S16LE,
            rate: 16000,
            channels: 1,
        };
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: if d == CallDevice::Speakers {
                1920
            } else {
                u32::MAX
            },
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: 320,
        };
        // SAFETY: a ready context; the proplist is ours and freed after the stream copied it.
        let failed = unsafe {
            let pl = (self.f.pa_proplist_new)();
            (self.f.pa_proplist_sets)(pl, c"media.role".as_ptr(), c"phone".as_ptr());
            (self.f.pa_proplist_sets)(pl, c"filter.want".as_ptr(), c"echo-cancel".as_ptr());
            let name = if d == CallDevice::Speakers {
                c"Call sound"
            } else {
                c"Call microphone"
            };
            let s =
                (self.f.pa_stream_new_with_proplist)(ctx, name.as_ptr(), &ss, std::ptr::null(), pl);
            (self.f.pa_proplist_free)(pl);
            if s.is_null() {
                true
            } else {
                c.stream = s;
                (self.f.pa_stream_set_state_callback)(s, Some(call_state), c.ud as *mut c_void);
                let r = if d == CallDevice::Speakers {
                    (self.f.pa_stream_connect_playback)(
                        s,
                        std::ptr::null(),
                        &attr,
                        0,
                        std::ptr::null(),
                        null_mut(),
                    )
                } else {
                    (self.f.pa_stream_set_read_callback)(s, Some(call_read), c.ud as *mut c_void);
                    (self.f.pa_stream_connect_record)(s, std::ptr::null(), &attr, ADJUST_LATENCY)
                };
                let state = (self.f.pa_stream_get_state)(s);
                r < 0 || state == STREAM_FAILED || state == STREAM_TERMINATED
            }
        };
        if failed {
            // SAFETY: a context that is (or was) ready.
            let errno = unsafe { (self.f.pa_context_errno)(ctx) };
            self.call_failed(st, d, rules::call_failure(errno));
        }
    }

    fn call_failed(&self, st: &mut State, d: CallDevice, r: CallDeviceResult) {
        if let Some(c) = st.calls.remove(&d) {
            if !c.answered {
                self.send(PlatformEvent::CallDevice(c.op, d, r));
            }
            self.end_call(c);
        }
        self.update(st);
    }

    fn end_call(&self, mut c: Call) {
        self.drop_stream(&mut c.stream);
        // SAFETY: the box made in `open_call`; its stream is gone, so no callback holds it.
        drop(unsafe { Box::from_raw(c.ud) });
    }
}

// --- Callbacks (library thread, loop locked) -----------------------------------------------------------------------

fn shared<'a>(ud: *mut c_void) -> &'a Shared {
    // SAFETY: every callback is given the `Shared` that outlives the loop.
    unsafe { &*(ud as *const Shared) }
}

extern "C" fn ctx_state(c: *mut Ctx, ud: *mut c_void) {
    let sh = shared(ud);
    // Taken: a report inside our own call; the caller checks the state itself.
    let Ok(mut st) = sh.st.try_lock() else {
        return;
    };
    if st.ctx != c {
        return;
    }
    // SAFETY: the context of this callback.
    let s = unsafe { (sh.f.pa_context_get_state)(c) };
    match (s, st.phase) {
        (CTX_READY, Phase::Connecting) => sh.ready(&mut st),
        (CTX_FAILED | CTX_TERMINATED, Phase::Connecting | Phase::Ready) => sh.failed(&mut st),
        _ => {}
    }
}

extern "C" fn ctx_event(_: *mut Ctx, t: u32, _idx: u32, ud: *mut c_void) {
    let sh = shared(ud);
    let mut st = sh.st.lock().unwrap();
    if st.phase != Phase::Ready {
        return;
    }
    match t & 0x0F {
        F_SINK | F_SERVER => {
            let n = sh.nexts(&st, false);
            if !n.is_empty()
                || st.wanted.contains(&Topic::Loudness)
                || st.wanted.contains(&Topic::AppVolume)
            {
                sh.read_server(&mut st, n);
            }
        }
        F_SINK_INPUT if st.wanted.contains(&Topic::AppVolume) => {
            // P.7: a burst is read once, 150 ms after the last event.
            sh.free_timer(&mut st.mixer_timer);
            st.mixer_timer = sh.timer(&st, 150, mixer_cb);
        }
        F_SOURCE | F_SOURCE_OUTPUT
            if st.wanted.contains(&Topic::Privacy) || st.wanted.contains(&Topic::Dictation) =>
        {
            sh.read_server(&mut st, vec![Next::Privacy]);
        }
        _ => {}
    }
}

extern "C" fn retry_cb(api: *mut Api, e: *mut TimeEvent, _: *const c_void, ud: *mut c_void) {
    let sh = shared(ud);
    // SAFETY: the one-shot timer that fired; freed here.
    unsafe { ((*api).time_free)(e) };
    let mut st = sh.st.lock().unwrap();
    if st.retry != e {
        return;
    }
    st.retry = null_mut();
    if st.phase == Phase::Backoff {
        sh.drop_ctx(&mut st);
        st.phase = Phase::Unloaded;
        sh.update(&mut st);
    }
}

extern "C" fn deadline_cb(api: *mut Api, e: *mut TimeEvent, _: *const c_void, ud: *mut c_void) {
    let sh = shared(ud);
    // SAFETY: the one-shot timer that fired; freed here.
    unsafe { ((*api).time_free)(e) };
    let mut st = sh.st.lock().unwrap();
    if st.deadline != e {
        return;
    }
    st.deadline = null_mut();
    // P.3: no connection within 5 s: the one-shots end.
    if st.phase == Phase::Connecting {
        for s in std::mem::take(&mut st.pending) {
            fail_shot(&sh.send, &s);
        }
        sh.update(&mut st);
    }
}

extern "C" fn mixer_cb(api: *mut Api, e: *mut TimeEvent, _: *const c_void, ud: *mut c_void) {
    let sh = shared(ud);
    // SAFETY: the one-shot timer that fired; freed here.
    unsafe { ((*api).time_free)(e) };
    let mut st = sh.st.lock().unwrap();
    if st.mixer_timer != e {
        return;
    }
    st.mixer_timer = null_mut();
    if st.phase == Phase::Ready && st.wanted.contains(&Topic::AppVolume) {
        sh.read_mixer(&mut st);
    }
}

fn job<'a>(ud: *mut c_void) -> &'a mut Job {
    // SAFETY: the box made by `job_with`, alive until its last callback.
    unsafe { &mut *(ud as *mut Job) }
}

fn end_job(ud: *mut c_void) -> Job {
    // SAFETY: the last callback of the job takes its box back.
    *unsafe { Box::from_raw(ud as *mut Job) }
}

extern "C" fn done_cb(c: *mut Ctx, ok: c_int, ud: *mut c_void) {
    let j = end_job(ud);
    // SAFETY: see `Job`.
    let sh = unsafe { &*j.sh };
    let mut st = sh.st.lock().unwrap();
    let live = st.answers.contains_key(&j.answer) || j.answer == 0;
    if live && let What::Done(a) = j.what {
        match a {
            Answer::Chosen(op) => sh.send(PlatformEvent::OutputChosen(op, ok != 0)),
            Answer::Mic(op, on) => {
                let result = if ok != 0 {
                    Ok(())
                } else {
                    // SAFETY: the context of this callback.
                    Err(unsafe { (sh.f.pa_context_errno)(c) })
                };
                let muted = result.is_ok().then_some(on);
                sh.send(PlatformEvent::MicMuteDone { op, result });
                sh.send(PlatformEvent::MicMuted(muted));
                if st.wanted.contains(&Topic::Privacy) {
                    st.mic = Some(muted);
                }
            }
            _ => {}
        }
    }
    sh.finish(&mut st, j.answer);
}

extern "C" fn server_cb(_: *mut Ctx, i: *const ServerInfo, ud: *mut c_void) {
    let j = end_job(ud);
    // SAFETY: see `Job`; the info lives for the callback.
    let (sh, info) = unsafe { (&*j.sh, i.as_ref()) };
    let mut st = sh.st.lock().unwrap();
    if let What::Server(mut then) = j.what
        && st.phase == Phase::Ready
    {
        let sink = info.and_then(|i| text(i.default_sink_name));
        let source = info.and_then(|i| text(i.default_source_name));
        let known = st.default_sink.is_some();
        if sink != st.default_sink {
            st.default_sink = sink;
            // P.4: a new default sink sends the outputs and a fresh `Read` volume; loudness and mixer follow it.
            if known {
                if st.wanted.contains(&Topic::Volume) {
                    st.volume_first = true;
                    st.last = None;
                    if !then.contains(&Next::Outputs) {
                        then.push(Next::Outputs);
                    }
                }
                if st.wanted.contains(&Topic::Loudness) && !then.contains(&Next::Loudness) {
                    then.push(Next::Loudness);
                }
                if st.wanted.contains(&Topic::AppVolume) {
                    sh.read_mixer(&mut st);
                }
            }
        }
        if source != st.default_source {
            st.default_source = source;
            if st.wanted.contains(&Topic::Privacy) && !then.contains(&Next::Privacy) {
                then.push(Next::Privacy);
            }
        }
        if st.wanted.contains(&Topic::Loudness)
            && st.loud.is_null()
            && !then.contains(&Next::Loudness)
        {
            then.push(Next::Loudness);
        }
        for n in then {
            match n {
                Next::Volume => sh.read_volume(&mut st),
                Next::Outputs => sh.read_outputs(&mut st),
                Next::Privacy => sh.read_privacy(&mut st),
                Next::Loudness => sh.open_loudness(&mut st),
            }
        }
    }
    sh.finish(&mut st, j.answer);
}

extern "C" fn sink_cb(c: *mut Ctx, i: *const SinkInfo, eol: c_int, ud: *mut c_void) {
    if eol == 0 {
        let j = job(ud);
        // SAFETY: see `Job`; the info lives for the callback.
        let (sh, i) = unsafe { (&*j.sh, &*i) };
        let mut st = sh.st.lock().unwrap();
        let ch = i.volume.list();
        let mute = i.mute != 0;
        match &mut j.what {
            What::Volume { found } => {
                *found = true;
                sh.put_volume(&mut st, Some((ch, mute)));
            }
            What::SetVolume(v) => {
                let v = *v;
                let new = rules::set_level(&ch, v);
                let unmute = mute && rules::unmutes(v);
                st.expected = Some((new.clone(), mute && !unmute));
                let cv = CVolume::of(&new);
                // SAFETY: the context of this callback; each new job is freed by its callback.
                unsafe {
                    let jj = sh.job(&mut st, What::Done(Answer::None));
                    let op = (sh.f.pa_context_set_sink_volume_by_name)(c, i.name, &cv, done_cb, jj);
                    sh.started(&mut st, op);
                    if unmute {
                        let jj = sh.job(&mut st, What::Done(Answer::None));
                        let op = (sh.f.pa_context_set_sink_mute_by_name)(c, i.name, 0, done_cb, jj);
                        sh.started(&mut st, op);
                    }
                }
            }
            What::Outputs(list) => {
                let name = text(i.name).unwrap_or_default();
                // SAFETY: the proplist and port of this info.
                let (ff, port) = unsafe {
                    (
                        text((sh.f.pa_proplist_gets)(
                            i.proplist,
                            c"device.form_factor".as_ptr(),
                        )),
                        i.active_port.as_ref().and_then(|p| text(p.name)),
                    )
                };
                let kind = match rules::output_symbol(ff.as_deref(), port.as_deref()) {
                    rules::OutputSymbol::Headphones => OutputKind::Headphones,
                    rules::OutputSymbol::Headset => OutputKind::Headset,
                    rules::OutputSymbol::Display => OutputKind::Display,
                    rules::OutputSymbol::Speakers => OutputKind::Speakers,
                };
                list.push(Output {
                    current: st.default_sink.as_deref() == Some(&name),
                    name: text(i.description).unwrap_or_else(|| name.clone()),
                    id: name,
                    kind,
                });
            }
            _ => {}
        }
        return;
    }
    let j = end_job(ud);
    // SAFETY: see `Job`.
    let sh = unsafe { &*j.sh };
    let mut st = sh.st.lock().unwrap();
    match j.what {
        What::Volume { found: false } if st.phase == Phase::Ready => sh.put_volume(&mut st, None),
        What::Outputs(list) if st.answers.contains_key(&j.answer) => {
            sh.send(PlatformEvent::OutputsChanged(list))
        }
        _ => {}
    }
    sh.finish(&mut st, j.answer);
}

fn prop(sh: &Shared, p: *mut Props, key: &CStr) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: a proplist of the info being read.
    text(unsafe { (sh.f.pa_proplist_gets)(p, key.as_ptr()) })
}

extern "C" fn input_cb(c: *mut Ctx, i: *const SinkInputInfo, eol: c_int, ud: *mut c_void) {
    if eol == 0 {
        let j = job(ud);
        // SAFETY: see `Job`; the info lives for the callback.
        let (sh, i) = unsafe { (&*j.sh, &*i) };
        let input = rules::SinkInput {
            role: prop(sh, i.proplist, c"media.role"),
            pid: prop(sh, i.proplist, c"application.process.id").and_then(|p| p.parse().ok()),
            binary: prop(sh, i.proplist, c"application.process.binary"),
            app_name: prop(sh, i.proplist, c"application.name"),
            icon_name: prop(sh, i.proplist, c"application.icon_name"),
            channels: i.volume.list(),
            muted: i.mute != 0,
            corked: i.corked != 0,
        };
        let index = i.index;
        match &mut j.what {
            What::Mixer(list) => list.push(input),
            What::SetApp(app, level, mute) => {
                // The same streams the mixer shows (P.7), by the row's key.
                let own = rules::mixer_rows(std::slice::from_ref(&input), sh.own_pid);
                if own.first().is_some_and(|r| &r.app == app) {
                    let mut st = sh.st.lock().unwrap();
                    // SAFETY: the context of this callback; each new job is freed by its callback.
                    unsafe {
                        if let Some(v) = *level {
                            let cv = CVolume::of(&rules::set_level(&input.channels, v));
                            let jj = sh.job(&mut st, What::Done(Answer::None));
                            let op =
                                (sh.f.pa_context_set_sink_input_volume)(c, index, &cv, done_cb, jj);
                            sh.started(&mut st, op);
                        }
                        let m = match (*level, *mute) {
                            (_, Some(m)) => Some(m),
                            (Some(v), None) if input.muted && rules::unmutes(v) => Some(false),
                            _ => None,
                        };
                        if let Some(m) = m {
                            let jj = sh.job(&mut st, What::Done(Answer::None));
                            let op = (sh.f.pa_context_set_sink_input_mute)(
                                c, index, m as c_int, done_cb, jj,
                            );
                            sh.started(&mut st, op);
                        }
                    }
                }
            }
            _ => {}
        }
        return;
    }
    let j = end_job(ud);
    // SAFETY: see `Job`.
    let sh = unsafe { &*j.sh };
    let mut st = sh.st.lock().unwrap();
    if let What::Mixer(list) = j.what
        && st.phase == Phase::Ready
        && st.wanted.contains(&Topic::AppVolume)
    {
        let rows = rules::mixer_rows(&list, sh.own_pid)
            .into_iter()
            .map(|r| AppRow {
                app: r.app,
                name: r.name,
                level: r.level,
                muted: r.muted,
                playing: r.playing,
                icon: None,
            })
            .collect();
        sh.send(PlatformEvent::AppVolumes(Some(rows)));
    }
    sh.finish(&mut st, j.answer);
}

extern "C" fn source_cb(c: *mut Ctx, i: *const SourceInfo, eol: c_int, ud: *mut c_void) {
    if eol == 0 {
        let j = job(ud);
        // SAFETY: the info lives for the callback.
        let i = unsafe { &*i };
        if let What::Sources(list) = &mut j.what {
            let name = text(i.name).unwrap_or_default();
            let monitor = i.monitor_of_sink != INVALID || name.ends_with(".monitor");
            list.push((i.index, name, i.mute != 0, monitor));
        }
        return;
    }
    let j = end_job(ud);
    // SAFETY: see `Job`.
    let sh = unsafe { &*j.sh };
    let mut st = sh.st.lock().unwrap();
    if let What::Sources(list) = j.what
        && eol > 0
        && st.phase == Phase::Ready
    {
        st.sources = list;
        let jj = sh.job(&mut st, What::Recorders(Vec::new()));
        // SAFETY: the context of this callback.
        let op = unsafe { (sh.f.pa_context_get_source_output_info_list)(c, output_cb, jj) };
        sh.started(&mut st, op);
    }
    sh.finish(&mut st, j.answer);
}

extern "C" fn output_cb(_: *mut Ctx, i: *const SourceOutputInfo, eol: c_int, ud: *mut c_void) {
    if eol == 0 {
        let j = job(ud);
        // SAFETY: see `Job`; the info lives for the callback.
        let (sh, i) = unsafe { (&*j.sh, &*i) };
        if let What::Recorders(list) = &mut j.what {
            let source_name = {
                let st = sh.st.lock().unwrap();
                st.sources
                    .iter()
                    .find(|s| s.0 == i.source)
                    .map(|s| s.1.clone())
                    .unwrap_or_default()
            };
            list.push(rules::SourceOutput {
                source_name,
                corked: i.corked != 0,
                pid: prop(sh, i.proplist, c"application.process.id").and_then(|p| p.parse().ok()),
                binary: prop(sh, i.proplist, c"application.process.binary"),
                app_name: prop(sh, i.proplist, c"application.name"),
                media_name: prop(sh, i.proplist, c"media.name"),
            });
        }
        return;
    }
    let j = end_job(ud);
    // SAFETY: see `Job`.
    let sh = unsafe { &*j.sh };
    let mut st = sh.st.lock().unwrap();
    if let What::Recorders(list) = j.what
        && eol > 0
        && st.phase == Phase::Ready
    {
        sh.put_privacy(&mut st, &list);
    }
    sh.finish(&mut st, j.answer);
}

extern "C" fn loud_state(s: *mut Stream, ud: *mut c_void) {
    let sh = shared(ud);
    let Ok(mut st) = sh.st.try_lock() else {
        return;
    };
    // SAFETY: the stream of this callback.
    let state = unsafe { (sh.f.pa_stream_get_state)(s) };
    if st.loud == s && (state == STREAM_FAILED || state == STREAM_TERMINATED) {
        sh.close_loudness(&mut st);
        sh.send(PlatformEvent::LoudnessLost);
    }
}

extern "C" fn loud_read(s: *mut Stream, _: usize, ud: *mut c_void) {
    let sh = shared(ud);
    let mut st = sh.st.lock().unwrap();
    if st.loud != s {
        return;
    }
    let mut rest = std::mem::take(&mut st.loud_rest);
    // P.5: 80 samples (10 ms) a value.
    sh.drain(s, &mut rest, 80, |b| {
        sh.send(PlatformEvent::Loudness(rules::rms(b)))
    });
    st.loud_rest = rest;
}

fn call_ud<'a>(ud: *mut c_void) -> &'a CallUd {
    // SAFETY: the box of `open_call`, alive while its stream has callbacks.
    unsafe { &*(ud as *const CallUd) }
}

extern "C" fn call_state(s: *mut Stream, ud: *mut c_void) {
    let cu = call_ud(ud);
    // SAFETY: see `CallUd`.
    let sh = unsafe { &*cu.sh };
    let Ok(mut st) = sh.st.try_lock() else {
        return;
    };
    let d = cu.device;
    // SAFETY: the stream of this callback.
    let state = unsafe { (sh.f.pa_stream_get_state)(s) };
    match state {
        STREAM_READY => {
            if let Some(c) = st.calls.get_mut(&d)
                && c.stream == s
                && !c.answered
            {
                c.answered = true;
                sh.send(PlatformEvent::CallDevice(c.op, d, CallDeviceResult::Opened));
            }
        }
        STREAM_FAILED | STREAM_TERMINATED if st.calls.get(&d).is_some_and(|c| c.stream == s) => {
            // SAFETY: the context is alive while a stream of it reports.
            let errno = unsafe { (sh.f.pa_context_errno)(st.ctx) };
            sh.call_failed(&mut st, d, rules::call_failure(errno));
        }
        _ => {}
    }
}

extern "C" fn call_read(s: *mut Stream, _: usize, ud: *mut c_void) {
    let cu = call_ud(ud);
    // SAFETY: see `CallUd`.
    let sh = unsafe { &*cu.sh };
    // shortcut: the blocks go nowhere until `OpenCallDevices` carries its queues (findings 6 of package 1.1).
    let mut rest = Vec::new();
    sh.drain(s, &mut rest, 160, |_| {});
}
