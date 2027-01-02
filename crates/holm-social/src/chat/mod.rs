//! Area `chat` (`chat.md`): the Book, the Outbox with the recipient pace, the Inbox rules and the groups. The
//! handler that wires them to facts, the disk and the relay lives in the core `chat` area.

pub mod book;
pub mod groups;
pub mod inbox;
pub mod outbox;
pub mod pace;
pub mod reactions;

pub use holm_data::chats::{Chats, Group, Member, Message, State as FileState};

/// Seven days: the 7-day retry (O2) and the relay's keep time (*Recipient pace*).
pub const WEEK: i64 = 604_800;

/// The conversation key of a group (`formats-files.md` 6.2).
pub fn group_key(id: &str) -> String {
    format!("group:{id}")
}
