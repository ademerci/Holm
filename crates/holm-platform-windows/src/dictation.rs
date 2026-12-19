#![cfg(target_os = "windows")]

//! Windows Handy offline dictation bridge (`WindowsDictationPlatform.cs`, `HandyBridge.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_platform::{
    BoxFuture, DictationPlatform, DictationTicker, DictationTickerFactory, EventHub, Subscription,
    UiDispatcher,
};

use crate::win32::handy_bridge;
use crate::win32::msg_loop::{start_handy_bridge, stop_handy_bridge};

#[derive(Default)]
struct DictationInner {
    running: bool,
    ticker: Option<Box<dyn DictationTicker>>,
}

pub struct WindowsDictationPlatform {
    hub: EventHub<bool>,
    inner: Arc<Mutex<DictationInner>>,
}

impl Default for WindowsDictationPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsDictationPlatform {
    pub fn new() -> Self {
        Self {
            hub: EventHub::new(),
            inner: Arc::new(Mutex::new(DictationInner::default())),
        }
    }
}

impl Drop for WindowsDictationPlatform {
    fn drop(&mut self) {
        self.stop();
    }
}

impl DictationPlatform for WindowsDictationPlatform {
    fn find_handy(&self) -> Option<String> {
        handy_bridge::find_install()
    }

    fn reports_listening(&self) -> bool {
        true
    }

    fn subscribe_listening_changed(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) -> Subscription {
        self.hub.subscribe(Arc::new(move |&on| cb(on)))
    }

    fn start(
        &self,
        dispatcher: Arc<dyn UiDispatcher>,
        ticker_factory: Arc<dyn DictationTickerFactory>,
    ) {
        self.stop();
        let ticker = ticker_factory.create(Arc::new(|| {}));
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.running = true;
            guard.ticker = Some(ticker);
        }

        let hub = self.hub.clone();
        let inner = Arc::clone(&self.inner);
        start_handy_bridge(
            true,
            Arc::new(move |on| {
                {
                    let guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                    if !guard.running {
                        return;
                    }
                    if let Some(ref t) = guard.ticker {
                        t.set_running(on);
                    }
                }
                let hub_post = hub.clone();
                dispatcher.post(Box::new(move || {
                    hub_post.emit(&on);
                }));
            }),
        );
    }

    fn stop(&self) {
        let was_running = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let was = guard.running;
            guard.running = false;
            if let Some(ticker) = guard.ticker.take() {
                ticker.set_running(false);
            }
            was
        };
        if was_running {
            stop_handy_bridge();
        }
    }

    fn overlay_off(&self) -> bool {
        handy_bridge::overlay_off()
    }

    fn launch(&self, program: &str) {
        handy_bridge::launch(program);
    }

    fn install_async(&self, cancel: Arc<AtomicBool>) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            let Some(handle) = crate::spawn_task(async move {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                let Ok(http) = handy_bridge::build_http_client() else {
                    return false;
                };
                let Ok(Some((url, sha256))) = handy_bridge::find_installer_url_async(&http).await
                else {
                    return false;
                };
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                let Ok((folder, installer_path)) =
                    handy_bridge::download_installer_async(&http, &url, Some(&sha256), &cancel)
                        .await
                else {
                    return false;
                };

                let cancel_wait = Arc::clone(&cancel);
                tokio::task::spawn_blocking(move || {
                    struct TempCleanup(std::path::PathBuf, std::path::PathBuf);
                    impl Drop for TempCleanup {
                        fn drop(&mut self) {
                            let _ = std::fs::remove_file(&self.1);
                            let _ = std::fs::remove_dir_all(&self.0);
                        }
                    }

                    let _cleanup = TempCleanup(folder, installer_path.clone());
                    if handy_bridge::verify_installer_file(&installer_path, &sha256).is_err() {
                        return false;
                    }
                    handy_bridge::run_installer_blocking(&installer_path, &cancel_wait)
                })
                .await
                .unwrap_or(false)
            }) else {
                return false;
            };
            handle.await.unwrap_or(false)
        })
    }
}
