# View models, intents, page state and drafts

Design document (Phase 2, step 6), one draft. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 2.6, 3.4, 5 and 8.5, and `events-and-effects.md`, whose four top types (`Event`, `Effect`, `Intent`, `ViewUpdate`)
this document fills in for the border between core and UI. Values marked *proposal* are guesses of this draft.

**Conflicts for the planner**

1. Architecture 5.1 names view models per window (`NotchView`, `HubView`, `StreamView`, `CallView`, `OverlayPickerView`);
   `events-and-effects.md` makes `ViewUpdate` an enum with one variant per area. This draft keeps both: an area sends its
   own views, and the UI puts a window together from them (step A). `NotchView`, `StreamView`, `CallView` and
   `OverlayPickerView` are each the view of one area; the Holm window is `HubView` plus the views of its page.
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
| Which pages show | the areas that own their content | from the facts `PageShown(PageKey)`, `PageLeft(PageKey)` of `hub.md` (Holm window) and `PageShown(Page)`, `AiPageShown` of `notch-cards.md` (open notch), and each area's own card and pop-out facts | no | yes |
| Decoded pictures in views | whoever holds a `PixelsId` | counted references (view rule 4) | no | freed with the last holder |
| Page state: focus, scroll place, hover, open menu, selection, caret, input method composition | UI | per window and page | no | yes |
| Text drafts of conversations and message edits (D2) | UI, one store for the run | map `DraftKey` (conversation, or conversation and message) → text | no | yes |
| Sign-in form and lock password fields | UI, Holm window | email and passwords, in buffers wiped when dropped | no | yes, also when the window closes |
| Setting drafts and profile draft (D3) | UI, Holm window | `SettingDrafts { staged: map SettingName → bool, profile: ProfileDraft }` | no | yes, also when the window closes |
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
   (architecture 8.5). Numbers, times, sizes and counts are formatted by the core ("99+" above 99, no badge at 0, HUB-004).
4. **Pictures are handles.** A cover, avatar, GIF frame or stream picture is a `PixelsId`: a type of `holm-view` that wraps a
   counted reference (`Arc`) to the decoded `Pixels` of `holm-base`. There is no store and no lookup: the UI reads the pixels
   through the handle. Two handles are equal when they point to the same buffer, so comparing views costs no pixel work. The
   buffer is freed with its last holder; the UI drops what it made from a picture once no current view holds the handle.
   The pixels were decoded by a job; the UI never decodes.
5. **Everything in a list has an id.** A row, message, friend, file, tile, chip or menu entry carries a stable id from its
   area (a friend key, a message id, a setting name, a transfer id). A position in a list is never an id. `SettingName` and `PageKey` (`hub.md`) are types of `holm-view`.
6. **Hidden means absent.** What a system cannot do (capabilities, architecture 6.2) is not in the view. The UI never asks
   the platform.
7. **Real values only.** A view shows saved values. Drafts are laid over it by the UI (D1). The one exception is a value the
   UI cannot make itself: the picture just chosen for the profile (D3.2).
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
| Colour picker, QR selection | `OverlayPickerView` |

`NotchView` is one struct in `holm-view`, the notch view of area `Overlay`. Its parts are explained where they are made:

| Fields | Document |
| --- | --- |
| `state`, `size`, `slot`, `card`, `page`, `sections`, `tools`, `dots`, `rings`, `volume_inline`, `menu` (the right-click menu), and any further member listed there | `notch-cards.md` |
| `shape { w, h, radius, ear, scale, lean }`, `views: Vec<{ view: ViewId, opacity, scale, offset_y }>`, `ring_turn` (degrees), `feel` | `motion.md` |
| `frame { box_w, box_h, notch_x, buffer: Rect, scaling, fit_scale }`, `fade: Option<{ to, ms }>` | `overlay-window.md` |

Also listed here so that the UI finds them in one place:

- `Overlay`: `ShortcutDialogView { open, now_text, pressed_text, hint_shown }` (`overlay-window.md` step 11): "Now:
  {shortcut}", the keys shown large, and whether the red line "Add Ctrl, Alt or Win (or use an F-key)" shows.
- `Overlay`: each screen entry of the right-click menu carries the screen's id and `ticked`; choosing it names that id, so
  a screen plugged in while the menu is open changes nothing about the choice.
- `Update`: `UpdateView { version_label, status_line, check_button { text, enabled }, update_button: Option<{ text, enabled,
  tooltip }>, reason: Option<{ text, link }>, row: Option<{ text, clickable, percent }>, auto_check: bool }`; `percent` drives
  the ring, `reason` has its text and link together or neither.
- `Overlay`: `NotchView.slot` carries `number: u32`, raised by one each time a pop-out takes the slot, also when the
  content is the same; `motion.md` M4.5 reads it for the pulse.
- `Media`: `ViewUpdate::Media(MediaView)`, members as in `media.md`, *View update*.
- `Hub`: `HubView.feel`; it and `NotchView.feel` are `Feel { animations, bounce, jelly }`, the values in force (`motion.md`).
- `Look`: `LookView`, `DesignPageView`, `SkyView`, fields as in `look.md`, *Inputs and outputs*; `DecorView`
  (`winter-and-verity.md`).
- `Tools`: `ViewUpdate::Tools(ToolsView)`, parts as in `tools.md`, *View*. The UI resolves the `sky` colour of the large clock
  from the media and weather views.
- `Outside`: the views listed under *View updates* of `tools-outside.md`.
- `Calls`: `StreamView` and `CallView` carry the members listed under *Views* in `streams-and-calls.md`.

**One-shot values.** `Pasted { field: FieldId, text }` (`tools.md` C7, `widgets-and-text.md` 8.6) is delivered once, as
`ViewUpdate::Tools`, whose payload is either the `ToolsView` or one `Pasted`. A `Pasted` is appended to the list of its batch
without dirty mark, comparison or on-screen test, and nobody keeps it; its text is in a buffer wiped when dropped.

**Field ids.** `FieldId(u32)` is a type of `holm-base`. The UI gives one to every text field, password fields included,
and sends it in `Clipboard::PasteInto(field)`; the core does not interpret it and only hands it back.

### Intents (UI to core)

`Intent` has one variant per area. It enters the core as `Event::Ui(Intent)` (`events-and-effects.md`). Rules:

1. **What the user did, no decision** (architecture 5.1): `Chat::Send { chat, text }`, not "send if online".
2. **By id.** An intent names the item by the id it had in the view the user saw (view rule 5).
3. **Text is raw.** Typed text goes in as typed. The core cleans it once, in `core::intent`, with the length limit of the
   field (architecture 8.5); the UI does not shorten it.
4. **Permission carries proof.** An effect that starts a program, opens a system page or asks for a permission needs a
   `UserAct` (architecture 4.5, ACC-025). It is not a field of an intent. `core::intent` makes it while it handles an intent
   that a click or a key press sends (*Apply* by Enter counts), and only that code can make one. An intent the UI sends by
   itself, a sync or a timer never gets one. The rule for the UI's intents: only one that is sent because of a button
   release, a menu entry or an Enter or Space key press can get a `UserAct`. Intents sent on pointer movement, focus,
   layout, typing or a page showing (for example `Chat::Front`, `Chat::Draft`, `Chat::LoadGif`, the pointer and measure
   intents of the notch, `Floor`, `VerityPointer(Moved)`) never get one. `core::intent` lists the variants that can in one
   `match`, so a new intent gets none until it is added there. One other source exists: `StartHandy` at start may be made
   from this computer's own stored consent (the `Dictation` switch with `Answers.handy` not *no*, `tools-outside.md` D2).
   A sync or a timer never makes one. `AskPosition` needs no `UserAct`.
5. **One step per intent.** *Apply* is one intent with all drafts (D3), so the core applies them together.

The intents of the Holm window are those of `hub.md`; the core there owns the page, the history and the window state. The
drafts of this document use `Hub::Apply(Vec<(SettingName, bool)>, Option<ProfileDraft>)`, `Hub::Close` (or `Hub::Back` with
nothing to go back to) and `Hub::Restart`. `ProfileDraft { picture: Option<PictureChange>, name: Option<String>, status:
Option<String>, colour: Option<Option<u8>> }`, with `PictureChange` either `Use(candidate number)` or `Remove`; an absent
field is unchanged, and `colour: Some(None)` clears the chosen colour (FRD-016). All other intents belong to their areas.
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
2. Every area whose view-relevant state changed in the batch sets its dirty mark. An area that has nothing on screen and
   no view still to end does not set it (step B).
3. For each dirty area the core builds its view, compares it with the last view sent, and keeps it only if they differ.
   Then it clears the mark.
4. The kept views go to the UI as one list, in the order of the area table. Ten media events in one batch give one view.
5. The UI replaces the views, puts the windows together, lays drafts over them (D1), and draws at most once.

### B. What is built

1. The core builds a view only for what is on screen: `NotchView` always; `HubView` only while the Holm window is open; a
   page's content only while that page shows; a stream, call or picker view only while its window exists. *Open* and
   *exists* mean created and not yet destroyed: a minimised Holm window, or one hidden for a picker, keeps its views and
   its drafts (`hub.md` S2.4). One exception: a view that carries a question of its area (`hub.md` S4.2, such as the
   account's "Which friend code?") is built whenever the Holm window is open, whatever page shows.
2. A fact that a page shows (`PageShown`, `AiPageShown`) makes every area that hears it and has content there dirty at
   once, so it shows current values; no table of pages and areas exists beside the areas' own documents. When the page is
   left, the area stops its timers and requests (HUB-004) and its view goes out once as `None`. `ViewShown`, `ViewHidden`,
   `Unfold` and the like are no facts of `notch-cards.md`: `motion.md` reads view changes from `NotchView`, and areas such
   as `Outside` use `PageShown`, `PageLeft` and `Closed(how)`.
3. Closing the Holm window ends all its views, which frees their pictures (GIFs: `chat.md`).
4. After a design or language change takes effect (at the next start, DSN-002, OVL-043) all views are built anew; nothing
   of the old texts survives.

### C. An intent arrives

1. The core looks up the id the intent names. If the item no longer exists (the message was deleted, the friend removed,
   the transfer ended while the click was on its way), the intent is dropped and nothing happens. No other item is chosen
   in its place.
2. Typed text is cleaned and measured (rule 3 of *Intents*). Over the limit, what the owning document says happens: a
   field that refuses shows the area's refusal, any other is cut (a live field, the profile's name and status).
3. The area handles it like any event (`events-and-effects.md`, part A).

### D. Page state and drafts

**D1. Laying drafts over a view.** The UI shows a draft where one exists, the real value of the view everywhere else. When
a view brings a new real value (account sync ACC-024, the notch's menu, the Start page, another window), the UI takes it,
and the draft for that row stays. A draft equal to the new real value is no change and is dropped (so *Apply* is not
active for it, HUB-006).

**D2. Text fields.** Where a typed text lives depends on who needs it.

*Live fields* (note, calculator sum, reminder; the owning area acts on every change): the area holds the text, the UI sends
each change as the area's intent, and the view carries the text with a number `text_rev`. The area raises the number only
when it changes the text itself (cut at a limit, emptied after adding). The UI replaces what the field holds only when the
number rises, so a view that is a keystroke behind never undoes typing.

The weather place field (`tools-outside.md` W2) is a live field too. A field the UI has just built is filled from the
view's `text`, whatever its number.

*Fields sent once* (everything else): the UI holds the text. No intent is sent per key, except where the owning document
lists one (`Chat::Draft` for the message count, `Notch::Typed` for the keyboard, `SearchGifs`, `Chat::Search`). A view
update never changes such a text (ACC-024: "the typed text stays"); it is emptied only as step 4 and step 6 say.

1. **Message boxes.** Opening a conversation shows that conversation's draft, under its friend key or group id; another
   conversation's text never shows in its box (CHT-024). Pasted line breaks stay (`chat.md` P2). When the UI shows
   a kept draft in a conversation it has just opened, it sends `Chat::Draft` once, so that the message count is right.
2. **Edit.** *Edit* and Esc send `chat.md`'s `BeginEdit` and `CancelEdit`; the core holds which message is edited. When the
   chat view's `editing` names a message, the conversation's draft is set aside and an edit draft opens with the message's
   text as it is (CHT-010). The UI compares conversation and message id: *Edit* on another message drops the first edit
   draft and opens the new one, the conversation's draft stays aside. When `editing` ends (saved, cancelled, the message
   gone, or another conversation opened, `chat.md` P2), the edit draft is dropped and the conversation's draft, empty or
   not, is kept under its key. A refused edit leaves `editing` as it is, so its text stays.
3. **Send.** `Chat::Send { chat, text }` names the key the draft is stored under, never "the open chat". The UI sends it only
   while the box is `On` (`chat.md` O1) and the text is not only blanks. Chat splits long text and refuses none of it, so
   the draft is cleared at once. A failed delivery is shown by the message's own state; the text is in the message.
4. **Other fields that can be refused** (friend code, group name, two-factor title and secret, web search, lock password
   forms). The text stays when the intent is sent. The area's view says when it was accepted (the form closes, or the
   view's counter `taken` rises), and only then the UI clears it. For an edit the UI does not drop the draft on sending
   `Chat::Edit`; it drops it when the chat view's `editing` ends (a refused edit keeps its text, CHT-010).
5. **A conversation that is gone.** The chat view lists the ids of all conversations that exist (`known`), whatever the
   search field shows. When a chat view arrives from a loaded book, the UI drops drafts whose id is not in `known`. A closed
   page, a filtered list or chats not yet loaded drop nothing.
6. **Sign-in form and password fields.** They live as long as the Holm window at most, not the run. A password stays in
   its field after a try that is refused, as in 2.10.1 (on the lock screen it is then selected whole). It is wiped when
   the try succeeds (the account view shows signed in, the lock screen opens, the lock page's `taken` rises) and when the
   page or window goes. The intent carries its own wiped copy. Password fields have a `FieldId`, so paste works, and
   no `DraftKey`.

**D3. Setting drafts and the profile draft** (the draft pages of HUB-006, and Profile, FRD-016).

1. Flipping a switch on a draft page stages its value; nothing is sent. A value equal to the real one removes the draft. The
   name, status and colour of the profile are staged in the same way, on each change; they are not text drafts of D2.
2. *Choose picture* sends the path to `friends.md`, whose job decodes and shrinks it. The core keeps the result as the
   candidate until the Holm window closes, and the profile view carries `candidate: Option<{ number, picture: PixelsId }>`.
   When a new number appears the UI stages `Use(number)` and previews that picture. *Apply* names the number; the core holds
   the encoded bytes, so no picture travels in an intent. *Remove picture* stages `Remove`.
3. *Reset to defaults* asks the question of HUB-006; on yes it stages, for every row in `HubView`, its default (a default
   equal to the real value removes the draft instead, `hub.md` S5.4). It never touches the profile.
4. *Apply* (also Enter in the name or status field, HUB-005) is active only while a draft exists. It sends one `Hub::Apply`
   with every staged switch and the profile draft, then clears the drafts. A name or status over its limit is cut by the
   core, not refused (`friends.md` F1). Only the start-at-sign-in switch can be refused: its row shows the applied value from
   *Apply* on, and on a failure the view shows the system's value again and the line of `hub.md` S5.6.
5. Changing page keeps the drafts (HUB-006). Closing the window with drafts asks "Unapplied changes" with *Keep editing*,
   *Discard*, *Apply and close*; *Restart now* asks the same first (HUB language page).
6. Closing without drafts, *Discard* and *Apply and close* drop all drafts with the window. So does a `HubView` that ends
   for any other reason (the system destroyed the window).

**State table of one setting row** (D1, D3)

| State \ Event | User flips | Real value changes elsewhere | *Reset* confirmed | *Apply* | Apply of this row fails | Window closes |
| --- | --- | --- | --- | --- | --- | --- |
| Clean (shows real) | Staged | shows new real; Clean | Staged at default, unless default = real | n/a: nothing to apply | cannot happen | gone |
| Staged (shows draft) | back to real: Clean | shows draft; if draft = new real: Clean | Staged at default; Clean if default = real | sent; Clean | Clean, shows real, failure told | after the question: Discard gone, Apply sent, Keep editing stays |

**State table of one conversation's draft** (D2)

| State \ Event | Typing | Send | Other conversation opened | `editing` starts | `editing` ends | Conversation gone | Other view update | Program ends |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Empty | Typed | nothing to send | kept | Set aside (empty) | n/a: no edit | dropped | stays | lost |
| Typed | Typed | sent; Empty | kept | Set aside | n/a: no edit | dropped | stays | lost |
| Set aside (edit under way) | edit draft changes | edit sent; stays until `editing` ends | `editing` ends: back to Typed or Empty | new message: new edit draft; stays Set aside | back to Typed or Empty | dropped with the edit | stays | lost |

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
| A | A view cannot be built (a mistake in our program) | the last view stays; development builds stop | all core state | at the next batch that marks the area |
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
| *Animations* staged, sync brings a new `ClockStyle` | draft stays, *Apply* active and works (ACC-024, HUB-006) |
| Authenticator switched on through the Start page, no draft | closing asks nothing; the row shows on (HUB-006) |
| *Reset* on Weather, *Apply* | changed switches on General at their defaults (HUB-006) |
| The sign-in switch fails during *Apply* | the others applied; that row shows its real value (D3.4) |
| Edit under way, another conversation opened and back | no edit; the conversation's draft is there (D2.2) |
| Wrong lock password, then the right one | the text stays after the first, is wiped after the second (D2.6) |
| `Paste` into a password field | `Pasted` with its `FieldId` arrives once (*One-shot values*) |
| General shown, the account raises its question | the question shows (B1) |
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
