//! The `calls` area of `streams-and-calls.md` (streams and video calls are one area, `crates.md` M1): the message
//! format and readers of `formats-streams.md`, the send order and queues of a call, reconnect attempt numbers, the
//! calls in other apps (X) and the pure decisions of the Desk. Times are milliseconds of a monotonic clock.

mod apps;
mod desk;
mod send;
mod wire;

pub use apps::{AppKind, Recorder, classify, linux_name, pick};
pub use desk::{
    Activity, AutoAnswer, CallAsk, FpsLine, Refusal, Seen, StreamAsk, activity, auto_call_answer,
    badge_text, check_call, check_stream, duration_text, keep_own_call, note_dropped, wait_text,
};
pub use send::{CallSender, CallTries, Play, SoundQueue, StreamReconnect, playout};
pub use wire::{
    Answer, CallRead, CallReader, First, StreamerRead, StreamerReader, ViewerRead, ViewerReader,
    first_message, msg, sound_valid,
};
