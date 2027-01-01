//! Codes typed into *Add a friend* (C5) and their result lines (C5, C10).

use holm_wire::code::{self, FriendCard};

/// C5: what the typed text is, checked in the order of the step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    NoCode,
    /// A long code whose server fails the check (6.4).
    Refused,
    OwnLong,
    OwnInvite,
    /// A long code of a blocked key: asks as B4 does.
    Blocked(FriendCard),
    /// A long code of a friend: nothing changes.
    Friend(FriendCard),
    /// C10: send a request without proof.
    Long(FriendCard),
    /// C6: an invite code, in its written form.
    Invite(String),
}

/// C5. `is_blocked` and `is_friend` take a canonical key; `invites` are the own `FriendInvites` codes.
pub fn typed(
    text: &str,
    own_key: &str,
    invites: &[String],
    server_ok: &dyn Fn(&str) -> bool,
    is_blocked: &dyn Fn(&str) -> bool,
    is_friend: &dyn Fn(&str) -> bool,
) -> Typed {
    // Long code first (case-sensitive), read without the server check so a refused server is its own result.
    if let Some(card) = code::read(text, &|_| true) {
        if code::read(text, server_ok).is_none() {
            return Typed::Refused;
        }
        let key = card.key.as_str();
        return if key == own_key {
            Typed::OwnLong
        } else if is_blocked(key) {
            Typed::Blocked(card)
        } else if is_friend(key) {
            Typed::Friend(card)
        } else {
            Typed::Long(card)
        };
    }
    match holm_wire::find_invite_code(text, false) {
        None => Typed::NoCode,
        Some(c) if invites.contains(&c) => Typed::OwnInvite,
        Some(c) => Typed::Invite(c),
    }
}

/// C5: *Add friend* and Enter work from 10 characters and while no add is running.
pub fn can_add(text: &str, running: bool) -> bool {
    !running && text.chars().count() >= 10
}

impl Typed {
    /// The line under the field for the results that end at once (2.10.1 texts); `None` goes on.
    pub fn line(&self) -> Option<String> {
        Some(match self {
            Typed::NoCode => {
                "That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ.".to_owned()
            }
            Typed::Refused => "That code isn't valid.".to_owned(),
            Typed::OwnLong => "That's your own friend code.".to_owned(),
            Typed::OwnInvite => "That's your own code: send it to a friend.".to_owned(),
            Typed::Friend(c) => format!("{} is already your friend.", c.name),
            Typed::Blocked(_) | Typed::Long(_) | Typed::Invite(_) => return None,
        })
    }
}

/// C10: how a request typed as a long code ended within 25 s of its `Posted`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Yes,
    No,
    Waiting,
}

/// C10 result lines (2.10.1).
pub fn long_result(name: &str, o: Outcome) -> String {
    match o {
        Outcome::Yes => format!("You and {name} are now friends."),
        Outcome::No => format!("{name} declined."),
        Outcome::Waiting => {
            format!("Request sent to {name}. You'll be friends once they accept it in their notch.")
        }
    }
}

/// C3: the invite message copied by *Copy invite message*.
pub fn invite_message(code: &str) -> String {
    format!("Add me as a friend on Holm: {code} (get Holm at holmnotch.ch)")
}

/// C3: the line under the code after a copy; it comes back 3 s after the last copy (`FeedbackBack`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    Code,
    Message,
    Long,
    Busy,
}

pub const FEEDBACK_SECS: i64 = 3;

impl Copied {
    pub fn line(self) -> &'static str {
        match self {
            Copied::Code => "Code copied",
            Copied::Message => "Message copied: paste it into any chat",
            Copied::Long => "Long friend code copied",
            Copied::Busy => "The clipboard is busy, try again",
        }
    }
}
