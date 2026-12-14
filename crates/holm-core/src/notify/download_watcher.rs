use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};

#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub temp_path: PathBuf,
    pub name: String,
    pub bytes: i64,
    pub bytes_per_second: f64,
    pub started: Timestamp,
    pub deleted_at: Option<Timestamp>,
    pub last_bytes: i64,
    pub last_sample: Timestamp,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DownloadEvent {
    Started(Download),
    Updated(Download),
    Cancelled(Download),
    Finished(Download, PathBuf),
}

type EventCallback = Arc<dyn Fn(DownloadEvent) + Send + Sync>;

/// The system's change notifications for the watched folder: blocks until an entry was created,
/// deleted or renamed, at most the given time, and says whether that happened.
pub type FolderWait = Box<dyn FnMut(Duration) -> bool + Send>;

#[derive(Default)]
struct State {
    active: HashMap<String, Download>,
    leftovers: HashSet<String>,
    disposed: bool,
    callbacks: Vec<EventCallback>,
}

/// Watches a folder for browser partial downloads (`.crdownload`, `.part`, `.partial`,
/// `.opdownload`, `.download`), emitting `Started`, `Updated`, `Cancelled`, and `Finished` events.
pub struct DownloadWatcher {
    folder: PathBuf,
    tick: Duration,
    state: Arc<Mutex<State>>,
    running: Arc<AtomicBool>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    folder_wait: Mutex<Option<FolderWait>>,
}

impl DownloadWatcher {
    pub const TEMP_EXTENSIONS: &'static [&'static str] = &[
        ".crdownload",
        ".part",
        ".partial",
        ".opdownload",
        ".download",
    ];

    pub fn new(folder: impl AsRef<Path>) -> Self {
        Self::with_tick(folder, Duration::from_millis(500))
    }

    pub fn with_tick(folder: impl AsRef<Path>, tick: Duration) -> Self {
        Self {
            folder: folder.as_ref().to_path_buf(),
            tick,
            state: Arc::new(Mutex::new(State::default())),
            running: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
            folder_wait: Mutex::new(None),
        }
    }

    /// With this, set before `start`, the folder is read only after a change and while a download
    /// runs (as C#'s FileSystemWatcher); without it, once per tick.
    pub fn set_folder_wait(&self, wait: FolderWait) {
        *self.folder_wait.lock().unwrap_or_else(|p| p.into_inner()) = Some(wait);
    }

    pub fn on_event(&self, cb: impl Fn(DownloadEvent) + Send + Sync + 'static) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .callbacks
            .push(Arc::new(cb));
    }

    pub fn active(&self) -> Vec<Download> {
        let st = self.state.lock().unwrap_or_else(|p| p.into_inner());
        st.active
            .values()
            .filter(|d| d.deleted_at.is_none())
            .cloned()
            .collect()
    }

    pub fn is_temp(path: &Path) -> bool {
        let s = path.to_string_lossy();
        let lower = s.to_ascii_lowercase();
        Self::TEMP_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
    }

    /// Strips the browser temp extension; returns `""` for Chrome's placeholder `"Unconfirmed 123456"`.
    pub fn name_of(temp_path: &Path) -> String {
        let mut name = temp_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let lower = name.to_ascii_lowercase();
        for ext in Self::TEMP_EXTENSIONS {
            if lower.ends_with(ext) {
                name.truncate(name.len() - ext.len());
                break;
            }
        }
        if !name.contains('.')
            && let Some(space) = name.rfind(' ')
            && space > 0
            && !name[space + 1..].is_empty()
            && name[space + 1..].bytes().all(|b| b.is_ascii_digit())
        {
            return String::new();
        }
        name
    }

    pub fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut snap = HashMap::new();
        {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if st.disposed {
                self.running.store(false, Ordering::SeqCst);
                return;
            }
            if let Ok(entries) = fs::read_dir(&self.folder) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if Self::is_temp(&p) {
                        st.leftovers.insert(path_key(&p));
                    }
                    if let Some(id) = file_identity(&p) {
                        snap.insert(p, id);
                    }
                }
            }
        }

        let folder = self.folder.clone();
        let state = Arc::clone(&self.state);
        let running = Arc::clone(&self.running);
        let tick = self.tick;
        let mut folder_wait = self.folder_wait.lock().unwrap_or_else(|p| p.into_inner()).take();

        let handle = std::thread::Builder::new()
            .name("holm-download-watcher".to_string())
            .spawn(move || {
                let mut prev = snap;
                let mut last_tick = Instant::now();
                let mut last_scan = Instant::now();
                while running.load(Ordering::SeqCst) {
                    let changed = match folder_wait.as_mut() {
                        Some(wait) => wait(tick),
                        None => {
                            std::thread::sleep(tick);
                            true
                        }
                    };
                    if !running.load(Ordering::SeqCst) {
                        break;
                    }
                    // The notifications tell of names only: a growing file is read once per tick.
                    let downloading = !state.lock().unwrap_or_else(|p| p.into_inner()).active.is_empty();
                    if changed || downloading {
                        // A scan opens every file in Downloads: at the former 25 ms that cost a
                        // third of a core with a few hundred files, so a burst of changes (an
                        // archive unpacked there) waits its turn.
                        if let Some(rest) = (tick / 2).checked_sub(last_scan.elapsed()) {
                            std::thread::sleep(rest);
                        }
                        last_scan = Instant::now();
                        let cur = scan_folder(&folder);
                        let events = diff_and_apply(&state, &prev, &cur, Timestamp::now());
                        prev = cur;
                        emit_all(&state, events);
                    }
                    let now = Timestamp::now();

                    if last_tick.elapsed() >= tick {
                        last_tick = Instant::now();
                        let tick_events = Self::tick_state(&state, now);
                        emit_all(&state, tick_events);
                    }
                }
            })
            .ok();

        *self.worker.lock().unwrap_or_else(|p| p.into_inner()) = handle;
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            st.disposed = true;
            st.active.clear();
        }
        if let Some(h) = self
            .worker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            let _ = h.join();
        }
    }

    pub fn on_created(&self, path: &Path, now: Timestamp) -> Vec<DownloadEvent> {
        let events = Self::apply_created(&self.state, path, now);
        emit_all(&self.state, events.clone());
        events
    }

    pub fn on_renamed(&self, from: &Path, to: &Path, now: Timestamp) -> Vec<DownloadEvent> {
        let events = Self::apply_renamed(&self.state, from, to, now);
        emit_all(&self.state, events.clone());
        events
    }

    pub fn on_deleted(&self, path: &Path, now: Timestamp) {
        Self::apply_deleted(&self.state, path, now);
    }

    pub fn tick_at(&self, now: Timestamp) -> Vec<DownloadEvent> {
        let events = Self::tick_state(&self.state, now);
        emit_all(&self.state, events.clone());
        events
    }

    fn apply_created(state: &Arc<Mutex<State>>, path: &Path, now: Timestamp) -> Vec<DownloadEvent> {
        if !Self::is_temp(path) {
            return Vec::new();
        }
        let key = path_key(path);
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        if st.disposed || st.active.contains_key(&key) || st.leftovers.contains(&key) {
            return Vec::new();
        }
        let dl = Download {
            temp_path: path.to_path_buf(),
            name: Self::name_of(path),
            bytes: 0,
            bytes_per_second: 0.0,
            started: now,
            deleted_at: None,
            last_bytes: 0,
            last_sample: now,
        };
        st.active.insert(key, dl.clone());
        vec![DownloadEvent::Started(dl)]
    }

    fn apply_renamed(
        state: &Arc<Mutex<State>>,
        from: &Path,
        to: &Path,
        now: Timestamp,
    ) -> Vec<DownloadEvent> {
        let was_temp = Self::is_temp(from);
        let is_temp = Self::is_temp(to);
        let from_key = path_key(from);
        let to_key = path_key(to);

        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.leftovers.remove(&from_key);
        st.leftovers.remove(&to_key);
        if st.disposed {
            return Vec::new();
        }
        if !was_temp && is_temp {
            drop(st);
            return Self::apply_created(state, to, now);
        }
        if !was_temp {
            return Vec::new();
        }
        let Some(mut dl) = st.active.remove(&from_key) else {
            drop(st);
            return if is_temp {
                Self::apply_created(state, to, now)
            } else {
                Vec::new()
            };
        };
        if is_temp {
            dl.temp_path = to.to_path_buf();
            dl.name = Self::name_of(to);
            st.active.insert(to_key, dl.clone());
            vec![DownloadEvent::Updated(dl)]
        } else {
            drop(st);
            vec![complete_download(dl, to)]
        }
    }

    fn apply_deleted(state: &Arc<Mutex<State>>, path: &Path, now: Timestamp) {
        if !Self::is_temp(path) {
            return;
        }
        let key = path_key(path);
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        st.leftovers.remove(&key);
        if let Some(dl) = st.active.get_mut(&key) {
            dl.deleted_at = Some(now);
        }
    }

    fn tick_state(state: &Arc<Mutex<State>>, now: Timestamp) -> Vec<DownloadEvent> {
        let mut events = Vec::new();
        let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
        if st.disposed {
            return events;
        }

        let keys: Vec<String> = st.active.keys().cloned().collect();
        for key in keys {
            let Some(dl) = st.active.get(&key).cloned() else {
                continue;
            };
            if let Some(deleted) = dl.deleted_at {
                if deleted.duration_until(now) < SignedDuration::from_secs(1) {
                    continue;
                }
                st.active.remove(&key);
                if let Some(final_path) = strip_temp_extension(&dl.temp_path) {
                    let done = fs::metadata(&final_path).ok().is_some_and(|m| {
                        m.is_file()
                            && m.len() > 0
                            && m.modified()
                                .ok()
                                .and_then(|t| Timestamp::try_from(t).ok())
                                .is_some_and(|mt| mt >= dl.started - SignedDuration::from_secs(2))
                    });
                    if done {
                        events.push(complete_download(dl, &final_path));
                    } else {
                        events.push(DownloadEvent::Cancelled(dl));
                    }
                } else {
                    events.push(DownloadEvent::Cancelled(dl));
                }
                continue;
            }

            let Ok(meta) = fs::metadata(&dl.temp_path) else {
                continue;
            };
            let bytes = meta.len() as i64;
            let seconds = dl.last_sample.duration_until(now).as_secs_f64();
            let mut next_dl = dl;
            let before = next_dl.bytes_per_second;
            if seconds > 0.0 {
                let rate = ((bytes - next_dl.last_bytes).max(0) as f64) / seconds;
                next_dl.bytes_per_second = if next_dl.last_bytes == 0 && next_dl.bytes_per_second == 0.0
                {
                    rate
                } else {
                    0.6 * next_dl.bytes_per_second + 0.4 * rate
                };
            }
            if bytes == next_dl.bytes && next_dl.bytes_per_second < 1024.0 {
                next_dl.bytes_per_second = 0.0;
            }
            next_dl.last_bytes = bytes;
            next_dl.last_sample = now;
            let changed = bytes != next_dl.bytes || (before - next_dl.bytes_per_second).abs() >= 1024.0;
            if changed {
                next_dl.bytes = bytes;
                events.push(DownloadEvent::Updated(next_dl.clone()));
            }
            st.active.insert(key, next_dl);
        }
        events
    }
}

impl Drop for DownloadWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn complete_download(mut dl: Download, file: &Path) -> DownloadEvent {
    if let Ok(meta) = fs::metadata(file) {
        dl.bytes = meta.len() as i64;
    }
    if dl.name.is_empty()
        && let Some(fname) = file.file_name()
    {
        dl.name = fname.to_string_lossy().into_owned();
    }
    DownloadEvent::Finished(dl, file.to_path_buf())
}

fn strip_temp_extension(temp_path: &Path) -> Option<PathBuf> {
    let fname = temp_path.file_name()?.to_string_lossy();
    let lower = fname.to_ascii_lowercase();
    for ext in DownloadWatcher::TEMP_EXTENSIONS {
        if lower.ends_with(ext) {
            let trimmed = &fname[..fname.len() - ext.len()];
            return Some(temp_path.with_file_name(trimmed));
        }
    }
    None
}

fn path_key(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().into_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    len: u64,
}

fn file_identity(path: &Path) -> Option<FileIdentity> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(FileIdentity {
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }
    #[cfg(not(unix))]
    {
        Some(FileIdentity { len: meta.len() })
    }
}

fn scan_folder(folder: &Path) -> HashMap<PathBuf, FileIdentity> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir(folder) else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Some(id) = file_identity(&p) {
            map.insert(p, id);
        }
    }
    map
}

fn diff_and_apply(
    state: &Arc<Mutex<State>>,
    prev: &HashMap<PathBuf, FileIdentity>,
    cur: &HashMap<PathBuf, FileIdentity>,
    now: Timestamp,
) -> Vec<DownloadEvent> {
    let mut events = Vec::new();
    let mut appeared: Vec<(&PathBuf, FileIdentity)> = cur
        .iter()
        .filter(|(p, id)| {
            #[cfg(unix)]
            {
                prev.get(*p) != Some(*id)
            }
            #[cfg(not(unix))]
            {
                let _ = id;
                !prev.contains_key(*p)
            }
        })
        .map(|(p, id)| (p, *id))
        .collect();
    let disappeared: Vec<(&PathBuf, FileIdentity)> = prev
        .iter()
        .filter(|(p, id)| {
            #[cfg(unix)]
            {
                cur.get(*p) != Some(*id)
            }
            #[cfg(not(unix))]
            {
                let _ = id;
                !cur.contains_key(*p)
            }
        })
        .map(|(p, id)| (p, *id))
        .collect();

    let mut matched_appeared = vec![false; appeared.len()];
    // Sort disappeared so deterministic processing order
    let mut dis = disappeared;
    dis.sort_by(|a, b| a.0.cmp(b.0));
    appeared.sort_by(|a, b| a.0.cmp(b.0));

    for (from_path, from_id) in dis {
        if let Some((idx, _)) = appeared
            .iter()
            .enumerate()
            .find(|(i, (_, to_id))| !matched_appeared[*i] && *to_id == from_id)
        {
            matched_appeared[idx] = true;
            let to_path = appeared[idx].0;
            events.extend(DownloadWatcher::apply_renamed(state, from_path, to_path, now));
        } else {
            DownloadWatcher::apply_deleted(state, from_path, now);
        }
    }

    for (i, (new_path, _)) in appeared.into_iter().enumerate() {
        if !matched_appeared[i] {
            events.extend(DownloadWatcher::apply_created(state, new_path, now));
        }
    }

    events
}

fn emit_all(state: &Arc<Mutex<State>>, events: Vec<DownloadEvent>) {
    if events.is_empty() {
        return;
    }
    let cbs = {
        state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .callbacks
            .clone()
    };
    for ev in events {
        for cb in &cbs {
            cb(ev.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn name_of_strips_temp_extensions_and_chrome_placeholders() {
        for (input, expected) in [
            ("Unconfirmed 123456.crdownload", ""),
            ("Nicht bestätigt 987.crdownload", ""),
            ("photo.jpg.crdownload", "photo.jpg"),
            ("report 2024.pdf.crdownload", "report 2024.pdf"),
            ("song.mp3.part", "song.mp3"),
            ("setup.exe.opdownload", "setup.exe"),
        ] {
            assert_eq!(DownloadWatcher::name_of(Path::new(input)), expected);
        }
        assert!(DownloadWatcher::is_temp(Path::new("foo.CRDOWNLOAD")));
        assert!(!DownloadWatcher::is_temp(Path::new("foo.txt")));
    }

    #[test]
    fn state_machine_speed_smoothing_and_stall_decay() {
        let dir = std::env::temp_dir().join(format!(
            "holm-dl-sm-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let watcher = DownloadWatcher::with_tick(&dir, Duration::from_millis(100));
        let t0: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();

        let temp = dir.join("movie.mp4.crdownload");
        fs::write(&temp, b"").unwrap();
        let evs = watcher.on_created(&temp, t0);
        assert!(matches!(evs.as_slice(), [DownloadEvent::Started(d)] if d.name == "movie.mp4"));

        // Write 200KB across ticks -> speed > 100_000 B/s
        fs::write(&temp, vec![1u8; 200_000]).unwrap();
        let u1 = watcher.tick_at(t0 + SignedDuration::from_millis(500));
        assert!(matches!(u1.as_slice(), [DownloadEvent::Updated(d)] if d.bytes == 200_000 && d.bytes_per_second > 100_000.0));

        // Stall until EMA drops < 1024 B/s -> zeroed
        let mut cur_t = t0 + SignedDuration::from_secs(1);
        for _ in 0..20 {
            cur_t += SignedDuration::from_secs(1);
            watcher.tick_at(cur_t);
        }
        assert_eq!(watcher.active()[0].bytes_per_second, 0.0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_filesystem_chrome_firefox_copy_cancel_and_leftovers() {
        let dir = std::env::temp_dir().join(format!(
            "holm-dl-live-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();

        // Pre-existing leftover should be ignored
        let leftover = dir.join("old.zip.crdownload");
        fs::write(&leftover, b"1234567890").unwrap();

        let watcher = DownloadWatcher::with_tick(&dir, Duration::from_millis(80));
        let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let log_c = Arc::clone(&log);
        watcher.on_event(move |ev| {
            let entry = match ev {
                DownloadEvent::Started(d) => format!("started {}", d.name),
                DownloadEvent::Updated(d) => format!("updated {} {}", d.name, d.bytes),
                DownloadEvent::Finished(d, p) => format!(
                    "finished {} {} {}",
                    d.name,
                    p.file_name().unwrap().to_string_lossy(),
                    d.bytes
                ),
                DownloadEvent::Cancelled(d) => format!("cancelled {}", d.name),
            };
            log_c.lock().unwrap().push(entry);
        });
        watcher.start();

        let wait_for = |pred: &dyn Fn(&[String]) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                {
                    let guard = log.lock().unwrap();
                    if pred(&guard) {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let guard = log.lock().unwrap();
            panic!("Timed out waiting for condition. Log: {:?}", *guard);
        };

        // Non-temp files and leftover appends ignored
        {
            let mut f = fs::OpenOptions::new().append(true).open(&leftover).unwrap();
            f.write_all(b"more").unwrap();
        }
        fs::write(dir.join("notes.txt"), b"hi").unwrap();
        fs::rename(dir.join("notes.txt"), dir.join("notes2.txt")).unwrap();
        std::thread::sleep(Duration::from_millis(120));
        assert!(log.lock().unwrap().is_empty());

        // Chrome flow: Unconfirmed -> named -> append 50KB -> final
        let placeholder = dir.join("Unconfirmed 123456.crdownload");
        fs::write(&placeholder, vec![0u8; 1000]).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "started "));
        assert_eq!(watcher.active().len(), 1);

        let named = dir.join("photo.jpg.crdownload");
        fs::rename(&placeholder, &named).unwrap();
        wait_for(&|l| l.iter().any(|e| e.starts_with("updated photo.jpg")));

        {
            let mut f = fs::OpenOptions::new().append(true).open(&named).unwrap();
            f.write_all(&vec![1u8; 50_000]).unwrap();
        }
        wait_for(&|l| l.iter().any(|e| e == "updated photo.jpg 51000"));

        fs::rename(&named, dir.join("photo.jpg")).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "finished photo.jpg photo.jpg 51000"));
        assert!(watcher.active().is_empty());
        assert!(!log.lock().unwrap().iter().any(|e| e.starts_with("cancelled")));

        // Copy-instead-of-rename flow (data.csv.part -> write data.csv + delete .part)
        let part = dir.join("data.csv.part");
        fs::write(&part, vec![2u8; 300]).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "started data.csv"));
        fs::write(dir.join("data.csv"), vec![2u8; 300]).unwrap();
        fs::remove_file(&part).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "finished data.csv data.csv 300"));

        // Cancellation flow (big.iso.crdownload deleted with no final file)
        let iso = dir.join("big.iso.crdownload");
        fs::write(&iso, vec![3u8; 1024]).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "started big.iso"));
        fs::remove_file(&iso).unwrap();
        wait_for(&|l| l.iter().any(|e| e == "cancelled big.iso"));

        watcher.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn firefox_part_flow_leftover_on_created_and_live_speed_measurement() {
        let dir = std::env::temp_dir().join(format!(
            "holm-dl-ff-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();

        // Pre-existing leftover tested both via start() and direct on_created()
        let leftover = dir.join("stale.part");
        fs::write(&leftover, b"abc").unwrap();

        type EventLog = Vec<(String, f64)>;
        let watcher = DownloadWatcher::with_tick(&dir, Duration::from_millis(80));
        let log: Arc<Mutex<EventLog>> = Arc::new(Mutex::new(Vec::new()));
        let log_c = Arc::clone(&log);
        watcher.on_event(move |ev| {
            let entry = match ev {
                DownloadEvent::Started(d) => (format!("started {}", d.name), d.bytes_per_second),
                DownloadEvent::Updated(d) => {
                    (format!("updated {} {}", d.name, d.bytes), d.bytes_per_second)
                }
                DownloadEvent::Finished(d, p) => (
                    format!(
                        "finished {} {} {}",
                        d.name,
                        p.file_name().unwrap().to_string_lossy(),
                        d.bytes
                    ),
                    d.bytes_per_second,
                ),
                DownloadEvent::Cancelled(d) => {
                    (format!("cancelled {}", d.name), d.bytes_per_second)
                }
            };
            log_c.lock().unwrap().push(entry);
        });
        watcher.start();

        // Calling on_created directly on a pre-existing leftover must ignore it
        let direct = watcher.on_created(&leftover, Timestamp::now());
        assert!(direct.is_empty());
        assert!(watcher.active().is_empty());

        let wait_for = |pred: &dyn Fn(&EventLog) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                {
                    let guard = log.lock().unwrap();
                    if pred(&guard) {
                        return;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let guard = log.lock().unwrap();
            panic!("Timed out waiting for condition. Log: {:?}", *guard);
        };

        // Firefox flow: empty final file reserved, then .part written, then empty deleted + .part moved
        let final_pdf = dir.join("notes.pdf");
        fs::write(&final_pdf, b"").unwrap();
        let part_pdf = dir.join("notes.pdf.part");
        fs::write(&part_pdf, vec![5u8; 2048]).unwrap();
        wait_for(&|l| l.iter().any(|(e, _)| e == "started notes.pdf"));

        fs::remove_file(&final_pdf).unwrap();
        fs::rename(&part_pdf, &final_pdf).unwrap();
        wait_for(&|l| l.iter().any(|(e, _)| e == "finished notes.pdf notes.pdf 2048"));
        assert_eq!(
            log.lock()
                .unwrap()
                .iter()
                .filter(|(e, _)| e.starts_with("started"))
                .count(),
            1
        );

        // Live speed Updated sample (Measures_the_speed)
        let movie = dir.join("movie.mp4.crdownload");
        fs::write(&movie, b"").unwrap();
        wait_for(&|l| l.iter().any(|(e, _)| e == "started movie.mp4"));

        for _ in 0..6 {
            let mut f = fs::OpenOptions::new().append(true).open(&movie).unwrap();
            f.write_all(&vec![7u8; 200_000]).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        wait_for(&|l| {
            l.iter()
                .any(|(e, bps)| e.starts_with("updated movie.mp4 ") && *bps > 100_000.0)
        });
        let active = watcher.active();
        assert_eq!(active.len(), 1);
        assert!(active[0].bytes > 0);
        assert!(active[0].bytes_per_second > 100_000.0);

        watcher.stop();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_change_notifications_the_folder_is_read_only_after_a_change() {
        let dir = std::env::temp_dir().join(format!(
            "holm-dl-wait-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&dir).unwrap();
        let watcher = DownloadWatcher::with_tick(&dir, Duration::from_millis(40));
        let (changed, changes) = std::sync::mpsc::channel::<()>();
        watcher.set_folder_wait(Box::new(move |timeout| changes.recv_timeout(timeout).is_ok()));
        let started = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&started);
        watcher.on_event(move |ev| {
            if matches!(ev, DownloadEvent::Started(_)) {
                seen.store(true, Ordering::SeqCst);
            }
        });
        watcher.start();

        fs::write(dir.join("film.mkv.crdownload"), b"x").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!started.load(Ordering::SeqCst), "no change was reported, so the folder is not read");

        changed.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !started.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(started.load(Ordering::SeqCst));

        watcher.stop();
        drop(changed);
        let _ = fs::remove_dir_all(&dir);
    }
}
