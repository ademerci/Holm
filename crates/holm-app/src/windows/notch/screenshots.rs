//! A new picture in the screenshots folder shows a card: Send, Shelf, Copy text
//! (`NotchWindow.Screenshots.cs`). A snip that only went to the clipboard is kept as a copy
//! for two days.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use holm_core::diag::Diag;
use holm_core::tools::achievements::AchievementBook;
use holm_core::tools::shelf::Shelf;
use holm_platform::{PlatformServices, ScreenImage};
use holm_ui::{MotionScheduler, TextureId, TextureStore};

use crate::host::HostSession;

use crate::l10n::L10n;
use crate::state::{AppState, SharingHooks};

use super::{NotchCommand, NotchWindow};

/// Waits for the tool to finish writing (`_shotSettle`, 400 ms). Notch tools use ids 201+.
pub const TIMER_SHOT_SETTLE: u64 = 204;
/// The Snipping Tool usually saves the picture too: give that a moment (`_clipShot`, 1.5 s).
pub const TIMER_CLIP_SHOT: u64 = 211;
/// What owns the clipboard right after a snip: Windows 11's Snipping Tool, Windows 10's overlay.
const SNIPPING_TOOLS: [&str; 3] = ["SnippingTool", "ScreenClippingHost", "ScreenSketch"];
/// Copies of clipboard snips go after two days, unless they're on the shelf (`ForgetOldShots`).
const KEEP_CLIP_SHOTS: Duration = Duration::from_secs(2 * 24 * 3600);
/// The card's picture: one texture, replaced by the next screenshot.
const SHOT_THUMB: TextureId = TextureId(0x5348_4F54_0000_0001);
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

/// A snip the snipping tools put on the clipboard; an image copied elsewhere is none of ours.
pub fn is_snipping_tool(owner: &str) -> bool {
    // Split by hand: the owner is a Windows path, which `Path` doesn't split on Linux.
    let name = owner.rsplit(['\\', '/']).next().unwrap_or(owner);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    SNIPPING_TOOLS.iter().any(|t| t.eq_ignore_ascii_case(stem))
}

/// Deletes kept clipboard snips older than two days that aren't on the shelf.
fn forget_old_shots(folder: &Path, shelf: &[String]) {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in dir.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("Screenshot ") || !name.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        if holm_core::security::SecurityGuards::is_link(&path) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= KEEP_CLIP_SHOTS);
        let shelved = shelf
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&path.to_string_lossy()));
        if old && !shelved {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The picture at 80 px high for the card (`Thumbnail`); `None` when it can't be read.
fn thumbnail(path: &Path, textures: &mut TextureStore) -> Option<TextureId> {
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    let rgba = img.thumbnail(u32::MAX, 80).into_rgba8();
    let (w, h) = rgba.dimensions();
    let mut premul = rgba.into_raw();
    for px in premul.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    textures.insert_rgba_premul(SHOT_THUMB, w, h, premul);
    Some(SHOT_THUMB)
}

/// What "Copy text" found, for the card (`CopyScreenshotTextAsync`); true when it was copied.
pub fn screenshot_text_subtitle(text: Option<&str>, copied: bool) -> (String, bool) {
    match text {
        None if cfg!(windows) => (L10n::t("Windows can't read text: add a language with OCR"), false),
        None => (L10n::t("Install tesseract to read text from pictures"), false),
        Some(t) if t.trim().is_empty() => (L10n::t("No text found"), false),
        Some(_) if !copied => (L10n::t("Clipboard busy, try again"), false),
        Some(t) => {
            let lines = t.trim_end().split('\n').count();
            let count = if lines == 1 {
                "1 line".to_string()
            } else {
                L10n::format_str("{0} lines", &[&lines.to_string()])
            };
            (L10n::t("Text copied · ") + &count, true)
        }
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
        textures: &mut TextureStore,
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
        platform.shell.is_screenshot(&path)
            && self.show_screenshot(path, true, state, platform, busy, textures, motion, now_s)
    }

    /// The clipboard changed: a snip from the snipping tools is kept once it had a moment to be
    /// saved as a file too (`OnClipboardForScreenshot`).
    pub(crate) fn on_clipboard_for_screenshot(
        &mut self,
        state: &AppState,
        platform: &PlatformServices,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) {
        if !state.settings.screenshots || self.selftest_mode {
            return;
        }
        if platform.clipboard.owner_process().is_some_and(|o| is_snipping_tool(&o)) {
            motion.set_timer(TIMER_CLIP_SHOT, 1.5, true, now_s);
        }
    }

    /// Keeps a copy of the snip on the clipboard and shows it (`SaveClipboardShotAsync`). True
    /// when a card shows.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn save_clipboard_shot(
        &mut self,
        state: &AppState,
        platform: &PlatformServices,
        session: &mut Option<&mut dyn HostSession>,
        busy: bool,
        textures: &mut TextureStore,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        motion.set_timer_enabled(TIMER_CLIP_SHOT, false, now_s);
        if self.shots.last_shot_s.is_some_and(|t| now_s - t < SAME_SHOT_S) {
            return false; // it was saved and has shown already
        }
        // shortcut: one read, no retry while another app holds the clipboard; retry if snips go missing.
        let Some(img) = session.as_deref().and_then(|s| s.clipboard().read_image_bgra()) else {
            return false;
        };
        let Some(path) = write_snip(&img, &state.settings.shelf) else {
            return false;
        };
        self.show_screenshot(path, false, state, platform, busy, textures, motion, now_s)
    }

    #[allow(clippy::too_many_arguments)]
    fn show_screenshot(
        &mut self,
        path: PathBuf,
        saved: bool,
        state: &AppState,
        platform: &PlatformServices,
        busy: bool,
        textures: &mut TextureStore,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        if self.shots.last_shot_s.is_some_and(|t| now_s - t < SAME_SHOT_S) {
            if saved && self.shots.shot_path.is_some() {
                self.shots.shot_path = Some(path); // the same picture, saved after all
            }
            return false;
        }
        if !state.settings.screenshots || busy || self.notify.task.as_ref().is_some_and(|t| t.active) {
            return false;
        }
        let Some(picture) = thumbnail(&path, textures) else {
            Diag::log("Screenshot preview: unreadable");
            return false;
        };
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
        let detail = if saved {
            L10n::t("Saved in ") + &folder
        } else {
            "Copied – a copy is kept for two days".to_string()
        };
        self.notify.show_task_card(
            SHOT_TAG,
            "Screenshot",
            &detail,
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
        self.notify.task_picture = Some(picture);
        true
    }

    /// A click on the card's picture opens the screenshot.
    pub(crate) fn open_screenshot(
        &mut self,
        platform: &PlatformServices,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) {
        if self.notify.active_task_tag() != Some(SHOT_TAG) {
            return;
        }
        self.notify.hide_task_with_motion(now_s, motion);
        match self.shots.shot_path.as_deref() {
            Some(path) if path.is_file() => platform.shell.open(path),
            _ => self
                .notify
                .show_peek(&L10n::t("Can't open the screenshot"), "", 3.0, now_s, motion),
        }
    }

    /// "Copy text": the card stays, saying it reads (`CopyScreenshotTextAsync`).
    pub(crate) fn reading_screenshot_text(&mut self, motion: &mut MotionScheduler, now_s: f64) {
        self.notify
            .update_task_card(None, &L10n::t("Reading…"), false, None, now_s, motion);
    }

    /// What the text reading found, on the screenshot's card while it still shows. False when
    /// the card has gone or shows another picture.
    pub(crate) fn screenshot_text_read(
        &mut self,
        path: &Path,
        text: Option<&str>,
        copied: bool,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        if self.screenshot_for_text().as_deref() != Some(path) {
            return false;
        }
        let (subtitle, done) = screenshot_text_subtitle(text, copied);
        let label = if done { L10n::t("Copied") } else { L10n::t("Copy text") };
        self.notify
            .update_task_card(Some(&subtitle), &label, !done, Some(4.0), now_s, motion);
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

/// Writes the clipboard's snip as "Screenshot <date time>-….png" in Holm's private folder,
/// after deleting copies older than two days.
fn write_snip(img: &ScreenImage, shelf: &[String]) -> Option<PathBuf> {
    let folder = holm_core::security::SecurityGuards::get_private_temp_directory("Screenshots").ok()?;
    forget_old_shots(&folder, shelf);
    let stamp = jiff::Zoned::now().strftime("%Y-%m-%d %H%M%S").to_string();
    super::tools::write_private_png(img, &folder, &format!("Screenshot {stamp}-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_snipping_tools_count() {
        assert!(is_snipping_tool(r"C:\Windows\SystemApps\ScreenClippingHost.exe"));
        assert!(is_snipping_tool("snippingtool.exe"));
        assert!(is_snipping_tool("ScreenSketch"));
        assert!(!is_snipping_tool(r"C:\Program Files\Browser\browser.exe"));
    }

    #[test]
    fn the_card_says_what_reading_the_text_found() {
        let _guard = crate::l10n::TEST_L10N_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(screenshot_text_subtitle(Some("a\nb"), true), ("Text copied · 2 lines".into(), true));
        assert_eq!(screenshot_text_subtitle(Some("a"), true), ("Text copied · 1 line".into(), true));
        assert_eq!(screenshot_text_subtitle(Some(" "), true), ("No text found".into(), false));
        assert_eq!(screenshot_text_subtitle(Some("a"), false), ("Clipboard busy, try again".into(), false));
        assert!(!screenshot_text_subtitle(None, false).1);
    }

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
