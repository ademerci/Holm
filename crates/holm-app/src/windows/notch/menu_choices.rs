//! The right-click menu's Customize choices: messages, quiet hours, weather, AI button and
//! bounce (`FillMessagesMenu`, `FillQuietMenu`, `FillWeatherMenu`, `FillAiMenu`,
//! `FillBounceMenu` in C#).

use holm_platform::{NotificationAccess, PlatformServices};
use holm_ui::UiEngine;

use super::context_menu::{BOUNCE_LEVELS, MenuCommand};
use super::{NotchCommand, NotchWindow};
use crate::host::HostSession;
use crate::state::{AppState, SharingHooks};

/// Adds `value` to `list`, or takes it off when it is there (case aside).
fn toggle_in(list: &mut Vec<String>, value: &str) {
    let had = list.iter().any(|v| v.eq_ignore_ascii_case(value));
    list.retain(|v| !v.eq_ignore_ascii_case(value));
    if !had {
        list.push(value.to_string());
    }
}

impl NotchWindow {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn on_menu_choice(
        &mut self,
        cmd: MenuCommand,
        engine: &mut UiEngine,
        state: &mut AppState,
        platform: &PlatformServices,
        sharing: &mut dyn SharingHooks,
        session: &mut Option<&mut dyn HostSession>,
        dev_top: i32,
        now_s: f64,
    ) {
        let settings = &mut state.settings;
        match cmd {
            MenuCommand::SetBounceLevel(name) => {
                if let Some((_, level)) = BOUNCE_LEVELS.iter().find(|(n, _)| *n == name) {
                    settings.bounce_level = *level;
                }
            }
            MenuCommand::ToggleMessages => {
                settings.messages = !settings.messages;
                // Once refused, the system doesn't ask again: its switch is in its settings.
                if settings.messages && platform.notifications.access() == NotificationAccess::Denied {
                    platform.notifications.open_access_settings();
                }
            }
            MenuCommand::ToggleMessengerApp(key) => {
                toggle_in(&mut settings.muted_apps, &key);
                self.notify.inbox.refilter(&settings.muted_apps);
                self.read_notifications(platform);
            }
            MenuCommand::OpenNotificationAccess => {
                platform.notifications.open_access_settings();
                return;
            }
            MenuCommand::ToggleQuietHours => settings.quiet_hours = !settings.quiet_hours,
            MenuCommand::SetQuietFrom(time) => settings.quiet_from = time,
            MenuCommand::SetQuietUntil(time) => settings.quiet_until = time,
            MenuCommand::ToggleQuietVip(vip) => toggle_in(&mut settings.quiet_vips, &vip),
            MenuCommand::ToggleWeather => settings.weather = !settings.weather,
            MenuCommand::ToggleBeamTextReceive => settings.beam_text = !settings.beam_text,
            MenuCommand::ChooseWeatherPlace => {
                self.expanded_request = true;
                self.choose_place(engine, state, platform, sharing, session, dev_top, true, now_s);
                return;
            }
            MenuCommand::UseApproximateLocation => {
                settings.weather_auto_location = true;
                settings.weather_place = None;
                settings.weather_latitude = None;
                settings.weather_longitude = None;
                self.home.weather = None;
                self.home.weather_at = None;
                self.feeds_locate_again();
            }
            MenuCommand::BluetoothRadio(on) => {
                self.set_radio(platform, on);
                return;
            }
            MenuCommand::BluetoothDevice(id) => {
                self.toggle_bluetooth(platform, &id);
                return;
            }
            MenuCommand::BluetoothSettings => {
                if let Some(link) = platform.bluetooth.settings_link() {
                    platform.shell.open(std::path::Path::new(link));
                }
                return;
            }
            MenuCommand::SelectOutput(id) => {
                let _ = platform.audio.set_default_output(&id);
                self.read_outputs(platform);
                return;
            }
            // The rest are handled where the menu's commands are read.
            _ => return,
        }
        self.notify.set_quiet_config(&state.settings);
        self.pending_commands.push(NotchCommand::SaveSettings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_goes_on_and_off_again() {
        let mut list = vec!["slack".to_string()];
        toggle_in(&mut list, "whatsapp");
        assert_eq!(list, ["slack", "whatsapp"]);
        toggle_in(&mut list, "Slack");
        assert_eq!(list, ["whatsapp"]);
    }
}
