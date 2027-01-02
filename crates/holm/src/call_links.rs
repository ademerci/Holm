//! Stream and call links (`streams-and-calls.md` *The parts*, M, R): every link meets on the transit relay with the
//! meeter of `transfer.md` M (`holm-net::beam::meet_within`), then runs the channel of `crypto.md` G.3 with the note's
//! secret on the first connection and `reconnect_secret(n)` on attempt `n`. The readers and the send order are the
//! `calls` area of `holm-social`; this module joins them to the connection, as `holm` hands functions to both sides
//! (`crates.md` E1 rule 5).
// shortcut: the app has no calls worker yet (findings-pkg-2-6.md); until it does, only the tests use this module.
#![cfg_attr(not(test), allow(dead_code))]

use holm_crypto::{
    Channel, ChannelKeys, CryptoError, ReconnectKind, Role, ShareSecret, channel_keys,
    reconnect_secret,
};
use holm_net::beam::{NotMet, ReadTimeout, meet_within};
use holm_social::calls::msg;
use std::io::{self, Read, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Which link, for the reconnect label of `formats-streams.md` 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stream,
    Call,
}

/// The channel keys of attempt `n` (0: the note's secret, the first connection).
pub fn link_keys(secret: &ShareSecret, kind: Kind, n: u32) -> Result<ChannelKeys, CryptoError> {
    if n == 0 {
        return channel_keys(secret.channel());
    }
    let k = match kind {
        Kind::Stream => ReconnectKind::Stream,
        Kind::Call => ReconnectKind::Call,
    };
    channel_keys(reconnect_secret(secret, k, n)?)
}

/// Streams 1: streamer and caller initiate; viewer and callee do not.
pub fn role(initiates: bool) -> Role {
    if initiates {
        Role::Initiator
    } else {
        Role::Responder
    }
}

/// M.1 to M.4 for one attempt: meets within `wait` and opens the channel. `split` gives a reader and a writer of
/// one connection. M.7 (10 s for a first message) does not apply to these links (M.4).
#[allow(clippy::too_many_arguments)]
pub fn meet_link<S: Read + Write + ReadTimeout, R: Read, W: Write>(
    connect: &mut dyn FnMut(std::time::Instant) -> io::Result<S>,
    secret: &ShareSecret,
    kind: Kind,
    attempt: u32,
    initiates: bool,
    side: &[u8; 8],
    wait: Duration,
    cancel: &AtomicBool,
    split: impl FnOnce(S) -> io::Result<(R, W)>,
) -> Result<Channel<R, W>, NotMet> {
    let keys = link_keys(secret, kind, attempt).map_err(|_| NotMet::Cancelled)?;
    let token = *keys.meeting_token().ok_or(NotMet::Cancelled)?;
    let nudge = AtomicBool::new(false);
    let s = meet_within(connect, &token, side, wait, false, &nudge, cancel)?;
    // After meeting no read may time out by itself: only the silence limits of 3.4 and 4.6 end a link.
    let _ = s.read_timeout(None);
    let (r, w) = split(s).map_err(|_| NotMet::NobodyCame {
        reached_relay: true,
    })?;
    Ok(Channel::new(keys, role(initiates), r, w))
}

/// How a link's End went (H.11, C.10): the goodbye cap is the closing time of *The parts* (2 s; the viewer's 350 ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goodbye {
    Sent,
    /// The cap passed while a message was still being written; the link is dropped without it.
    TooLate,
    Failed,
}

/// Sends End behind whatever is being written (the channel never interleaves two sends) and waits at most `cap`.
pub fn send_end<R: Read + Send + 'static, W: Write + Send + 'static>(
    link: &Arc<Channel<R, W>>,
    cap: Duration,
) -> Goodbye {
    let (tx, rx) = std::sync::mpsc::channel();
    let l = Arc::clone(link);
    std::thread::spawn(move || {
        let _ = tx.send(l.send(msg::END).is_ok());
    });
    match rx.recv_timeout(cap) {
        Ok(true) => Goodbye::Sent,
        Ok(false) => Goodbye::Failed,
        Err(_) => Goodbye::TooLate,
    }
}

#[cfg(test)]
mod tests {
    //! Link tests of `streams-and-calls.md` *Tests* over a local test relay that pairs by token, never the public relay.

    use super::*;
    use holm_social::calls::{
        Answer, CallRead, CallReader, CallTries, First, StreamReconnect, StreamerRead,
        StreamerReader, ViewerRead, ViewerReader, first_message, keep_own_call,
    };
    use std::io::{BufRead, BufReader};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::Mutex;
    use std::thread;
    use std::time::Instant;

    type Link = Channel<TcpStream, TcpStream>;

    /// Pairs the first two connections whose greetings name the same token. `cut()` shuts every paired connection.
    struct Relay {
        port: u16,
        paired: Arc<Mutex<Vec<TcpStream>>>,
    }

    impl Relay {
        fn start() -> Relay {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let paired = Arc::new(Mutex::new(Vec::new()));
            let p = Arc::clone(&paired);
            thread::spawn(move || {
                let mut waiting: Vec<(String, TcpStream)> = Vec::new();
                for s in l.incoming().flatten() {
                    let mut line = String::new();
                    if BufReader::new(s.try_clone().unwrap())
                        .read_line(&mut line)
                        .is_err()
                    {
                        continue;
                    }
                    let token = line.split(' ').nth(2).unwrap_or("").to_string();
                    waiting.retain(|(_, w)| w.peer_addr().is_ok());
                    if let Some(i) = waiting.iter().position(|(t, _)| *t == token) {
                        let (_, mut a) = waiting.remove(i);
                        let mut b = s;
                        let _ = a.write_all(b"ok\n");
                        let _ = b.write_all(b"ok\n");
                        p.lock()
                            .unwrap()
                            .extend([a.try_clone().unwrap(), b.try_clone().unwrap()]);
                        let (mut a2, mut b2) = (a.try_clone().unwrap(), b.try_clone().unwrap());
                        thread::spawn(move || {
                            let _ = io::copy(&mut a, &mut b2);
                            let _ = b2.shutdown(Shutdown::Both);
                        });
                        thread::spawn(move || {
                            let _ = io::copy(&mut b, &mut a2);
                            let _ = a2.shutdown(Shutdown::Both);
                        });
                    } else {
                        waiting.push((token, s));
                    }
                }
            });
            Relay { port, paired }
        }

        fn cut(&self) {
            for s in self.paired.lock().unwrap().drain(..) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    fn connect(port: u16) -> impl FnMut(Instant) -> io::Result<TcpStream> {
        move |_| {
            let s = TcpStream::connect(("127.0.0.1", port))?;
            s.set_read_timeout(Some(Duration::from_secs(5)))?;
            Ok(s)
        }
    }

    fn split(s: TcpStream) -> io::Result<(TcpStream, TcpStream)> {
        Ok((s.try_clone()?, s))
    }

    fn secret(b: u8) -> ShareSecret {
        ShareSecret::from_bytes([b; 16])
    }

    fn meet(
        port: u16,
        s: u8,
        kind: Kind,
        n: u32,
        initiates: bool,
        wait: Duration,
    ) -> Result<Link, NotMet> {
        let cancel = AtomicBool::new(false);
        let side = [u8::from(initiates) + 1; 8];
        meet_link(
            &mut connect(port),
            &secret(s),
            kind,
            n,
            initiates,
            &side,
            wait,
            &cancel,
            split,
        )
    }

    /// Both sides of one attempt, met in parallel: (initiator, other).
    fn pair(port: u16, s: u8, kind: Kind, n: u32) -> (Link, Link) {
        let other = thread::spawn(move || meet(port, s, kind, n, false, Duration::from_secs(10)));
        let a = meet(port, s, kind, n, true, Duration::from_secs(10)).unwrap();
        (a, other.join().unwrap().unwrap())
    }

    fn ms(t0: Instant) -> u64 {
        t0.elapsed().as_millis() as u64
    }

    #[test]
    fn cal_008_stream_reconnects_on_the_same_numbers_and_stops_after_five() {
        let relay = Relay::start();
        let (streamer, viewer) = pair(relay.port, 8, Kind::Stream, 0);
        viewer.send(msg::WATCH).unwrap();
        assert_eq!(
            first_message(&streamer.receive().unwrap()),
            First::Watching { receipts: true }
        );
        relay.cut();
        assert!(
            viewer.receive().is_err(),
            "the cut is seen as a lost connection"
        );
        let (mut on_streamer, mut on_viewer) =
            (StreamReconnect::default(), StreamReconnect::default());
        // Attempts 1 and 2 fail on the viewer's side (nobody came), attempt 3 meets: both count the same numbers.
        for _ in 0..2 {
            let n = on_viewer.next_attempt().unwrap();
            assert_eq!(on_streamer.next_attempt(), Some(n));
            assert!(matches!(
                meet(
                    relay.port,
                    8,
                    Kind::Stream,
                    n,
                    true,
                    Duration::from_millis(300)
                ),
                Err(NotMet::NobodyCame {
                    reached_relay: true
                })
            ));
        }
        let n = on_viewer.next_attempt().unwrap();
        assert_eq!((n, on_streamer.next_attempt()), (3, Some(3)));
        let (streamer, viewer) = pair(relay.port, 8, Kind::Stream, 3);
        viewer.send(msg::WATCH).unwrap();
        assert_eq!(
            first_message(&streamer.receive().unwrap()),
            First::Watching { receipts: true }
        );
        // The keys of attempt 3 are not those of the note: a side on the note's secret never meets it.
        assert!(matches!(
            meet(
                relay.port,
                8,
                Kind::Stream,
                0,
                true,
                Duration::from_millis(300)
            ),
            Err(NotMet::NobodyCame { .. })
        ));
        relay.cut();
        assert_eq!(
            (on_viewer.next_attempt(), on_viewer.next_attempt()),
            (Some(4), Some(5))
        );
        assert_eq!(on_viewer.next_attempt(), None, "the sixth drop is final");
    }

    #[test]
    fn cal_023_call_reconnect_three_tries_renewed_when_paired() {
        let relay = Relay::start();
        let (caller, callee) = pair(relay.port, 23, Kind::Call, 0);
        callee.send(msg::ACCEPT).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Accepted
        );
        relay.cut();
        assert!(caller.receive().is_err());
        let mut tries = CallTries::default();
        let n = tries.next_attempt().unwrap();
        assert!(matches!(
            meet(
                relay.port,
                23,
                Kind::Call,
                n,
                false,
                Duration::from_millis(300)
            ),
            Err(NotMet::NobodyCame {
                reached_relay: true
            })
        ));
        let n = tries.next_attempt().unwrap();
        assert_eq!(n, 2);
        let (caller, callee) = pair(relay.port, 23, Kind::Call, n);
        tries.paired();
        assert_eq!(tries.left(), 3, "pairing gives three new tries");
        caller.send(&msg::state(true, true)).unwrap();
        let mut r = CallReader::new(0);
        assert_eq!(
            r.read(&callee.receive().unwrap(), 1),
            CallRead::State {
                camera: true,
                mic: true
            }
        );
        relay.cut();
        assert_eq!(
            [
                tries.next_attempt(),
                tries.next_attempt(),
                tries.next_attempt(),
                tries.next_attempt()
            ],
            [Some(3), Some(4), Some(5), None]
        );
    }

    #[test]
    fn cal_029_refused_port_is_hm_r01_and_a_lonely_relay_is_not() {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        assert_eq!(
            meet(port, 29, Kind::Call, 0, true, Duration::from_millis(500)).err(),
            Some(NotMet::NobodyCame {
                reached_relay: false
            })
        );
        let relay = Relay::start();
        assert_eq!(
            meet(
                relay.port,
                29,
                Kind::Stream,
                0,
                true,
                Duration::from_millis(500)
            )
            .err(),
            Some(NotMet::NobodyCame {
                reached_relay: true
            })
        );
        // An address the dialler refuses is `NotAllowed` (AddressRefused): ended at once, not retried.
        let cancel = AtomicBool::new(false);
        let mut refuse =
            |_: Instant| -> io::Result<TcpStream> { Err(io::ErrorKind::PermissionDenied.into()) };
        let t = Instant::now();
        let r = meet_link(
            &mut refuse,
            &secret(29),
            Kind::Call,
            0,
            true,
            &[1; 8],
            Duration::from_secs(5),
            &cancel,
            split,
        );
        assert_eq!(r.err(), Some(NotMet::NotAllowed));
        assert!(t.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn cal_030_caller_writes_nothing_while_it_rings() {
        let relay = Relay::start();
        let (caller, callee) = pair(relay.port, 30, Kind::Call, 0);
        let callee = Arc::new(callee);
        let c = Arc::clone(&callee);
        let heard = thread::spawn(move || c.receive());
        // The callee's link hears nothing from Met to the answer: 1.5 s of ringing, then it answers and hears End.
        thread::sleep(Duration::from_millis(1500));
        assert!(
            !heard.is_finished(),
            "the caller wrote something while it rang"
        );
        callee.send(msg::ACCEPT).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Accepted
        );
        caller.send(msg::END).unwrap();
        assert_eq!(heard.join().unwrap().unwrap(), msg::END);
    }

    #[test]
    fn cal_012_accept_and_hang_up_while_ringing() {
        let relay = Relay::start();
        let (caller, callee) = pair(relay.port, 12, Kind::Call, 0);
        callee.send(msg::ACCEPT).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Accepted
        );
        callee.send(&msg::state(false, true)).unwrap();
        let mut r = CallReader::new(0);
        assert_eq!(
            r.read(&caller.receive().unwrap(), 5),
            CallRead::State {
                camera: false,
                mic: true
            }
        );
        // A second call: the caller hangs up before the answer; the ringing callee reads End.
        let (caller, callee) = pair(relay.port, 13, Kind::Call, 0);
        caller.send(msg::END).unwrap();
        assert_eq!(callee.receive().unwrap(), msg::END);
        // And a callee that declines: the caller reads Declined.
        let (caller, callee) = pair(relay.port, 14, Kind::Call, 0);
        callee.send(&msg::decline(msg::DECLINED)).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Declined
        );
    }

    #[test]
    fn cal_016_crossing_calls_keep_one_call_on_both_sides() {
        let relay = Relay::start();
        let (key_a, key_b) = ([3u8; 91], [7u8; 91]);
        for (own, friend) in [(key_a, key_b), (key_b, key_a)] {
            // Each side rang the other: two call links, one per note.
            let (a_calls, b_answers) = pair(relay.port, 160, Kind::Call, 0);
            let (b_calls, a_answers) = pair(relay.port, 161, Kind::Call, 0);
            let a_keeps = keep_own_call(&own, &friend);
            let b_keeps = keep_own_call(&friend, &own);
            assert_ne!(a_keeps, b_keeps, "exactly one of the two calls stays");
            // The side whose call is dropped answers the other's call with Accept; its own call is hung up.
            let (kept_caller, kept_callee, dropped_caller, dropped_callee) = if a_keeps {
                (&a_calls, &b_answers, &b_calls, &a_answers)
            } else {
                (&b_calls, &a_answers, &a_calls, &b_answers)
            };
            dropped_caller.send(msg::END).unwrap();
            assert_eq!(dropped_callee.receive().unwrap(), msg::END);
            kept_callee.send(msg::ACCEPT).unwrap();
            assert_eq!(
                Answer::read(&kept_caller.receive().unwrap(), &mut 0),
                Answer::Accepted
            );
        }
        // A busy answer before the crossing was noticed is read as Busy, after it as the kept call's Accept.
        let (caller, callee) = pair(relay.port, 162, Kind::Call, 0);
        callee.send(&msg::decline(msg::BUSY)).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Busy
        );
    }

    #[test]
    fn cal_009_end_behind_a_frame_and_two_viewers_in_parallel() {
        let relay = Relay::start();
        let (s1, v1) = pair(relay.port, 90, Kind::Stream, 0);
        let (s2, v2) = pair(relay.port, 91, Kind::Stream, 0);
        let (s1, s2) = (Arc::new(s1), Arc::new(s2));
        // The viewer's reader runs all along, as a link's reader thread does.
        let reading = thread::spawn(move || [v1.receive().unwrap(), v1.receive().unwrap()]);
        let big = msg::frame(&vec![0xAB; 1_000_000]);
        let w = Arc::clone(&s1);
        let writing = thread::spawn(move || w.send(&big).unwrap());
        thread::sleep(Duration::from_millis(5));
        let cap = Duration::from_secs(2);
        let (e1, e2) = thread::scope(|sc| {
            let a = sc.spawn(|| send_end(&s1, cap));
            let b = sc.spawn(|| send_end(&s2, cap));
            (a.join().unwrap(), b.join().unwrap())
        });
        writing.join().unwrap();
        assert_eq!((e1, e2), (Goodbye::Sent, Goodbye::Sent));
        let mut r = ViewerReader::new(0);
        let [frame, end] = reading.join().unwrap();
        assert_eq!(r.read(&frame, 1), ViewerRead::Frame { ack: false });
        assert_eq!(r.read(&end, 2), ViewerRead::End);
        assert_eq!(v2.receive().unwrap(), msg::END);
    }

    #[test]
    fn cal_024_end_after_a_large_video() {
        let relay = Relay::start();
        let (caller, callee) = pair(relay.port, 24, Kind::Call, 0);
        callee.send(msg::ACCEPT).unwrap();
        assert_eq!(
            Answer::read(&caller.receive().unwrap(), &mut 0),
            Answer::Accepted
        );
        let caller = Arc::new(caller);
        let reading = thread::spawn(move || [callee.receive().unwrap(), callee.receive().unwrap()]);
        let w = Arc::clone(&caller);
        let video = msg::video(&vec![0x11; 900_000]);
        let writing = thread::spawn(move || w.send(&video).unwrap());
        thread::sleep(Duration::from_millis(5));
        assert_eq!(send_end(&caller, Duration::from_secs(2)), Goodbye::Sent);
        writing.join().unwrap();
        let mut r = CallReader::new(0);
        let [video, end] = reading.join().unwrap();
        assert_eq!(r.read(&video, 1), CallRead::Video);
        assert_eq!(r.read(&end, 2), CallRead::HungUp);
    }

    #[test]
    fn cal_002_not_now_goes_out_when_met_after_beam_off() {
        let relay = Relay::start();
        // Beam was switched off while the viewer's link was still meeting: once met, Not now is its only message.
        let (streamer, viewer) = pair(relay.port, 2, Kind::Stream, 0);
        viewer.send(msg::NOT_NOW).unwrap();
        assert_eq!(first_message(&streamer.receive().unwrap()), First::NotNow);
        drop(viewer);
        assert!(streamer.receive().is_err());
    }

    #[test]
    fn cal_006_one_picture_per_viewer_a_slow_one_is_skipped() {
        let relay = Relay::start();
        let (fast_s, fast_v) = pair(relay.port, 60, Kind::Stream, 0);
        let (slow_s, slow_v) = pair(relay.port, 61, Kind::Stream, 0);
        let t0 = Instant::now();
        let (mut fast, mut slow) = (StreamerReader::new(ms(t0)), StreamerReader::new(ms(t0)));
        let mut busy = [false, false];
        let mut sent = [0u32, 0];
        let links = [&fast_s, &slow_s];
        for _ in 0..4 {
            for (i, l) in links.iter().enumerate() {
                if !busy[i] {
                    l.send(&msg::frame(&[0xFF, 0xD8, 0xFF, 0xD9])).unwrap();
                    [&mut fast, &mut slow][i].frame_sent(ms(t0));
                    busy[i] = true;
                    sent[i] += 1;
                }
            }
            // The fast viewer acks every picture; the slow one never does.
            assert_eq!(fast_v.receive().unwrap()[0], 0x46);
            fast_v.send(msg::ACK).unwrap();
            assert!(matches!(
                fast.read(&fast_s.receive().unwrap(), ms(t0)),
                StreamerRead::Free { .. }
            ));
            busy[0] = false;
        }
        assert_eq!(sent, [4, 1], "a busy viewer is handed no new picture");
        assert_eq!(slow_v.receive().unwrap()[0], 0x46);
        assert!(!slow.overdue(ms(t0)) && slow.overdue(ms(t0) + 15_001));
    }
}
