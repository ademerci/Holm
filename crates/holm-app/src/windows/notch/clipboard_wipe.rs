//! Wipes a copied password 30 s later if it is still on the clipboard (`NotchWindow.PasswordWipe.cs`).

use holm_core::settings::AppSettings;
use holm_ui::MotionScheduler;

use super::NotchWindow;
use super::notify_center::notify_timers;
use crate::host::HostSession;

impl NotchWindow {
    /// `CLIP_WIPE` fired: clears the clipboard when the armed password is still the latest copy
    /// and the setting is still on. Returns whether a peek was shown.
    pub(crate) fn wipe_copied_password(
        &mut self,
        settings: &AppSettings,
        session: &mut Option<&mut dyn HostSession>,
        motion: &mut MotionScheduler,
        now_s: f64,
    ) -> bool {
        motion.set_timer_enabled(notify_timers::CLIP_WIPE, false, now_s);
        let wipe = &mut self.notify.clipboard_wipe;
        let sequence = wipe.sequence();
        if !settings.clear_passwords || !wipe.take_due(sequence) {
            return false;
        }
        let Some(sess) = session.as_deref() else {
            return false;
        };
        let mut done = false;
        for attempt in 0..3 {
            if attempt > 0 {
                // Another app has the clipboard open.
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            if sess.clipboard().clear() {
                done = true;
                break;
            }
        }
        holm_core::diag::Diag::log(if done {
            "Copied password wiped"
        } else {
            "Copied password: clipboard busy"
        });
        if done {
            self.notify
                .show_peek("Password cleared from the clipboard", "", 3.0, now_s, motion);
        }
        done
    }
}
