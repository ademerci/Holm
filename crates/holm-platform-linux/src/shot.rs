//! C.2 under Wayland (LNX-027): `grim`, the portal, `spectacle`, `gnome-screenshot`; the X server is the caller's last way.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use holm_platform::{Picture, Screen};
use zbus::export::futures_core::Stream;
use zbus::wire::{OwnedVariant, Variant};

use crate::bus::Stop;
use crate::drives::{RunEnd, run};
use crate::pure::capture::{self, Box2, Crop};
use crate::sense::read_checked;
use crate::system::DecodePng;

const MAX: usize = 32 << 20;

/// Where the ways look: `PATH`, the session bus of the portal (`None`: the environment's), Holm's private temp folder.
pub struct Ways {
    pub path: String,
    pub bus: Option<String>,
    pub temp: PathBuf,
    pub png: DecodePng,
    pub portal_wait: Duration,
}

/// The end of the chain before the X server.
#[derive(Debug, PartialEq)]
pub enum Shot {
    Got(Picture),
    /// The portal's response code 1: the user refused; the chain stops.
    Refused,
    /// Every way failed: the caller grabs from the X server ("X11 windows only").
    Fallback,
}

fn decode(ways: &Ways, b: &[u8]) -> Option<Picture> {
    let (w, h) = capture::png_size(b)?;
    if !capture::picture_size_ok(b.len(), w, h) {
        return None;
    }
    (ways.png)(b).filter(|p| p.width == w && p.height == h)
}

/// A picture of all screens or of this one, cut by C.2's rule.
fn fit(p: Picture, screen: &Screen, desktop: Box2) -> Option<Picture> {
    let s = Box2 {
        x: screen.x,
        y: screen.y,
        w: screen.width,
        h: screen.height,
    };
    match capture::crop(p.width, p.height, s, desktop) {
        Crop::Keep => Some(p),
        Crop::Cut(b) => Some(Picture {
            width: b.w as u32,
            height: b.h as u32,
            bgra: capture::cut(&p.bgra, p.width, p.height, b),
        }),
        Crop::Next => None,
    }
}

/// A new file name in the private temp folder; the file is read like a logo (regular, no link) and deleted.
fn take_file(ways: &Ways, file: &Path) -> Option<Picture> {
    let b = read_checked(file, MAX as u64, &[]);
    let _ = std::fs::remove_file(file);
    decode(ways, &b?)
}

fn tool(ways: &Ways, name: &str, args: &[&str], file: &Path, limit: Duration) -> Option<Picture> {
    let ok = matches!(
        run(&ways.path, name, args, false, limit, 64 << 10),
        RunEnd::Exited { ok: true, .. }
    );
    let p = take_file(ways, file);
    ok.then_some(p).flatten()
}

enum Portal {
    Uri(String),
    Refused,
    Failed,
}

async fn portal(bus: Option<&str>, token: &str) -> zbus::Result<Portal> {
    let c = match bus {
        Some(a) => zbus::conn::Builder::address(a).build().await?,
        None => zbus::conn::Builder::session().build().await?,
    };
    let me = c
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let path = format!("/org/freedesktop/portal/desktop/request/{me}/{token}");
    let rule = format!(
        "type='signal',interface='org.freedesktop.portal.Request',member='Response',path='{path}'"
    );
    let mut answers = zbus::MessageStream::for_match_rule(rule.as_str(), &c, None).await?;
    let mut opts: HashMap<&str, Variant<'_>> = HashMap::new();
    opts.insert("handle_token", Variant::from(token));
    opts.insert("interactive", Variant::from(false));
    c.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Screenshot"),
        "Screenshot",
        &("", opts),
    )
    .await?;
    let Some(Ok(m)) =
        std::future::poll_fn(|cx| std::pin::Pin::new(&mut answers).poll_next(cx)).await
    else {
        return Ok(Portal::Failed);
    };
    let (code, results): (u32, HashMap<String, OwnedVariant>) = m.body().deserialize()?;
    Ok(match code {
        0 => results
            .get("uri")
            .and_then(|v| v.downcast_ref::<&str>().ok().map(String::from))
            .map_or(Portal::Failed, Portal::Uri),
        1 => Portal::Refused,
        _ => Portal::Failed,
    })
}

/// The portal way: awaited up to `portal_wait`; the answer must be a `file://` address without host.
fn by_portal(ways: &Ways, token: &str) -> Result<Option<Picture>, ()> {
    let stop = Arc::new(Stop::default());
    let (t, wait) = (stop.clone(), ways.portal_wait);
    // The timer ends the wait after `portal_wait`, or at once when the answer came first.
    std::thread::spawn(move || {
        t.sleep(wait);
        t.stop();
    });
    let r = zbus::block_on(stop.until(portal(ways.bus.as_deref(), token)));
    stop.stop();
    match r {
        Some(Ok(Portal::Refused)) => Err(()),
        Some(Ok(Portal::Uri(u))) => {
            let Some(rest) = u.strip_prefix("file:///") else {
                return Ok(None);
            };
            let file = crate::pure::files::icon_file(&format!("file:///{rest}"));
            Ok(file.and_then(|f| take_file(ways, Path::new(&f))))
        }
        _ => Ok(None),
    }
}

/// The chain of C.2 under Wayland for `screen` of the desktop `desktop` (both in device pixels). `token` names the
/// temp files and the portal request (new per grab).
pub fn wayland(ways: &Ways, screen: &Screen, desktop: Box2, token: &str) -> Shot {
    let sc = if screen.scaling > 0.0 {
        screen.scaling
    } else {
        1.0
    };
    let v = |n: i32| (n as f64 / sc).round() as i32;
    let geo = format!(
        "{},{} {}x{}",
        v(screen.x),
        v(screen.y),
        v(screen.width),
        v(screen.height)
    );
    if let RunEnd::Exited { ok: true, out, .. } = run(
        &ways.path,
        "grim",
        &["-g", &geo, "-t", "png", "-"],
        false,
        Duration::from_secs(3),
        MAX,
    ) && let Some(p) = decode(ways, &out)
    {
        return Shot::Got(p);
    }
    match by_portal(ways, token) {
        Err(()) => return Shot::Refused,
        Ok(Some(p)) => {
            if let Some(p) = fit(p, screen, desktop) {
                return Shot::Got(p);
            }
        }
        Ok(None) => {}
    }
    let file = ways.temp.join(format!("{token}.png"));
    let f = file.to_string_lossy();
    let four = Duration::from_secs(4);
    for (name, args) in [
        ("spectacle", vec!["-b", "-n", "-f", "-o", &f]),
        ("gnome-screenshot", vec!["-f", &f]),
    ] {
        if let Some(p) = tool(ways, name, &args, &file, four).and_then(|p| fit(p, screen, desktop))
        {
            return Shot::Got(p);
        }
    }
    Shot::Fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_platform::{Rect, ScreenId};
    use std::os::unix::fs::PermissionsExt;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("holm-g4-shot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("bin")).unwrap();
        d
    }

    /// A fake helper in `<d>/bin`.
    fn script(d: &Path, name: &str, body: &str) {
        let f = d.join("bin").join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The test's `decode_png`: a PNG header and, after it, one byte giving the grey of every pixel.
    fn fake_png(b: &[u8]) -> Option<Picture> {
        let (w, h) = capture::png_size(b)?;
        let g = *b.get(24)?;
        Some(Picture {
            width: w,
            height: h,
            bgra: [g, g, g, 255].repeat((w * h) as usize),
        })
    }

    /// `printf` text of such a file.
    fn png_printf(w: u32, h: u32, grey: u8) -> String {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.push(grey);
        b.iter().map(|c| format!("\\{c:03o}")).collect()
    }

    fn screen(x: i32, w: i32, h: i32) -> Screen {
        Screen {
            id: ScreenId("s".into()),
            name: None,
            x,
            y: 0,
            width: w,
            height: h,
            work: Rect::default(),
            scaling: 2.0,
            refresh_mhz: None,
            primary: true,
        }
    }

    fn ways(d: &Path) -> Ways {
        Ways {
            path: d.join("bin").to_string_lossy().into(),
            // No bus at this address: the portal way fails at once.
            bus: Some(format!("unix:path={}/no-bus", d.display())),
            temp: d.to_path_buf(),
            png: fake_png,
            portal_wait: Duration::from_secs(5),
        }
    }

    #[test]
    fn lnx_027_wayland_chain_by_helpers() {
        let d = temp("chain");
        let w = ways(&d);
        // Two screens side by side, 100 × 50 each; ours is the right one.
        let s = screen(100, 100, 50);
        let desk = Box2 {
            x: 0,
            y: 0,
            w: 200,
            h: 50,
        };
        // grim gets the area divided by the scale, and its picture is the screen's.
        script(
            &d,
            "grim",
            &format!(
                "[ \"$2\" = '50,0 50x25' ] || exit 1; printf '{}'",
                png_printf(100, 50, 7)
            ),
        );
        let Shot::Got(p) = wayland(&w, &s, desk, "t1") else {
            panic!()
        };
        assert_eq!((p.width, p.height, p.bgra[0]), (100, 50, 7));

        // grim fails; spectacle gives all screens at twice the size: the right half is cut out, not scaled.
        script(&d, "grim", "exit 1");
        script(
            &d,
            "spectacle",
            &format!("printf '{}' > \"$5\"", png_printf(400, 100, 9)),
        );
        let Shot::Got(p) = wayland(&w, &s, desk, "t2") else {
            panic!()
        };
        assert_eq!((p.width, p.height, p.bgra[0]), (200, 100, 9));
        assert!(!d.join("t2.png").exists(), "the temp file is deleted");

        // A height that fits neither rule goes to the next way, gnome-screenshot.
        script(
            &d,
            "spectacle",
            &format!("printf '{}' > \"$5\"", png_printf(400, 300, 9)),
        );
        script(
            &d,
            "gnome-screenshot",
            &format!("printf '{}' > \"$2\"", png_printf(100, 50, 3)),
        );
        let Shot::Got(p) = wayland(&w, &s, desk, "t3") else {
            panic!()
        };
        assert_eq!((p.width, p.bgra[0]), (100, 3));

        // A link in place of the file is not read; no way left: the X server.
        script(&d, "gnome-screenshot", "ln -s /etc/hostname \"$2\"");
        script(&d, "spectacle", "exit 0");
        assert_eq!(wayland(&w, &s, desk, "t4"), Shot::Fallback);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A fake portal on a private bus: answers `Screenshot` with the request path and sends `Response(code, uri)`.
    async fn fake_portal(
        addr: &str,
        answer: Arc<std::sync::Mutex<(u32, String)>>,
    ) -> zbus::Connection {
        let c = zbus::conn::Builder::address(addr).build().await.unwrap();
        c.request_name("org.freedesktop.portal.Desktop")
            .await
            .unwrap();
        let mut calls = zbus::MessageStream::from(&c);
        let c2 = c.clone();
        std::thread::spawn(move || {
            zbus::block_on(async move {
                while let Some(Ok(m)) =
                    std::future::poll_fn(|cx| std::pin::Pin::new(&mut calls).poll_next(cx)).await
                {
                    let h = m.header();
                    if h.member().map(|m| m.as_str()) != Some("Screenshot") {
                        continue;
                    }
                    let (_, opts): (String, HashMap<String, OwnedVariant>) =
                        m.body().deserialize().unwrap();
                    let token: String = opts["handle_token"].downcast_ref::<&str>().unwrap().into();
                    let who = h.sender().unwrap().to_string();
                    let path = format!(
                        "/org/freedesktop/portal/desktop/request/{}/{token}",
                        who.trim_start_matches(':').replace('.', "_")
                    );
                    let p = zbus::wire::ObjectPath::try_from(path.as_str()).unwrap();
                    c2.reply(&h, &(p.clone(),)).await.unwrap();
                    let (code, uri) = answer.lock().unwrap().clone();
                    let mut r: HashMap<&str, Variant<'_>> = HashMap::new();
                    r.insert("uri", Variant::from(uri.as_str()));
                    c2.emit_signal(
                        Some(who.as_str()),
                        p,
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(code, r),
                    )
                    .await
                    .unwrap();
                }
            })
        });
        c
    }

    #[test]
    fn lnx_027_portal_way_keep_refuse_and_links() {
        let d = temp("portal");
        let (mut daemon, addr) = crate::bus::private_bus(&d.join("bus"));
        let mut w = ways(&d);
        w.bus = Some(addr.clone());
        let s = screen(0, 100, 50);
        let desk = Box2 {
            x: 0,
            y: 0,
            w: 100,
            h: 50,
        };
        let file = d.join("portal.png");
        let bytes: Vec<u8> = {
            let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            b.extend(100u32.to_be_bytes());
            b.extend(50u32.to_be_bytes());
            b.push(5);
            b
        };
        std::fs::write(&file, &bytes).unwrap();
        let uri = format!("file://{}", file.display());
        let answer = Arc::new(std::sync::Mutex::new((0, uri.clone())));
        let _portal = zbus::block_on(fake_portal(&addr, answer.clone()));
        let Shot::Got(p) = wayland(&w, &s, desk, "p1") else {
            panic!()
        };
        assert_eq!((p.width, p.bgra[0]), (100, 5));
        assert!(!file.exists(), "the portal's file is deleted after reading");
        // Code 1: the user refused; the chain stops before the helpers.
        script(&d, "spectacle", "exit 9");
        *answer.lock().unwrap() = (1, uri.clone());
        assert_eq!(wayland(&w, &s, desk, "p2"), Shot::Refused);
        // A link as the answer is not read; a host in the address is refused.
        std::os::unix::fs::symlink(d.join("none"), &file).unwrap();
        *answer.lock().unwrap() = (0, uri);
        assert_eq!(wayland(&w, &s, desk, "p3"), Shot::Fallback);
        *answer.lock().unwrap() = (0, format!("file://host{}", file.display()));
        assert_eq!(wayland(&w, &s, desk, "p4"), Shot::Fallback);
        let _ = daemon.kill();
        let _ = daemon.wait();
        let _ = std::fs::remove_dir_all(&d);
    }
}
