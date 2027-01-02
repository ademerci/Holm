//! Inbox rules of `chat.md` I3 and I4.

use holm_wire::note::Kind;

/// I4: the shown time, `T` held between arrival minus 600 s and arrival; an own copy takes the smaller of `T` and
/// arrival.
pub fn shown_time(t: i64, arrival: i64, own: bool) -> i64 {
    if own {
        t.min(arrival)
    } else {
        t.clamp(arrival - 600, arrival)
    }
}

/// I4: a chat note of a friend with relay age at most 30 s is a sign of life (`ChatHeard`). A negative age is 0.
pub fn sign_of_life(kind: Kind, relay_age: i64, from_friend: bool) -> bool {
    let chat = matches!(
        kind,
        Kind::Chat
            | Kind::React
            | Kind::ChatEdit
            | Kind::GroupChat
            | Kind::GroupReact
            | Kind::GroupChatEdit
            | Kind::GroupLeave
            | Kind::GroupInvite
    );
    from_friend && chat && relay_age.max(0) <= 30
}

/// I4 with open point 6: a group member who is not a friend is heard by any note that opens and did not wait.
pub fn member_heard(waited: bool) -> bool {
    !waited
}

/// I3 `chat-edit`: the edit is taken only if the message was written by that sender.
pub fn may_edit(
    message_mine: bool,
    message_sender: Option<&str>,
    editor: &str,
    editor_is_me: bool,
) -> bool {
    if editor_is_me {
        message_mine
    } else {
        !message_mine && message_sender.is_none_or(|s| s == editor)
    }
}

/// Reactions per group message (I3).
pub const MAX_GROUP_REACTIONS: usize = 16;
