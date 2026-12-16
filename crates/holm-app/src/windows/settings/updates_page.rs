//! `Settings › Updates`: `UpdateService` check/download + `UpdateInstaller`
//! on Windows or `shell.open(release_url)` on Linux (`Holm.App/NotchWindow.Updates.cs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use holm_core::settings::AppSettings;
use holm_core::updates::pe_check::VersionTuple;
use holm_core::updates::update_installer::UpdateInstaller;
use holm_core::updates::update_service::{UpdateRelease, UpdateService};
use holm_platform::{PlatformServices, UiDispatcher};
use holm_ui::text::TextStyle;
use holm_ui::{HubTheme, NodeId, NodeKind, Scene, TextNodeData};
use taffy::prelude::*;

use crate::assets;
use crate::windows::settings::start_page::{
    make_action_button, make_checkbox_row, set_button_enabled, set_checkbox_visual,
};

#[derive(Debug, Clone)]
pub enum UpdatesEvent {
    ToggleAutoCheck,
    CheckClicked,
    InstallClicked,
}

#[derive(Debug, Clone)]
enum AsyncOutcome {
    CheckDone {
        manual: bool,
        result: Result<Option<UpdateRelease>, String>,
    },
    InstallProgress(i32),
    InstallDone(Result<(), String>),
}

/// The check and the install themselves, without a page: the Hub's Updates page and the notch
/// (its automatic look and its update row) each run one.
pub struct UpdateFlow {
    pub available_update: Option<UpdateRelease>,
    pub checking: bool,
    pub installing: bool,
    pub update_percent: i32,
    pub status_message: Option<String>,
    async_outcomes: Arc<Mutex<Vec<AsyncOutcome>>>,
    cancelled: Arc<AtomicBool>,
}

/// What [`UpdateFlow::drain`] applied.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FlowNews {
    /// Something finished or moved on: redraw.
    pub any: bool,
    /// A check finished (the release may be the same as before).
    pub checked: bool,
    /// The update is handed to the installer: Holm must close now so it can be replaced.
    pub installed: bool,
}

pub struct UpdatesPageController {
    pub root: NodeId,
    pub flow: UpdateFlow,
    auto_check_box: NodeId,
    status_node: NodeId,
    check_btn: NodeId,
    check_btn_label: NodeId,
    install_btn: NodeId,
    install_btn_label: NodeId,
    events: Arc<Mutex<Vec<UpdatesEvent>>>,
}

impl std::ops::Deref for UpdatesPageController {
    type Target = UpdateFlow;
    fn deref(&self) -> &UpdateFlow {
        &self.flow
    }
}

impl std::ops::DerefMut for UpdatesPageController {
    fn deref_mut(&mut self) -> &mut UpdateFlow {
        &mut self.flow
    }
}

impl UpdateFlow {
    pub fn new(available_update: Option<UpdateRelease>) -> Self {
        Self {
            available_update,
            checking: false,
            installing: false,
            update_percent: 0,
            status_message: None,
            async_outcomes: Arc::new(Mutex::new(Vec::new())),
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    pub const fn installs_itself() -> bool {
        cfg!(target_os = "windows")
    }

    pub fn running_version() -> VersionTuple {
        VersionTuple::parse(assets::app_version()).unwrap_or(VersionTuple::new(2, 4, 2, 0))
    }

    /// Answers that come in later are dropped.
    pub fn detach(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn begin_check(&mut self, manual: bool) -> bool {
        if self.checking || self.installing {
            return false;
        }
        self.checking = true;
        if manual {
            self.status_message = Some("Checking GitHub for a new release…".to_string());
        }
        true
    }

    pub fn apply_check_result(
        &mut self,
        manual: bool,
        res: Result<Option<UpdateRelease>, String>,
    ) {
        self.checking = false;
        match res {
            Ok(Some(release)) => {
                self.status_message = Some(crate::l10n::L10n::format_str(
                    "Version {0} is ready to download",
                    &[&release.version.to_string()],
                ));
                self.available_update = Some(release);
            }
            Ok(None) => {
                self.available_update = None;
                if manual {
                    self.status_message =
                        Some(crate::l10n::L10n::format_str("You're up to date · {0}", &[&Self::running_version().to_string()]));
                }
            }
            Err(_) => {
                if manual {
                    self.status_message =
                        Some("Couldn't check for updates. Please try again.".to_string());
                }
            }
        }
    }

    /// Evaluates pre-install guards and either opens Linux release URL or enters downloading state.
    pub fn try_begin_install(
        &mut self,
        busy: bool,
        sharing: bool,
        task_visible: bool,
        platform: &PlatformServices,
    ) -> Option<UpdateRelease> {
        if self.checking || self.installing {
            return None;
        }
        let release = self.available_update.clone()?;
        if !Self::installs_itself() {
            platform.shell.open(std::path::Path::new(&release.release_url));
            return None;
        }
        if busy || sharing || task_visible {
            self.status_message =
                Some("Finish or dismiss the current activity, then try again.".to_string());
            return None;
        }
        if let Some(reason) = UpdateInstaller::unavailable_reason() {
            self.status_message = Some(reason.to_string());
            return None;
        }
        self.installing = true;
        self.update_percent = 0;
        self.status_message = Some("Downloading update…".to_string());
        Some(release)
    }

    pub fn apply_install_result(&mut self, res: Result<(), String>) {
        self.installing = false;
        if let Err(err) = res {
            self.status_message = Some(err);
        } else {
            self.status_message = Some("Restarting Holm to apply the update…".to_string());
        }
    }

    /// A look asked for by a click: it says what it found, also when nothing is new.
    pub fn spawn_check(
        &mut self,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) {
        self.spawn_check_as(true, rt, dispatcher);
    }

    pub fn spawn_check_as(
        &mut self,
        manual: bool,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) {
        let Some(handle) = rt else {
            if manual && !self.checking && !self.installing {
                self.status_message =
                    Some("Couldn't check for updates: background runtime unavailable.".to_string());
            }
            return;
        };
        if !self.begin_check(manual) {
            return;
        }
        let out = Arc::clone(&self.async_outcomes);
        let cancel = Arc::clone(&self.cancelled);
        let current = Self::running_version();
        handle.spawn(async move {
            let svc = UpdateService::new();
            let res = svc.check_async(&current).await.map_err(|e| e.to_string());
            if cancel.load(Ordering::Acquire) {
                return;
            }
            out.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(AsyncOutcome::CheckDone {
                    manual,
                    result: res,
                });
            dispatcher.post(Box::new(|| {}));
        });
    }

    pub fn spawn_install(
        &mut self,
        release: UpdateRelease,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
    ) {
        let Some(handle) = rt else {
            self.installing = false;
            self.update_percent = 0;
            self.status_message =
                Some("Couldn't install update: background runtime unavailable.".to_string());
            return;
        };
        let out = Arc::clone(&self.async_outcomes);
        let cancel = Arc::clone(&self.cancelled);
        let current = Self::running_version();
        handle.spawn(async move {
            let svc = UpdateService::new();
            let staging = std::env::temp_dir().join("Holm-updates");
            let out_prog = Arc::clone(&out);
            let disp_prog = Arc::clone(&dispatcher);
            let mut cb = move |pct: i32| {
                out_prog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(AsyncOutcome::InstallProgress(pct));
                disp_prog.post(Box::new(|| {}));
            };
            let dl = svc.download_async(&release, &staging, Some(&mut cb)).await;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let res: Result<(), String> = match dl {
                Ok(_staged_exe) => {
                    #[cfg(windows)]
                    {
                        UpdateInstaller::begin_install_async(
                            &_staged_exe,
                            &release.version,
                            &current,
                        )
                        .await
                        .map_err(|e| e.to_string())
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = current;
                        Ok(())
                    }
                }
                Err(e) => Err(e.to_string()),
            };
            out.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(AsyncOutcome::InstallDone(res));
            dispatcher.post(Box::new(|| {}));
        });
    }

    /// Applies the checks and download steps that finished since the last frame.
    pub fn drain(&mut self) -> FlowNews {
        let outcomes: Vec<AsyncOutcome> = {
            let mut g = self.async_outcomes.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let mut news = FlowNews {
            any: !outcomes.is_empty(),
            ..FlowNews::default()
        };
        for out in outcomes {
            match out {
                AsyncOutcome::CheckDone { manual, result } => {
                    self.apply_check_result(manual, result);
                    news.checked = true;
                }
                AsyncOutcome::InstallProgress(pct) => {
                    if self.installing {
                        self.update_percent = pct.clamp(0, 100);
                        self.status_message = Some(crate::l10n::L10n::format_str(
                            "Downloading update… {0}%",
                            &[&self.update_percent.to_string()],
                        ));
                    }
                }
                AsyncOutcome::InstallDone(res) => {
                    news.installed = res.is_ok() && Self::installs_itself();
                    self.apply_install_result(res);
                }
            }
        }
        news
    }
}

impl UpdatesPageController {
    pub const fn installs_itself() -> bool {
        UpdateFlow::installs_itself()
    }

    pub fn running_version() -> VersionTuple {
        UpdateFlow::running_version()
    }

    pub fn build(
        scene: &mut Scene,
        parent: NodeId,
        theme: &HubTheme,
        settings: &AppSettings,
        initial_available: Option<UpdateRelease>,
    ) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let look = &theme.look;

        let root = scene.add_node(
            parent,
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: percent(1.0),
                    height: auto(),
                },
                padding: taffy::Rect {
                    left: length(20.0),
                    top: length(20.0),
                    right: length(20.0),
                    bottom: length(20.0),
                },
                ..Default::default()
            },
            NodeKind::Container {
                bg: Some(theme.card.clone()),
                border: None,
                radii: [theme.round(12.0) as f32; 4],
                shadow: None,
            },
        );

        scene.add_node(
            root,
            Style::default(),
            NodeKind::Text(Box::new(TextNodeData::new(
                crate::l10n::L10n::format_str("Holm {0}", &[assets::app_version()]),
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 17.0,
                    weight: 600,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );
        scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(6.0),
                    right: length(0.0),
                    bottom: length(0.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "Check for a new release and update Holm when you're ready.",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: theme.dim,
                    ..TextStyle::default()
                },
            ))),
        );

        let ev_auto = Arc::clone(&events);
        let (_, auto_check_box, _) = make_checkbox_row(
            scene,
            root,
            theme,
            "Check for updates automatically",
            settings.check_for_updates_automatically,
            13.0,
            taffy::Rect {
                left: length(0.0),
                top: length(18.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_auto
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(UpdatesEvent::ToggleAutoCheck);
            }),
        );

        let status_node = scene.add_node(
            root,
            Style {
                margin: taffy::Rect {
                    left: length(0.0),
                    top: length(22.0),
                    right: length(0.0),
                    bottom: length(16.0),
                },
                ..Default::default()
            },
            NodeKind::Text(Box::new(TextNodeData::new(
                "",
                TextStyle {
                    font_family: look.font_key().to_string(),
                    font_size: 13.0,
                    color: look.ink,
                    ..TextStyle::default()
                },
            ))),
        );

        let actions = scene.add_node(
            root,
            Style {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                ..Default::default()
            },
            NodeKind::Container {
                bg: None,
                border: None,
                radii: [0.0; 4],
                shadow: None,
            },
        );
        let ev_chk = Arc::clone(&events);
        let check_btn = make_action_button(
            scene,
            actions,
            theme,
            "Check for updates",
            true,
            taffy::Rect::zero(),
            Arc::new(move || {
                ev_chk
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(UpdatesEvent::CheckClicked);
            }),
        );
        let check_btn_label = scene
            .nodes
            .get(check_btn)
            .and_then(|n| n.children.first().copied())
            .unwrap_or(check_btn);

        let ev_inst = Arc::clone(&events);
        let install_btn = make_action_button(
            scene,
            actions,
            theme,
            "Update and restart",
            false,
            taffy::Rect {
                left: length(10.0),
                top: length(0.0),
                right: length(0.0),
                bottom: length(0.0),
            },
            Arc::new(move || {
                ev_inst
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(UpdatesEvent::InstallClicked);
            }),
        );
        let install_btn_label = scene
            .nodes
            .get(install_btn)
            .and_then(|n| n.children.first().copied())
            .unwrap_or(install_btn);

        let ctrl = Self {
            root,
            flow: UpdateFlow::new(initial_available),
            auto_check_box,
            status_node,
            check_btn,
            check_btn_label,
            install_btn,
            install_btn_label,
            events,
        };
        ctrl.refresh_ui(scene, theme, settings);
        ctrl
    }

    pub fn refresh_ui(&self, scene: &mut Scene, theme: &HubTheme, settings: &AppSettings) {
        set_checkbox_visual(
            scene,
            self.auto_check_box,
            theme,
            settings.check_for_updates_automatically,
        );

        let unavailable = if Self::installs_itself() {
            UpdateInstaller::unavailable_reason()
        } else {
            None
        };

        let mut status = self
            .status_message
            .clone()
            .unwrap_or_else(|| {
                "Check for updates when you want to see if a new version is available.".to_string()
            });
        if let Some(reason) = unavailable
            && self.available_update.is_some()
        {
            status.push('\n');
            status.push_str(reason);
        }
        scene.set_text(self.status_node, status);

        scene.set_text(
            self.check_btn_label,
            if self.checking {
                "Checking…"
            } else {
                "Check for updates"
            },
        );
        set_button_enabled(scene, self.check_btn, !self.checking && !self.installing);

        scene.set_visible(self.install_btn, self.available_update.is_some());
        let install_text = if self.installing {
            if self.update_percent > 0 {
                format!("Updating… {}%", self.update_percent)
            } else {
                "Updating…".to_string()
            }
        } else if let Some(ref rel) = self.available_update {
            if Self::installs_itself() {
                crate::l10n::L10n::format_str("Update to {0} and restart", &[&rel.version.to_string()])
            } else {
                crate::l10n::L10n::format_str("Get {0}", &[&rel.version.to_string()])
            }
        } else {
            "Update and restart".to_string()
        };
        scene.set_text(self.install_btn_label, install_text);
        set_button_enabled(
            scene,
            self.install_btn,
            !self.checking && !self.installing && unavailable.is_none(),
        );
    }

    /// Processes UI clicks and completed async outcomes. Returns `(settings_changed, new_available,
    /// installed)`; after `installed` Holm must close so the installer can replace it.
    #[allow(clippy::too_many_arguments)]
    pub fn drain_and_step(
        &mut self,
        scene: &mut Scene,
        theme: &HubTheme,
        settings: &mut AppSettings,
        platform: &PlatformServices,
        rt: Option<&tokio::runtime::Handle>,
        dispatcher: Arc<dyn UiDispatcher>,
        busy: bool,
        sharing: bool,
        task_visible: bool,
    ) -> (bool, Option<Option<UpdateRelease>>, bool) {
        let evs: Vec<UpdatesEvent> = {
            let mut g = self.events.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *g)
        };
        let news = self.flow.drain();
        if evs.is_empty() && !news.any {
            return (false, None, false);
        }

        let mut settings_changed = false;
        let mut available_update_changed = None;

        for ev in evs {
            match ev {
                UpdatesEvent::ToggleAutoCheck => {
                    settings.check_for_updates_automatically =
                        !settings.check_for_updates_automatically;
                    settings.save();
                    settings_changed = true;
                }
                UpdatesEvent::CheckClicked => {
                    self.spawn_check(rt, Arc::clone(&dispatcher));
                }
                UpdatesEvent::InstallClicked => {
                    if let Some(rel) =
                        self.try_begin_install(busy, sharing, task_visible, platform)
                    {
                        self.spawn_install(rel, rt, Arc::clone(&dispatcher));
                    }
                }
            }
        }

        if news.checked {
            available_update_changed = Some(self.available_update.clone());
        }

        self.refresh_ui(scene, theme, settings);
        (settings_changed, available_update_changed, news.installed)
    }
}
