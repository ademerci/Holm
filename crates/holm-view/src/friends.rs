//! `FriendsView` of `friends.md` *Views*: every member is present while its page shows; texts are finished.

/// F5: initials on the name colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub initials: String,
    pub colour: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddState {
    NeedsBeam,
    NoIdentity,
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

/// The lists and state of *Add a friend*; the code, its line and the field result come as their own updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddView {
    pub state: AddState,
    pub busy: bool,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FriendsView {
    pub add: Option<AddView>,
    pub blocked: Option<Vec<Blocked>>,
}
