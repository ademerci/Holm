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

/// One question inside the window (`hub.md` S4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// "Unapplied changes" (S5.3), before a close or a restart.
    Unapplied(After),
    /// "Reset settings?" (S5.4).
    Reset,
    /// "Replace the design “{name}”?" (S4.6); the core carries it.
    Replace(String),
    /// The open question of another area, carried by that area's view: its area and subject.
    Area(&'static str, String),
}

impl Question {
    /// The UI's own questions are dropped at the window's or the program's end (S4.4).
    pub fn own(&self) -> bool {
        matches!(self, Question::Unapplied(_) | Question::Reset)
    }
}

/// The one queue of S4: the first is shown; two of the same kind and subject are kept once.
#[derive(Debug, Default)]
pub struct Questions {
    queue: std::collections::VecDeque<Question>,
}

impl Questions {
    pub fn push(&mut self, q: Question) {
        if !self.queue.contains(&q) {
            self.queue.push_back(q);
        }
    }
    pub fn shown(&self) -> Option<&Question> {
        self.queue.front()
    }
    /// The shown one was answered or dismissed; the next one shows.
    pub fn done(&mut self) -> Option<Question> {
        self.queue.pop_front()
    }
    /// An area's question left its view (answered elsewhere).
    pub fn gone(&mut self, q: &Question) {
        self.queue.retain(|x| x != q);
    }
    /// The window or the program ends: the UI's own questions are dropped, which is "no".
    pub fn end(&mut self) {
        self.queue.retain(|q| !q.own());
    }
}

/// What a key or button of the window asks the UI to do (S3.4, S4, S5.3, S5.4).
#[derive(Debug, PartialEq)]
pub enum Do<S> {
    Nothing,
    /// Send `Close` (after `Apply`, when any).
    Close(Option<Apply<S>>),
    /// Send `Restart` (after `Apply`, when any).
    Restart(Option<Apply<S>>),
}

/// The UI store of the open window: drafts, the questions and their answers (S5.1 to S5.4), tested without a window.
#[derive(Debug)]
pub struct HubStore<S> {
    pub drafts: SettingDrafts<S>,
    pub questions: Questions,
    /// "Restart Holm to apply your changes." with *Restart now* (S6.7): only a language choice sets it, leaving the
    /// page hides it.
    pub restart_banner: bool,
}

impl<S> Default for HubStore<S> {
    fn default() -> Self {
        Self {
            drafts: SettingDrafts::default(),
            questions: Questions::default(),
            restart_banner: false,
        }
    }
}

impl<S: Ord + Copy> HubStore<S> {
    fn finish(after: After, apply: Option<Apply<S>>) -> Do<S> {
        match after {
            After::Close => Do::Close(apply),
            After::Restart => Do::Restart(apply),
        }
    }

    /// Cross, Esc, back with no history, Alt+F4 (`After::Close`) or *Restart now* (`After::Restart`).
    /// Esc with a question shown dismisses it instead (S3.4).
    pub fn request(&mut self, after: After) -> Do<S> {
        if self.questions.shown().is_some() {
            return Do::Nothing;
        }
        if self.drafts.any() {
            self.questions.push(Question::Unapplied(after));
            Do::Nothing
        } else {
            Self::finish(after, None)
        }
    }

    /// Esc on a shown question: dismissed without a choice; the caller sends an area's dismiss intent.
    pub fn escape(&mut self) -> Option<Question> {
        self.questions.done()
    }

    /// A button of "Unapplied changes".
    pub fn answer(&mut self, a: Answer) -> Do<S> {
        let Some(Question::Unapplied(after)) = self.questions.shown().cloned() else {
            return Do::Nothing;
        };
        self.questions.done();
        match a {
            Answer::KeepEditing => Do::Nothing,
            Answer::Discard => {
                self.drafts = SettingDrafts::default();
                Self::finish(after, None)
            }
            Answer::ApplyAndClose => Self::finish(after, self.drafts.apply()),
        }
    }

    /// A language was clicked on the Language page (the UI also sends `SetLanguage`).
    pub fn language_chosen(&mut self) {
        self.restart_banner = true;
    }

    /// The page was left.
    pub fn page_left(&mut self) {
        self.restart_banner = false;
    }

    /// *Reset to defaults* pressed: the question.
    pub fn ask_reset(&mut self) {
        self.questions.push(Question::Reset);
    }

    /// "Reset settings?" answered; `rows` as `SettingDrafts::reset`.
    pub fn answer_reset(&mut self, confirm: bool, rows: impl IntoIterator<Item = (S, bool, bool)>) {
        if self.questions.shown() == Some(&Question::Reset) {
            self.questions.done();
            if confirm {
                self.drafts.reset(rows);
            }
        }
    }
}

/// One switch row of a settings page as the view carries it (`hub.md` *Inputs and outputs*, `HubView`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowView {
    pub name: crate::rows::SettingName,
    pub title: String,
    pub help: String,
    pub icon: u32,
    pub real: bool,
    pub default: bool,
    pub needs_click: bool,
    pub disabled: Option<&'static str>,
    /// A `Jelly` row that does not show: in the view so that *Reset* stages it.
    pub hidden: bool,
}

/// One tile of the Achievements page (S8.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileView {
    pub title: &'static str,
    pub description: &'static str,
    pub colour: u32,
    pub icon: u32,
    /// "Unlocked 2 Jan 2027", or "{value}/{goal}".
    pub line: String,
    pub unlocked: bool,
    /// value / goal for the bar, 0 to 1000.
    pub progress: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockView {
    pub message: Option<String>,
    pub busy: bool,
    pub status_on: bool,
    pub damaged: Option<&'static str>,
    pub taken: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AchievementsView {
    /// "{0} of {1} unlocked".
    pub header: String,
    pub count: u32,
    pub line: Option<&'static str>,
    pub tiles: Vec<TileView>,
    /// `storage.md`'s line while the file cannot be read.
    pub failed: bool,
}

/// `HubView` (`hub.md` *Inputs and outputs*); texts in English until the catalogue has them (findings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubView {
    pub locked: bool,
    pub maximized: bool,
    pub brand: String,
    pub chat_badge: Option<String>,
    pub add_badge: Option<String>,
    pub page: crate::PageKey,
    pub can_go_back: bool,
    pub back_hint: String,
    /// Every row of the seven draft pages, the Start page's five and the Updates check box, in table order.
    pub rows: Vec<RowView>,
    pub apply_error: Option<String>,
    pub keys_line: Option<String>,
    pub restart_line: Option<&'static str>,
    pub beam_name_line: Option<&'static str>,
    pub lock: LockView,
    pub achievements: AchievementsView,
    pub ask_replace: Option<String>,
    /// The last `OwnCard` of `friends.md` (S3.5); none until it came.
    pub own_card: Option<OwnCard>,
    /// "Holm {version}" of the Updates page (S6.8); the rest of that page is `update.md`'s view.
    pub updates_title: String,
    pub start: StartView,
    pub languages: Vec<LanguageRow>,
    /// `storage.md` and `first-start.md` lines of the open page (S6.9, *Data lines*), in the order they came.
    pub data_lines: Vec<String>,
    /// The settings question on General (`storage.md` S3 step 15); empty while none is open.
    pub settings_question: Vec<ChoiceRow>,
    /// The Store offer on General (`first-start.md` P2): its two buttons send `StoreAnswer`.
    pub store_offer: bool,
    /// `ShortcutDialogView.open`: the window takes no input (S6.2).
    pub disabled: bool,
}

/// Own card (S3.5): all of it from `friends.md`'s fact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnCard {
    /// Decoded picture's number in the UI's picture store; none shows initials.
    pub face: Option<u32>,
    pub name: String,
    pub status: String,
    /// "Dev" or "Admin" for Holm's developers.
    pub badge: Option<String>,
}

impl OwnCard {
    /// The status line: the status or "Set a status".
    pub fn status_line(&self) -> &str {
        if self.status.is_empty() {
            "Set a status"
        } else {
            &self.status
        }
    }
    pub const HINT: &'static str = "Edit your profile";
}

/// One section row of the Start page (S6.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionView {
    pub name: &'static str,
    /// The row's text, with " (hidden)" when hidden.
    pub title: String,
    pub hidden: bool,
    pub mirrored: bool,
    pub can_hide: bool,
    pub can_mirror: bool,
}

/// One tool chip of the Start page (S6.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChipView {
    pub name: &'static str,
    pub hidden: bool,
    /// Its feature is switched off.
    pub off: bool,
    /// Clipboard history and AI usage while off: the hint under the chosen chip's check box, which is disabled.
    pub hint: Option<&'static str>,
}

impl ChipView {
    /// The tooltip's ending.
    pub fn tip(&self) -> &'static str {
        if self.hidden {
            " (hidden)"
        } else if self.off {
            " (switched off)"
        } else {
            ""
        }
    }
    /// 40 % while hidden or switched off.
    pub fn alpha(&self, dragged: bool) -> u8 {
        if dragged {
            70
        } else if self.hidden || self.off {
            40
        } else {
            100
        }
    }
}

impl SectionView {
    /// 45 % while hidden, 70 % while dragged (percent).
    pub fn alpha(&self, dragged: bool) -> u8 {
        if dragged {
            70
        } else if self.hidden {
            45
        } else {
            100
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartView {
    pub sections: Vec<SectionView>,
    pub tools: Vec<ChipView>,
    pub can_reset: bool,
}

/// One entry of the Language page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageRow {
    pub tag: &'static str,
    pub label: &'static str,
    pub ticked: bool,
}

/// One row of the settings question (`storage.md` S3 step 15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceRow {
    pub member: String,
    /// The label of that setting's row, or the member name.
    pub label: String,
    pub in_file: String,
    pub in_holm: String,
}

/// Start page state of the UI (S6.6): the chosen chip, the pointed-at section, a drag from 4 px.
#[derive(Debug, Default)]
pub struct StartPage {
    pub chosen: Option<&'static str>,
    pub framed: Option<&'static str>,
    press: Option<(f64, f64)>,
    pub dragging: bool,
}

impl StartPage {
    pub const DRAG_FROM: f64 = 4.0;
    pub fn press(&mut self, x: f64, y: f64) {
        self.press = Some((x, y));
        self.dragging = false;
    }
    /// A drag starts once the pointer moved 4 px from the press.
    pub fn moved(&mut self, x: f64, y: f64) -> bool {
        if let Some((px, py)) = self.press
            && !self.dragging
            && (x - px).hypot(y - py) >= Self::DRAG_FROM
        {
            self.dragging = true;
        }
        self.dragging
    }
    pub fn release(&mut self) {
        self.press = None;
        self.dragging = false;
    }
    /// "Show {0} in tool bar" of the chosen chip: text, ticked, enabled, hint.
    pub fn check_box(&self, v: &StartView) -> Option<(String, bool, bool, Option<&'static str>)> {
        let chip = v.tools.iter().find(|c| Some(c.name) == self.chosen)?;
        Some((
            format!("Show {} in tool bar", chip.name),
            !chip.hidden,
            chip.hint.is_none(),
            chip.hint,
        ))
    }
}

/// A badge text: "99+" above 99, none at 0 (S3.5).
pub fn badge(n: u32) -> Option<String> {
    match n {
        0 => None,
        1..=99 => Some(n.to_string()),
        _ => Some("99+".into()),
    }
}
