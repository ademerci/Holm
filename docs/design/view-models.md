# View models, intents, page state and drafts

Design document (Phase 2, step 6), one draft. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 2.6, 3.4, 5 and 8.5, and `events-and-effects.md`, whose four top types (`Event`, `Effect`, `Intent`, `ViewUpdate`)
this document fills in for the border between core and UI. Values marked *proposal* are guesses of this draft.

**Conflicts for the planner**

1. Architecture 5.1 names view models per window (`NotchView`, `HubView`, `StreamView`, `CallView`, `OverlayPickerView`);
   `events-and-effects.md` makes `ViewUpdate` an enum with one variant per area. This draft keeps both: an area sends its
   own views, and the UI puts a window together from them (step A). `NotchView`, `StreamView` and `CallView` are each the
   view of one area. *OverlayPickerView* names a kind of window with two views of two areas: the colour picker's
   `OverlayPickerView` (`Tools`) and the QR selection's `scan` view (`Outside`). The Holm window is `HubView` plus the
   views of its page.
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
| Which pages show | the areas that own their content | from the facts `PageShown(PageKey)`, `PageLeft(PageKey)` of `hub.md` (Holm window; `HubPageShown` and `HubPageLeft` in the fact list) and `PageShown(Page)`, `AiPageShown` of `notch-cards.md` (open notch), and each area's own card and pop-out facts | no | yes |
| Decoded pictures in views | whoever holds a `PixelsId` | counted references (view rule 4) | no | freed with the last holder |
| Page state: focus, scroll place, hover, open menu, selection, caret, input method composition | UI | per window and page | no | yes |
| Text drafts of conversations and message edits (D2) | UI, one store for the run | map `DraftKey` (conversation, or conversation and message) → text | no | yes |
| Sign-in form and lock password fields | UI, Holm window | email and passwords, in buffers wiped when dropped | no | yes, also when the window closes |
| Setting drafts and profile draft (D3) | UI, Holm window | `SettingDrafts { staged: map SettingName → bool, profile: ProfileDraft, last_candidate: u32 (0 at first) }` | no | yes, also when the window closes |
| Open question of a window: a queue, one shown at a time (`hub.md` S4) | UI | per window | no | yes |

Nothing in this document is written to disk. Settings, chats and the profile reach the disk only through the intents of
their own areas (`storage.md`). A crash therefore loses every draft; the last applied values are safe.

## Inputs and outputs

### View updates (core to UI)

`ViewUpdate` has one variant per area (`events-and-effects.md`, table *The four top types*). A variant carries the views of
that area as one struct with an `Option` for each view that can be absent. Rules:

1. **A view is a whole value.** An area always sends its complete current views, never a change. The UI replaces the old
   ones; a view that has ended arrives once as `None`, and the UI forgets it. The one thing kept longer is what `holm-ui`
   needs to fade a notch view out (`motion.md`, *a view that fades out*): the content it last drew, until its opacity is 0.
2. **Plain data.** A view holds no function, reference into the core, clock, file or socket. It can be written by hand; the
   self-test does that (architecture 5.3, OVL-046).
3. **Texts are finished.** Every text is either a catalogue text already filled in, in the user's language, or `CleanText`
   (architecture 8.5). Numbers, times, sizes and counts that are read as text are formatted by the core ("99+" above 99, no
   badge at 0, HUB-004); numbers that only steer drawing (`percent` of a ring, `shape`, `level`, `shade`) stay numbers.
4. **Pictures are handles.** A cover, avatar, GIF frame or stream picture is a `PixelsId`: a type of `holm-view` that wraps a
   counted reference (`Arc`) to the decoded `Pixels` of `holm-base`. There is no store and no lookup: the UI reads the pixels
   through the handle. Two handles are equal when they point to the same buffer, so comparing views costs no pixel work. The
   buffer is freed with its last holder; the UI drops what it made from a picture once no current view holds the handle.
   The pixels were decoded by a job; the UI never decodes. A stream picture reaches `StreamView` this way. The video pictures
   of a call are the one exception: they pass neither the core nor a view; the UI reads them from their queues and draws the
   newest (`events-and-effects.md` B.4, `streams-and-calls.md`).
5. **Everything in a list has an id.** A row, message, friend, file, tile, chip or menu entry carries a stable id from its
   area (a friend key, a message id, a setting name, a transfer id). A position in a list is never an id; this holds too for the suggestions of the weather place field, so `PlaceChosen`
   names the suggestion's id. `SettingName` and `PageKey` (`hub.md`) are types of `holm-view`.
6. **Hidden means absent.** What a system cannot do (capabilities, architecture 6.2) is not in the view. The UI never asks
   the platform. One row is not a system matter and stays in `HubView`: a `Jelly` row that does not show (`hub.md` S5.7) is
   carried with a `hidden` mark, so that *Reset to defaults* can stage it.
7. **Real values only.** A view shows the values in force in the core, never a draft; the UI lays drafts over it (D1). After
   a failed save they are ahead of the disk (`storage.md`), and the start-at-sign-in row shows the asked value until the
   system answers (D3.4). A picture just chosen for the profile is carried beside the real values as a candidate (D3.2).
8. **Fixed sizes and spring tables are not in a view.** The UI takes them from `holm-view` (architecture 5.1). Values that
   the core computes are in the views that need them: the animated values of this frame (`motion.md`) and the window frame
   (`overlay-window.md`) in `NotchView`, `window_corners` in `LookView` (`look.md`), the positions in `DecorView`.
9. A control without a visible label or tooltip carries a name text for the screen reader; its role follows from the widget
   the UI draws.

The areas name their own view types in their own documents. What the UI puts together:

| Window | Made of |
| --- | --- |
| Notch | `NotchView` (area `Overlay`), plus the view of the area whose content shows in it (a tool page, for example) |
| Holm window | `HubView` (area `Hub`), members as listed in `hub.md`, *Inputs and outputs* (frame with page and lock state, the rows of all seven draft pages, lock, Start page, language, achievements). The data lines and the open settings question (`storage.md` S3 step 15, S6) are not in `HubView` but in the view of `Data`, as `hub.md` says (one owner, no second copy). Plus the page's content, from every area that owns a part of it (Profile: `Friends` for the editor, `Account` for the card), as that area's document lists it: among others `MediaView`, `NotifyView`, the views of `Ai`, `Beam` and `Data`, and `RelayView` on the friends pages |
| Decoration, part of the notch and of the Holm window | `DecorView` (area `Look`, `winter-and-verity.md`) |
| Stream, call | `StreamView`, `CallView` (area `Calls`) |
| Colour picker, QR selection | `OverlayPickerView` of area `Tools`; the `scan` view of area `Outside` (`tools-outside.md`) |

`NotchView` is one struct in `holm-view`, the notch view of area `Overlay`. Its parts are explained where they are made:

| Fields | Document |
| --- | --- |
| `state`, `size`, `slot`, `card`, `page`, `sections`, `tools`, `dots`, `rings`, `volume_inline`, `menu` (the right-click menu), and any further member listed there | `notch-cards.md` |
| `shape { w, h, radius, ear, scale, lean }`, `views: Vec<{ view: ViewId, opacity, scale, offset_y }>`, `ring_turn` (degrees), `feel` | `motion.md` |
| `frame { box_w, box_h, notch_x, buffer: Rect, scaling, fit_scale, window: u32 }`, `fade: Option<{ to, ms }>` (`window` rises with each new notch window; the UI then draws the whole buffer) | `overlay-window.md` |

Also listed here so that the UI finds them in one place:

- `Overlay`: `ShortcutDialogView { open, now_text, pressed_text, hint_shown }` (`overlay-window.md` step 11): "Now:
  {shortcut}", the keys shown large, and whether the red line "Add Ctrl, Alt or Win (or use an F-key)" shows.
- `Overlay`: each screen entry of the right-click menu carries the screen's id and `ticked`; choosing it names that id, so
  a screen plugged in while the menu is open changes nothing about the choice.
- `Update`: `UpdateView { version_label, status_line, check_button { text, enabled }, update_button: Option<{ text, enabled,
  tooltip }>, reason: Option<{ text, link }>, row: Option<{ text, second, clickable, percent }>, auto_check: bool }`; `second` is the
  row's second line, always present (`update.md` B.2), `percent` drives the ring, `reason` has its text and link together or neither.
- `Overlay`: `NotchView.slot` carries `number: u32`, raised by one each time a pop-out takes the slot, also when the
  content is the same; `motion.md` M4.5 reads it for the pulse.
- `Media`: `ViewUpdate::Media(MediaView)`, members as in `media.md`, *View update*.
- `Hub`: `HubView.feel`; it and `NotchView.feel` are `Feel { animations, bounce, jelly }`, the values in force (`motion.md`).
- `Look`: `LookView`, `DesignPageView`, `SkyView`, fields as in `look.md`, *Inputs and outputs*; `DecorView`
  (`winter-and-verity.md`).
- `Tools`: `ViewUpdate::Tools(ToolsUpdate)`, where `ToolsUpdate` is either `Views { tools: Option<ToolsView>, picker:
  Option<OverlayPickerView> }` or `Pasted(Pasted)` (*One-shot values*); parts as in `tools.md`, *View*. The UI resolves the `sky` colour of the large clock
  from the media and weather views.
- `Outside`: the views listed under *View updates* of `tools-outside.md`. Its place suggestions carry ids, named by the
  intents `PlaceHover(id)` and `PlaceChosen(id)`; the Focumon view carries, among others, name, phase and `down`. Asking
  before a code is deleted is the UI's own question: there is no `CodeDelete` intent, only `CodeDeleteConfirmed(id)`.
- `Beam`: the Beam page `{ can_pick }` (`transfer.md` D.9); the phone view: QR code of the link, title, second line, status
  line, buttons (`transfer.md` H.13); the waiting rows `{ send id, title, second line, buttons }` (`transfer.md` L.10), shown
  in section `Live`.
- `Calls`: `StreamView` and `CallView` carry the members listed under *Views* in `streams-and-calls.md`.

**One-shot values.** `Pasted { field: FieldId, text }` (`tools.md` C7, `widgets-and-text.md` 8.6) is delivered once, as
`ViewUpdate::Tools(ToolsUpdate::Pasted)`. It is appended to the list of its batch without dirty mark or comparison, and nobody
keeps it; its text is in a buffer wiped when dropped.

**Field ids.** `FieldId(u32)` is a type of `holm-base`. The UI gives one to every text field, password fields included,
and sends it in `Clipboard::PasteInto(field)`; the core does not interpret it and only hands it back. `Clipboard::`,
`Shortcut::`, `Settings::` and `Notch::` in this and other documents are names of intent enums, not areas: `Clipboard::`
intents are in the `Tools` variant, the other three in the `Overlay` variant.

### Intents (UI to core)

`Intent` has one variant per area. It enters the core as `Event::Ui(Intent)` (`events-and-effects.md`). Rules:

1. **What the user did, no decision** (architecture 5.1): `Chat::Send { chat, text }`, not "send if online".
2. **By id.** An intent names the item by the id it had in the view the user saw (view rule 5). For a click that is the id
   under the button press; if at the release another item or nothing is under the pointer, nothing is sent.
3. **Text is raw.** Typed text goes in as typed; the UI does not shorten it. The core cleans it once, by the rule and length
   limit of the owning document (architecture 8.5), at the step that document names (chat cleans in `chat.md` O1; the friend
   code field changes nothing). The cleaning functions are the one place of validation that architecture 8.5 puts in
   `core::intent`; an area calls them at its step. A password is never cleaned, trimmed or cut: it arrives byte for byte as typed.
4. **Permission carries proof.** An effect that starts a program, opens a system page or asks for a permission needs a
   `UserAct` (architecture 4.5, ACC-025). It is not a field of an intent, so the UI cannot make one: `core::intent` makes it,
   and only that code can. The core hands the area's handler the intent together with an `Option<UserAct>`; the area may
   use it in the same call or put it into a fact (`hub.md`: `SettingsChanged` with origin `User`). It is never stored.
   `core::intent` matches the area variants of `Intent` without a catch-all; each area's own file says, with a `match` over
   its intents, also without a catch-all, which of them are clicks (architecture 2.6), and only `core::intent` turns that
   answer into the proof. A variant gets a `UserAct` exactly when
   every way the UI sends it is a button release, a menu entry or an Enter or Space key press (*Apply* by Enter counts).
   A screen reader's `Click` counts as the button release it stands for, and its slider actions as the release of the
   slider (`widgets-and-text.md` 6.6);
   nothing else decides, also not whether the area needs one. So intents sent on pointer movement, focus, layout, typing or
   a page showing (for example `Chat::Front`, `Chat::Draft`, `Chat::LoadGif`, the pointer-move and measure intents of the
   notch, `Floor`, `VerityPointer(Moved)`) get none. One other source exists: a second function of `core::intent` makes the
   proof for `StartHandy` from this computer's own stored consent (the `Dictation` switch with `Answers.handy` not *no*),
   at start and after a click here, because `HandyFound` arrives later and a `UserAct` is never stored; area `Outside`
   calls it at `tools-outside.md` D2 and nowhere else. A sync stores *no* first, so it never gives that consent; a sync or
   a timer never makes a `UserAct`. One program is started with no `UserAct` at all: `Ai::Effect::RunAgy`, also from a
   timer, on this computer's own stored consent (`Answers["ai-usage"]` with `Yes`, `ai-usage.md` step 12; question 16 of
   `open-decisions.md`). (Two change requests rewrote this sentence; both are kept, since each names a different start.)
   `AskPosition` needs no `UserAct`.
5. **One step per intent.** *Apply* is one intent with all drafts (D3), so the core applies them together.

The intents of the Holm window are those of `hub.md`; the core there owns the page, the history and the window state.
Among them there is no intent to minimize (only the system does that, `hub.md` S2.4), and `Focused` says that the Holm
window gained the focus. The
drafts of this document use `Hub::Apply(Vec<(SettingName, bool)>, Option<ProfileDraft>)`, `Hub::Close` (or `Hub::Back` with
nothing to go back to) and `Hub::Restart`. `ProfileDraft { picture: Option<PictureChange>, name: Option<String>, status:
Option<String>, colour: Option<Option<u8>> }`, with `PictureChange` either `Use(candidate number)` or `Remove`; an absent
field is unchanged, and `colour: Some(None)` clears the chosen colour (FRD-016). `Apply` with no profile draft sends `None`. All other intents belong to their areas.
The notch's pointer intents and their order are `overlay-window.md`'s and `notch-cards.md`'s. Among them
`Notch::Pressed { x, y, desktop_x }` (`x`, `y` in the shape's own px before the scales), `Notch::DragMoved { desktop_x }`
(`desktop_x` filled by the program from `OverlayWindow::pointer_x()`) and `Shortcut::KeyRecorded { ctrl, alt, shift, win,
key: Option<String> }`.

Intents of area `Look` (`winter-and-verity.md`):

- `Floor(Option<Floor { width, controls }>)`: sent after a layout pass whose result differs from the last one sent; Verity's
  row or seat and the controls in it, in row coordinates.
- `VerityPointer(Moved(Option<(x, lift)>), Pressed(x, lift), Released, Lost)`.
- `VerityMenu(FeedVerity or PetVerity)`.

## Steps

### A. One batch

1. The main loop handles the batch (`events-and-effects.md`, part B, steps 1 to 5).
2. Every area whose view-relevant state changed in the batch sets its dirty mark.
3. For each dirty area the core builds its views (step B), compares them with the last ones sent, and keeps them only if
   they differ. Then it clears the mark. A view builder returns `Result`; an error (a mistake in our program) keeps the last
   view sent, adds `Log::Error(area, none, "view")` and stops a development build (`debug_assert`).
4. The kept views go to the UI as one list, in the order of the area table. Ten media events in one batch give one view.
5. The UI replaces the views, puts the windows together, lays drafts over them (D1), and draws at most once.

### B. What is built

1. What an area builds follows from what it knows itself; no area has to ask what is visible:
   - a page's content, for which the area hears the page's facts: only between `PageShown` and `PageLeft`. The open notch
     has no `PageLeft`: there a page is left by a `PageShown` that names another page (`Home` when the notch closes,
     `notch-cards.md`);
   - `HubView`, and a stream, call or picker view: by the area that owns the window, only while it exists;
   - everything else (parts of the closed or open notch such as timer, today, shelf, pill, rings and update row, views that
     carry a question of the area (`hub.md` S4.2, such as the account's "Which friend code?"), the data lines, a card on
     a page whose facts the area does not hear): at every dirty batch, whatever is on screen. The UI draws it where there
     is a place for it, and ignores it otherwise. A view that carries a question is built whole this way, also where the
     rest of it is page content (`AccountView`, the friends view); it does not end as `None` when the page is left.

   *Exists* means created and not yet destroyed: a minimised Holm window, or one hidden for a picker, keeps its views and
   its drafts (`hub.md` S2.4).
2. A fact that a page shows (`PageShown`, `AiPageShown`) makes every area that hears it and has content there dirty at
   once, so it shows current values; no table of pages and areas exists beside the areas' own documents. When the page is
   left, the area stops its timers and requests (HUB-004) and its page content goes out once as `None` (step B1 names the
   views that stay). `ViewShown`, `ViewHidden`,
   `Unfold` and the like are no facts of `notch-cards.md`: `motion.md` reads view changes from `NotchView`, and areas such
   as `Outside` use `PageShown`, `PageLeft` and `Closed(how)`.
3. Closing the Holm window ends all its views, which frees their pictures (GIFs: `chat.md`).
4. After a design or language change takes effect (at the next start, DSN-002, OVL-043) all views are built anew; nothing
   of the old texts survives.

### C. An intent arrives

1. The core looks up the id the intent names. If the item no longer exists (the message was deleted, the friend removed,
   the transfer ended while the click was on its way), the intent is dropped and nothing happens. No other item is chosen
   in its place.
2. Typed text is cleaned and measured as rule 3 of *Intents* says (a password is not). Over the limit, what the owning document says happens: a
   field that refuses shows the area's refusal, any other is cut (a live field, the profile's name and status).
3. The area handles it like any event (`events-and-effects.md`, part A).

### D. Page state and drafts

**D1. Laying drafts over a view.** The UI shows a draft where one exists, the real value of the view everywhere else. When
a view brings a new real value (account sync ACC-024, the notch's menu, the Start page, another window), the UI takes it,
and the draft for that row stays. A draft equal to the new real value is no change and is dropped (so *Apply* is not
active for it, HUB-006). For the profile's name and status, "equal" means equal after the cleaning and cutting that the core
applies (`friends.md` F1), done by the same function, which lives in `holm-base`: "Anna " against "Anna" leaves *Apply*
inactive and asks nothing on closing. While the user types, the field keeps the typed text either way; a draft dropped
because a *view* brought the same value counts the field as not typed in again.

**D2. Text fields.** Where a typed text lives depends on who needs it.

*Live fields* (note, calculator sum, reminder; the owning area acts on every change): the area holds the text, the UI sends
each change as the area's intent, and the view carries the text with a number `text_rev`. The area raises the number only
when it changes the text itself (cut at a limit, emptied after adding). The UI replaces what the field holds only when the
number rises, so a view that is a keystroke behind never undoes typing.

The weather place field (`tools-outside.md` W2) is a live field too. Every live field that the UI has just built is filled
from the view's `text`, whatever its number.

*Value fields* show a saved value that the user may edit (profile name and status, the accent hex field). While the user
has not typed in such a field since it was built or last committed, it shows the view's value and follows it (a sync, a
colour picked from the screen). Once typed in, the text stays whatever views arrive (except as D1 says): for name and status
it is the draft of D3, and after *Apply* the field shows the sent text until the next view, which it follows; the hex field's text is held until Enter or focus loss, when the UI sends it, puts the view's current value back at once
and then follows the view again (`look.md` S6).

*Fields sent once* (everything else): the UI holds the text. No intent is sent per key, except where the owning document
lists one (`Chat::Draft` for the message count, `Notch::Typed` for the keyboard, `SearchGifs`, `Chat::Search`). A view
update never changes such a text (ACC-024: "the typed text stays"); it is emptied only as step 4 and step 6 say. Message
drafts live for the run (step 1) and passwords as step 6 says. Every other such text (friend code, group name, two-factor
title and secret, web search, the searches, the GIF key) lives as long as the page, form or picker it is on, and is gone
when that is left (HUB-004). Profile is not left in this sense: it and the switch pages keep their state while the Holm
window is open (HUB-004, `hub.md` S3.3), so the sign-in form keeps its text on going to another page. A field whose text the view echoes (`search` of `chat.md`) is filled from the view when built,
so a filtered list never sits under an empty field.

1. **Message boxes.** Opening a conversation shows that conversation's draft, under its friend key or group id; another
   conversation's text never shows in its box (CHT-024). Pasted line breaks stay (`chat.md` P2). Chat counts the parts of
   one text only, the one last sent in `Chat::Draft`. So whenever the box comes to show another text without typing (a
   conversation opened, the page built, an edit draft opened or dropped, the box cleared on send), the UI sends
   `Chat::Draft` once with what the box then holds, also when that is empty. While an edit draft is open `Draft` carries the
   edit text; chat then answers only with "Too long" (`chat.md` O6), never with a count of messages or `Full`.
2. **Edit.** *Edit* and Esc send `chat.md`'s `BeginEdit` and `CancelEdit`; the core holds which message is edited. When the
   chat view's `editing` names a message, the conversation's draft is set aside and an edit draft opens with the message's
   text as it is (CHT-010). The UI compares conversation and message id: *Edit* on another message drops the first edit
   draft and opens the new one, the conversation's draft stays aside. Each chat view that arrives drops every edit draft it
   does not name in `editing`, so an edit that ended while no chat view was built leaves no old text. When `editing` ends (saved, cancelled, the message
   gone, or another conversation opened, `chat.md` P2), the edit draft is dropped and the conversation's draft, empty or
   not, is kept under its key. A refused edit leaves `editing` as it is, so its text stays.
3. **Send.** `Chat::Send { chat, text }` names the key the draft is stored under, never "the open chat". The UI sends it only
   while the box is `On` (`chat.md` O1) and the text is not only blanks. Chat splits long text and refuses none of it, so
   a draft sent from the message box is cleared at once. A failed delivery is shown by the message's own state; the text is
   in the message. A view can be a moment behind the core; chat therefore drops no `Send` of a loaded book, also when the
   box has meanwhile become `Off` or `Full` (`chat.md` O1). A GIF click and "Say hi" also send `Chat::Send`, with a text of their own: they leave the draft as it is.
   A text that cleaning empties holds only invisible or control characters, so clearing it loses nothing.
4. **Other fields that can be refused** (friend code, group name, two-factor title and secret, web search, lock password
   forms). The text stays when the intent is sent. The area's view says when it was accepted (the form closes, or the
   view's counter `taken` rises above the value the view had when the UI sent the intent), and only then the UI clears it. For an edit the UI does not drop the draft on sending
   `Chat::Edit`; it drops it when the chat view's `editing` ends (a refused edit keeps its text, CHT-010).
5. **A conversation that is gone.** The chat view lists in `known` the id of every row the list has with an empty search
   field: each friend, group and kept conversation, with or without messages. When a chat view arrives with `loaded` true, the UI drops drafts whose id is not in `known`. A closed
   page, a filtered list or chats not yet loaded drop nothing.
6. **Sign-in form and password fields.** They live as long as the Holm window at most, not the run. A password stays in
   its field after a try that is refused, as in 2.10.1 (on the lock screen it is then selected whole). It is wiped when
   the try succeeds (the account view shows signed in, the lock screen opens, the lock page's `taken` rises) and when the
   page or window goes. The field of the delete-account question (`account-sync.md` D1) lives only as long as the question
   and is wiped when the question closes, by either button or Esc. The intent carries its own wiped copy. Password fields have a `FieldId`, so
   paste works, and no `DraftKey`.

**D3. Setting drafts and the profile draft** (the draft pages of HUB-006, and Profile, FRD-016).

1. Flipping a switch on a draft page stages its value; nothing is sent. A value equal to the real one removes the draft. The
   name, status and colour of the profile are staged in the same way, on each change; they are not text drafts of D2. While a
   profile draft exists, the preview is made by the UI: name and colour from the draft where it has one, else from the view;
   the picture is the candidate for `Use`, none for `Remove`, else the view's. A name that cleaning leaves empty previews as
   the computer's account name (`account_name` of the profile view), as the applied profile does. Initials and name colour come from one pure
   function `default_face(name, chosen colour)` in `holm-base` (the rule of `friends.md` F5), which `Friends` uses too.
2. *Choose picture* sends the path to `friends.md`, whose job decodes and shrinks it. The core keeps the result as the
   candidate until area `Friends` hears `HubWindow(Closed)`; candidate numbers start at 1. The profile view carries `candidate: Option<{ number, picture: PixelsId }>`.
   When the number is greater than `last_candidate`, the UI stages `Use(number)`, previews that picture and remembers the
   number. So leaving Profile and returning, or an *Apply*, stages nothing again; the memory ends with the Holm window, as
   the candidate does. *Apply* names the number; the core holds
   the encoded bytes, so no picture travels in an intent. *Remove picture* stages `Remove`.
3. *Reset to defaults* asks the question of HUB-006; on yes it stages, for every switch row of the seven draft pages in
   `HubView`, its default (a default equal to the real value removes the draft instead, `hub.md` S5.4). It never touches
   the five check boxes of the Start page or the profile.
4. The footer's *Apply* (also Enter in the name or status field, HUB-005) is active only while a draft exists. It sends one `Hub::Apply`
   with every staged switch and the profile draft, then clears the drafts. A name or status over its limit is cut by the
   core, not refused (`friends.md` F1). Only the start-at-sign-in switch can be refused: its row shows the applied value from
   *Apply* on, and on a failure the view shows the system's value again and the line of `hub.md` S5.6. The check boxes of the
   Start page and of the update page send `Hub::Apply` with their one row and no profile at once; they stage nothing and
   clear no draft.
5. Changing page keeps the drafts (HUB-006). Closing the window with drafts asks "Unapplied changes" with *Keep editing*,
   *Discard*, *Apply and close*; *Restart now* asks the same first (HUB language page).
6. Closing without drafts, *Discard* and *Apply and close* drop all drafts with the window. So does a `HubView` that ends
   for any other reason (the system destroyed the window).

**State table of one setting row** (D1, D3)

| State \ Event | User flips | Real value changes elsewhere | *Reset* confirmed | *Apply* | Apply of this row fails | Window closes |
| --- | --- | --- | --- | --- | --- | --- |
| Clean (shows real) | Staged | shows new real; Clean | Staged at default, unless default = real | n/a: nothing to apply | Clean, shows the system's value and the line | gone |
| Staged (shows draft) | back to real: Clean | shows draft; if draft = new real: Clean | Staged at default; Clean if default = real | sent; Clean | (flipped again since) keeps the draft, the line shows; if draft = real: Clean | after the question: Discard gone, Apply sent, Keep editing stays |

**State table of one conversation's draft** (D2)

| State \ Event | Typing | Send | Other conversation opened | `editing` starts | `editing` ends | Conversation gone | Other view update | Program ends | Text deleted to empty | Page left or window closed | Enter, box `Off` or text blank |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |---|---|---|
| Empty | Typed | nothing to send | kept | Set aside (empty) | n/a: no edit | dropped | stays | lost | Empty | kept (Empty) | nothing sent |
| Typed | Typed | sent; Empty | kept | Set aside | n/a: no edit | dropped | stays | lost | Empty | kept | nothing sent; kept |
| Set aside (edit under way) | edit draft changes | edit sent; stays until `editing` ends | `editing` ends: back to Typed or Empty | new message: new edit draft; stays Set aside | back to Typed or Empty | dropped with the edit | stays | lost | empty edit draft; stays Set aside | kept; the next chat view follows `editing` (D2.2) | nothing sent; stays |

**State table of the Holm window**

| State \ Event | Draft made | Last draft gone | Close, Esc, back with no page | *Restart now* | Answer *Keep editing* | Answer *Discard* | Answer *Apply and close* |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Closed | n/a | n/a | n/a | n/a | n/a | n/a | n/a |
| Open, no drafts | Open, drafts | stays | Closed | restart | n/a | n/a | n/a |
| Open, drafts | stays | Open, no drafts | Asking | Asking (restart waits) | n/a | n/a | n/a |
| Asking | n/a: page blocked (HUB-005) | question stays; answers act on what is left | stays | stays | Open, drafts; restart dropped | Closed, or restart | `Hub::Apply`, then Closed, or restart |

| State \ Event | `HubView` ends by itself | A question of an area arrives | `OpenWindow` to another page | Program ends |
| --- | --- | --- | --- | --- |
| Closed | stays | waits in its view (`hub.md` S4.2) | opens | nothing |
| Open, no drafts | Closed | queued and shown | page changes | gone |
| Open, drafts | Closed; drafts dropped | queued and shown | page changes; drafts kept | drafts lost |
| Asking | Closed; drafts and question dropped | queued behind "Unapplied changes" | page changes under the question, which stays | drafts lost |

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A | A view cannot be built (a mistake in our program, A3) | the last view stays; `error.log` has a line; development builds stop | all core state | at the next batch that marks the area |
| C1 | The item of an intent is gone | nothing happens | everything | never; the user sees the new view |
| C2 | Typed text over the field's limit, in a field that refuses (D2.4) | the area's refusal in its view | the text in the field, not yet cleared | when the user shortens it |
| D3.4 | The start-at-sign-in switch of an *Apply* fails | its row back at the real value, and the line of `hub.md` S5.6 | every other applied value | when the user flips and applies again |
| D3.4 | The disk thread is dead while applying | `storage.md` | the values in the core's memory | after `WorkerBack(Disk)` |
| D | The program crashes or ends | "Holm has a problem" (architecture 9.4) or nothing | applied values only; drafts are lost | never |

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Views sent per batch | at most one per area | architecture 3.4 |
| Drawings per batch | at most one | architecture 3.4 |
| Memory of UI tree and views | 2 MiB | architecture 11.1 |
| Length of typed text | the limit of its field, in its owning chapter | architecture 8.5 |
| Text drafts | one per `DraftKey`, no other limit | *proposal*; bounded by the number of conversations |
| Questions shown | one per window; more wait in the queue (`hub.md` S4) | HUB-007 |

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
| Page left, window closed | each of its views arrives once as `None`; its pictures are freed (B2, B3) |
| Reaction intent for a deleted message id | dropped, no other message changed (C1) |
| Draft for Anna, open Ben, back to Anna | Ben's box empty, Anna's draft back (CHT-024) |
| Draft, edit an older message, cancel | the draft is back (CHT-024) |
| Draft for Anna, Ben opened, text typed, *Send* | the intent names Ben's key; Anna's draft is unchanged (D2.3) |
| Half-typed status, a profile arrives from the account | typed text stays (ACC-024) |
| Draft for Anna; page left, search filters the list, chats not loaded | the draft stays; after Anna is removed, a chat view drops it (D2.5) |
| Refused friend code | the text is still in the field (D2.4) |
| Live field: an older view arrives while typing | the typed text stays (D2) |
| Profile name typed, *Discard*, open again | the old name (D3.6) |
| Choose a picture, *Apply* | `Use(number)` sent; the preview showed that picture before (D3.2) |
| `Chat::Front`, a sync | no `UserAct` is made (intent rule 4) |
| Password with leading blanks and a tab | arrives byte for byte (intent rule 3) |
| GIF clicked and "Say hi" while a text is typed | the typed draft stays (D2.3) |
| Picture chosen, *Apply*, Profile left and opened again | nothing staged, *Apply* inactive (D3.2) |
| Draft name typed, nothing applied | preview shows its initials and name colour (D3.1) |
| *Animations* staged, sync brings a new `ClockStyle` | draft stays, *Apply* active and works (ACC-024, HUB-006) |
| Authenticator switched on through the Start page, no draft | closing asks nothing; the row shows on (HUB-006) |
| *Reset* on Weather, *Apply* | changed switches on General at their defaults (HUB-006) |
| The sign-in switch fails during *Apply* | the others applied; that row shows its real value (D3.4) |
| Edit under way, another conversation opened and back | no edit; the conversation's draft is there (D2.2) |
| Wrong lock password, then the right one | the text stays after the first, is wiped after the second (D2.6) |
| `Paste` into a password field | `Pasted` with its `FieldId` arrives once (*One-shot values*) |
| General shown, the account raises its question | the question shows (B1) |
| Draft name "Anna " while the name is "Anna" | *Apply* inactive, closing asks nothing, the field keeps the text (D1) |
| Sign-in form typed, other page, back to Profile | the text is there; closed and reopened window: empty (D2) |
| Edit ended while the chat page was closed, page opened | no edit draft; the conversation's draft (D2.2) |
| Draft, *Restart now* | the question appears before anything closes (D3.5) |
| Self-test with hand-written views | the pictures of architecture 5.3 come from views alone (view rule 2) |

## Not in this document

- The fields of each area's view and its intents: the owning document of that area (`notch-cards.md`, `hub.md`, `chat.md`,
  and the others).
- Which card wins, sizes and springs: `notch-cards.md`, `motion.md`. Widgets, focus order, screen reader names, input
  methods: `widgets-and-text.md`.
- The message types and the batch: `events-and-effects.md`. What the disk does with applied values: `storage.md`.
- Left open: the three conflicts at the top; whether drafts are to survive a restart of the program (no chapter asks
  for it, so they do not).
