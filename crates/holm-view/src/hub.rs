//! Setting drafts, the profile draft and the closing question of the Holm window
//! (view-models.md, steps D1 and D3, and the state tables).

use std::collections::BTreeMap;

/// `PictureChange` of `Hub::Apply`: a candidate number, or remove the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureChange {
    Use(u32),
    Remove,
}

/// The profile draft of `Hub::Apply`; an absent field is unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileDraft {
    pub picture: Option<PictureChange>,
    pub name: Option<String>,
    pub status: Option<String>,
    /// `Some(None)` clears the chosen colour (FRD-016).
    pub colour: Option<Option<u8>>,
}

impl ProfileDraft {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// The payload of one `Hub::Apply(Vec<(SettingName, bool)>, Option<ProfileDraft>)`.
pub type Apply<S> = (Vec<(S, bool)>, Option<ProfileDraft>);

/// The real profile values of the profile view that the draft is laid over.
#[derive(Clone, Copy, Debug)]
pub struct RealProfile<'a> {
    pub name: &'a str,
    pub status: &'a str,
    pub colour: Option<u8>,
}

/// `SettingDrafts` of the State table: staged switches and the profile draft.
/// `S` is the hub's `SettingName`.
#[derive(Debug)]
pub struct SettingDrafts<S> {
    staged: BTreeMap<S, bool>,
    profile: ProfileDraft,
    last_candidate: u32,
}

impl<S> Default for SettingDrafts<S> {
    fn default() -> Self {
        Self {
            staged: BTreeMap::new(),
            profile: ProfileDraft::default(),
            last_candidate: 0,
        }
    }
}

impl<S: Ord + Copy> SettingDrafts<S> {
    /// *Apply* is active only while a draft exists (D3.4).
    pub fn any(&self) -> bool {
        !self.staged.is_empty() || !self.profile.is_empty()
    }

    pub fn profile(&self) -> &ProfileDraft {
        &self.profile
    }

    /// What the row shows: the draft where one exists, else the real value (D1).
    pub fn shown(&self, row: S, real: bool) -> bool {
        self.staged.get(&row).copied().unwrap_or(real)
    }

    /// D3.1: a flip stages; a value equal to the real one removes the draft.
    pub fn flip(&mut self, row: S, value: bool, real: bool) {
        if value == real {
            self.staged.remove(&row);
        } else {
            self.staged.insert(row, value);
        }
    }

    /// D1: a view brought real values; drafts equal to them are dropped.
    pub fn view(&mut self, real: impl Fn(S) -> bool) {
        self.staged.retain(|r, v| *v != real(*r));
    }

    /// D3.3: *Reset to defaults* confirmed, for every switch row `(row, default, real)`
    /// of the seven draft pages in `HubView`, hidden rows included. Never the profile.
    pub fn reset(&mut self, rows: impl IntoIterator<Item = (S, bool, bool)>) {
        for (row, default, real) in rows {
            self.flip(row, default, real);
        }
    }

    /// D3.1 and D1: name typed. `clean` is the core's cleaning and cutting (`friends.md` F1).
    pub fn name(&mut self, typed: &str, real: &RealProfile<'_>, clean: impl Fn(&str) -> String) {
        self.profile.name = (clean(typed) != clean(real.name)).then(|| typed.to_owned());
    }

    pub fn status(&mut self, typed: &str, real: &RealProfile<'_>, clean: impl Fn(&str) -> String) {
        self.profile.status = (clean(typed) != clean(real.status)).then(|| typed.to_owned());
    }

    pub fn colour(&mut self, colour: Option<u8>, real: &RealProfile<'_>) {
        self.profile.colour = (colour != real.colour).then_some(colour);
    }

    /// D1 for the profile: a new real profile drops drafts it equals.
    pub fn profile_view(&mut self, real: &RealProfile<'_>, clean: impl Fn(&str) -> String) {
        if self
            .profile
            .name
            .as_deref()
            .is_some_and(|n| clean(n) == clean(real.name))
        {
            self.profile.name = None;
        }
        if self
            .profile
            .status
            .as_deref()
            .is_some_and(|s| clean(s) == clean(real.status))
        {
            self.profile.status = None;
        }
        if self.profile.colour == Some(real.colour) {
            self.profile.colour = None;
        }
    }

    /// D3.2: the profile view's candidate number. A number not seen before stages `Use`.
    pub fn candidate(&mut self, number: u32) -> bool {
        if number > self.last_candidate {
            self.last_candidate = number;
            self.profile.picture = Some(PictureChange::Use(number));
            true
        } else {
            false
        }
    }

    pub fn remove_picture(&mut self) {
        self.profile.picture = Some(PictureChange::Remove);
    }

    /// D3.4: one `Hub::Apply` with every staged switch and the profile draft; clears the drafts.
    /// `last_candidate` stays, so the same candidate is not staged again.
    pub fn apply(&mut self) -> Option<Apply<S>> {
        if !self.any() {
            return None;
        }
        let rows = std::mem::take(&mut self.staged).into_iter().collect();
        let profile = std::mem::take(&mut self.profile);
        Some((rows, (!profile.is_empty()).then_some(profile)))
    }
}

/// What the closing question waits to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Close,
    Restart,
}

/// An answer to "Unapplied changes".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    KeepEditing,
    Discard,
    ApplyAndClose,
}

/// What the UI does next.
#[derive(Debug, PartialEq)]
pub enum Outcome<S> {
    /// Nothing more; the window stays open.
    Stay,
    /// Show "Unapplied changes" (*Keep editing*, *Discard*, *Apply and close*).
    Ask,
    /// Send this first (when any), then close the window or restart.
    Done(Option<Apply<S>>, After),
}

/// The open Holm window's drafts with its closing question (state table of the Holm window).
/// Created when the window opens; dropping it drops every draft (D3.6).
#[derive(Debug)]
pub struct HubWindow<S> {
    pub drafts: SettingDrafts<S>,
    asking: Option<After>,
}

impl<S> Default for HubWindow<S> {
    fn default() -> Self {
        Self {
            drafts: SettingDrafts::default(),
            asking: None,
        }
    }
}

impl<S: Ord + Copy> HubWindow<S> {
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Close, Esc, back with no page (`after = Close`) or *Restart now* (`after = Restart`).
    pub fn request(&mut self, after: After) -> Outcome<S> {
        if self.asking.is_some() {
            return Outcome::Stay;
        }
        if self.drafts.any() {
            self.asking = Some(after);
            Outcome::Ask
        } else {
            Outcome::Done(None, after)
        }
    }

    pub fn answer(&mut self, answer: Answer) -> Outcome<S> {
        let Some(after) = self.asking.take() else {
            return Outcome::Stay;
        };
        match answer {
            Answer::KeepEditing => Outcome::Stay,
            Answer::Discard => {
                self.drafts = SettingDrafts::default();
                Outcome::Done(None, after)
            }
            Answer::ApplyAndClose => Outcome::Done(self.drafts.apply(), after),
        }
    }
}
