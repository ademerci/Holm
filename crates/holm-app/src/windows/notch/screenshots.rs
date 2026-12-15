//! A new picture in the screenshots folder shows a card: Send, Shelf, Copy text
//! (`NotchWindow.Screenshots.cs`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::diag::Diag;
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::shelf::Shelf;
use holm_platform::PlatformServices;
use holm_ui::MotionScheduler;

use crate::l10n::L10n;
use crate::state::{AppState, SharingHooks};

use super::{NotchCommand, NotchWindow};

/// Waits for the tool to finish writing (`_shotSettle`, 400 ms). Notch tools use ids 201+.
pub const TIMER_SHOT_SETTLE: u64 = 204;
pub const SHOT_TAG: &str = "screenshot";
const SCREENSHOT_GLYPH: char = '\u{E722}';
/// The same picture seen twice (saved and renamed) shows once (`SameShot`).
const SAME_SHOT_S: f64 = 4.0;

/// The `*.png` names in `folder` (hidden files left out: some tools write one first and rename it).
fn png_names(folder: &Path) -> HashSet<String> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return HashSet::new();
    };
    dir.filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.') && n.to_ascii_lowercase().ends_with(".png"))
        .collect()
}

/// The pictures in `now` that weren't in `before`.
fn new_shots(before: &HashSet<String>, now: &HashSet<String>) -> Vec<String> {
    let mut fresh: Vec<String> = now.difference(before).cloned().collect();
    fresh.sort();
    fresh
}

/// Watches the folder on a worker thread; new pictures wait in `seen` for the UI.
#[derive(Default)]
pub struct Screenshots {
    folder: Option<PathBuf>,
    running: Option<Arc<AtomicBool>>,
    seen: Arc<Mutex<Vec<PathBuf>>>,
    pending: Option<PathBuf>,
    tries: u32,
    last_shot_s: Option<f64>,
    shot_path: Option<PathBuf>,
}

impl Drop for Screenshots {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Screenshots {
    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.store(false, Ordering::Release);
        }
        self.folder = None;
        self.pending = None;
    }

    fn start(&mut self, folder: PathBuf, platform: &PlatformServices) {
        let running = Arc::new(AtomicBool::new(true));
        let seen = Arc::clone(&self.seen);
        let mut wait = platform.shell.folder_wait(&folder);
        let dir = folder.clone();
        let alive = Arc::clone(&running);
        let spawned = std::thread::Builder::new()
            .name("holm-screenshots".into())
            .spawn(move || {
                let mut known = png_names(&dir);
                while alive.load(Ordering::Acquire) {
                    // Without change notifications the folder is read every two seconds.
                    match wait.as_mut() {
                        Some(wait) => {
                            if !wait(Duration::from_secs(2)) {
                                continue;
                            }
                        }
                        None => std::thread::sleep(Duration::from_secs(2)),
                    }
                    if !alive.load(Ordering::Acquire) {
                        break;
                    }
                    let now = png_names(&dir);
                    let fresh = new_shots(&known, &now);
                    known = now;
                    if !fresh.is_empty() {
                        let mut q = seen.lock().unwrap_or_else(|e| e.into_inner());
                        q.extend(fresh.into_iter().map(|n| dir.join(n)));
                    }
                }
            });
        if spawned.is_err() {
            Diag::log("Screenshots folder unavailable: no thread");
            return;
        }
        self.folder = Some(folder);
        self.running = Some(running);
    }
}

/// Holds while the file is still being written (`Readable`).
fn readable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() > 0) && std::fs::File::open(path).is_ok()
}

impl NotchWindow {
    /// Starts or stops the watcher to match the setting (`StartScreenshots`).
    pub(crate) fn sync_screenshots(&mut self, state: &AppState, platform: &PlatformServices) {
        let want = (state.settings.screenshots && !self.selftest_mode)
            .then(|| platform.shell.screenshots_folder())
            .flatten()
            .filter(|f| f.is_dir());
        if want == self.shots.folder {
            return;
        }
        self.shots.stop();
        if let Some(folder) = want {
            self.shots.start(folder, platform);
        }
    }

    /// New pictures from the watcher: look once the folder has been quiet for 400 ms (`SeenShot`).
    pub(crate) fn poll_screenshots(&mut self, motion: &mut MotionScheduler, now_s: f64) {
        let last = self.shots.seen.lock().unwrap_or_else(|e| e.into_inner()).drain(..).next_back();
        if let Some(path) = last {
            self.shots.pending = Some(path);
            self.shots.tries = 0;
            motion.set_timer(TIMER_SHOT_SETTLE, 0.4, true, now_s);
        }
    }

    /// The settle timer fired (`CheckShot`). True when a card shows.
    pub(crate) fn check_screenshot(
        &mut self,
        state: &AppState,
        platform: &PlatformServices,
        busy: bool,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        motion.set_timer_enabled(TIMER_SHOT_SETTLE, false, now_s);
        let Some(path) = self.shots.pending.clone() else {
            return false;
        };
        if !readable(&path) {
            self.shots.tries += 1;
            if self.shots.tries < 10 {
                motion.set_timer(TIMER_SHOT_SETTLE, 0.4, true, now_s); // still being written
            } else {
                self.shots.pending = None;
            }
            return false;
        }
        self.shots.pending = None;
        platform.shell.is_screenshot(&path) && self.show_screenshot(path, state, platform, busy, motion, now_s)
    }

    fn show_screenshot(
        &mut self,
        path: PathBuf,
        state: &AppState,
        platform: &PlatformServices,
        busy: bool,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        if self.shots.last_shot_s.is_some_and(|t| now_s - t < SAME_SHOT_S) {
            if self.shots.shot_path.is_some() {
                self.shots.shot_path = Some(path); // the same picture, saved after all
            }
            return false;
        }
        if !state.settings.screenshots || busy || self.notify.task.as_ref().is_some_and(|t| t.active) {
            return false;
        }
        self.shots.last_shot_s = Some(now_s);
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.shots.shot_path = Some(path);
        {
            let mut book = self.achievements.lock().unwrap_or_else(|e| e.into_inner());
            let _ = book.add(AchievementBook::SCREENSHOTS, 1);
        }
        Diag::log("Screenshot taken");
        let copy_text = (state.settings.screenshot_text && platform.screen.can_read_text())
            .then_some("Copy text");
        // shortcut: the card shows the screenshot glyph, not a thumbnail of the picture.
        self.notify.show_task_card(
            SHOT_TAG,
            "Screenshot",
            &(L10n::t("Saved in ") + &folder),
            Some("Send"),
            Some("Shelf"),
            copy_text,
            None,
            None,
            None,
            Some(SCREENSHOT_GLYPH),
            Some(6.0),
            now_s,
            motion,
            Arc::new(|_, _| {}),
        );
        true
    }

    /// "Send" (0) and "Shelf" (1) on the screenshot card. True when it was that card.
    pub(crate) fn screenshot_task_button(
        &mut self,
        idx: usize,
        state: &mut AppState,
        sharing: &mut dyn SharingHooks,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        if self.notify.active_task_tag() != Some(SHOT_TAG) {
            return false;
        }
        if self.notify.task.as_ref().is_some_and(|t| now_s - t.shown_at_s < 0.6) {
            return true;
        }
        self.notify.hide_task_with_motion(now_s, motion);
        let Some(shot) = self.shots.shot_path.clone() else {
            return true;
        };
        if idx == 0 {
            sharing.handle_dropped_paths(&[shot]);
        } else {
            let added = Shelf::add(&mut state.settings.shelf, vec![shot.to_string_lossy().into_owned()]);
            self.pending_commands.push(NotchCommand::SaveSettings);
            let (title, subtitle) = crate::social::beam_stream::shelf_peek(added, state.settings.shelf.len());
            self.notify.show_peek(&title, &subtitle, 2.5, now_s, motion);
        }
        true
    }

    /// "Copy text" on the screenshot card: the picture it shows, if that card is up.
    pub(crate) fn screenshot_for_text(&self) -> Option<PathBuf> {
        (self.notify.active_task_tag() == Some(SHOT_TAG))
            .then(|| self.shots.shot_path.clone())
            .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_visible_pngs_count() {
        let before: HashSet<String> = ["a.png".to_string()].into();
        let now: HashSet<String> = ["a.png".to_string(), "b.png".to_string()].into();
        assert_eq!(new_shots(&before, &now), vec!["b.png".to_string()]);

        let dir = std::env::temp_dir().join(format!("holm-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["x.png", ".hidden.png", "y.jpg", "Z.PNG"] {
            std::fs::write(dir.join(n), b"1").unwrap();
        }
        let names = png_names(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(names.contains("x.png") && names.contains("Z.PNG"));
        assert_eq!(names.len(), 2);
    }
}
