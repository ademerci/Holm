//! Tests of `streams-and-calls.md` and `formats-streams.md` on the pure parts of the `calls` area, fake clock in ms.

use holm_social::calls::*;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn m1_to_m11_messages() {
    let jpeg = [0xff, 0xd8, 0xff, 0xd9];
    assert_eq!(hex(msg::WATCH), "5752");
    assert_eq!(hex(msg::RECEIPT), "51");
    assert_eq!(hex(&msg::video(&jpeg)), "56ffd8ffd9");
    assert_eq!(hex(msg::NOT_NOW), "4e");
    assert_eq!(
        [msg::PACED, msg::ACK, msg::ALIVE, msg::END].map(hex),
        ["50", "41", "4b", "45"]
    );
    assert_eq!(hex(msg::ACCEPT), "4101");
    assert_eq!(hex(&msg::decline(msg::BUSY)), "4e01");
    assert_eq!(hex(&msg::decline(msg::NO_ANSWER)), "4e02");
    assert_eq!(hex(&msg::decline(msg::DECLINED)), "4e00");
    assert_eq!(hex(&msg::state(false, true)), "4d02");
    assert_eq!(hex(&msg::sound(&[0, 1, -2])), "5300000100feff");
    assert_eq!(hex(&msg::frame(&jpeg)), "46ffd8ffd9");
}

#[test]
fn a1_to_a8_answers() {
    let one = |m: &[u8]| Answer::read(m, &mut 0);
    assert_eq!(one(&[0x41, 0x01]), Answer::Accepted);
    assert_eq!(one(&[0x41]), Answer::Accepted);
    assert_eq!(one(&[0x4e, 0x01]), Answer::Busy);
    assert_eq!(one(&[0x4e, 0x02]), Answer::NoAnswer);
    for m in [&[0x4e, 0x00][..], &[0x4e], &[0x4e, 0x07], &[0x58]] {
        assert_eq!(one(m), Answer::Declined);
    }
    assert_eq!(one(&[0x45]), Answer::HungUp);
    let mut n = 0;
    for _ in 0..60 {
        assert_eq!(Answer::read(&[0x4b], &mut n), Answer::Pending);
    }
    assert_eq!(Answer::read(&[0x41, 0x01], &mut n), Answer::Accepted);
    let mut n = 0;
    let last = (0..61).map(|_| Answer::read(&[0x4b], &mut n)).last();
    assert_eq!(last, Some(Answer::Refused));
    let mut long = vec![0x41];
    long.extend([0; 16]);
    assert_eq!(one(&long), Answer::Refused);
}

fn viewer(msgs: &[Vec<u8>]) -> Vec<ViewerRead> {
    let mut r = ViewerReader::new(0);
    msgs.iter().map(|m| r.read(m, 0)).collect()
}

fn frame(len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    v[0] = 0x46;
    v
}

#[test]
fn cal_011_viewer_refusals_x1_to_x8_x20() {
    let refused = |m: Vec<Vec<u8>>| *viewer(&m).last().unwrap() == ViewerRead::Refuse;
    assert!(refused(vec![vec![0x4b]; 21])); // X1
    assert!(!refused(vec![vec![0x4b]; 20]));
    let mut x2 = vec![0x4b];
    x2.extend([0; 16]);
    assert!(refused(vec![x2])); // X2
    assert!(refused(vec![frame(2); 46])); // X3
    assert!(!refused(vec![frame(2); 45]));
    assert!(refused(vec![vec![]; 21])); // X4
    assert!(
        viewer(&vec![vec![0x46]; 20])
            .iter()
            .all(|r| *r == ViewerRead::Ignore)
    ); // X5
    let x7 = viewer(&vec![frame(1_048_576); 25]);
    assert_eq!(x7[23], ViewerRead::Frame { ack: false });
    assert_eq!(x7[24], ViewerRead::Refuse); // X7
    let mut x8 = vec![0x58];
    x8.extend([0; 16]);
    assert_eq!(viewer(&[x8]), [ViewerRead::Ignore]); // X8
    for b in [0x50, 0x45] {
        let mut m = vec![b];
        m.extend([0; 16]);
        assert!(refused(vec![m])); // X20
    }
}

#[test]
fn x30_x34_x35_viewer_clock() {
    let mut r = ViewerReader::new(0);
    for _ in 0..20 {
        r.read(&[0x4b], 0);
    }
    assert_eq!(r.clone().read(&[0x4b], 999), ViewerRead::Refuse); // X34
    assert_eq!(r.read(&[0x4b], 1000), ViewerRead::Ignore); // X35
    assert!(!r.silent(20_999));
    assert!(r.silent(21_000)); // X30
}

#[test]
fn viewer_acks_only_after_paced() {
    let mut r = ViewerReader::new(0);
    assert_eq!(r.read(&frame(3), 0), ViewerRead::Frame { ack: false });
    assert_eq!(r.read(&[0x50], 1), ViewerRead::Paced);
    assert_eq!(r.read(&frame(3), 2), ViewerRead::Frame { ack: true });
    assert_eq!(r.read(&[0x45], 3), ViewerRead::End);
}

#[test]
fn x23_x24_first_message() {
    for m in [&[][..], &[0x4e], &[0x50]] {
        assert_eq!(first_message(m), First::NotNow);
    }
    assert_eq!(
        first_message(&[0x57, 0x00]),
        First::Watching { receipts: false }
    );
    assert_eq!(first_message(&[0x57]), First::Watching { receipts: false });
    assert_eq!(
        first_message(&[0x57, 0x52]),
        First::Watching { receipts: true }
    );
}

#[test]
fn x6_x9_x10_x11_x22_x32_streamer() {
    let drops = |m: &[u8], n: usize| {
        let mut r = StreamerReader::new(0);
        (0..n).map(|_| r.read(m, 0)).last().unwrap() == StreamerRead::Drop
    };
    assert!(drops(&[0x41], 16)); // X6: no quality change, it never gives Free
    assert!(!drops(&[0x41], 15));
    assert!(drops(&[0u8; 17], 1)); // X9
    assert!(drops(&[], 16)); // X11
    assert!(drops(&[0x58], 16)); // X22
    let mut r = StreamerReader::new(0);
    for _ in 0..31 {
        r.frame_sent(0);
        assert!(matches!(r.read(&[0x41], 0), StreamerRead::Free { .. }));
    }
    for _ in 0..14 {
        assert_eq!(r.read(&[], 0), StreamerRead::Ignore);
    }
    assert_eq!(r.read(&[], 0), StreamerRead::Drop); // X10: the 46th
    let mut r = StreamerReader::new(0);
    r.frame_sent(100);
    assert!(!r.overdue(15_100));
    assert!(r.overdue(15_101)); // X32
    assert_eq!(
        r.read(&[0x41], 15_200),
        StreamerRead::Free { rtt_ms: 15_100.0 }
    );
    assert_eq!(
        StreamerReader::new(0).read(&[0x45], 0),
        StreamerRead::CleanEnd
    );
}

fn call(msgs: &[Vec<u8>]) -> CallRead {
    let mut r = CallReader::new(0);
    msgs.iter().map(|m| r.read(m, 0)).last().unwrap()
}

#[test]
fn cal_025_call_limits_x12_to_x21() {
    assert_eq!(call(&vec![vec![0x4b]; 16]), CallRead::Lost); // X12
    assert_eq!(call(&vec![vec![0x4b]; 15]), CallRead::Ignore);
    let mut x13 = vec![0x4d];
    x13.extend([0; 8]);
    assert_eq!(call(&[x13]), CallRead::Lost); // X13
    let mut big = vec![0u8; 1_048_576];
    big[0] = 0x56;
    let mut r = CallReader::new(0);
    let reads: Vec<_> = (0..9).map(|_| r.read(&big, 0)).collect();
    assert_eq!(reads[7], CallRead::Video);
    assert_eq!(reads[8], CallRead::Lost); // X15
    assert_eq!(call(&vec![vec![0x56, 0]; 31]), CallRead::Lost); // X16
    assert_eq!(call(&vec![vec![0x53, 0, 0]; 61]), CallRead::Lost);
    assert_eq!(call(&vec![vec![0x51]; 41]), CallRead::Lost);
    assert_eq!(call(&vec![vec![0x4d, 3]; 16]), CallRead::Lost); // X17
    assert_eq!(call(&vec![vec![]; 16]), CallRead::Lost);
    assert_eq!(call(&vec![vec![0x58]; 16]), CallRead::Lost);
    assert_eq!(
        call(&[vec![0x53, 0, 0, 1]]),
        CallRead::Sound { valid: false }
    ); // X18
    let mut x19 = vec![0x53];
    x19.extend(vec![0; 16_002]);
    assert_eq!(call(&[x19]), CallRead::Sound { valid: false }); // X19
    for b in [0x51, 0x4b, 0x45] {
        let mut m = vec![b];
        m.extend([0; 8]);
        assert_eq!(call(&[m]), CallRead::Lost); // X21
    }
    assert_eq!(
        call(&[vec![0x4d, 0x02]]),
        CallRead::State {
            camera: false,
            mic: true
        }
    );
    assert_eq!(call(&[vec![0x45]]), CallRead::HungUp);
    let r = CallReader::new(5);
    assert!(!r.silent(12_004));
    assert!(r.silent(12_005)); // X31
}

#[test]
fn x14_call_total_limit_only() {
    // 121 messages spread so that no single kind limit is passed first.
    let kinds: [&[u8]; 8] = [
        &[0x53, 0, 0],
        &[0x51],
        &[0x4b],
        &[0x4d, 1],
        &[0x56, 0],
        &[],
        &[0x58],
        &[0x53, 0, 0],
    ];
    let mut counts = [0u32; 8];
    let caps = [30, 40, 15, 15, 30, 7, 8, 30]; // empty and unknown share the "other" counter
    let mut r = CallReader::new(0);
    let mut last = CallRead::Ignore;
    let mut sent = 0;
    'outer: while sent < 121 {
        for (i, k) in kinds.iter().enumerate() {
            if counts[i] < caps[i] && sent < 121 {
                counts[i] += 1;
                sent += 1;
                last = r.read(k, 0);
                if last == CallRead::Lost {
                    break 'outer;
                }
            }
        }
    }
    assert_eq!(sent, 121);
    assert_eq!(last, CallRead::Lost);
}

#[test]
fn sound_valid_and_playout_cal_020() {
    assert!(sound_valid(&msg::sound(&[0; 640])));
    assert_eq!(msg::sound(&[0; 640]).len(), 1281);
    assert!(!sound_valid(&[0x53, 0]));
    assert!(sound_valid(&msg::sound(&[0; 8000])));
    assert!(!sound_valid(&msg::sound(&[0; 8001])));
    assert_eq!(
        playout(0, 200),
        Play::Play {
            silence_first: true
        }
    );
    assert_eq!(playout(0, 280), Play::Drop);
    assert_eq!(
        playout(200, 40),
        Play::Play {
            silence_first: false
        }
    );
    assert_eq!(playout(201, 40), Play::Drop);
}

#[test]
fn n1_n2_stream_attempts_cal_008() {
    let mut r = StreamReconnect::default();
    assert_eq!(r.next_attempt(), Some(1)); // N1
    assert_eq!(r.next_attempt(), Some(2)); // attempt 1 failed; joined on 2
    assert_eq!(r.next_attempt(), Some(3)); // N2
    assert_eq!(r.next_attempt(), Some(4));
    assert_eq!(r.next_attempt(), Some(5));
    assert_eq!(r.next_attempt(), None); // the sixth drop: 5 in all
}

#[test]
fn cal_023_call_tries() {
    let mut t = CallTries::default();
    assert_eq!(t.next_attempt(), Some(1));
    assert_eq!(t.next_attempt(), Some(2));
    t.paired();
    assert_eq!(
        [
            t.next_attempt(),
            t.next_attempt(),
            t.next_attempt(),
            t.next_attempt()
        ],
        [Some(3), Some(4), Some(5), None]
    );
}

#[test]
fn call_sender_order_and_holds() {
    let mut s = CallSender::default();
    s.set_state(true, true);
    assert_eq!(s.next(0), None, "nothing before the devices (S.8)");
    s.devices_ready(0);
    s.sound.push(msg::sound(&[1; 640]));
    s.receipt_due();
    s.receipt_due();
    assert!(s.may_take_picture(0));
    s.picture_taken(&[0xff, 0xd8], 0);
    s.set_state(false, true);
    assert_eq!(
        s.next(0),
        Some(msg::state(false, true)),
        "newest State first"
    );
    assert_eq!(s.next(0).as_deref(), Some(msg::RECEIPT), "receipts joined");
    assert_eq!(
        s.next(0),
        None,
        "Sound and Video held until the friend was heard"
    );
    s.heard();
    assert_eq!(s.next(0).unwrap()[0], 0x53);
    assert_eq!(s.next(10).unwrap()[0], 0x56);
    assert!(!s.may_take_picture(100), "one Video on the way");
    assert_eq!(s.receipt_read(150), Some(140.0));
    assert!(s.may_take_picture(150));
    s.picture_taken(&[0xff, 0xd8], 150);
    assert!(!s.may_take_picture(200), "one waits");
    s.next(210);
    assert!(!s.may_take_picture(4_209));
    assert!(s.may_take_picture(4_210), "free 4 s after the send began");
    s.sent(5_000);
    assert_eq!(s.next(6_999), None);
    assert_eq!(s.next(7_000).as_deref(), Some(msg::ALIVE));
    s.new_connection(8_000);
    s.sound.push(msg::sound(&[1; 640]));
    assert_eq!(s.next(8_000), None, "new connection: not heard yet");
}

#[test]
fn sound_queue_pushes_out_oldest() {
    let mut q = SoundQueue::default();
    for i in 0..7 {
        q.push(vec![i]);
    }
    assert_eq!(q.len(), 6);
    assert_eq!(q.pop(), Some(vec![1]));
    q.clear();
    assert!(q.is_empty());
}

#[test]
fn cal_024_duration() {
    assert_eq!(duration_text(65), "1:05");
    assert_eq!(duration_text(0), "0:00");
    assert_eq!(duration_text(3600 + 61), "1:01:01");
}

#[test]
fn cal_003_badge_and_cal_010_activity() {
    assert_eq!(
        badge_text(&["Ann"], false, false).unwrap().0,
        "Ann is watching"
    );
    let (t, tip) = badge_text(&["Ann", "Bo"], true, true).unwrap();
    assert_eq!((t.as_str(), tip.as_str()), ("2 watching", "Ann, Bo"));
    assert_eq!(
        badge_text(&[], true, false).unwrap().0,
        "Waiting for viewers…"
    );
    assert_eq!(badge_text(&[], true, true).unwrap().0, "Reconnecting…");
    assert_eq!(badge_text(&[], false, false), None);
    assert_eq!(
        activity(true, 1, Some("Zoom")),
        Activity::Streaming { viewers: 1 }
    );
    assert_eq!(
        activity(false, 1, Some("Zoom")),
        Activity::InCall { app: "Zoom".into() }
    );
    assert_eq!(activity(true, 0, None), Activity::None);
}

#[test]
fn cal_001_cal_003_cal_012_p1_order() {
    let ok = StreamAsk {
        permit_open: true,
        identity: true,
        beam_on: true,
        capture_ok: true,
        ..Default::default()
    };
    assert_eq!(check_stream(&ok), Ok(()));
    assert_eq!(
        check_stream(&StreamAsk { viewers: 16, ..ok }),
        Err(Refusal::Full)
    );
    assert_eq!(
        check_stream(&StreamAsk {
            viewers: 16,
            beam_on: false,
            ..ok
        }),
        Err(Refusal::BeamOff)
    );
    assert_eq!(
        check_stream(&StreamAsk { busy: true, ..ok }),
        Err(Refusal::Busy)
    );
    assert_eq!(
        check_stream(&StreamAsk {
            permit_open: false,
            ..ok
        }),
        Err(Refusal::NotYet)
    );
    assert_eq!(
        Refusal::Full.text(true, "Ann").unwrap(),
        "The stream is full · 16 friends watch already"
    );
    let c = CallAsk {
        permit_open: true,
        identity: true,
        beam_on: true,
        ..Default::default()
    };
    assert_eq!(check_call(&c), Ok(()));
    assert_eq!(
        check_call(&CallAsk {
            call_exists: true,
            busy: true,
            ..c
        }),
        Err(Refusal::InCallAlready)
    );
    assert_eq!(
        Refusal::BeamOff.text(false, "Ann").unwrap(),
        "Turn on Beam to call"
    );
}

#[test]
fn cal_014_automatic_answers() {
    let ring = AutoAnswer {
        beam_on: true,
        ..Default::default()
    };
    assert_eq!(
        auto_call_answer(&ring),
        None,
        "a friend request does not count as busy"
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            call_exists: true,
            ..ring
        }),
        Some(0x01)
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            beam_on: false,
            call_exists: true,
            ..ring
        }),
        Some(0x02)
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            sound_missing: true,
            camera_missing: true,
            busy: true,
            ..ring
        }),
        Some(0x02)
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            sound_missing: true,
            ..ring
        }),
        None
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            card_refused: true,
            busy: true,
            ..ring
        }),
        Some(0x01)
    );
    assert_eq!(
        auto_call_answer(&AutoAnswer {
            card_refused: true,
            ..ring
        }),
        Some(0x02)
    );
}

#[test]
fn cal_016_crossing_calls_agree() {
    let a = [1u8; 91];
    let mut b = [1u8; 91];
    b[90] = 2;
    assert!(keep_own_call(&a, &b));
    assert!(!keep_own_call(&b, &a));
    assert_ne!(
        keep_own_call(&a, &b),
        keep_own_call(&b, &a),
        "exactly one side keeps its call"
    );
}

#[test]
fn p2_notes_dropped() {
    let mut seen = Seen::default();
    let s = [7u8; 16];
    assert!(note_dropped(true, 31, &s, &mut seen, 0));
    assert!(!note_dropped(false, 60, &s, &mut seen, 0));
    assert!(note_dropped(true, 0, &s, &mut seen, 1), "secret seen");
    assert!(
        !note_dropped(true, 0, &s, &mut seen, 11 * 60_000),
        "kept 11 minutes"
    );
    assert!(note_dropped(true, 0, &[1; 15], &mut seen, 0));
    for i in 0..70u8 {
        assert!(!note_dropped(true, 0, &[i + 100; 16], &mut seen, 0));
    }
}

#[test]
fn cal_031_wait_text() {
    assert_eq!(
        wait_text(false, "Ann", 0, 4_001),
        "You can call Ann again in 5 s"
    );
    assert_eq!(
        wait_text(true, "Ann", 0, 0),
        "You can stream to Ann again in 1 s"
    );
}

#[test]
fn v4_fps_line() {
    let mut f = FpsLine::default();
    assert_eq!(f.picture(0, 10, 10), None);
    for t in 1..20 {
        assert_eq!(f.picture(t * 100, 10, 10), None);
    }
    assert_eq!(
        f.picture(2000, 1280, 720).as_deref(),
        Some("10 fps · 1280×720")
    );
}

#[test]
fn cal_026_app_calls() {
    let r = |key: &str, since| Recorder {
        name: key.into(),
        key: key.into(),
        since,
    };
    let list = [r("chrome", 1), r("zoom", 5), r("holm", 0), r("notepad", 0)];
    let (got, kind) = pick(&list).unwrap();
    assert_eq!((got.key.as_str(), kind), ("zoom", AppKind::CallApp));
    assert_eq!(
        pick(&[r("firefox-esr", 3), r("google-chrome", 2)])
            .unwrap()
            .0
            .key,
        "google-chrome"
    );
    assert_eq!(classify("DISCORD"), Some(AppKind::CallApp));
    assert_eq!(
        classify("5319275A.WhatsAppDesktop_cv1g1gvanyjgm"),
        Some(AppKind::CallApp)
    );
    assert_eq!(classify("zoomit"), None);
    assert_eq!(linux_name("teams-for-linux"), "Teams");
    assert_eq!(pick(&[r("Holm", 0)]), None);
}

#[test]
fn x33_call_send_over_8_s_is_lost() {
    let mut s = CallSender::default();
    s.devices_ready(0);
    s.set_state(false, true);
    assert!(s.next(1000).is_some());
    assert!(!s.send_overdue(9000), "8 s exactly still waits");
    assert!(s.send_overdue(9001));
    s.sent(9000);
    assert!(!s.send_overdue(20_000), "nothing being written");
}
