# View models, intents, page state and drafts

Design document (Phase 2, step 6), one draft. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 2.6, 3.4, 5 and 8.5, and `events-and-effects.md`, whose four top types (`Event`, `Effect`, `Intent`, `ViewUpdate`)
this document fills in for the border between core and UI. Values marked *proposal* are guesses of this draft.

**Conflicts for the planner**

1. Architecture 5.1 names view models per window (`NotchView`, `HubView`, `StreamView`, `CallView`, `OverlayPickerView`);
   `events-and-effects.md` makes `ViewUpdate` an enum with one variant per area. This draft keeps both: an area sends its
   own view, and the UI puts the window together from area views (step A). The window names of architecture 5.1 stay as
   the names of what the UI shows, not of messages.
2. HUB-004 says every page other than the switch pages and Profile "is built anew each time it is opened". CHT-024 wants a
   draft per conversation, and chat lives on such a page. This draft keeps chat drafts in a UI store that outlives the
   page and the Holm window for the whole run (step D2), so leaving Chat does not lose them. The page itself is still built
   anew. If the planner reads HUB-004 strictly, chat drafts end when the window closes.
3. HUB-006 asks before closing the window and before *Restart now* when drafts exist. No chapter says what *Quit* in the
   notch's menu, an update restart or the end of the session do with drafts. This draft does not ask then: drafts are lost,
   as in 2.10.1 (*proposal*). Asking there would be a visible change and needs an entry in `docs/open-decisions.md`.

## Purpose

The core decides what is shown and the UI only shows it: the core hands over plain values, the UI hands back what the user
did. This document fixes the shape of those values, the rules that keep a click from hitting the wrong item, and where the
things the user has typed or flipped but not yet sent live. For the user it means a Holm whose pages never lose a half-typed
message or an unapplied switch, never send a draft to the wrong friend, and never undo a change made elsewhere.

## Features

This document owns no feature (`docs/design/README.md`, section 3). It gives the common rules that these features rely on;
their owners explain them:

- HUB-004, HUB-005, HUB-006 (drafts with *Apply*, the closing question): `hub.md`; the draft rules are step D3 here.
- CHT-024 (one draft per conversation, an edit sets it aside): `chat.md`; the draft rules are step D2 here.
- ACC-024 (a sync keeps unapplied changes and typed text): `account-sync.md`; it follows from step D1 here.
- FRD-016 (profile previewed, applied with *Apply* or Enter): `friends.md`; the profile draft is step D3 here.

## State

| What | Owner | Type | On disk | Lost at the end |
| --- | --- | --- | --- | --- |
| Last view sent, per area | core | the area's view value | no | yes |
| Dirty mark, per area | core | one bit | no | yes |
| Shown pages: which notch view, whether the Holm window is open and on which page, which picker or stream window is open | core, area `Hub` and `Overlay` | from intents `Hub::Shown(page)`, `Hub::Closed`, and the notch's own state | no | yes |
| Picture handles | `holm-view` | `PixelsId`, counted references to decoded pixels | no | yes |
| Page state: focus, scroll place, hover, open menu, selection, caret, input method composition | UI | per window and page | no | yes |
| Text drafts (D2) | UI, one store for the run | map `DraftKey` → `DraftText` | no | yes |
| Setting drafts and profile draft (D3) | UI, Holm window | `SettingDrafts { staged: map SettingName → Value, reset: bool, profile: Option<ProfileDraft> }` | no | yes, also when the window closes |
| Open question of a window | UI | one at a time per window | no | yes |

Nothing in this document is written to disk. Settings, chats and the profile reach the disk only through the intents of
their own areas (`storage.md`). A crash therefore loses every draft; the last applied values are safe.

## Inputs and outputs

### View updates (core to UI)

`ViewUpdate` has one variant per area (`events-and-effects.md`, table *The four top types*). Rules:

1. **A view is a whole value.** An area always sends its complete current view, never a change. The UI replaces the old one.
2. **Plain data.** A view holds no function, reference into the core, clock, file or socket. It can be written by hand; the
   self-test does that (architecture 5.3, OVL-046).
3. **Texts are finished.** Every text is either a catalogue text already filled in, in the user's language, or `CleanText`
   (architecture 8.5). Numbers, times, sizes and counts ("99+", HUB-004) are formatted by the core.
4. **Pictures are handles.** A cover, avatar, GIF frame or stream picture is a `PixelsId`. The pixels were decoded by a job;
   the UI never decodes.
5. **Everything in a list has an id.** A row, message, friend, file, tile, chip or menu entry carries a stable id from its
   area (a friend key, a message id, a setting name, a transfer id). A position in a list is never an id.
6. **Hidden means absent.** What a system cannot do (capabilities, architecture 6.2) is not in the view. The UI never asks
   the platform.
7. **Real values only.** A view shows saved values. Drafts are laid over it by the UI (D1).
8. **Sizes and springs are not in a view.** They come from `holm-view` directly (architecture 5.1). A view says which card,
   the UI looks up its size.

The areas name their own view types in their own documents. The window views of architecture 5.1 are put together by the
UI: the notch from `Overlay` (which card, menu, peek, chips) plus the views of the area whose card shows; the Holm window
from `Hub` (sidebar, badges, own card, page) plus the view of the page's area; `StreamView`, `CallView` from `Calls`;
`OverlayPickerView` from `Look`.

Fields and views listed here so that the UI finds them in one place:

- `Overlay`: `NotchView.frame { box_w, box_h (device px), scaling, fit_scale }` from `overlay-window.md`: the size of the
  window box for the buffer and the scale to draw with. It is the window's box, not a spring size, so rule 8 still holds.
- `Overlay`: `NotchView.fade: Option<{ to: 0 or 1, ms }>` from `overlay-window.md` (drawn as `motion.md` says).
- `Overlay`: `ShortcutDialogView { open: bool, now_text: "Now: {shortcut}", hint_shown: bool }`; the hint is the red line "Add
  Ctrl, Alt or Win (or use an F-key)".
- `Overlay`: the right-click menu entries for screens are `{ label, ticked }` inside the menu view; `Notch::ChooseScreen(index)`
  counts in that list.
- `Update`: `UpdateView { version_label, status_line, check_button { text, enabled }, update_button: Option<{ text, enabled,
  tooltip }>, reason: Option<{ text, link }>, row: Option<{ text, clickable, percent }>, auto_check: bool }`; `percent` drives
  the ring, `reason` has its text and link together or neither.

### Intents (UI to core)

`Intent` has one variant per area. It enters the core as `Event::Ui(Intent)` (`events-and-effects.md`). Rules:

1. **What the user did, no decision** (architecture 5.1): `Chat::Send { chat, text }`, not "send if online".
2. **By id.** An intent names the item by the id it had in the view the user saw (view rule 5).
3. **Text is raw.** Typed text goes in as typed. The core cleans it once, in `core::intent`, with the length limit of the
   field (architecture 8.5); the UI does not shorten it.
4. **Permission carries proof.** An effect that starts a program, opens a system page or asks for a permission needs a
   value that only an intent of a click carries (architecture 4.5, ACC-025). A sync or a timer can never make one.
5. **One step per intent.** *Apply* is one intent with all drafts (D3), so the core applies them together.

`Hub` intents owned here: `Hub::Shown(page)`, `Hub::Closed`, `Hub::Apply(Vec<(SettingName, Value)>, Option<ProfileDraft>)`,
`Hub::Restart`. All other intents belong to their areas.

`Overlay` intents from `overlay-window.md`: `Notch::Pressed { x, y }`, `Notch::DragMoved { x }`, `Notch::Released`,
`Notch::PointerLost`. `Notch::Released` is sent before `Notch::Clicked`.

## Steps

### A. One batch

1. The main loop handles the batch (`events-and-effects.md`, part B, steps 1 to 5).
2. Every area whose view-relevant state changed in the batch sets its dirty mark. An area that is not shown anywhere does
   not set it (step B).
3. For each dirty area the core builds its view, compares it with the last view sent, and keeps it only if they differ.
   Then it clears the mark.
4. The kept views go to the UI as one list, in the order of the area table. Ten media events in one batch give one view.
5. The UI replaces the views, puts the windows together, lays drafts over them (D1), and draws at most once.

### B. What is built

1. The core builds a view only for what is on screen: the notch view always; a page of the Holm window only while the window
   is open and that page shows (`Hub::Shown`); a stream, call or picker view only while its window exists.
2. `Hub::Shown(page)` makes that page's area dirty at once, so the page shows current values. Leaving a page stops its
   timers and requests (HUB-004); its area drops its view.
3. `Hub::Closed` drops all page views and frees their picture handles (GIFs: `chat.md`).
4. After a design or language change takes effect (at the next start, DSN-002, OVL-043) all views are built anew; nothing
   of the old texts survives.

### C. An intent arrives

1. The core looks up the id the intent names. If the item no longer exists (the message was deleted, the friend removed,
   the transfer ended while the click was on its way), the intent is dropped and nothing happens. No other item is chosen
   in its place.
2. Typed text is cleaned and measured (rule 3 of *Intents*). Over the limit: the area's own refusal, shown in its view.
3. The area handles it like any event (`events-and-effects.md`, part A).

### D. Page state and drafts

**D1. Laying drafts over a view.** The UI shows a draft where one exists, the real value of the view everywhere else. When
a view brings a new real value (account sync ACC-024, the notch's menu, the Start page, another window), the UI takes it,
and the draft for that row stays. A draft equal to the new real value is no change and is dropped (so *Apply* is not
active for it, HUB-006).

**D2. Text drafts.** A `DraftKey` names one text box: a conversation (friend key or group id, CHT-024), a message being
edited, the profile name and status, the sign-in form, the search and input fields of the notch.

1. Typing changes only the draft. No intent is sent per key, except where the owning document asks for one
   (`Notch::Typed` for the keyboard, `overlay-window.md`).
2. Opening a conversation shows that conversation's draft; another conversation's text never shows in its box (CHT-024).
3. Starting an edit sets the conversation's draft aside under its key and opens a draft for the edit. Ending or cancelling
   the edit drops the edit draft and brings the conversation's draft back (CHT-024).
4. *Send* sends `Chat::Send { chat, text }` with the key the draft is stored under, never "the open chat", and clears the
   draft when the intent is sent. A failed send is shown by the message's own state (`chat.md`); the text is in the message.
5. When a conversation disappears from the view (friend removed, group left), its draft is dropped.
6. A view update never changes a text draft (ACC-024: "the typed text stays").

**D3. Setting drafts and the profile draft** (pages *Draft* in HUB-006, and Profile, FRD-016).

1. Flipping a switch on a draft page stages its value; nothing is sent. The profile's picture, name, status and colour stage
   in `profile`; a chosen picture is first decoded by a job (`friends.md`), and the draft holds its handle.
2. *Reset to defaults* asks the question of HUB-006; on yes it stages the default of every switch on all seven draft pages
   and sets `reset`. It never touches the profile.
3. *Apply* (also Enter in the name or status field, HUB-005) sends one `Hub::Apply` with every staged value that differs
   from the real value, and the profile draft, then clears all setting drafts. The core applies them one by one; one that
   fails does not stop the others. The view then shows the real values, so a failed switch is back at its real state by
   itself. The failure text is HUB-006 question (3).
4. Changing page keeps the drafts (HUB-006). Closing the window with drafts asks "Unapplied changes" with *Keep editing*,
   *Discard*, *Apply and close*; *Restart now* asks the same first (HUB language page).
5. Closing without drafts, *Discard* and *Apply and close* drop all drafts with the window.

**State table of one setting row** (D1, D3)

| State \ Event | User flips | Real value changes elsewhere | *Reset* confirmed | *Apply* | Apply of this row fails | Window closes |
| --- | --- | --- | --- | --- | --- | --- |
| Clean (shows real) | Staged | shows new real; Clean | Staged at default, unless default = real | nothing to send; Clean | cannot happen | gone |
| Staged (shows draft) | back to real: Clean; else stays Staged | shows draft; if draft = new real: Clean | Staged at default | sent; Clean | Clean, shows real, failure told | after the question: Discard gone, Apply sent, Keep editing stays |

**State table of one text draft** (D2)

| State \ Event | Typing | Send | Other conversation opened | Edit started | Edit ended | Conversation gone | View update | Program ends |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | Typed | nothing to send | stays Empty | edit draft opens | n/a: no edit | dropped | stays | lost |
| Typed | stays Typed | sent; Empty | kept under its key | Set aside | n/a: no edit | dropped | stays | lost |
| Set aside (edit under way) | edit draft changes | edit sent; back to Typed | kept under its key | n/a: one edit at a time | back to Typed | dropped with the edit | stays | lost |

**State table of the Holm window**

| State \ Event | Draft made | Last draft gone | Close, Esc, back with no page | *Restart now* | Answer *Keep editing* | Answer *Discard* | Answer *Apply and close* |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | n/a | n/a | n/a | n/a | n/a | n/a | n/a |
| Open, no drafts | Open, drafts | stays | Closed | restart | n/a | n/a | n/a |
| Open, drafts | stays | Open, no drafts | Asking | Asking (restart waits) | n/a | n/a | n/a |
| Asking | n/a: page blocked (HUB-005) | n/a | stays | stays | Open, drafts; restart dropped | Closed, or restart | `Hub::Apply`, then Closed, or restart |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A | A view cannot be built (a mistake in our program) | the last view stays; development builds stop | all core state | at the next batch that marks the area |
| C1 | The item of an intent is gone | nothing happens | everything | never; the user sees the new view |
| C2 | Typed text over the field's limit | the area's refusal in its view | the draft | when the user shortens it |
| D3.3 | One switch of an *Apply* fails | its row back at the real value, and the failure text of HUB-006 (3) | every other applied value | when the user flips and applies again |
| D3.3 | The disk thread is dead while applying | `storage.md` | the values in the core's memory | after `WorkerBack(Disk)` |
| D | The program crashes or ends | "Holm has a problem" (architecture 9.4) or nothing | applied values only; drafts are lost | never |

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Views sent per batch | at most one per area | architecture 3.4 |
| Drawings per batch | at most one | architecture 3.4 |
| Memory of UI tree and views | 2 MiB | architecture 11.1 |
| Length of typed text | the limit of its field, in its owning chapter | architecture 8.5 |
| Text drafts | one per `DraftKey`, no other limit | *proposal*; bounded by the number of conversations |
| Open questions | one per window | HUB-005 |

## Windows and Linux

Nothing here differs. Views and intents are the same on both systems; what one system cannot do is absent from the view
(view rule 6). Input method composition (Enter that only confirms Chinese or Japanese input does not send, CHT-024) is page
state of the UI on both; `widgets-and-text.md` owns how each system reports it.

## Tests

All tests run without a window: views are compared as values, intents are fed as events (architecture 10.1).

| Test | Proves |
| --- | --- |
| Ten media events in one batch | one media view, one drawing (A4) |
| A batch that changes nothing visible | no view sent (A3) |
| Hub closed, chat message arrives | no chat page view built (B1) |
| Reaction intent for a deleted message id | dropped, no other message changed (C1) |
| Draft for Anna, open Ben, back to Anna | Ben's box empty, Anna's draft back (CHT-024) |
| Draft, edit an older message, cancel | the draft is back (CHT-024) |
| Draft for Anna, Ben opened, text typed, *Send* | the intent names Ben's key; Anna's draft is unchanged (D2.4) |
| Half-typed status, a profile arrives from the account | typed text stays (ACC-024) |
| *Animations* staged, sync brings a new `ClockStyle` | draft stays, *Apply* active and works (ACC-024, HUB-006) |
| Authenticator switched on through the Start page, no draft | closing asks nothing; the row shows on (HUB-006) |
| *Reset* on Weather, *Apply* | changed switches on General at their defaults (HUB-006) |
| One switch fails during *Apply* | the others applied; the failed row shows its real value (D3.3) |
| Draft, *Restart now* | the question appears before anything closes (D3.4) |
| Self-test with hand-written views | the pictures of architecture 5.3 come from views alone (view rule 2) |

## Not in this document

- The fields of each area's view and its intents: the owning document of that area (`notch-cards.md`, `hub.md`, `chat.md`,
  and the others).
- Which card wins, sizes and springs: `notch-cards.md`, `motion.md`. Widgets, focus order, screen reader names, input
  methods: `widgets-and-text.md`.
- The message types and the batch: `events-and-effects.md`. What the disk does with applied values: `storage.md`.
- Left open: the three conflicts at the top; whether drafts are to survive a restart of the program (no chapter asks
  for it, so they do not).
