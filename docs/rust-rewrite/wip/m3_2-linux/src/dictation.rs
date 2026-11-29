//! Handy dictation discovery & launching (`handy` on `$PATH` or `Handy*.AppImage`).

use std::fs;
use std::future::ready;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use holm_core::diag::Diag;
use holm_platform::{
    BoxFuture, DictationPlatform, DictationTickerFactory, Subscription, UiDispatcher,
};

use crate::x11::find_exe;

#[derive(Debug, Default)]
pub struct LinuxDictationPlatform;

impl LinuxDictationPlatform {
    pub fn new() -> Self {
        Self
    }

    fn is_handy_running() -> bool {
        let Ok(entries) = fs::read_dir("/proc") else {
            return false;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue };
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = fs::read_to_string(entry.path().join("comm"))
                && comm.trim() == "handy"
            {
                return true;
            }
        }
        false
    }
}

impl DictationPlatform for LinuxDictationPlatform {
    fn find_handy(&self) -> Option<String> {
        if let Some(p) = find_exe("handy") {
            return Some(p.to_string_lossy().into_owned());
        }
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)?;
        for folder in [home.join("Applications"), home.join(".local/bin")] {
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            let mut matches: Vec<String> = entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    if name.starts_with("Handy") && name.ends_with(".AppImage") {
                        Some(e.path().to_string_lossy().into_owned())
                    } else {
                        None
                    }
                })
                .collect();
            matches.sort_by(|a, b| b.cmp(a));
            if let Some(first) = matches.into_iter().next() {
                return Some(first);
            }
        }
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

    fn launch(&self, program: &str) {
        if Self::is_handy_running() {
            return;
        }
        if let Err(err) = Command::new(program)
            .arg("--start-hidden")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Diag::log(&format!("Handy didn't start: {err}"));
        }
    }

    fn install_async(&self, _cancel: Arc<AtomicBool>) -> BoxFuture<'_, bool> {
        Box::pin(ready(false))
    }
}
