//! The `friends` area of `friends.md`: the pure parts of the Book, Presence, Profile and Devices. The event
//! handler around them (facts, timers, disk) is wired by the core's `friends` area.

mod book;
mod codes;
mod devices;
mod face;
mod presence;

pub use book::{
    InRequest, Incoming, Invite, OutRequest, OutState, proof_time_ok, same_name, shown_code,
};
pub use codes::{
    Copied, FEEDBACK_SECS, Outcome, Typed, can_add, invite_message, long_result, typed,
};
pub use devices::{Device, Devices};
pub use face::{
    BADGES, Badge, COLOURS, badge, clean_profile, default_face, profile_hash, short_key,
};
pub use presence::{Doing, Limiter, Presence, activity, is_sign_of_life};
