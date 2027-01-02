//! The Book (`chat.md` B2, P1): placing messages, the 300 limit, unread counts.

use super::{Chats, Message};
use holm_data::chats::MAX_MESSAGES;

/// Own messages that may wait per conversation (B2, *proposal*).
pub const MAX_WAITING: usize = 250;

/// What placing did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    /// A message with the same id (letter for letter) is there: nothing changed.
    Repeat,
    /// Added; `dropped` is the id of the oldest message that went for it.
    Added { dropped: Option<String> },
}

/// The conversations, groups, left groups and unread counts in memory (the content of `chats.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book(pub Chats);

impl Book {
    pub fn conversation(&self, key: &str) -> Option<&Vec<Message>> {
        self.0.chats.iter().find(|(k, _)| k == key).map(|(_, m)| m)
    }

    pub fn conversation_mut(&mut self, key: &str) -> &mut Vec<Message> {
        if let Some(i) = self.0.chats.iter().position(|(k, _)| k == key) {
            return &mut self.0.chats[i].1;
        }
        self.0.chats.push((key.to_owned(), Vec::new()));
        &mut self.0.chats.last_mut().expect("just pushed").1
    }

    pub fn unread(&self, key: &str) -> i32 {
        self.0
            .unread
            .iter()
            .find(|(k, _)| k == key)
            .map_or(0, |(_, n)| *n)
    }

    pub fn set_unread(&mut self, key: &str, n: i32) {
        self.0.unread.retain(|(k, _)| k != key);
        if n != 0 {
            self.0.unread.push((key.to_owned(), n));
        }
    }

    /// B2. `busy(id)` is true for an own message that is `Held` or `Posting`: it never goes for the limit.
    /// `seen` is true when the conversation is open, `Front` and not `Locked` (no unread count then).
    pub fn place(
        &mut self,
        key: &str,
        msg: Message,
        seen: bool,
        busy: &dyn Fn(&str) -> bool,
    ) -> Placed {
        let mine = msg.mine;
        let list = self.conversation_mut(key);
        if list.iter().any(|m| m.id == msg.id) {
            return Placed::Repeat;
        }
        let mut dropped = None;
        if list.len() >= MAX_MESSAGES
            && let Some(i) = list.iter().position(|m| !(m.mine && busy(&m.id)))
        {
            dropped = Some(list.remove(i).id);
        }
        // By shown time; the same second keeps the order of arrival.
        let at = list
            .iter()
            .rposition(|m| m.sent <= msg.sent)
            .map_or(0, |i| i + 1);
        list.insert(at, msg);
        if !mine && !seen {
            let n = self.unread(key).saturating_add(1);
            self.set_unread(key, n);
        }
        Placed::Added { dropped }
    }
}

/// Unread count as the list shows it (P1): up to "99+".
pub fn unread_text(n: i32) -> Option<String> {
    match n {
        ..=0 => None,
        1..=99 => Some(n.to_string()),
        _ => Some("99+".to_owned()),
    }
}

/// B2: whether `typed` more parts may be added while `waiting` own messages wait ("Too many messages are still
/// waiting." otherwise).
pub fn room_for(waiting: usize, typed: usize) -> bool {
    waiting + typed <= MAX_WAITING
}
