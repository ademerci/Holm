//! The backend's job pool (*State*): at most 4 threads, each ends after 10 s without work; `cancel` takes a queued job
//! out or sets the flag of a running one, which the job looks at between its steps. No system call, so it is tested on
//! both systems.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use holm_base::msg::{OpId, WorkerId};
use holm_platform::{EventSender, PlatformEvent, Threads};

pub const MAX_THREADS: usize = 4;
pub const IDLE: Duration = Duration::from_secs(10);
const STACK: usize = 256 * 1024;

/// What a running job looks at between steps.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

type Body = Box<dyn FnOnce(&Cancel) -> PlatformEvent + Send>;

#[derive(Default)]
struct State {
    queue: VecDeque<(Option<OpId>, Body)>,
    threads: usize,
    idle: usize,
    running: HashMap<OpId, Cancel>,
}

pub struct Pool {
    state: Arc<(Mutex<State>, Condvar)>,
    threads: Arc<dyn Threads>,
    events: EventSender,
    idle: Duration,
}

impl Pool {
    pub fn new(threads: Arc<dyn Threads>, events: EventSender, idle: Duration) -> Self {
        Pool {
            state: Arc::default(),
            threads,
            events,
            idle,
        }
    }

    /// Queues one job; starts a thread if none is idle and fewer than 4 run.
    pub fn submit(&self, op: Option<OpId>, body: Body) {
        let (lock, cv) = &*self.state;
        let mut s = lock.lock().unwrap();
        s.queue.push_back((op, body));
        if s.idle > 0 || s.threads >= MAX_THREADS {
            cv.notify_one();
            return;
        }
        s.threads += 1;
        drop(s);
        let state = self.state.clone();
        let threads = self.threads.clone();
        let events = self.events.clone();
        let idle = self.idle;
        self.threads.spawn(
            WorkerId::Job,
            STACK,
            Box::new(move || worker(state, threads, events, idle)),
        );
    }

    /// Takes a queued job out (no answer is sent) or flags a running one (its answer is still sent; the core drops it).
    pub fn cancel(&self, op: OpId) {
        let mut s = self.state.0.lock().unwrap();
        if let Some(i) = s.queue.iter().position(|(o, _)| *o == Some(op)) {
            s.queue.remove(i);
        } else if let Some(c) = s.running.get(&op) {
            c.0.store(true, Ordering::Relaxed);
        }
    }

    #[cfg(test)]
    fn threads(&self) -> usize {
        self.state.0.lock().unwrap().threads
    }
}

fn worker(
    state: Arc<(Mutex<State>, Condvar)>,
    threads: Arc<dyn Threads>,
    events: EventSender,
    idle: Duration,
) {
    let (lock, cv) = &*state;
    loop {
        let mut s = lock.lock().unwrap();
        let (op, body) = loop {
            if let Some(j) = s.queue.pop_front() {
                break j;
            }
            s.idle += 1;
            let (g, t) = cv.wait_timeout(s, idle).unwrap();
            s = g;
            s.idle -= 1;
            if t.timed_out() && s.queue.is_empty() {
                s.threads -= 1;
                return;
            }
        };
        let cancel = Cancel::default();
        if let Some(op) = op {
            s.running.insert(op, cancel.clone());
        }
        drop(s);
        if let Some(op) = op {
            threads.took(op);
        }
        let e = body(&cancel);
        if let Some(op) = op {
            lock.lock().unwrap().running.remove(&op);
        }
        events(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    struct Real;
    impl Threads for Real {
        fn spawn(&self, _: WorkerId, _: usize, body: Box<dyn FnOnce() + Send>) {
            std::thread::spawn(body);
        }
        fn took(&self, _: OpId) {}
    }

    fn pool(idle: Duration) -> (Pool, mpsc::Receiver<PlatformEvent>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let p = Pool::new(
            Arc::new(Real),
            Arc::new(move |e| tx.lock().unwrap().send(e).unwrap()),
            idle,
        );
        (p, rx)
    }

    fn opened(op: u64) -> Body {
        Box::new(move |_| PlatformEvent::Opened(OpId(op)))
    }

    #[test]
    fn at_most_four_threads_and_every_job_answers() {
        let (p, rx) = pool(Duration::from_millis(200));
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        for i in 0..10 {
            let g = gate.clone();
            p.submit(
                Some(OpId(i)),
                Box::new(move |_| {
                    let mut open = g.0.lock().unwrap();
                    while !*open {
                        open = g.1.wait(open).unwrap();
                    }
                    PlatformEvent::Opened(OpId(i))
                }),
            );
        }
        assert_eq!(p.threads(), MAX_THREADS);
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        let mut got: Vec<_> = (0..10).map(|_| rx.recv().unwrap()).collect();
        got.sort_by_key(|e| format!("{e:?}"));
        assert_eq!(got.len(), 10);
        // Idle threads end.
        let t = Instant::now();
        while p.threads() > 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(p.threads(), 0);
        // And a new job starts a new one.
        p.submit(None, opened(99));
        assert_eq!(rx.recv().unwrap(), PlatformEvent::Opened(OpId(99)));
    }

    #[test]
    fn cancel_queued_and_running() {
        let (p, rx) = pool(IDLE);
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        // Four blockers fill the pool; the running one with op 1 looks at its flag.
        p.submit(
            Some(OpId(1)),
            Box::new(move |c| {
                go_rx.lock().unwrap().recv().unwrap();
                PlatformEvent::Log {
                    area: "test",
                    what: "flag",
                    number: c.is_set() as i64,
                }
            }),
        );
        let (b_tx, b_rx) = mpsc::channel::<()>();
        let b_rx = Arc::new(Mutex::new(b_rx));
        for i in 2..5 {
            let r = b_rx.clone();
            p.submit(
                Some(OpId(i)),
                Box::new(move |_| {
                    r.lock().unwrap().recv().unwrap();
                    PlatformEvent::Opened(OpId(i))
                }),
            );
        }
        p.submit(Some(OpId(5)), opened(5));
        // Wait until op 1 is running.
        let t = Instant::now();
        while !p.state.0.lock().unwrap().running.contains_key(&OpId(1)) {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        p.cancel(OpId(5));
        p.cancel(OpId(1));
        go_tx.send(()).unwrap();
        for _ in 2..5 {
            b_tx.send(()).unwrap();
        }
        let got: Vec<_> = (0..4).map(|_| rx.recv().unwrap()).collect();
        assert!(got.contains(&PlatformEvent::Log {
            area: "test",
            what: "flag",
            number: 1
        }));
        assert!(!got.contains(&PlatformEvent::Opened(OpId(5))));
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    }
}
