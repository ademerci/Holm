use std::future::ready;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::{BoxFuture, Subscription, UiDispatcher};

/// Periodic 1-second timer handle passed into `DictationPlatform::start`.
pub trait DictationTicker: Send + Sync {
    fn set_running(&self, running: bool);
}

impl<F> DictationTicker for F
where
    F: Fn(bool) + Send + Sync,
{
    fn set_running(&self, running: bool) {
        self(running);
    }
}

/// Factory that creates a `DictationTicker` invoking `on_tick` every ~1s on the UI loop.
pub trait DictationTickerFactory: Send + Sync {
    fn create(&self, on_tick: Arc<dyn Fn() + Send + Sync>) -> Box<dyn DictationTicker>;
}

impl<F, T> DictationTickerFactory for F
where
    F: Fn(Arc<dyn Fn() + Send + Sync>) -> T + Send + Sync,
    T: DictationTicker + 'static,
{
    fn create(&self, on_tick: Arc<dyn Fn() + Send + Sync>) -> Box<dyn DictationTicker> {
        Box::new(self(on_tick))
    }
}

/// Dictation integration with Handy (`github.com/cjpais/Handy`).
pub trait DictationPlatform: Send + Sync {
    fn find_handy(&self) -> Option<String>;
    fn reports_listening(&self) -> bool;
    fn subscribe_listening_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription;
    fn start(
        &self,
        dispatcher: Arc<dyn UiDispatcher>,
        ticker_factory: Arc<dyn DictationTickerFactory>,
    );
    fn stop(&self);
    fn overlay_off(&self) -> bool;
    fn launch(&self, program: &str);
    fn install_async(&self, cancel: Arc<AtomicBool>) -> BoxFuture<'_, bool>;
}

/// Fallback when no dictation backend is present.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoDictationPlatform;

impl DictationPlatform for NoDictationPlatform {
    fn find_handy(&self) -> Option<String> {
        None
    }
    fn reports_listening(&self) -> bool {
        false
    }
    fn subscribe_listening_changed(&self, _cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        Subscription::empty()
    }
    fn start(
        &self,
        _dispatcher: Arc<dyn UiDispatcher>,
        _ticker_factory: Arc<dyn DictationTickerFactory>,
    ) {
    }
    fn stop(&self) {}
    fn overlay_off(&self) -> bool {
        false
    }
    fn launch(&self, _program: &str) {}
    fn install_async(&self, _cancel: Arc<AtomicBool>) -> BoxFuture<'_, bool> {
        Box::pin(ready(false))
    }
}

/// One-time approximate location returned for initial weather setup.
#[derive(Debug, Clone, PartialEq)]
pub struct ApproximateLocation {
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// One-time approximate location lookup for initial weather setup.
pub trait LocationPlatform: Send + Sync {
    fn is_supported(&self) -> bool;
    fn try_get_approximate_async(&self) -> BoxFuture<'_, Option<ApproximateLocation>>;
}

/// Fallback when approximate location lookup is unsupported.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoLocationPlatform;

impl LocationPlatform for NoLocationPlatform {
    fn is_supported(&self) -> bool {
        false
    }
    fn try_get_approximate_async(&self) -> BoxFuture<'_, Option<ApproximateLocation>> {
        Box::pin(ready(None))
    }
}
