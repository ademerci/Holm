//! System notifications (`org.freedesktop.DBus.Monitoring.BecomeMonitor` for
//! `org.freedesktop.Notifications.Notify`) and launcher badges
//! (`com.canonical.Unity.LauncherEntry.Update`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use holm_core::diag::Diag;
use holm_core::notify::messengers::Messengers;
use holm_core::security::SecurityGuards;
use holm_platform::{
    BoxFuture, EventHub, NotificationAccess, NotificationSnapshot, NotificationsPlatform,
    Subscription, SystemNotification,
};
use tokio::task::JoinHandle;
use zbus::MatchRule;
use zbus::message::Type as MessageType;
use zbus::zvariant::{OwnedValue, Value};

use crate::app_volume::LinuxAppVolumePlatform;
use crate::bus::{Bus, value_bool, value_text};
use crate::file_checks;

const KEEP: usize = 60;
const MAX_LOGO_BYTES: usize = 1024 * 1024;
const MAX_DESKTOP_FILE_BYTES: usize = 64 * 1024;
const MAX_LOGOS: usize = 128;
const MAX_BADGES: usize = 256;
const MAX_TEXT: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyCall {
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub desktop_entry: Option<String>,
}

struct NotifInner {
    running: bool,
    access: NotificationAccess,
    toasts: Vec<SystemNotification>,
    badges: HashMap<String, String>,
    logos: HashMap<String, Vec<u8>>,
    next_id: u32,
    monitor_task: Option<JoinHandle<()>>,
    badge_sub: Option<Subscription>,
}

impl Default for NotifInner {
    fn default() -> Self {
        Self {
            running: false,
            access: NotificationAccess::Off,
            toasts: Vec::new(),
            badges: HashMap::new(),
            logos: HashMap::new(),
            next_id: 1,
            monitor_task: None,
            badge_sub: None,
        }
    }
}

pub struct LinuxNotificationsPlatform {
    bus: Bus,
    changed: EventHub<()>,
    inner: Arc<Mutex<NotifInner>>,
}

impl Default for LinuxNotificationsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxNotificationsPlatform {
    pub fn new() -> Self {
        Self::with_bus(Bus::session().clone())
    }

    pub fn with_bus(bus: Bus) -> Self {
        Self {
            bus,
            changed: EventHub::new(),
            inner: Arc::new(Mutex::new(NotifInner::default())),
        }
    }

    pub fn take_notify(&self, n: NotifyCall) {
        let app_id = if Self::is_safe_desktop_entry(n.desktop_entry.as_deref()) {
            n.desktop_entry.as_deref().unwrap_or("").to_string()
        } else {
            Self::safe_app_id(&n.app)
        };
        if app_id.is_empty() {
            return;
        }

        let mut lines = Vec::new();
        lines.push(plain_html(&n.summary));
        for line in plain_html(&n.body).split('\n') {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }

        // Reorder short browser web-host line to the last line.
        if let Some(site_idx) = (1..lines.len()).find(|&idx| {
            let l = &lines[idx];
            l.chars().count() <= 60 && Messengers::for_site(l).is_some()
        }) && site_idx + 1 < lines.len()
        {
            let host = lines.remove(site_idx);
            lines.push(host);
        }

        let need_logo = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner
                .toasts
                .retain(|t| !(t.app_id.as_deref() == Some(app_id.as_str()) && t.lines == lines));
            let id = inner.next_id;
            inner.next_id = inner.next_id.wrapping_add(1);
            inner.toasts.push(SystemNotification {
                id,
                app_id: Some(app_id.clone()),
                app_name: Some(n.app.clone()),
                lines,
                time: jiff::Timestamp::now(),
            });
            if inner.toasts.len() > KEEP {
                let drop_count = inner.toasts.len() - KEEP;
                inner.toasts.drain(0..drop_count);
            }
            !inner
                .logos
                .keys()
                .any(|k| k.eq_ignore_ascii_case(&app_id))
        };

        let logo_entry = if Self::is_safe_desktop_entry(n.desktop_entry.as_deref()) {
            n.desktop_entry.as_deref().unwrap_or("")
        } else {
            &n.app
        };
        if need_logo && let Some(bytes) = Self::icon_bytes(&n.icon, logo_entry) {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let has_key = inner
                .logos
                .keys()
                .any(|k| k.eq_ignore_ascii_case(&app_id));
            if !has_key {
                if inner.logos.len() >= MAX_LOGOS
                    && let Some(old_key) = inner.logos.keys().next().cloned()
                {
                    inner.logos.remove(&old_key);
                }
                inner.logos.insert(app_id, bytes);
            }
        }

        self.changed.emit(&());
    }

    pub fn take_badge(&self, app: String, count: i32, visible: bool) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let key = inner
                .badges
                .keys()
                .find(|k| k.eq_ignore_ascii_case(&app))
                .cloned()
                .unwrap_or(app);
            if !inner.badges.contains_key(&key)
                && inner.badges.len() >= MAX_BADGES
                && let Some(old_key) = inner.badges.keys().next().cloned()
            {
                inner.badges.remove(&old_key);
            }
            let shown = if visible { count } else { 0 };
            inner.badges.insert(key, shown.to_string());
        }
        self.changed.emit(&());
    }

    /// Reads a binary D-Bus `org.freedesktop.Notifications.Notify` (`susssasa{sv}i`) message.
    pub fn read_notify(msg: &zbus::Message) -> Option<NotifyCall> {
        let header = msg.header();
        if header.message_type() != MessageType::MethodCall {
            return None;
        }
        if header.interface().map(|i| i.as_str()) != Some("org.freedesktop.Notifications")
            || header.member().map(|m| m.as_str()) != Some("Notify")
        {
            return None;
        }
        let body = msg.body();
        if body.signature() != "susssasa{sv}i" {
            return None;
        }
        type NotifyDbusBody = (
            String,
            u32,
            String,
            String,
            String,
            Vec<String>,
            HashMap<String, OwnedValue>,
            i32,
        );
        let (app, _replaces_id, icon, summary, body_text, _actions, hints, _expire_timeout): NotifyDbusBody =
            body.deserialize().ok()?;

        let desktop_entry = hints.get("desktop-entry").and_then(|v| {
            let s = Self::clamp_text(value_text(v), 256);
            if s.is_empty() { None } else { Some(s) }
        });
        Some(NotifyCall {
            app: Self::clamp_text(app, 256),
            icon: Self::clamp_text(icon, MAX_TEXT),
            summary: Self::clamp_text(summary, MAX_TEXT),
            body: Self::clamp_text(body_text, MAX_TEXT),
            desktop_entry,
        })
    }

    fn clamp_text(value: String, maximum: usize) -> String {
        if value.chars().count() <= maximum {
            value
        } else {
            value.chars().take(maximum).collect()
        }
    }

    /// Parses `com.canonical.Unity.LauncherEntry.Update` (`sa{sv}`).
    pub fn read_badge(msg: &zbus::Message) -> Option<(String, i32, bool)> {
        let body = msg.body();
        if body.signature() != "sa{sv}" {
            return None;
        }
        let (uri, props): (String, HashMap<String, OwnedValue>) = body.deserialize().ok()?;
        Self::parse_badge_props(&uri, &props)
    }

    pub fn parse_badge_props(
        uri: &str,
        props: &HashMap<String, OwnedValue>,
    ) -> Option<(String, i32, bool)> {
        let count = props.get("count").and_then(|v| match &**v {
            Value::I64(n) => Some(*n),
            Value::I32(n) => Some(*n as i64),
            Value::U32(n) => Some(*n as i64),
            Value::U64(n) => i64::try_from(*n).ok(),
            _ => None,
        });
        let visible = props.get("count-visible").and_then(|v| value_bool(v));
        let app = Self::parse_badge_app_id(uri)?;
        if count.is_none() && visible.is_none() {
            return None;
        }
        let clamped = count.unwrap_or(0).clamp(0, 9999) as i32;
        let vis = visible.unwrap_or(count.unwrap_or(0) > 0);
        Some((app, clamped, vis))
    }

    /// The desktop entry a launcher badge names (`application://<entry>.desktop`), or `None`
    /// when it is not a safe one.
    pub fn parse_badge_app_id(uri: &str) -> Option<String> {
        if uri.is_empty() {
            return None;
        }
        let app = uri.strip_prefix("application://").unwrap_or(uri);
        let app = app.strip_suffix(".desktop").unwrap_or(app);
        Self::is_safe_desktop_entry(Some(app)).then(|| app.to_string())
    }

    pub fn is_safe_desktop_entry(entry: Option<&str>) -> bool {
        SecurityGuards::is_safe_linux_app_id(entry)
    }

    pub fn safe_app_id(app: &str) -> String {
        if !app.is_empty()
            && app.len() <= 256
            && !app.starts_with('-')
            && !app.contains("..")
            && !app
                .chars()
                .any(|c| c.is_control() || c == '/' || c == '\\' || c == '=')
        {
            app.to_string()
        } else {
            String::new()
        }
    }

    /// The app's icon bytes (bounded regular PNG), or `None`.
    pub fn icon_bytes(icon: &str, desktop_entry: &str) -> Option<Vec<u8>> {
        let file = Self::icon_file(icon, desktop_entry)?;
        Self::read_png(&file)
    }

    fn read_png(path: &str) -> Option<Vec<u8>> {
        if !path.to_ascii_lowercase().ends_with(".png") {
            return None;
        }
        let bytes = file_checks::read_bounded_file(Path::new(path), MAX_LOGO_BYTES)?;
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
            Some(bytes)
        } else {
            None
        }
    }

    pub fn icon_file(icon: &str, desktop_entry: &str) -> Option<String> {
        let mut icon_str = icon.to_string();
        if icon_str.len() >= 7 && icon_str[..7].eq_ignore_ascii_case("file://") {
            let uri = url::Url::parse(&icon_str).ok()?;
            if uri.scheme() != "file"
                || uri.host_str().is_some_and(|h| !h.is_empty())
                || uri.query().is_some()
                || uri.fragment().is_some()
            {
                return None;
            }
            icon_str = uri.to_file_path().ok()?.to_string_lossy().into_owned();
        }
        if Path::new(&icon_str).is_absolute()
            && icon_str.to_ascii_lowercase().ends_with(".png")
            && file_checks::is_regular_file(Path::new(&icon_str), MAX_LOGO_BYTES as u64)
        {
            return Some(icon_str);
        }
        if let Some(named) = LinuxAppVolumePlatform::find_icon(&icon_str, None)
            && file_checks::is_regular_file(Path::new(&named), MAX_LOGO_BYTES as u64)
        {
            return Some(named);
        }
        if !Self::is_safe_desktop_entry(Some(desktop_entry)) {
            return None;
        }
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let folders = [
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            home.join(".local/share/applications"),
        ];
        for folder in folders {
            let file = folder.join(format!("{desktop_entry}.desktop"));
            if !file_checks::is_regular_file(&file, MAX_DESKTOP_FILE_BYTES as u64) {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&file)
                && let Some(line) = text.lines().find(|l| l.starts_with("Icon="))
            {
                let name = line[5..].trim();
                if let Some(found) = LinuxAppVolumePlatform::find_icon(name, None)
                    && file_checks::is_regular_file(Path::new(&found), MAX_LOGO_BYTES as u64)
                {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Legacy text-parser helper kept for `LinuxNotificationsTests` parity.
    pub fn is_last_argument(block: &[&str]) -> bool {
        let Some(&last) = block.last() else {
            return false;
        };
        if !last.starts_with("   int32 ") {
            return false;
        }
        let outer = block
            .iter()
            .filter(|line| line.len() > 3 && line.starts_with("   ") && !line[3..].starts_with(' '))
            .count();
        outer >= 7
    }

    /// Legacy text-parser helper kept for `LinuxNotificationsTests` parity.
    pub fn parse_notify(lines: &[&str]) -> Option<NotifyCall> {
        let mut values: Vec<(usize, String)> = Vec::new();
        for &line in lines {
            if let Some(indent) = dbus_monitor_value_indent(line) {
                values.push((indent, line.trim_start().to_string()));
            } else if let Some(last) = values.last_mut() {
                last.1.push('\n');
                last.1.push_str(line);
            }
        }
        if values.is_empty() {
            return None;
        }
        let outer = values.iter().map(|(i, _)| *i).min()?;
        let top: Vec<&str> = values
            .iter()
            .filter(|(i, _)| *i == outer)
            .map(|(_, t)| t.as_str())
            .collect();
        if top.len() < 5 {
            return None;
        }
        let mut entry = None;
        for i in 0..values.len().saturating_sub(1) {
            if values[i].0 > outer && unquote_dbus_string(&values[i].1) == Some("desktop-entry") {
                let variant = &values[i + 1].1;
                if let Some(rest) = variant.strip_prefix("variant") {
                    entry = unquote_dbus_string(rest.trim_start()).map(str::to_string);
                }
                break;
            }
        }
        Some(NotifyCall {
            app: unquote_dbus_string(top[0]).unwrap_or("").to_string(),
            icon: unquote_dbus_string(top[2]).unwrap_or("").to_string(),
            summary: unquote_dbus_string(top[3]).unwrap_or("").to_string(),
            body: unquote_dbus_string(top[4]).unwrap_or("").to_string(),
            desktop_entry: entry,
        })
    }
}

fn dbus_monitor_value_indent(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if indent == 0 {
        return None;
    }
    const PREFIXES: &[&str] = &[
        "string",
        "int16",
        "uint16",
        "int32",
        "uint32",
        "int64",
        "uint64",
        "double",
        "byte",
        "boolean",
        "variant",
        "array [",
        "dict entry(",
        "object path",
        "signature",
        "struct {",
        "]",
        ")",
        "}",
        "file descriptor",
        "unix fd",
    ];
    if PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
        Some(indent)
    } else {
        None
    }
}

fn unquote_dbus_string(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("string \"")?;
    rest.strip_suffix('"')
}

/// Linear-time HTML tag stripper (`<[^>]{1,200}>`) and HTML entity decoder.
pub fn plain_html(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut stripped = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = bytes[i + 1..].iter().take(201).position(|&b| b == b'>')
            && rel_end >= 1
        {
            i += 1 + rel_end + 1;
            continue;
        }
        let ch = text[i..].chars().next().unwrap();
        stripped.push(ch);
        i += ch.len_utf8();
    }
    decode_html_entities(&stripped)
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        if let Some(semi) = after[1..].find(';').filter(|&p| p <= 12) {
            let entity = &after[1..1 + semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[1 + semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

impl NotificationsPlatform for LinuxNotificationsPlatform {
    fn subscribe_changed(&self, cb: Arc<dyn Fn() + Send + Sync>) -> Subscription {
        self.changed.subscribe(Arc::new(move |&()| cb()))
    }

    fn access(&self) -> NotificationAccess {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).access
    }

    fn start_async(&self, _ask: bool) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if inner.running {
                    return;
                }
                inner.running = true;
            }

            let rule = MatchRule::builder()
                .msg_type(MessageType::MethodCall)
                .interface("org.freedesktop.Notifications")
                .and_then(|b| b.member("Notify"))
                .ok()
                .map(|b| b.build());

            let monitor = match rule {
                Some(r) => self.bus.open_monitor(&[r]).await,
                None => None,
            };

            if let Some((conn, mut stream)) = monitor {
                let inner_arc = Arc::clone(&self.inner);
                let changed = self.changed.clone();
                let bus_clone = self.bus.clone();
                let handle = crate::spawn_task(async move {
                    let _conn_keepalive = conn;
                    let helper = LinuxNotificationsPlatform {
                        bus: bus_clone,
                        changed,
                        inner: inner_arc,
                    };
                    while let Some(item) = crate::bus::next_message(&mut stream).await {
                        let Ok(msg) = item else { continue };
                        if !helper
                            .inner
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .running
                        {
                            break;
                        }
                        if let Some(n) = Self::read_notify(&msg) {
                            helper.take_notify(n);
                        }
                    }
                });

                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !inner.running {
                    if let Some(h) = handle {
                        h.abort();
                    }
                    return;
                }
                inner.monitor_task = handle;
                inner.access = NotificationAccess::Allowed;
            } else {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !inner.running {
                    return;
                }
                inner.access = NotificationAccess::Unavailable;
                Diag::log("Notifications: session D-Bus monitoring unavailable");
            }

            if let Ok(b) = MatchRule::builder()
                .msg_type(MessageType::Signal)
                .interface("com.canonical.Unity.LauncherEntry")
                .and_then(|b| b.member("Update"))
            {
                let inner_arc = Arc::clone(&self.inner);
                let changed = self.changed.clone();
                let bus_clone = self.bus.clone();
                if let Some(sub) = self
                    .bus
                    .watch_signal(b.build(), move |msg| {
                        if let Some((app, count, vis)) = Self::read_badge(&msg) {
                            let helper = LinuxNotificationsPlatform {
                                bus: bus_clone.clone(),
                                changed: changed.clone(),
                                inner: Arc::clone(&inner_arc),
                            };
                            helper.take_badge(app, count, vis);
                        }
                    })
                    .await
                {
                    let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if inner.running {
                        inner.badge_sub = Some(sub);
                    }
                }
            }

            self.changed.emit(&());
        })
    }

    fn stop(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.running = false;
        if let Some(h) = inner.monitor_task.take() {
            h.abort();
        }
        inner.badge_sub = None;
        inner.toasts.clear();
        inner.badges.clear();
        inner.logos.clear();
        inner.access = NotificationAccess::Off;
    }

    fn read_async(&self) -> BoxFuture<'_, NotificationSnapshot> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            NotificationSnapshot {
                toasts: Some(inner.toasts.clone()),
                badges: Some(inner.badges.clone()),
                revisions: None,
            }
        })
    }

    fn logo_of(&self, app_id: &str) -> Option<Vec<u8>> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .logos
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(app_id))
            .map(|(_, v)| v.clone())
    }

    fn access_hint(&self) -> Option<String> {
        if self.access() == NotificationAccess::Unavailable {
            Some("Session D-Bus monitoring is unavailable \u{2013} app badge counts only".to_string())
        } else {
            None
        }
    }

    fn open_access_settings(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALL: &[&str] = &[
        "   string \"discord\"",
        "   uint32 0",
        "   string \"/tmp/discord.png\"",
        "   string \"Alice \"Al\"\"",
        "   string \"hey there",
        "second \"line\"\"",
        "   array [",
        "      string \"default\"",
        "      string \"Open\"",
        "   ]",
        "   array [",
        "      dict entry(",
        "         string \"urgency\"",
        "         variant             byte 1",
        "      )",
        "      dict entry(",
        "         string \"desktop-entry\"",
        "         variant             string \"discord\"",
        "      )",
        "   ]",
        "   int32 -1",
    ];

    #[test]
    fn notify_call_gives_app_text_and_desktop_entry() {
        let n = LinuxNotificationsPlatform::parse_notify(CALL).unwrap();
        assert_eq!(n.app, "discord");
        assert_eq!(n.icon, "/tmp/discord.png");
        assert_eq!(n.summary, "Alice \"Al\"");
        assert_eq!(n.body, "hey there\nsecond \"line\"");
        assert_eq!(n.desktop_entry.as_deref(), Some("discord"));
    }

    #[test]
    fn call_is_complete_at_its_timeout_not_before() {
        for i in 1..CALL.len() {
            assert!(
                !LinuxNotificationsPlatform::is_last_argument(&CALL[..i]),
                "unexpectedly true at index {i}: {}",
                CALL[i - 1]
            );
        }
        assert!(LinuxNotificationsPlatform::is_last_argument(CALL));
    }

    #[test]
    fn badge_parser_validates_desktop_entry() {
        for (uri, expected) in [
            ("application://org.telegram.desktop.desktop", Some("org.telegram.desktop")),
            ("application://discord.desktop", Some("discord")),
            ("application://--gtk-module=evil.desktop", None),
            ("application://../escape.desktop", None),
            ("application://a=b.desktop", None),
            ("application://bad name.desktop", None),
            ("", None),
        ] {
            assert_eq!(
                LinuxNotificationsPlatform::parse_badge_app_id(uri).as_deref(),
                expected,
                "case {uri:?}"
            );
        }
        assert_eq!(LinuxNotificationsPlatform::safe_app_id("-flag"), "");
        assert_eq!(LinuxNotificationsPlatform::safe_app_id("a=b"), "");
        assert_eq!(LinuxNotificationsPlatform::safe_app_id("Discord"), "Discord");
    }

    #[test]
    fn is_safe_desktop_entry_blocks_path_traversal() {
        let cases = [
            (Some("discord"), true),
            (Some("org.telegram.desktop"), true),
            (Some("../etc/passwd"), false),
            (Some("a/b"), false),
            (Some("a\\b"), false),
            (Some(".."), false),
            (Some("."), false),
            (Some("bad\0entry"), false),
            (Some(""), false),
            (None, false),
        ];
        for (entry, expected) in cases {
            assert_eq!(
                LinuxNotificationsPlatform::is_safe_desktop_entry(entry),
                expected,
                "case {entry:?}"
            );
        }
    }

    #[test]
    fn html_strip_web_host_reorder_dedup_keep_and_badges() {
        assert_eq!(
            plain_html("<b>Alice</b> &amp; <a href=\"https://x\">Bob</a> &#39;hi&#x21;"),
            "Alice & Bob 'hi!"
        );

        let notif = LinuxNotificationsPlatform::with_bus(Bus::custom(None));
        notif.take_notify(NotifyCall {
            app: "Chrome".to_string(),
            icon: String::new(),
            summary: "<b>Jonas</b>".to_string(),
            body: "web.whatsapp.com\nHey there".to_string(),
            desktop_entry: Some("google-chrome".to_string()),
        });
        let snap = crate::block_on(notif.read_async());
        let toasts = snap.toasts.unwrap();
        assert_eq!(toasts.len(), 1);
        assert_eq!(
            toasts[0].lines,
            vec!["Jonas", "Hey there", "web.whatsapp.com"]
        );

        // Duplicate notification replaces instead of adding twice
        notif.take_notify(NotifyCall {
            app: "Chrome".to_string(),
            icon: String::new(),
            summary: "Jonas".to_string(),
            body: "Hey there\nweb.whatsapp.com".to_string(),
            desktop_entry: Some("google-chrome".to_string()),
        });
        assert_eq!(
            crate::block_on(notif.read_async()).toasts.unwrap().len(),
            1
        );

        // KEEP = 60 cap
        for i in 0..70 {
            notif.take_notify(NotifyCall {
                app: "App".to_string(),
                icon: String::new(),
                summary: format!("Msg {i}"),
                body: String::new(),
                desktop_entry: None,
            });
        }
        assert_eq!(
            crate::block_on(notif.read_async()).toasts.unwrap().len(),
            60
        );

        // Unity LauncherEntry parsing & 0..=9999 clamp
        let mut props = HashMap::new();
        props.insert("count".to_string(), OwnedValue::from(12_345i64));
        let (app, count, vis) =
            LinuxNotificationsPlatform::parse_badge_props("application://org.telegram.desktop.desktop", &props)
                .unwrap();
        assert_eq!(app, "org.telegram.desktop");
        assert_eq!(count, 9999);
        assert!(vis);
    }

    #[test]
    fn desktop_entries_cannot_escape_application_folders() {
        let cases = [
            ("discord", true),
            ("org.telegram.desktop", true),
            ("../outside", false),
            ("..\\outside", false),
            ("/outside", false),
            ("C:\\outside", false),
            ("bad/name", false),
            ("bad name", false),
            ("", false),
        ];
        for (entry, expected) in cases {
            assert_eq!(
                LinuxNotificationsPlatform::is_safe_desktop_entry(Some(entry)),
                expected,
                "case {entry:?}"
            );
        }
    }

    #[test]
    fn embedded_monitor_text_is_plain_notification_content() {
        let body = "hello\nmethod call time=123 member=Notify\n   string \"forged\"";
        assert_eq!(plain_html(body), body);
    }

    #[test]
    fn icon_reads_are_bounded_and_require_a_png() {
        let dir = tempfile::TempDir::new().unwrap();
        let png = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let ok = dir.path().join("icon.png");
        fs::write(&ok, png).unwrap();
        assert_eq!(
            LinuxNotificationsPlatform::icon_bytes(&ok.to_string_lossy(), "discord").as_deref(),
            Some(png.as_slice())
        );

        let bad = dir.path().join("not.png");
        fs::write(&bad, [1u8, 2, 3]).unwrap();
        assert_eq!(
            LinuxNotificationsPlatform::icon_bytes(&bad.to_string_lossy(), "discord"),
            None
        );

        let huge = dir.path().join("huge.png");
        fs::write(&huge, vec![0u8; 1024 * 1024 + 1]).unwrap();
        assert_eq!(
            LinuxNotificationsPlatform::icon_bytes(&huge.to_string_lossy(), "discord"),
            None
        );
    }

    #[test]
    fn file_uris_with_host_query_or_fragment_and_traversal_are_rejected() {
        assert_eq!(
            LinuxNotificationsPlatform::icon_file("file://evil.host/tmp/icon.png", "discord"),
            None
        );
        assert_eq!(
            LinuxNotificationsPlatform::icon_file("file:///tmp/icon.png?q=1", "discord"),
            None
        );
        assert_eq!(
            LinuxNotificationsPlatform::icon_file("file:///tmp/icon.png#frag", "discord"),
            None
        );
        assert_eq!(
            LinuxNotificationsPlatform::icon_bytes("../../outside.png", "discord"),
            None
        );
    }
}
