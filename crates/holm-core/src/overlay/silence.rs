//! `notch-cards.md` part 3 `Silence` (step 15): the silence table and the quiet-hours reader. One file, one owner.

use crate::common::{Sender, Verdict};
use holm_view::cards::{CardKind, PopoutKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    P(PopoutKind),
    C(CardKind),
}

/// The quiet-hours settings.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Quiet {
    pub on: bool,
    pub from: String,
    pub until: String,
    pub vips: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Context {
    pub quiet: Quiet,
    pub muted: bool,
    pub fullscreen: bool,
    pub hidden_by_choice: bool,
}

/// One row: (quiet hours, mute pop-outs, fullscreen or hidden). `None` in the quiet column means "drop, except VIPs".
struct Row {
    quiet: Verdict,
    vip_apps: bool,
    vip_people: bool,
    mute: Verdict,
    hidden: Verdict,
}

const fn row(quiet: Verdict, mute: Verdict, hidden: Verdict) -> Row {
    Row {
        quiet,
        vip_apps: false,
        vip_people: false,
        mute,
        hidden,
    }
}

/// The silence table: an exhaustive `match`, so a kind without a row does not compile.
fn row_of(k: Kind) -> Row {
    use CardKind as C;
    use PopoutKind as P;
    use Verdict::*;
    match k {
        Kind::P(P::Message) => Row {
            quiet: DropCounted,
            vip_apps: true,
            vip_people: true,
            mute: DropCounted,
            hidden: DropCounted,
        },
        Kind::P(P::OtherApp) => Row {
            quiet: DropUncounted,
            vip_apps: false,
            vip_people: true,
            mute: DropUncounted,
            hidden: DropUncounted,
        },
        Kind::P(P::ChatLine | P::ChatReaction | P::ChatReacted | P::ChatAdded)
        | Kind::C(C::Message) => row(Show, Show, DropCounted),
        Kind::P(P::FriendLine) | Kind::C(C::FriendRequest) => row(Show, Show, DropCounted),
        Kind::C(C::FileOffer) => row(Show, Show, Decline),
        Kind::C(C::PhoneQuestion) => row(Show, Show, Wait),
        Kind::P(P::TransferLine) | Kind::C(C::Transfer) => row(Show, Show, Show),
        Kind::C(C::StreamOffer) => row(Show, Show, Decline),
        Kind::C(C::Call) => row(ShowNoSound, Show, Decline),
        Kind::C(C::CallWait) => row(Show, Show, Show),
        Kind::C(C::TimerDone | C::Reminder) => row(Show, Show, Wait),
        Kind::C(C::DiskWarning | C::SaveFailed | C::WipeFailed) => row(Show, Show, Wait),
        Kind::P(P::UsbLine | P::DownloadLine) | Kind::C(C::DownloadDone | C::Usb) => {
            row(Show, Show, RunOutUnseen)
        }
        Kind::P(P::CallEnded | P::SleepTimer)
        | Kind::C(C::CodeOffer | C::CopyOffer | C::CallInfo) => row(Show, Show, DropUncounted),
        Kind::P(P::UpdateOffer) => row(Show, Show, DropUncounted),
        Kind::P(P::UpdateNote) => row(Show, Show, DropUncounted),
        Kind::P(P::Shortcut) => row(Show, Show, Wait),
        Kind::C(C::FirstStart | C::StoreOffer) => row(Show, Show, Wait),
        Kind::C(C::AiConsent) => row(Show, Show, Wait),
        Kind::P(P::Wave | P::Achievement | P::Status | P::ToolLine)
        | Kind::C(C::Achievement | C::Screenshot | C::Dictation) => row(Show, Show, DropUncounted),
    }
}

/// Step 15.1. `minute` is the local minute of the day.
pub fn decide(k: Kind, sender: Option<&Sender>, minute: u32, c: &Context) -> Verdict {
    let r = row_of(k);
    if (c.fullscreen || c.hidden_by_choice) && r.hidden != Verdict::Show {
        return r.hidden;
    }
    if c.muted && r.mute != Verdict::Show {
        return r.mute;
    }
    if quiet_now(&c.quiet, minute) && r.quiet != Verdict::Show {
        let vip = sender.is_some_and(|s| {
            c.quiet.vips.iter().any(|v| {
                (r.vip_apps && matches_app(v, s.app.as_deref()))
                    || (r.vip_people && matches_who(v, &s.title))
            })
        });
        if !vip {
            return r.quiet;
        }
    }
    Verdict::Show
}

/// `h:mm` or `hh:mm`, blanks allowed; minutes exactly two digits.
pub fn read_time(s: &str) -> Option<u32> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let (h, m) = s.split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Step 15.2.
pub fn quiet_now(q: &Quiet, t: u32) -> bool {
    if !q.on {
        return false;
    }
    let (Some(from), Some(until)) = (read_time(&q.from), read_time(&q.until)) else {
        return false;
    };
    if from < until {
        from <= t && t < until
    } else if from > until {
        t >= from || t < until
    } else {
        false
    }
}

fn matches_app(entry: &str, app: Option<&str>) -> bool {
    match (entry.strip_prefix("app:"), app) {
        (Some(k), Some(a)) => !k.is_empty() && k.to_lowercase() == a.to_lowercase(),
        _ => false,
    }
}

/// `who:<name>`: whole words anywhere in the title, any case and alphabet, literal.
pub fn matches_who(entry: &str, title: &str) -> bool {
    let Some(name) = entry.strip_prefix("who:") else {
        return false;
    };
    let name: Vec<char> = name.to_lowercase().chars().collect();
    if name.is_empty() {
        return false;
    }
    let t: Vec<char> = title.to_lowercase().chars().collect();
    if t.len() < name.len() {
        return false;
    }
    (0..=t.len() - name.len()).any(|i| {
        t[i..i + name.len()] == name[..]
            && (i == 0 || !t[i - 1].is_alphanumeric())
            && t.get(i + name.len()).is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Step 15.4: up to 8 unread senders (newest first, once ignoring case), then everyone chosen before.
pub fn recent(unread_senders: &[String], vips: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let has = |out: &Vec<String>, n: &str| out.iter().any(|o| o.to_lowercase() == n.to_lowercase());
    for s in unread_senders {
        if out.len() == 8 {
            break;
        }
        if !s.is_empty() && !has(&out, s) {
            out.push(s.clone());
        }
    }
    for v in vips {
        if let Some(n) = v.strip_prefix("who:")
            && !n.is_empty()
            && !has(&out, n)
        {
            out.push(n.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use CardKind as C;
    use PopoutKind as P;
    use Verdict::*;

    fn ctx(fs: bool, muted: bool, quiet: bool) -> Context {
        Context {
            quiet: Quiet {
                on: quiet,
                from: "0:00".into(),
                until: "23:59".into(),
                vips: vec!["app:WhatsApp".into(), "who:Lena".into()],
            },
            muted,
            fullscreen: fs,
            hidden_by_choice: false,
        }
    }

    /// NTF-028: every kind in every one of the 8 combinations gives the verdict of 15.1.
    #[test]
    fn every_kind_in_every_column() {
        let kinds: Vec<Kind> = P::ALL
            .iter()
            .map(|&k| Kind::P(k))
            .chain(C::ALL.iter().map(|&k| Kind::C(k)))
            .collect();
        for k in kinds {
            let r = row_of(k);
            for bits in 0..8u8 {
                let (fs, mu, qu) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
                let want = [(fs, r.hidden), (mu, r.mute), (qu, r.quiet)]
                    .into_iter()
                    .find(|&(on, v)| on && v != Show)
                    .map_or(Show, |(_, v)| v);
                assert_eq!(decide(k, None, 600, &ctx(fs, mu, qu)), want, "{k:?} {bits}");
                let mut c = ctx(false, mu, qu);
                c.hidden_by_choice = fs;
                assert_eq!(decide(k, None, 600, &c), want, "{k:?} hidden {bits}");
            }
        }
        assert_eq!(
            decide(Kind::C(C::Call), None, 600, &ctx(false, false, true)),
            ShowNoSound
        );
        assert_eq!(
            decide(Kind::C(C::Call), None, 600, &ctx(true, false, true)),
            Decline
        );
        assert_eq!(
            decide(
                Kind::C(C::DownloadDone),
                None,
                600,
                &ctx(true, false, false)
            ),
            RunOutUnseen
        );
    }

    /// NTF-010: a VIP message while muted is still dropped and counted.
    #[test]
    fn vips() {
        let lena = Sender {
            app: Some("Signal".into()),
            title: "Lena".into(),
        };
        let helena = Sender {
            app: Some("Signal".into()),
            title: "Helena".into(),
        };
        let wa = Sender {
            app: Some("whatsapp".into()),
            title: "Max".into(),
        };
        let q = ctx(false, false, true);
        assert_eq!(decide(Kind::P(P::Message), Some(&lena), 600, &q), Show);
        assert_eq!(
            decide(Kind::P(P::Message), Some(&helena), 600, &q),
            DropCounted
        );
        assert_eq!(decide(Kind::P(P::Message), Some(&wa), 600, &q), Show);
        assert_eq!(
            decide(Kind::P(P::OtherApp), Some(&wa), 600, &q),
            DropUncounted
        );
        assert_eq!(decide(Kind::P(P::OtherApp), Some(&lena), 600, &q), Show);
        assert_eq!(
            decide(
                Kind::P(P::Message),
                Some(&lena),
                600,
                &ctx(false, true, true)
            ),
            DropCounted
        );
    }

    #[test]
    fn who_matching() {
        assert!(matches_who("who:Lena", "Lena Meier"));
        assert!(matches_who("who:lena", "Chat with LENA!"));
        assert!(!matches_who("who:Lena", "Helena"));
        assert!(!matches_who("who:Lena", "Lena2"));
        assert!(matches_who("who:Ölaf", "öLAF: hi"));
        assert!(matches_who("who:Мария", "мария пишет"));
        assert!(!matches_who("who:", "anything"));
        assert!(!matches_who("vip:Lena", "Lena"));
        assert!(matches_who("who:a.b", "x a.b y"));
        assert!(!matches_who("who:a.b", "x aXb y"));
    }

    /// NTF-011: 22:00 silent, 07:00 shows; "late" ignored.
    #[test]
    fn quiet_hours() {
        let q = |f: &str, u: &str| Quiet {
            on: true,
            from: f.into(),
            until: u.into(),
            vips: vec![],
        };
        let n = q("22:00", "07:00");
        assert!(quiet_now(&n, 22 * 60));
        assert!(quiet_now(&n, 3 * 60));
        assert!(!quiet_now(&n, 7 * 60));
        assert!(!quiet_now(&n, 21 * 60 + 59));
        assert!(quiet_now(&q(" 9:05 ", "10:00"), 9 * 60 + 5));
        assert!(!quiet_now(&q("late", "07:00"), 3 * 60));
        assert!(!quiet_now(&q("22:0", "07:00"), 23 * 60));
        assert!(!quiet_now(&q("24:00", "07:00"), 3 * 60));
        assert!(!quiet_now(&q("7:00", "07:00"), 7 * 60));
        let mut off = n.clone();
        off.on = false;
        assert!(!quiet_now(&off, 23 * 60));
        assert_eq!(read_time("09:60"), None);
        assert_eq!(read_time("123:00"), None);
    }

    #[test]
    fn recent_people() {
        let s: Vec<String> = ["Ana", "ana", "Bo", "C", "D", "E", "F", "G", "H", "I"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let r = recent(&s, &["who:Zed".into(), "who:bo".into(), "app:x".into()]);
        assert_eq!(r, ["Ana", "Bo", "C", "D", "E", "F", "G", "H", "Zed"]);
    }
}
