//! The jobs of package 2.10 that the program runs for the core: the Focumon listener for `outside`'s
//! `Listen`/`StopListening` (`tools-outside.md` F1, TLB-024) and the 9.2 log reader for `ai`'s `ReadLogs`
//! (`formats-neighbours.md` 9.2). The core loop that calls them arrives with wave 4.
#![cfg_attr(not(test), allow(dead_code))] // shortcut: unused until the wave 4 loop calls these, then drop this line

use holm_core::ai::{LogDelta, Tool};
use holm_core::outside::{Effect, Event, Shown};
use holm_net::focumon::Listener;
use holm_tools::ai_usage::is_subagent_log;
use holm_tools::ai_usage::log::{self, LogTool, Position};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

/// Runs `Listen` / `StopListening`; every other effect is not the listener's and is ignored.
pub fn focumon(
    slot: &mut Option<Listener>,
    e: &Effect,
    start: impl FnOnce(
        Box<dyn Fn(holm_wire::focumon::Status) + Send + Sync>,
    ) -> Result<Listener, holm_net::focumon::Busy>,
    send: impl Fn(Event) + Send + Sync + Clone + 'static,
) {
    match e {
        Effect::Listen if slot.is_none() => {
            let s = send.clone();
            match start(Box::new(move |st| {
                s(Event::FocumonStatus(Shown::from_wire(st)))
            })) {
                Ok(l) => {
                    *slot = Some(l);
                    send(Event::ListenerUp);
                }
                Err(_) => send(Event::ListenerBusy),
            }
        }
        Effect::StopListening => *slot = None, // drop closes the port
        _ => {}
    }
}

fn log_tool(t: Tool) -> Option<LogTool> {
    Some(match t {
        Tool::Claude => LogTool::Claude,
        Tool::Codex => LogTool::Codex,
        Tool::Gemini => LogTool::Gemini,
        Tool::Antigravity => LogTool::Antigravity,
        Tool::Copilot => LogTool::Copilot,
        Tool::Pi => LogTool::Pi,
        Tool::Cursor => return None, // no log (step 3)
    })
}

/// A Gemini `.json` snapshot is read whole, never cut, only up to this size (9.5).
const SNAPSHOT_MAX: u64 = 32 * 1024 * 1024;

/// One `ReadLogs` pass over the files the lister found, as the core's `LogDelta`s: each file opened read only
/// (std shares read, write and delete on Windows), too old ones skipped and their position forgotten, files gone
/// forgotten too. Raw lines become UTF-8 text (bad bytes U+FFFD).
pub fn read_logs(
    tool: Tool,
    files: &[PathBuf],
    known: &mut HashMap<PathBuf, Position>,
    now_ms: i64,
) -> Vec<LogDelta> {
    let Some(t) = log_tool(tool) else {
        return Vec::new();
    };
    known.retain(|p, _| files.contains(p));
    let mut out = Vec::new();
    for p in files {
        let Ok(mut f) = File::open(p) else {
            known.remove(p);
            continue;
        };
        let Ok(m) = f.metadata() else { continue };
        let written = m
            .modified()
            .ok()
            .and_then(|w| w.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as i64);
        if log::too_old(t, written, now_ms) {
            known.remove(p);
            continue;
        }
        let path = p.to_string_lossy().into_owned();
        let old = known.get(p).copied();
        if t == LogTool::Gemini
            && p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            if old.is_some_and(|k| k.length == m.len() && k.written == written) {
                continue;
            }
            // Over 32 MiB, unreadable or not JSON: left as last counted (9.5); a read error tries again next pass.
            let mut body = Vec::new();
            if m.len() > SNAPSHOT_MAX || f.read_to_end(&mut body).is_err() {
                continue;
            }
            let position = Position {
                length: m.len(),
                written,
                offset: m.len(),
            };
            if holm_base::json::parse(&body, holm_base::json::Source::File).is_err() {
                known.insert(p.clone(), position);
                continue;
            }
            known.insert(p.clone(), position);
            out.push(LogDelta {
                subagent: is_subagent_log(&path),
                path,
                written,
                from_start: true,
                lines: vec![String::from_utf8_lossy(&body).into_owned()],
            });
            continue;
        }
        // A read error keeps the old position: the next pass tries again.
        if let Ok(Some(d)) = log::read_log(&mut f, t, m.len(), written, old) {
            known.insert(p.clone(), d.position);
            out.push(LogDelta {
                subagent: is_subagent_log(&path),
                path,
                written,
                from_start: d.from_start,
                lines: d
                    .lines
                    .iter()
                    .map(|l| String::from_utf8_lossy(l).into_owned())
                    .collect(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, SystemTime};

    fn now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    }

    /// TLB-024 from the program's side, on loopback port 0: Listen starts once and reports up, a status reaches the
    /// core as an event, a taken port reports busy, StopListening closes the port.
    #[test]
    fn focumon_job() {
        let (tx, rx) = mpsc::channel();
        let tx = Arc::new(Mutex::new(tx));
        let send = move |e| tx.lock().unwrap().send(e).unwrap();
        let mut slot = None;
        focumon(
            &mut slot,
            &Effect::Listen,
            |f| Listener::start_on(0, f),
            send.clone(),
        );
        assert_eq!(rx.recv().unwrap(), Event::ListenerUp);
        let addr = slot.as_ref().unwrap().addr();
        // A second Listen while running starts nothing.
        focumon(
            &mut slot,
            &Effect::Listen,
            |_| panic!("started twice"),
            send.clone(),
        );

        let body = r#"{"v":1,"phase":"gone"}"#;
        let mut c = TcpStream::connect(addr).unwrap();
        write!(c, "POST /focumon HTTP/1.1\r\nHost: 127.0.0.1:47631\r\nOrigin: chrome-extension://abc\r\nX-Holm-Focumon: 1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let mut out = String::new();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = c.read_to_string(&mut out);
        assert!(out.starts_with("HTTP/1.1 204"), "{out}");
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(10)).unwrap(),
            Event::FocumonStatus(None)
        );

        let mut other = None;
        focumon(
            &mut other,
            &Effect::Listen,
            |f| Listener::start_on(addr.port(), f),
            send.clone(),
        );
        assert_eq!(rx.recv().unwrap(), Event::ListenerBusy);
        assert!(other.is_none());

        focumon(&mut slot, &Effect::StopListening, |_| unreachable!(), send);
        assert!(slot.is_none());
        assert!(TcpStream::connect(addr).is_err(), "off closes the port");
    }

    /// 9.2 through files: first read, unchanged not read, appended read from the offset, gone and too old forgotten.
    #[test]
    fn log_job() {
        let dir = std::env::temp_dir().join(format!("holm-log-job-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jsonl");
        std::fs::write(&p, "{\"type\":\"user\"}\n{\"type\":\"other\"}\n").unwrap();
        let files = vec![p.clone()];
        let mut known = HashMap::new();

        let d = read_logs(Tool::Claude, &files, &mut known, now());
        assert_eq!(d.len(), 1);
        assert!(d[0].from_start);
        assert_eq!(d[0].lines, vec!["{\"type\":\"user\"}"]);
        assert!(!d[0].subagent);
        assert!(read_logs(Tool::Claude, &files, &mut known, now()).is_empty());

        std::fs::OpenOptions::new()
            .append(true)
            .open(&p)
            .unwrap()
            .write_all(b"{\"type\":\"assistant\"}\n")
            .unwrap();
        // Same length and time would look unchanged; forget the time so the longer length is what counts.
        known.get_mut(&p).unwrap().written -= 1;
        let d = read_logs(Tool::Claude, &files, &mut known, now());
        assert_eq!(d.len(), 1);
        assert!(!d[0].from_start);
        assert_eq!(d[0].lines, vec!["{\"type\":\"assistant\"}"]);

        // Not written for more than 7 days: skipped and forgotten.
        assert!(read_logs(Tool::Claude, &files, &mut known, now() + 8 * 86_400_000).is_empty());
        assert!(known.is_empty());

        read_logs(Tool::Claude, &files, &mut known, now());
        assert!(read_logs(Tool::Claude, &[], &mut known, now()).is_empty());
        assert!(known.is_empty(), "a file no longer listed is forgotten");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 9.5: a Gemini `.json` snapshot goes to the core whole as one line from the start, read again only when
    /// changed; not JSON is left as last counted.
    #[test]
    fn gemini_snapshot_job() {
        let dir = std::env::temp_dir().join(format!("holm-gemini-job-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.json");
        let body = "{\"messages\": [\n {\"id\": \"a\"}\n]}\n";
        std::fs::write(&p, body).unwrap();
        let files = vec![p.clone()];
        let mut known = HashMap::new();
        let d = read_logs(Tool::Gemini, &files, &mut known, now());
        assert_eq!(d.len(), 1);
        assert!(d[0].from_start);
        assert_eq!(d[0].lines, vec![body]);
        assert!(read_logs(Tool::Gemini, &files, &mut known, now()).is_empty());
        std::fs::write(&p, "{\"messages\": [").unwrap();
        assert!(
            read_logs(Tool::Gemini, &files, &mut known, now()).is_empty(),
            "not JSON: nothing replaced"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
