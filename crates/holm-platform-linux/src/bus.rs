//! B and N (LNX-002, LNX-023 to LNX-025): the session bus of the `Notifications` topic. One private monitoring connection
//! (N.1) and one plain connection for `LauncherEntry.Update` (N.4), driven by the state table of `pure::bus`.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Condvar, Mutex};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use holm_platform::{Cap, Capability, EventSender, Picture, PlatformEvent};
use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{Connection, MessageStream, conn::Builder};

use crate::pure::bus::{Backoff, Event, State, step};
use crate::pure::files;

pub const LIMITED: Capability =
    Capability::Limited("Session D-Bus monitoring is unavailable – app badge counts only");
const NO_BUS: Capability = Capability::Missing("no session bus");
const NOTIFY_RULE: &str =
    "type='method_call',interface='org.freedesktop.Notifications',member='Notify'";
const BADGE_RULE: &str =
    "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'";

/// Ends a worker from another thread: wakes its sleep and its bus future.
#[derive(Default)]
pub struct Stop {
    on: Mutex<(bool, Option<Waker>)>,
    cv: Condvar,
}

impl Stop {
    pub fn stop(&self) {
        let mut g = self.on.lock().unwrap_or_else(|e| e.into_inner());
        g.0 = true;
        if let Some(w) = g.1.take() {
            w.wake();
        }
        self.cv.notify_all();
    }
    fn stopped(&self) -> bool {
        self.on.lock().unwrap_or_else(|e| e.into_inner()).0
    }
    /// Sleeps `d`; true if stopped meanwhile.
    fn sleep(&self, d: Duration) -> bool {
        let g = self.on.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = self
            .cv
            .wait_timeout_while(g, d, |g| !g.0)
            .unwrap_or_else(|e| e.into_inner());
        g.0
    }
    /// Runs `f` until it ends or the worker is stopped (`None`).
    async fn until<T>(&self, f: impl Future<Output = T>) -> Option<T> {
        let mut f = pin!(f);
        std::future::poll_fn(|cx| {
            {
                let mut g = self.on.lock().unwrap_or_else(|e| e.into_inner());
                if g.0 {
                    return Poll::Ready(None);
                }
                g.1 = Some(cx.waker().clone());
            }
            f.as_mut().poll(cx).map(Some)
        })
        .await
    }
}

/// What N keeps per app while reading is on: the newest 128 `app_icon` fields (N.2) and 128 decoded logos (N.5).
#[derive(Default)]
pub struct Kept {
    pub icons: VecDeque<(String, String)>,
    pub logos: VecDeque<(String, Option<Picture>)>,
    pub access: Option<Capability>,
}

impl Kept {
    fn keep_icon(&mut self, app: &str, icon: &str) {
        self.icons.retain(|(a, _)| a != app);
        self.icons.push_back((app.to_string(), icon.to_string()));
        if self.icons.len() > 128 {
            self.icons.pop_front();
        }
        // A new icon field may name a new picture.
        self.logos.retain(|(a, _)| a != app);
    }
    pub fn icon(&self, app: &str) -> Option<String> {
        self.icons
            .iter()
            .find(|(a, _)| a == app)
            .map(|(_, i)| i.clone())
    }
    pub fn logo(&self, app: &str) -> Option<Option<Picture>> {
        self.logos
            .iter()
            .find(|(a, _)| a == app)
            .map(|(_, p)| p.clone())
    }
    pub fn keep_logo(&mut self, app: &str, p: Option<Picture>) {
        self.logos.retain(|(a, _)| a != app);
        self.logos.push_back((app.to_string(), p));
        if self.logos.len() > 128 {
            self.logos.pop_front();
        }
    }
}

pub type Shared = Arc<Mutex<Kept>>;

fn set_access(kept: &Shared, send: &EventSender, v: Capability) {
    kept.lock().unwrap_or_else(|e| e.into_inner()).access = Some(v);
    send(PlatformEvent::Capability(Cap::NotificationTexts, v));
}

async fn connect(addr: Option<&str>) -> zbus::Result<Connection> {
    match addr {
        Some(a) => Builder::address(a).build().await,
        None => Builder::session().build().await,
    }
}

type Notify = (
    String,
    u32,
    String,
    String,
    String,
    Vec<String>,
    HashMap<String, zbus::wire::OwnedVariant>,
    i32,
);

/// One monitored message as a toast (N.2); anything else is dropped.
fn toast(m: &zbus::Message, kept: &Shared, now_ticks: i64) -> Option<holm_platform::SystemToast> {
    let h = m.header();
    if h.message_type() != Type::MethodCall
        || h.interface().map(|i| i.as_str()) != Some("org.freedesktop.Notifications")
        || h.member().map(|i| i.as_str()) != Some("Notify")
    {
        return None;
    }
    let body = m.body();
    if body.signature().to_string() != "susssasa{sv}i" {
        return None;
    }
    let (app_name, replaces, app_icon, summary, text, _, hints, _): Notify =
        body.deserialize().ok()?;
    let entry = hints
        .get("desktop-entry")
        .and_then(|v| v.downcast_ref::<&str>().ok().map(String::from));
    let t = files::notify_toast(
        &app_name,
        replaces,
        &app_icon,
        &summary,
        &text,
        entry.as_deref(),
        now_ticks,
    )?;
    if !app_icon.is_empty() {
        kept.lock()
            .unwrap_or_else(|e| e.into_inner())
            .keep_icon(&t.app_id, &app_icon);
    }
    Some(t)
}

/// One `LauncherEntry.Update` as `Badge` (N.4).
fn badge(m: &zbus::Message, badges: &mut files::Badges) -> Option<(String, u32)> {
    if m.header().member().map(|i| i.as_str()) != Some("Update")
        || m.body().signature().to_string() != "sa{sv}"
    {
        return None;
    }
    let (uri, props): (String, HashMap<String, zbus::wire::OwnedVariant>) =
        m.body().deserialize().ok()?;
    let count = props.get("count").and_then(|v| {
        v.downcast_ref::<i64>()
            .ok()
            .or_else(|| v.downcast_ref::<i32>().ok().map(i64::from))
            .or_else(|| v.downcast_ref::<u32>().ok().map(i64::from))
    });
    let visible = props
        .get("count-visible")
        .and_then(|v| v.downcast_ref::<bool>().ok());
    badges.update(&uri, count, visible)
}

/// One open session: both connections, until one is lost. `Err` before `O` is a failed connect.
async fn session(
    addr: Option<&str>,
    send: &EventSender,
    kept: &Shared,
    ticks: &(dyn Fn() -> i64 + Send + Sync),
    opened: &mut bool,
) -> zbus::Result<()> {
    let plain = connect(addr).await?;
    let mut badges_in = MessageStream::for_match_rule(BADGE_RULE, &plain, None).await?;
    let monitor = connect(addr).await?;
    let mut notes_in = MessageStream::from(&monitor);
    let became = monitor
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Monitoring"),
            "BecomeMonitor",
            &(vec![NOTIFY_RULE], 0u32),
        )
        .await;
    *opened = true;
    let watching = became.is_ok();
    set_access(
        kept,
        send,
        if watching {
            Capability::Available
        } else {
            LIMITED
        },
    );
    let mut badges = files::Badges::default();
    std::future::poll_fn(|cx| {
        use std::pin::Pin;
        if watching {
            loop {
                match Pin::new(&mut notes_in).poll_next(cx) {
                    Poll::Ready(Some(Ok(m))) => {
                        if let Some(t) = toast(&m, kept, ticks()) {
                            send(PlatformEvent::Notification(t));
                        }
                    }
                    Poll::Ready(Some(Err(_))) => {}
                    Poll::Ready(None) => return Poll::Ready(()),
                    Poll::Pending => break,
                }
            }
        }
        loop {
            match Pin::new(&mut badges_in).poll_next(cx) {
                Poll::Ready(Some(Ok(m))) => {
                    if let Some((app, n)) = badge(&m, &mut badges) {
                        send(PlatformEvent::Badge(app, Some(n)));
                    }
                }
                Poll::Ready(Some(Err(_))) => {}
                Poll::Ready(None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    })
    .await;
    Ok(())
}

/// The worker of the `Notifications` topic: runs until `stop`. `addr` `None` is the session bus of the environment.
pub fn run(
    addr: Option<String>,
    send: EventSender,
    kept: Shared,
    stop: Arc<Stop>,
    ticks: Arc<dyn Fn() -> i64 + Send + Sync>,
) {
    let mut state = step(State::Closed, Event::Want).map_or(State::Closed, |(s, _)| s);
    let mut back = Backoff::default();
    while !stop.stopped() {
        let began = Instant::now();
        let mut opened = false;
        let r = zbus::block_on(stop.until(session(
            addr.as_deref(),
            &send,
            &kept,
            &*ticks,
            &mut opened,
        )));
        if r.is_none() {
            break;
        }
        let e = if opened { Event::Lost } else { Event::Failed };
        // Connect failed before `O`: as if it had been `Connecting`; then it is lost from `Open`.
        if opened {
            state = step(state, Event::Connected).map_or(state, |(s, _)| s);
        }
        state = step(state, e).map_or(state, |(s, _)| s);
        set_access(&kept, &send, NO_BUS);
        if stop.sleep(back.next(if opened {
            began.elapsed()
        } else {
            Duration::ZERO
        })) {
            break;
        }
        state = step(state, Event::Timer).map_or(state, |(s, _)| s);
    }
    let _ = step(state, Event::Ending);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use zbus::Message;
    use zbus::message::Flags;
    use zbus::wire::Variant;

    /// A private session bus of `dbus-daemon` (LNX-023: no real session bus is touched).
    fn private_bus(dir: &std::path::Path) -> (std::process::Child, String) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let mut c = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .arg(format!("--address=unix:path={}/bus", dir.display()))
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is needed for the private-bus test");
        let mut line = String::new();
        BufReader::new(c.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        (c, line.trim().to_string())
    }

    fn wait_for(got: &Mutex<Vec<PlatformEvent>>, f: impl Fn(&PlatformEvent) -> bool) -> bool {
        for _ in 0..100 {
            if got.lock().unwrap().iter().any(&f) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn lnx_023_024_private_bus_monitor_and_badges() {
        let dir = std::env::temp_dir().join(format!("holm-g4-bus-{}", std::process::id()));
        let (mut daemon, addr) = private_bus(&dir);
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let send: EventSender = Arc::new(move |e| g.lock().unwrap().push(e));
        let kept = Shared::default();
        let stop = Arc::new(Stop::default());
        let (a, s, k, st) = (addr.clone(), send.clone(), kept.clone(), stop.clone());
        let worker = std::thread::spawn(move || run(Some(a), s, k, st, Arc::new(|| 7)));
        assert!(wait_for(&got, |e| matches!(
            e,
            PlatformEvent::Capability(Cap::NotificationTexts, Capability::Available)
        )));

        zbus::block_on(async {
            let c = connect(Some(&addr)).await.unwrap();
            let me = c.unique_name().unwrap().to_string();
            fn call<B: zbus::export::serde::Serialize + zbus::wire::DynamicType>(
                me: &str,
                body: &B,
            ) -> Message {
                Message::method_call("/org/freedesktop/Notifications", "Notify")
                    .interface("org.freedesktop.Notifications")
                    .destination(me)
                    .with_flags(Flags::NO_REPLY_EXPECTED)
                    .build(body)
                    .unwrap()
            }
            let mut hints = HashMap::new();
            hints.insert("desktop-entry", Variant::from("org.example.Chat"));
            let body = (
                "Chat",
                5u32,
                "/tmp/chat.png",
                "Ada",
                "hi\nthere",
                Vec::<&str>::new(),
                hints,
                -1i32,
            );
            c.send(&call(&me, &body)).await.unwrap();
            // Another signature is dropped; so is a name that fails the rule with no hint.
            c.send(&call(&me, &("Chat", 1u32))).await.unwrap();
            let bad = (
                "../x",
                0u32,
                "",
                "t",
                "b",
                Vec::<&str>::new(),
                HashMap::<&str, Variant>::new(),
                -1i32,
            );
            c.send(&call(&me, &bad)).await.unwrap();
            let mut p = HashMap::new();
            p.insert("count", Variant::from(12_000i64));
            c.emit_signal(
                None::<&str>,
                "/",
                "com.canonical.Unity.LauncherEntry",
                "Update",
                &("application://org.example.Chat.desktop", p),
            )
            .await
            .unwrap();
            let mut p = HashMap::new();
            p.insert("count-visible", Variant::from(false));
            c.emit_signal(
                None::<&str>,
                "/",
                "com.canonical.Unity.LauncherEntry",
                "Update",
                &("application://org.example.Chat.desktop", p),
            )
            .await
            .unwrap();
        });

        assert!(wait_for(&got, |e| matches!(
            e,
            PlatformEvent::Badge(_, Some(0))
        )));
        let toasts: Vec<_> = got
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                PlatformEvent::Notification(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(toasts.len(), 1, "{toasts:?}");
        assert_eq!(toasts[0].app_id, "org.example.Chat");
        assert_eq!((toasts[0].id, toasts[0].ticks), (5, 7));
        assert_eq!(toasts[0].lines, ["Ada", "hi", "there"]);
        assert_eq!(
            kept.lock().unwrap().icon("org.example.Chat").as_deref(),
            Some("/tmp/chat.png")
        );
        let badges: Vec<_> = got
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                PlatformEvent::Badge(a, n) => Some((a.clone(), *n)),
                _ => None,
            })
            .collect();
        let id = "org.example.Chat".to_string();
        assert_eq!(badges, [(id.clone(), Some(9999)), (id, Some(0))]);

        // A lost bus sends `Missing`; the worker keeps trying until stopped.
        let _ = daemon.kill();
        let _ = daemon.wait();
        assert!(wait_for(&got, |e| matches!(
            e,
            PlatformEvent::Capability(Cap::NotificationTexts, Capability::Missing(_))
        )));
        stop.stop();
        worker.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
