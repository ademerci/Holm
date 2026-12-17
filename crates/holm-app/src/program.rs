//! Application bootstrap (`Program.cs` port): CLI parsing, single-instance locking,
//! in-house `tracing::Subscriber` routing to `Diag`, settings/platform init, and runtime loop.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::diag::{Diag, FormerName};
use holm_core::instance_wake::{InstanceWake, WakeHandle};
use holm_core::security::SecurityGuards;
use holm_core::settings::AppSettings;
use holm_core::tools::achievements::AchievementBook;
use holm_platform::PlatformServices;
use holm_ui::RenderBackend;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

use crate::host::{HostEvent, HostEventLoop, HostWaker, LoopControl, create_host_driver};
use crate::windows::{AppUiDispatcher, WindowRegistry};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliArgs {
    pub diag: bool,
    pub restart: bool,
    pub selftest: Option<PathBuf>,
    pub selftest_hub: Option<String>,
}

impl CliArgs {
    pub fn from_env() -> Self {
        let mut parsed = Self::parse_from(std::env::args_os());
        if parsed.selftest.is_none()
            && let Some(dir) = std::env::var_os("HOLM_SELFTEST").filter(|v| !v.is_empty())
        {
            parsed.selftest = Some(PathBuf::from(dir));
        }
        if parsed.selftest_hub.is_none()
            && let Some(hub) = std::env::var("HOLM_SELFTEST_HUB")
                .ok()
                .filter(|v| !v.trim().is_empty())
        {
            parsed.selftest_hub = Some(hub);
        }
        parsed
    }

    pub fn parse_from<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let mut out = Self::default();
        let mut iter = args.into_iter().map(Into::into).peekable();
        // Skip argv[0] if present only if caller passed env::args_os; handle flags anywhere.
        while let Some(arg) = iter.next() {
            let s = arg.to_string_lossy();
            if s == "--diag" {
                out.diag = true;
            } else if s == "--restart" {
                out.restart = true;
            } else if s == "--selftest" {
                let next_dir = if let Some(next) = iter.peek()
                    && !next.to_string_lossy().starts_with('-')
                {
                    let dir = iter.next().unwrap();
                    if dir.is_empty() {
                        PathBuf::from("selftest")
                    } else {
                        PathBuf::from(dir)
                    }
                } else {
                    PathBuf::from("selftest")
                };
                out.selftest = Some(next_dir);
            } else if let Some(rest) = s.strip_prefix("--selftest=") {
                if !rest.is_empty() {
                    out.selftest = Some(PathBuf::from(rest));
                } else {
                    out.selftest = Some(PathBuf::from("selftest"));
                }
            }
        }
        out
    }
}

/// Exclusive single-instance lock file (`<Diag::folder()>/holm-app.lock`), matching `Program.cs`.
pub struct SingleInstanceLock {
    _file: Option<File>,
    path: PathBuf,
}

impl SingleInstanceLock {
    pub const LOCK_FILE_NAME: &'static str = "holm-app.lock";
    pub const RESTART_RETRIES: usize = 50;
    pub const RESTART_DELAY: Duration = Duration::from_millis(200);

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn acquire(restart: bool) -> Option<Self> {
        Self::acquire_in(&Diag::folder(), restart)
    }

    pub fn acquire_in(folder: &Path, restart: bool) -> Option<Self> {
        let mut attempt = 0usize;
        loop {
            match Self::try_once(folder) {
                Ok(lock) => return Some(lock),
                Err(AcquireError::Busy) if restart && attempt < Self::RESTART_RETRIES => {
                    attempt += 1;
                    std::thread::sleep(Self::RESTART_DELAY);
                }
                Err(AcquireError::Busy) => return None,
            }
        }
    }

    fn try_once(folder: &Path) -> Result<Self, AcquireError> {
        let lock_path = folder.join(Self::LOCK_FILE_NAME);
        if let Err(err) = SecurityGuards::ensure_private_directory(folder) {
            if err.kind() == ErrorKind::PermissionDenied {
                return Ok(Self {
                    _file: None,
                    path: lock_path,
                });
            }
            return Err(AcquireError::Busy);
        }

        for log_name in ["diag.log", "error.log"] {
            let p = folder.join(log_name);
            if p.exists() {
                SecurityGuards::set_private_permissions(&p);
            }
        }

        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
        {
            Ok(f) => f,
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {
                return Ok(Self {
                    _file: None,
                    path: lock_path,
                });
            }
            Err(_) => return Err(AcquireError::Busy),
        };

        SecurityGuards::set_private_permissions(&lock_path);

        match file.try_lock() {
            Ok(()) => Ok(Self {
                _file: Some(file),
                path: lock_path,
            }),
            Err(std::fs::TryLockError::WouldBlock) => Err(AcquireError::Busy),
            Err(std::fs::TryLockError::Error(err)) if err.kind() == ErrorKind::PermissionDenied => {
                Ok(Self {
                    _file: None,
                    path: lock_path,
                })
            }
            Err(_) => Err(AcquireError::Busy),
        }
    }
}

enum AcquireError {
    Busy,
}

/// Lightweight in-house `tracing::Subscriber` routing events directly to `holm_core::diag::Diag`
/// (zero `tracing-subscriber` / `lazy_static`).
pub struct DiagTracingSubscriber {
    next_span_id: AtomicU64,
}

impl Default for DiagTracingSubscriber {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagTracingSubscriber {
    pub const fn new() -> Self {
        Self {
            next_span_id: AtomicU64::new(1),
        }
    }

    pub fn install() {
        let _ = tracing::subscriber::set_global_default(Self::new());
    }
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
    fields: Vec<(String, String)>,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.fields.push((field.name().to_string(), format!("{value:?}")));
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.fields.push((field.name().to_string(), value.to_string()));
        }
    }
}

impl Subscriber for DiagTracingSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        if *metadata.level() <= Level::WARN {
            true
        } else {
            Diag::is_enabled() && *metadata.level() <= Level::INFO
        }
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        let id = self.next_span_id.fetch_add(1, Ordering::Relaxed);
        Id::from_u64(id.max(1))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        if !self.enabled(meta) {
            return;
        }
        let mut vis = MessageVisitor::default();
        event.record(&mut vis);
        let formatted = if vis.fields.is_empty() {
            format!("[{}] {}: {}", meta.level(), meta.target(), vis.message)
        } else {
            let extra: Vec<String> = vis
                .fields
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            format!(
                "[{}] {}: {} ({})",
                meta.level(),
                meta.target(),
                vis.message,
                extra.join(", ")
            )
        };
        if *meta.level() <= Level::WARN {
            Diag::error(&formatted);
        } else {
            Diag::log(&formatted);
        }
        if Diag::is_enabled() {
            eprintln!("{formatted}");
        }
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

/// Returns `HOLM_DEV_TOP` vertical pixel offset in debug builds (`NotchWindow.cs:273-276`).
pub fn dev_top_offset() -> i32 {
    #[cfg(debug_assertions)]
    {
        std::env::var("HOLM_DEV_TOP")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(0)
    }
    #[cfg(not(debug_assertions))]
    {
        0
    }
}

/// Creates the OS-appropriate `PlatformServices` bundle (`App.axaml.cs:38-47`).
#[cfg(target_os = "linux")]
pub fn create_platform_with_linux() -> (
    PlatformServices,
    Option<holm_platform_linux::LinuxPlatformServices>,
) {
    let linux = holm_platform_linux::LinuxPlatformServices::build();
    let services = linux.into_platform_services();
    (services, Some(linux))
}

#[cfg(target_os = "windows")]
pub fn create_platform() -> PlatformServices {
    holm_platform_windows::WindowsPlatformServices::build()
}

#[cfg(target_os = "linux")]
pub fn create_platform() -> PlatformServices {
    create_platform_with_linux().0
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn create_platform() -> PlatformServices {
    PlatformServices::none()
}

pub fn resolve_render_backend(
    cli_selftest: bool,
    holm_gpu: Option<&str>,
    holm_cpu: Option<&str>,
    holm_selftest_env: Option<&str>,
) -> RenderBackend {
    let selftest_flag = if cli_selftest {
        Some("1")
    } else {
        holm_selftest_env
    };
    // Holm draws on the CPU unless HOLM_GPU=1, as the C# build does: each window's wgpu device
    // holds about 140 MB more private memory, and on Windows the wgpu path also paints the
    // transparent areas black and lags behind window resizes (cut off or blurry).
    if holm_gpu != Some("1") {
        return RenderBackend::ForceCpu;
    }
    RenderBackend::resolve(holm_gpu, holm_cpu, selftest_flag)
}

/// Signals an already-running Holm instance for `folder` to wake and open Settings.
pub fn signal_running_instance_in(folder: &Path) -> bool {
    InstanceWake::signal(folder)
}

/// Starts listening on `folder` for wake signals from a second Holm launch, flagging
/// `wake_pending` and waking the host event loop immediately.
pub fn listen_instance_wake_in(
    folder: &Path,
    wake_pending: Arc<AtomicBool>,
    waker: HostWaker,
) -> Option<WakeHandle> {
    InstanceWake::listen(folder, move || {
        wake_pending.store(true, Ordering::Release);
        waker.wake();
    })
}

pub fn run() -> ExitCode {
    // Two glibc malloc arenas instead of up to eight per core: each worker thread's own arena
    // otherwise keeps its freed memory resident after a busy moment.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: the first thing Holm does, before any other thread; it only tunes the allocator.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    let cli = CliArgs::from_env();
    run_with_args(cli)
}

pub fn run_with_args(cli: CliArgs) -> ExitCode {
    Diag::set_enabled(cli.diag);
    DiagTracingSubscriber::install();

    FormerName::migrate();

    let _instance_lock = SingleInstanceLock::acquire(cli.restart);
    if _instance_lock.is_none() {
        let woken = signal_running_instance_in(&Diag::folder());
        Diag::log(&format!(
            "Another Holm instance already holds holm-app.lock; wake signaled={woken}, exiting."
        ));
        return ExitCode::SUCCESS;
    }

    #[cfg(target_os = "windows")]
    if Diag::dev_folder().is_none() && holm_platform_windows::WindowsStoreInstance::is_running() {
        Diag::log("The Microsoft Store copy of Holm is already running.");
        return ExitCode::SUCCESS;
    }

    // The release build aborts on a panic: write it to error.log first.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        Diag::error(&format!("Panic: {info}"));
        default_hook(info);
    }));
    holm_core::ensure_rustls_provider();
    AppSettings::set_read_only(cli.selftest.is_some());
    let settings = AppSettings::load();
    crate::l10n::L10n::initialize(Some(settings.language.as_str()));
    // Text layout shows every catalog key translated; the call sites stay plain English.
    // Not in a self-test: its checks read the English labels.
    if cli.selftest.is_none() {
        holm_ui::l10n::set_translator(crate::l10n::L10n::t);
    }
    let holm_gpu = std::env::var("HOLM_GPU").ok();
    let holm_cpu = std::env::var("HOLM_CPU").ok();
    let holm_selftest_env = std::env::var("HOLM_SELFTEST").ok();
    let backend = resolve_render_backend(
        cli.selftest.is_some(),
        holm_gpu.as_deref(),
        holm_cpu.as_deref(),
        holm_selftest_env.as_deref(),
    );
    Diag::log(&format!(
        "Render backend selected: {} (HOLM_GPU={:?}, HOLM_CPU={:?})",
        backend.mode_label(),
        holm_gpu,
        holm_cpu
    ));

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("holm-async")
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            Diag::error(&format!("tokio runtime failed: {err}"));
            return ExitCode::FAILURE;
        }
    };
    let _rt_guard = rt.enter();

    let selftest_mode = cli.selftest.is_some();

    #[cfg(target_os = "linux")]
    let (platform, linux_services) = create_platform_with_linux();
    #[cfg(not(target_os = "linux"))]
    let platform = create_platform();

    #[cfg(target_os = "linux")]
    let driver = match create_host_driver(selftest_mode, linux_services.as_ref()) {
        Ok(d) => d,
        Err(err) => {
            Diag::error(&format!("host initialization failed: {err}"));
            return ExitCode::FAILURE;
        }
    };
    #[cfg(not(target_os = "linux"))]
    let driver = match create_host_driver(selftest_mode, None) {
        Ok(d) => d,
        Err(err) => {
            Diag::error(&format!("host initialization failed: {err}"));
            return ExitCode::FAILURE;
        }
    };

    let mut ev_loop = HostEventLoop::new(driver);
    let dispatcher = Arc::new(AppUiDispatcher::new(
        std::thread::current().id(),
        ev_loop.wake_queue(),
        ev_loop.waker(),
    ));
    let mut registry = WindowRegistry::new(backend, platform, dispatcher, settings, dev_top_offset());
    registry.set_backend_kind(ev_loop.backend_kind());
    registry.set_runtime_handle(rt.handle().clone());

    if let Some(ref selftest_dir) = cli.selftest {
        registry.selftest_mode = true;
        let code = crate::selftest::run(
            &mut ev_loop,
            &mut registry,
            selftest_dir,
            cli.selftest_hub.as_deref(),
        );
        registry.shutdown_services();
        return code;
    }

    let ach_path = (!AppSettings::is_read_only()).then(|| Diag::folder().join("achievements.json"));
    registry.set_achievements(Arc::new(Mutex::new(AchievementBook::new(ach_path))));
    let app_ctx = registry.app_context();
    let social = crate::social::SocialContext::new(&app_ctx);
    registry.install_social_hooks(
        Box::new(crate::social::SocialSharingHooks(Arc::clone(&social))),
        Box::new(crate::social::SocialAccountHooks(Arc::clone(&social))),
        Box::new(crate::social::SocialStreamHooks(social)),
        true,
    );

    if let Err(err) = registry.open_notch(ev_loop.session_mut()) {
        registry.shutdown_services();
        Diag::error(&format!("open_notch failed: {err}"));
        return ExitCode::FAILURE;
    }

    let wake_pending = Arc::new(AtomicBool::new(false));
    let _wake_handle =
        listen_instance_wake_in(&Diag::folder(), Arc::clone(&wake_pending), ev_loop.waker());

    let t0 = ev_loop.now_s();
    registry.step_frame_with_session(Some(ev_loop.session_mut()), t0);

    loop {
        if wake_pending.swap(false, Ordering::AcqRel) {
            let _ = registry.open_settings(ev_loop.session_mut(), None);
        }
        if step_program_loop_once(&mut ev_loop, &mut registry) == LoopControl::Exit {
            break;
        }
    }

    registry.shutdown_services();
    ExitCode::SUCCESS
}

/// Runs one iteration of the main UI loop with the M5a-3 wake-queue & timeout ordering fix:
/// 1. Drain pending `UiDispatcher` wake-queue tasks and step frame if `> 0` *before*
///    computing `next_wait_timeout(now_s)` so animations/timers armed on background threads
///    never miss their timeout.
/// 2. Wait/drain OS events with `step_with(timeout, ...)`.
/// 3. Step one frame after the batch (or the expired timeout) so due timers & spring steps
///    advance on Win32/X11/Wayland, and the events' changes are drawn in this iteration.
pub fn step_program_loop_once(
    ev_loop: &mut HostEventLoop,
    registry: &mut WindowRegistry,
) -> LoopControl {
    if ev_loop.drain_wake_queue() > 0 {
        let t = ev_loop.now_s();
        registry.step_frame_with_session(Some(ev_loop.session_mut()), t);
    }

    let now_s = ev_loop.now_s();
    let timeout = registry.next_wait_timeout(now_s);
    let mut pending = false;
    let ctrl = ev_loop.step_with(timeout, |sess, ev, ts| {
        // Pointer moves and wheel ticks of one batch share one frame; any other event still
        // sees the frame its predecessors produced.
        if pending && !matches!(ev, HostEvent::PointerMove { .. } | HostEvent::Wheel { .. }) {
            registry.step_frame_with_session(Some(sess), ts);
        }
        pending = true;
        registry.dispatch_event(sess, ev, ts)
    });
    if ctrl == LoopControl::Continue {
        let t = ev_loop.now_s();
        return registry.step_after_events(ev_loop.session_mut(), t);
    }
    ctrl
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn cli_args_parses_diag_restart_and_selftest_variants() {
        let c1 = CliArgs::parse_from(["holm-app", "--diag", "--restart"]);
        assert!(c1.diag);
        assert!(c1.restart);
        assert_eq!(c1.selftest, None);

        let c2 = CliArgs::parse_from(["holm-app", "--selftest", "/tmp/st-dir"]);
        assert_eq!(c2.selftest, Some(PathBuf::from("/tmp/st-dir")));

        let c3 = CliArgs::parse_from(["holm-app", "--selftest=/tmp/eq-dir"]);
        assert_eq!(c3.selftest, Some(PathBuf::from("/tmp/eq-dir")));

        let c4 = CliArgs::parse_from(["holm-app", "--selftest"]);
        assert_eq!(c4.selftest, Some(PathBuf::from("selftest")));

        let c5 = CliArgs::parse_from(["holm-app", "--selftest", "--diag"]);
        assert!(c5.diag);
        assert_eq!(c5.selftest, Some(PathBuf::from("selftest")));

        let c6 = CliArgs::parse_from(["holm-app", "--selftest", "--restart", "--diag"]);
        assert!(c6.restart);
        assert!(c6.diag);
        assert_eq!(c6.selftest, Some(PathBuf::from("selftest")));
    }

    #[test]
    fn single_instance_lock_excludes_second_process_and_restart_acquires_after_release() {
        let dir = TempDir::new().unwrap();
        let lock1 = SingleInstanceLock::acquire_in(dir.path(), false).expect("first lock succeeds");
        assert!(lock1.path().ends_with("holm-app.lock"));

        // Second non-restart attempt immediately fails
        assert!(SingleInstanceLock::acquire_in(dir.path(), false).is_none());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
            let file_mode = std::fs::metadata(lock1.path()).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }

        // Release lock1 from background thread after 150ms; --restart waits and succeeds
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(lock1);
        });

        let lock2 = SingleInstanceLock::acquire_in(dir.path(), true)
            .expect("restart lock acquires once previous instance exits");
        handle.join().unwrap();
        drop(lock2);
    }

    #[test]
    fn render_backend_env_matches_holm_rules() {
        assert_eq!(
            RenderBackend::resolve(None, None, None),
            RenderBackend::AutoGpuWithCpuFallback
        );
        assert_eq!(
            RenderBackend::resolve(None, Some("1"), None),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            RenderBackend::resolve(None, None, Some("selftest")),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            RenderBackend::resolve(Some("1"), Some("1"), Some("selftest")),
            RenderBackend::AutoGpuWithCpuFallback
        );
        assert_eq!(
            resolve_render_backend(false, Some("1"), None, None),
            RenderBackend::AutoGpuWithCpuFallback
        );
        assert_eq!(
            resolve_render_backend(false, None, Some("1"), None),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            resolve_render_backend(true, None, None, None),
            RenderBackend::ForceCpu
        );
        assert_eq!(
            resolve_render_backend(true, Some("1"), Some("1"), None),
            RenderBackend::AutoGpuWithCpuFallback
        );
        assert_eq!(RenderBackend::AutoGpuWithCpuFallback.mode_label(), "gpu");
        assert_eq!(RenderBackend::ForceCpu.mode_label(), "cpu");
    }

    #[test]
    fn instance_wake_signals_listener_and_wakes_host_waker() {
        let dir = TempDir::new().unwrap();
        assert!(!signal_running_instance_in(dir.path()));

        let woken = Arc::new(AtomicBool::new(false));
        let host_woke = Arc::new(AtomicBool::new(false));
        struct FlagWaker(Arc<AtomicBool>);
        impl crate::host::WakerImpl for FlagWaker {
            fn wake(&self) {
                self.0.store(true, Ordering::Release);
            }
            fn clear_wake(&self) {}
        }
        let waker = HostWaker::new(Arc::new(FlagWaker(Arc::clone(&host_woke))));
        let _handle = listen_instance_wake_in(dir.path(), Arc::clone(&woken), waker)
            .expect("wake listener must bind");

        assert!(signal_running_instance_in(dir.path()));
        for _ in 0..100 {
            if woken.load(Ordering::Acquire) && host_woke.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(woken.load(Ordering::Acquire));
        assert!(host_woke.load(Ordering::Acquire));
    }

    #[test]
    fn diag_tracing_subscriber_routes_errors_and_diag_logs() {
        let _guard = Diag::test_env_lock().lock().unwrap_or_else(|e| e.into_inner());
        let dir = TempDir::new().unwrap();
        let prev_data = std::env::var_os("HOLM_DATA");
        unsafe {
            std::env::set_var("HOLM_DATA", dir.path());
        }
        Diag::set_enabled(true);

        let sub = DiagTracingSubscriber::new();
        tracing::subscriber::with_default(sub, || {
            tracing::warn!("warn test message");
            tracing::info!("info test message");
        });

        let err_log = std::fs::read_to_string(dir.path().join("error.log")).unwrap();
        let diag_log = std::fs::read_to_string(dir.path().join("diag.log")).unwrap();
        assert!(err_log.contains("warn test message"));
        assert!(diag_log.contains("info test message"));

        Diag::set_enabled(false);
        unsafe {
            match prev_data {
                Some(v) => std::env::set_var("HOLM_DATA", v),
                None => std::env::remove_var("HOLM_DATA"),
            }
        }
    }
}
