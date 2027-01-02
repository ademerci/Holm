//! W.9 and K.11 of `platform-linux.md`: reduced motion and file dialogs through the desktop portal on the session bus.

use std::collections::HashMap;
use std::path::PathBuf;

use holm_platform::{EventSender, PlatformEvent};
use zbus::export::futures_core::Stream;
use zbus::{Connection, MessageStream, OwnedVariant, Variant, conn::Builder};

use crate::pure::files;

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const CHANGED_RULE: &str =
    "type='signal',interface='org.freedesktop.portal.Settings',member='SettingChanged'";
const RESPONSE_RULE: &str =
    "type='signal',interface='org.freedesktop.portal.Request',member='Response'";
const APPEARANCE: (&str, &str) = ("org.freedesktop.appearance", "reduced-motion");
const GNOME: (&str, &str) = ("org.gnome.desktop.interface", "enable-animations");

async fn connect(addr: Option<&str>) -> zbus::Result<Connection> {
    match addr {
        Some(a) => Builder::address(a).build().await,
        None => Builder::session().build().await,
    }
}

fn plain<'a>(mut v: &'a Variant<'a>) -> &'a Variant<'a> {
    while let Variant::Variant(b) = v {
        v = b;
    }
    v
}

/// W.9: what the two settings say. `reduced-motion` 1, or else `enable-animations` false, is reduced motion.
#[derive(Default)]
struct Motion {
    appearance: Option<u32>,
    animations: Option<bool>,
}

impl Motion {
    fn take(&mut self, ns: &str, key: &str, v: &Variant<'_>) {
        match ((ns, key), plain(v)) {
            (APPEARANCE, Variant::U32(n)) => self.appearance = Some(*n),
            (GNOME, Variant::Bool(b)) => self.animations = Some(*b),
            _ => {}
        }
    }
    fn reduced(&self) -> bool {
        self.appearance == Some(1) || (self.appearance.is_none() && self.animations == Some(false))
    }
}

async fn read_one(c: &Connection, (ns, key): (&str, &str)) -> Option<OwnedVariant> {
    let r = c
        .call_method(Some(DEST), PATH, Some(SETTINGS), "ReadOne", &(ns, key))
        .await
        .ok()?;
    r.body().deserialize::<OwnedVariant>().ok()
}

/// W.9: runs on its own thread from the first `Want(Front, true)`: sends `ReducedMotion(true)` when a setting says so,
/// then each change of the answer. Without the portal or both keys nothing is sent.
// shortcut: a lost bus ends the watch (no retry by part E); it comes back with the next run.
pub fn reduced_motion(addr: Option<String>, send: EventSender) {
    zbus::block_on(async {
        let Ok(c) = connect(addr.as_deref()).await else {
            return;
        };
        // Subscribed first, so no change between the reads and the watch is lost.
        let Ok(mut changes) = MessageStream::for_match_rule(CHANGED_RULE, &c, None).await else {
            return;
        };
        let mut m = Motion::default();
        for k in [APPEARANCE, GNOME] {
            if let Some(v) = read_one(&c, k).await {
                m.take(k.0, k.1, &v);
            }
        }
        let mut last = m.reduced();
        if last {
            send(PlatformEvent::ReducedMotion(true));
        }
        while let Some(msg) =
            std::future::poll_fn(|cx| std::pin::Pin::new(&mut changes).poll_next(cx)).await
        {
            let Ok(msg) = msg else { continue };
            let Ok((ns, key, v)) = msg.body().deserialize::<(String, String, OwnedVariant)>()
            else {
                continue;
            };
            m.take(&ns, &key, &v);
            if m.reduced() != last {
                last = m.reduced();
                send(PlatformEvent::ReducedMotion(last));
            }
        }
    });
}

/// K.11: which dialog.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Files,
    Program,
    Design,
    Code,
}

/// Title, several files, filter (name, patterns), start folder.
type Dialog = (
    &'static str,
    bool,
    Option<(&'static str, &'static [&'static str])>,
    Option<&'static str>,
);

impl Pick {
    /// Title, several files, filter name and patterns, start folder (K.11, titles as 2.10.1).
    // shortcut: English titles; the program's translated title and filter name come when the effect carries them.
    fn options(self) -> Dialog {
        match self {
            Pick::Files => ("Choose files to send", true, None, None),
            Pick::Program => (
                "Choose the app the AI button opens",
                false,
                Some(("Apps", &["*.desktop", "*.AppImage", "*"])),
                Some("/usr/share/applications"),
            ),
            Pick::Design => (
                "Import a Holm design",
                false,
                Some(("Holm design", &["*.json"])),
                None,
            ),
            Pick::Code => (
                "Import authenticator backup (JSON or otpauth:// text)",
                false,
                Some((
                    "Authenticator exports",
                    &["*.json", "*.txt", "*.uri", "*.2fas"],
                )),
                None,
            ),
        }
    }
}

/// K.11: `FileChooser.OpenFile` and its `Response`; only `file://` answers without host count. Cancel, an error or no
/// portal: no paths.
pub fn pick(addr: Option<&str>, which: Pick, parent: &str, token: &str) -> Vec<PathBuf> {
    zbus::block_on(async {
        let Ok(c) = connect(addr).await else {
            return Vec::new();
        };
        let Ok(mut responses) = MessageStream::for_match_rule(RESPONSE_RULE, &c, None).await else {
            return Vec::new();
        };
        let (title, multiple, filter, folder) = which.options();
        let mut o: HashMap<&str, Variant<'_>> = HashMap::new();
        o.insert("handle_token", Variant::from(token));
        o.insert("multiple", Variant::from(multiple));
        if let Some((name, globs)) = filter {
            let f: Vec<(String, Vec<(u32, String)>)> = vec![(
                name.into(),
                globs.iter().map(|g| (0u32, g.to_string())).collect(),
            )];
            o.insert("filters", Variant::from(f));
        }
        if let Some(d) = folder {
            let mut b = d.as_bytes().to_vec();
            b.push(0);
            o.insert("current_folder", Variant::from(b));
        }
        let Ok(r) = c
            .call_method(
                Some(DEST),
                PATH,
                Some("org.freedesktop.portal.FileChooser"),
                "OpenFile",
                &(parent, title, o),
            )
            .await
        else {
            return Vec::new();
        };
        let Ok(handle) = r.body().deserialize::<zbus::OwnedObjectPath>() else {
            return Vec::new();
        };
        // The dialog waits for the user: no deadline.
        while let Some(msg) =
            std::future::poll_fn(|cx| std::pin::Pin::new(&mut responses).poll_next(cx)).await
        {
            let Ok(msg) = msg else { continue };
            if msg.header().path().map(|p| p.as_str()) != Some(handle.as_str()) {
                continue;
            }
            let Ok((code, results)) = msg
                .body()
                .deserialize::<(u32, HashMap<String, OwnedVariant>)>()
            else {
                return Vec::new();
            };
            if code != 0 {
                return Vec::new();
            }
            let Some(Variant::Array(a)) = results.get("uris").map(|v| plain(v)) else {
                return Vec::new();
            };
            let list: String = a
                .inner()
                .iter()
                .filter_map(|u| match plain(u) {
                    Variant::Str(s) => Some(format!("{}\n", s.as_str())),
                    _ => None,
                })
                .collect();
            return files::uri_paths(list.as_bytes());
        }
        Vec::new()
    })
}

/// K.11: the answer event of one dialog.
pub fn answer(op: holm_base::msg::OpId, which: Pick, paths: Vec<PathBuf>) -> PlatformEvent {
    if which == Pick::Files {
        return PlatformEvent::Picked(op, paths);
    }
    let first = paths.into_iter().next();
    match which {
        Pick::Files => unreachable!(),
        Pick::Program => PlatformEvent::ProgramPicked(op, first),
        Pick::Design | Pick::Code => PlatformEvent::FilePicked { op, path: first },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use zbus::message::Message;

    /// A fake portal on a private bus (no real desktop is touched): settings, one `SettingChanged`, one dialog answer.
    fn fake_portal(
        addr: &str,
        reduced: u32,
        uris: Vec<String>,
        code: u32,
    ) -> std::thread::JoinHandle<()> {
        let addr = addr.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        let h = std::thread::spawn(move || {
            zbus::block_on(async move {
                let c = connect(Some(&addr)).await.unwrap();
                c.request_name(DEST).await.unwrap();
                let mut calls = MessageStream::from(&c);
                tx.send(()).unwrap();
                while let Some(Ok(m)) =
                    std::future::poll_fn(|cx| std::pin::Pin::new(&mut calls).poll_next(cx)).await
                {
                    let h = m.header();
                    if h.message_type() != zbus::message::Type::MethodCall {
                        continue;
                    }
                    match h.member().map(|m| m.as_str()) {
                        Some("ReadOne") => {
                            let (ns, key): (String, String) = m.body().deserialize().unwrap();
                            let r = if (ns.as_str(), key.as_str()) == APPEARANCE {
                                Message::method_return(&h)
                                    .build(&Variant::from(reduced))
                                    .unwrap()
                            } else {
                                Message::error(&h, "org.freedesktop.portal.Error.NotFound")
                                    .build(&("no such key",))
                                    .unwrap()
                            };
                            c.send(&r).await.unwrap();
                            // Then the setting flips once.
                            if (ns.as_str(), key.as_str()) == GNOME {
                                c.emit_signal(
                                    None::<&str>,
                                    PATH,
                                    SETTINGS,
                                    "SettingChanged",
                                    &(
                                        APPEARANCE.0,
                                        APPEARANCE.1,
                                        Variant::from(1 - reduced.min(1)),
                                    ),
                                )
                                .await
                                .unwrap();
                            }
                        }
                        Some("OpenFile") => {
                            let (parent, title, o): (
                                String,
                                String,
                                HashMap<String, OwnedVariant>,
                            ) = m.body().deserialize().unwrap();
                            assert_eq!(parent, "x11:2a");
                            assert_eq!(title, "Import a Holm design");
                            let Variant::Str(token) = plain(&o["handle_token"]) else {
                                panic!()
                            };
                            assert!(o.contains_key("filters"));
                            let sender = h.sender().unwrap().as_str()[1..].replace('.', "_");
                            let path = format!("{PATH}/request/{sender}/{}", token.as_str());
                            let p = zbus::ObjectPath::try_from(path.as_str()).unwrap();
                            c.send(&Message::method_return(&h).build(&p).unwrap())
                                .await
                                .unwrap();
                            let mut r: HashMap<&str, Variant<'_>> = HashMap::new();
                            r.insert("uris", Variant::from(uris.clone()));
                            c.emit_signal(
                                None::<&str>,
                                p,
                                "org.freedesktop.portal.Request",
                                "Response",
                                &(code, r),
                            )
                            .await
                            .unwrap();
                        }
                        _ => {}
                    }
                }
            })
        });
        rx.recv().unwrap();
        h
    }

    fn got() -> (EventSender, Arc<Mutex<Vec<PlatformEvent>>>) {
        let g = Arc::new(Mutex::new(Vec::new()));
        let g2 = g.clone();
        (Arc::new(move |e| g2.lock().unwrap().push(e)), g)
    }

    #[test]
    fn w9_reduced_motion_from_the_portal_and_its_change() {
        let dir = std::env::temp_dir().join(format!("holm-g1-motion-{}", std::process::id()));
        let (mut daemon, addr) = crate::bus::private_bus(&dir);
        let _portal = fake_portal(&addr, 1, Vec::new(), 0);
        let (send, g) = got();
        let a = addr.clone();
        std::thread::spawn(move || reduced_motion(Some(a), send));
        let want = [
            PlatformEvent::ReducedMotion(true),
            PlatformEvent::ReducedMotion(false),
        ];
        for _ in 0..100 {
            if g.lock().unwrap().len() >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(*g.lock().unwrap(), want);
        let _ = daemon.kill();
        let _ = daemon.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn w9_no_portal_sends_nothing() {
        let dir = std::env::temp_dir().join(format!("holm-g1-noportal-{}", std::process::id()));
        let (mut daemon, addr) = crate::bus::private_bus(&dir);
        let (send, g) = got();
        let a = addr.clone();
        std::thread::spawn(move || reduced_motion(Some(a), send));
        std::thread::sleep(Duration::from_millis(700));
        assert!(g.lock().unwrap().is_empty());
        let _ = daemon.kill();
        let _ = daemon.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn motion_rule() {
        let mut m = Motion::default();
        assert!(!m.reduced());
        m.take(GNOME.0, GNOME.1, &Variant::from(false));
        assert!(m.reduced());
        m.take(APPEARANCE.0, APPEARANCE.1, &Variant::from(0u32));
        assert!(!m.reduced(), "the appearance key comes first");
        m.take(
            APPEARANCE.0,
            APPEARANCE.1,
            &Variant::Variant(Box::new(Variant::from(1u32))),
        );
        assert!(m.reduced());
    }

    #[test]
    fn k11_file_dialog_answer_cancel_and_no_portal() {
        let dir = std::env::temp_dir().join(format!("holm-g1-pick-{}", std::process::id()));
        let (mut daemon, addr) = crate::bus::private_bus(&dir);
        let uris = vec![
            "file:///home/u/My%20Design.json".to_string(),
            "file://host/x.json".to_string(),
        ];
        let portal = fake_portal(&addr, 0, uris, 0);
        assert_eq!(
            pick(Some(&addr), Pick::Design, "x11:2a", "holm1"),
            [PathBuf::from("/home/u/My Design.json")]
        );
        drop(portal);
        let _ = daemon.kill();
        let _ = daemon.wait();

        let (mut daemon, addr) = crate::bus::private_bus(&dir);
        let _portal = fake_portal(&addr, 0, vec!["file:///a.json".into()], 1);
        assert!(
            pick(Some(&addr), Pick::Design, "x11:2a", "holm2").is_empty(),
            "cancel"
        );
        let _ = daemon.kill();
        let _ = daemon.wait();

        let (mut daemon, addr) = crate::bus::private_bus(&dir);
        assert!(
            pick(Some(&addr), Pick::Files, "", "holm3").is_empty(),
            "no portal"
        );
        let _ = daemon.kill();
        let _ = daemon.wait();
        let _ = std::fs::remove_dir_all(&dir);

        let op = holm_base::msg::OpId(4);
        assert_eq!(
            answer(
                op,
                Pick::Program,
                vec![PathBuf::from("/a"), PathBuf::from("/b")]
            ),
            PlatformEvent::ProgramPicked(op, Some(PathBuf::from("/a")))
        );
        assert_eq!(
            answer(op, Pick::Code, vec![]),
            PlatformEvent::FilePicked { op, path: None }
        );
    }
}
