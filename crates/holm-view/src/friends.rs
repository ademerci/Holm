//! `FriendsView` of `friends.md` *Views*: every member is present while its page shows; texts are finished.

/// F5: initials on the name colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub initials: String,
    pub colour: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddState {
    NeedsBeam,
    /// The identity page's line (`None` before one shows) and whether *Try again* shows.
    NoIdentity {
        line: Option<Line>,
        try_again: bool,
    },
    Ready,
}

/// An "added you" offer (*Add back*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub key: String,
    pub face: Face,
    pub name: String,
}

/// An incoming request (*Accept*, *Decline*); `warning` as R4.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub id: String,
    pub face: Face,
    pub name: String,
    pub warning: Option<String>,
}

/// An own request (*Withdraw*).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub id: String,
    pub face: Face,
    pub name: String,
    pub line: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
}

/// The lists, state and code area of *Add a friend*.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddView {
    pub state: AddState,
    pub code: Option<String>,
    /// Feedback or reason under the code; `None` with a code: the view writes the expiry from `expires` in local time.
    pub under_code: Option<Line>,
    pub expires: Option<i64>,
    pub copy_on: bool,
    /// *Revoke and renew*: text and whether it can be clicked.
    pub renew: (String, bool),
    pub busy: bool,
    pub result: Option<Line>,
    /// Rises when a typed code was accepted (C5): the field empties.
    pub taken: u32,
    pub offers: Vec<Person>,
    pub incoming: Vec<Incoming>,
    pub sent: Vec<Sent>,
}

/// B3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub key: String,
    pub name: String,
}

/// A friend's activity on *Active now* (HUB-027); `since` is "just now", "for 12 min" or "for 1 h 5 min".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityLine {
    pub kind: String,
    pub label: String,
    pub title: String,
    pub detail: Option<String>,
    pub since: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendRow {
    pub key: String,
    pub face: Face,
    pub name: String,
    pub status: String,
    pub activity: Option<ActivityLine>,
    pub can_stream: bool,
}

/// A group with its title ("Active now — 2"); empty groups are left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub rows: Vec<FriendRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Empty {
    pub title: String,
    pub text: String,
    pub add_button: bool,
}

/// *Active now* (FRD-015, HUB-027).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveView {
    pub headline: String,
    pub subline: String,
    pub groups: Vec<Group>,
    pub empty: Option<Empty>,
}

/// F2: the picked picture waiting for *Apply*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub number: u32,
    pub pixels: u64,
}

/// The real profile values (F1); the editor previews its own changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileView {
    pub face: Face,
    pub name: String,
    pub status: String,
    pub colour: Option<String>,
    pub has_picture: bool,
    pub account_name: String,
    pub candidate: Option<Candidate>,
    pub note: Option<Line>,
}

/// I3's choice page (or its "making" / "not ready" / failed forms), in place of the friends pages' content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityView {
    pub message: String,
    pub cause: Option<String>,
    pub retry: bool,
    pub take_account: bool,
    pub make_new: bool,
}

/// The first open question (hub S4 queue); `no: None` has one button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub id: u32,
    pub title: String,
    pub text: String,
    pub yes: String,
    pub no: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendsView {
    pub add: Option<AddView>,
    pub active: Option<ActiveView>,
    pub blocked: Option<Vec<Blocked>>,
    pub profile: Option<ProfileView>,
    pub identity: Option<IdentityView>,
    pub question: Option<Question>,
}
