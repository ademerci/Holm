# Hub

Draft 1 (Phase 2, step 6). Owner of the Holm window ("the hub"): its life, its pages, drafts with *Apply*, questions, the
settings lock and the achievements.

**Conflicts for the planner**

1. **Messages not yet in `events-and-effects.md`.** That document gives the area `Hub` all four columns but lists no messages;
   the messages are those of *Inputs and outputs* here. New names for other documents are marked *proposal*.
2. **Drafts.** `architecture.md` 4.5 and `view-models.md` (D3) keep unapplied switches and the profile draft in the UI, and so does
   this document. The UI therefore also holds the queue of questions and asks "Unapplied changes" before it sends `Close` or
   `Restart`.
3. **Achievements live in `holm-tools` but are owned here.** Architecture section 2 puts the achievement rules into the crate
   `holm-tools`; this document describes them under the area `Hub`, and the code is a module of `holm-tools` that `hub` calls.
4. **Texts the chapters ask for but do not give.** Texts marked *proposal* are built as written until `open-decisions.md` says
   otherwise.
5. **Other documents that must follow.** `overlay-window.md` (window calls, work area in `NotchScreen`, minimum size, shortcut
   dialog window, capture before the first show), `notch-cards.md` (one achievements card), `friends.md` (Active now starts and
   stops by `PageShown` / `PageLeft`), `first-start.md` (second start, data lines), `account-sync.md` (offer
   after 4 s, merged trophies), and the senders of the facts in S8.2. Where they differ from this text, this text says what `hub`
   needs.
6. **Beam switches.** `features/hub.md` lists four Beam switches; `open-decisions.md` BEA-018 (a) puts a fifth on the page. This
   document builds five.

## Purpose

The hub is Holm's one normal window: a sidebar with the friends pages, the tools and the settings, and the chosen page on the
right. Here the user flips switches and applies them together, protects the window with a password, changes the keyboard
shortcut, the start page, the language and the start at sign-in, and sees what Holm has achieved. Everything a page does not
need is given back when the window closes, and a screen stream never shows it.

## Features

| ID | Where |
| --- | --- |
| HUB-001 | Open the hub, one window only: S2.1, S2.3, state table S2.8 |
| HUB-002 | Frame, size, position, maximize: S2.2 |
| HUB-003 | Version and island in the sidebar: S3.2 |
| HUB-004 | Sidebar, header, badges, own card, page life: S3 |
| HUB-005 | History, back, Esc, flipping a row: S3.4, S5.1 |
| HUB-006 | Drafts with *Apply*, at once, reset, close question, sync: S5 |
| HUB-007 | Questions inside the window and their queue: S4 |
| HUB-008 | Closing gives everything back: S2.6 |
| HUB-009 | Hidden from the user's own screen stream: S2.5 |
| HUB-010 | Settings lock screen, page and wait: S7 |
| HUB-011 | General page and its two buttons: S6.1 |
| HUB-013 | Shortcut dialog: S6.2 |
| HUB-015 | Pop-outs page, system page only on the user's own click: S6.3 |
| HUB-016 | Calls and privacy page and what applying does: S6.4 |
| HUB-017 | Beam, Friends, Weather pages: S6.5 |
| HUB-018 | The five check boxes of the Start page: S6.6 |
| HUB-019 | Language page and *Restart now*: S6.7 |
| HUB-020 | Updates page shell: S6.8 |
| HUB-021 | Pages of other areas and the first account offer: S2.7, S3.1 |
| HUB-024 | Achievements: counters, streak, night owl, unlock: S8 |
| HUB-025 | Achievement card, page, sharing, sync: S8.5, S8.6 |
| HUB-029 | Other windows and their life beside the hub: S2.6, S9 |
| OVL-034 | Start page editor: S6.6 |
| SET-008 | Start with Windows / Start at sign-in: S5.6 |
| SET-009 | Switches staged until *Apply*: S5 |
| SET-010 | Reset to defaults: S5.4 |
| SET-011 | A switch shows only where it can work: S5.7 |
| SET-012 | Settings lock: S7 |
| CRY-030 | Password hash for the lock: S7.2 (function in `crypto.md`, F19) |

The hub's page contents owned elsewhere: HUB-012 jelly (`motion.md`), HUB-014 Winter (`winter-and-verity.md`), HUB-022 Wi-Fi
(`notifications.md`), HUB-023 Color picker (`tools.md`), HUB-026 to HUB-028 activity, Active now and waves (`friends.md`),
HUB-030 keyboard and screen reader (`widgets-and-text.md`). This document gives them their place, their page life (S3.3) and,
for Winter, the draft rule (S5).

## State

All state below is owned by the core, area `Hub`, unless the row says otherwise.

| What | Owner | On disk | At the end of the program |
| --- | --- | --- | --- |
| `Window`: `Closed`, `Locked`, `Open`, with `minimized: bool` and `maximized: bool` | core | no | lost |
| `Page`: a `PageKey`; while `Locked` the wanted page. Which chat is open belongs to `chat.md` | core | no | lost |
| `History`: page keys, newest last | core | no | lost; emptied when the window closes |
| `SettingDrafts`: staged values by row id, and `ProfileDraft { picture: Option<PictureChange>, name, status, colour: Option<Option<u8>> }`, `PictureChange` = `Use(candidate number)` or `Remove` (`view-models.md`, *Intents*) | UI (`view-models.md` D3) | no | lost, also when the window closes (a `HubView` that ends drops them); the close question protects them |
| Questions: the queue and the one shown (S4) | UI | no | lost |
| `JellyShown`, letters typed of the hidden word (at most 5) | core (`motion.md` M7.5) | no | lost when the window closes |
| The restart banner, text typed in a field, focus, scroll, hover, open menus | UI page state | no | lost |
| `PendingOpen`: the newest `OpenWindow` that waits (S2.1) | core | no | lost |
| `WorkArea`, `Scaling` of the notch's screen: copy of the last fact `NotchScreen` | core | no | lost |
| `NotchReady` seen; notch open (`NotchOpened` without a `Closed(how)` yet) | core | no | lost |
| `ApplyError`: cause of a refused sign-in entry | core | no | lost |
| `PickerHides`: the window is hidden for a picker or scan (S6.9); `ShownAt`: the rectangle of the last `Place`, then of the last `WindowBounds(Hub, Some)` | core | no | lost when the window closes |
| `RestartWaits`: a restart waits for `AutostartDone` (S6.7); `RestartLine`: the restart failed | core | no | lost |
| `ReplaceName`: the name of an unanswered `AskReplace` (S4.6) | core | no | lost |
| `Unsaved`: the achievement facts counted since the last `Written(Trophies)`, shaped like `Waiting` (S8.1) | core | no | lost |
| `SignIn`: whether the system's entry names this program, and a change still to send | core | the system's entry | the entry stays |
| `NeedsClick`: switches that came from the account and wait for a click here (S6.3) | their owners; the hub keeps the last facts | owner's | owner's |
| The settings values: the one typed copy of the `Settings` part (`storage.md`) | core; the hub reads it when it builds a view and changes a member only by `Setting::Set` (S5.5) | `settings.json` | kept |
| `OwnCard`, `Capability` of `MediaKeys` and `Location`, `AnimationsInForce`, `backdrop`, `window_corners` and `wash` of `RunningLook`: the last one heard | core | no | lost |
| `LockWait` {`Until` time, `Tries` whole number} | core | `holm3.json` member `LockWait` (`storage.md`) | kept |
| `SettingsLockEnabled`, `SettingsLockHash` | core | `settings.json` (`formats-files.md` 5.4) | kept |
| `LockJob`: `OpId`, the form that sent it, the new password (wiped with the entry), `orphaned: bool` | core | no | lost |
| `Trophies`: counters, unlock times, `StreakDay` | core | `achievements.json` (`formats-files.md` 9) | kept |
| `Waiting`: achievement facts that came before `Trophies` loaded (S8.1) | core | no | lost |
| `PendingCards`: loud unlocks whose card has not been answered | core | no | lost; the page still shows them |
| `TrimTimer`: the 5 s timer after closing | scheduler | no | lost |
| Window handle, its pixels, glyph cache, decoded pictures | program `holm`, main thread | no | dropped at close (S2.6) |

`AccountOffered` (HUB-021) and `HotKeyCombo` are setting members owned by `storage.md`.

A **row id** (`SettingName`) names one switch row of the chapter's switch table, and its value is always a `bool`. The core alone
knows where a row is stored: a `bool` member; one bit of `WinterFeatures` (only that bit is changed, so a synced change of another
bit stays); "Beam in the tool bar" = `beam` is not in `HomeHiddenTools`; "Load GIFs by themselves" = `GifAutoLoad` in `holm3.json`;
the sign-in row = the system's entry. A member's name in `SettingsChanged` and `Setting::Set` is its `settings.json` name.

`SettingName` has one variant per row of the switch table, named like the row's setting in the chapter (`Animations`,
`MutePopOuts`, ...), plus `Autostart`, `BeamInToolBar`, `GifAutoLoad` and `Winter(bit)`; the five check boxes of the Start page
are rows too, and so is `CheckForUpdatesAutomatically` (S6.8). `PageKey` is `Activity`, `Chat`, `Achievements`, `Add`, `Totp`, `Network`, `Color`, `Profile`, `Language`,
`General`, `Winter`, `Popouts`, `Privacy`, `Beam`, `Friends`, `Weather`, `Start`, `Design`, `Lock`, `Updates`: the chapter's
page keys. `StartLayout`'s `Change` is `MoveSection(name, place)`, `SetSectionHidden(name, bool)`, `SetSectionSwapped(name,
bool)`, `MoveTool(name, place)`, `SetToolHidden(name, bool)` or `Reset`. `Tag` is a value of the setting `Language`
(`system` for *System default*).

## Inputs and outputs

Types as in `events-and-effects.md`. An area never calls another area; what goes between areas is a fact (architecture 2.6).

**Intents** (`Hub::Intent`):

| Intent | From |
| --- | --- |
| `Go(PageKey)`, `Back`, `Close`, `ToggleMaximize`, `BeginDrag(Move or an edge)` | sidebar, back button, Alt+Left, mouse back button, Esc, the two round buttons, header, edges; there is no intent to minimize, only the system does that (S2.4); a close asked by the system (Alt+F4, taskbar) reaches the UI, which treats it as the cross |
| `Apply(Vec<(SettingName, bool)>, Option<ProfileDraft>)` | *Apply*; Enter in Profile's name or status field; a check box of the Start page (one item) |
| `ConfirmHere(SettingName)` | the button of S6.3 |
| `Restart` | *Restart now* (language page and design page) |
| `TypedKey(Option<char>, modifiers)` | every key press on General outside a text field; `TypedKey(None, ..)` when the window loses the focus or a question shows (HUB-012) |
| `Focused` *proposal* | the window gained the focus (S5.6) |
| `AnswerReplace(bool)` *proposal* | the buttons of the question of S4.6 |
| `Unlock(password)`, `LockEnable(new, confirm)`, `LockChange(current, new, confirm)`, `LockDisable(current)` | lock screen and lock page |
| `StartLayout(Change)` | Start page |
| `SetLanguage(Tag)` | Language page |
| `StoreAnswer(bool)` | answer to the Store question on General, two buttons (`first-start.md` P2, step 2), passed on to `Data` |

The buttons "Reset Position" and "Change…" send `Settings::ResetPosition` and `Shortcut::StartRecording` of `overlay-window.md`.
The profile picture is chosen with `Friends::ChoosePicture(path)`; `friends.md` decodes it, and the profile view gives the candidate
picture with its number, which the UI stages as `Use(number)`.

**Events and facts** the area handles:

| Event or fact | From | Meaning |
| --- | --- | --- |
| `System::Started`, `Timer(TimerKey::Hub(…))`, `Resumed`, `ClockChanged`, `Ending`, `WorkerDied` | `events-and-effects.md` | as there |
| `System::Capability(MediaKeys or Location, ..)` | platform backend | S5.7 |
| `WindowBounds(Hub, Option<Rect>)` | `OverlayWindow` (`overlay-window.md`; the hub hears it too) | a `Some` replaces `ShownAt`, a `None` changes nothing (S6.9) |
| fact `SettingWritten(name, origin)` *proposal* | `Setting::Set`, whoever called it | a real value changed: the view is built again (S5.8) |
| fact `RunningLook { wash, backdrop, window_corners, .. }` (the last two *proposal*) | `look.md`, once at `Started` | S2.1, S6.5 |
| fact `OpenWindow(Hub(PageKey, Option<ChatTarget>))` | notch tool, menu, a card's *Show* / *Reply*, Active now's *Message*, the authenticator's "+", a second start, account's offer and question; `chat.md` sends it for *Reply* and the picture of a message card, `tools-outside.md` sends `OpenWindow(Hub(Totp, none))` for the notch's "+" and row | S2.1. The hub ignores the chat target; `chat.md` hears the same fact and keeps it |
| `DiskEvent::Loaded`, `LoadFailed`, `Written`, `SaveFailed` (`Settings`, `Holm3`, `Trophies`), `PermitChanged` | `storage.md`, `first-start.md` | real values, results of saves |
| `WindowCreated(op, Hub, result)`, `WindowLost(Hub)`, `WindowState(Hub, {minimized, maximized})` *proposal* | `OverlayWindow` | the window exists or not; the user minimized, restored or maximized it through the system |
| `Hub::Event::LockChecked(OpId, Result<bool>)`, `LockHashed(OpId, Result<text>)` | crypto jobs F19 | `crypto.md` |
| `Hub::Event::AutostartDone(OpId, Result<bool>)` (the state read back), `AutostartState(bool)` | platform | SET-008 |
| facts `NotchReady`, `NotchOpened`, `Closed(how)` | `notch-cards.md` | held card (S8.5), streak day (S8.3), trim (S2.6) |
| fact `NotchScreen { .., work: Rect, scaling }` *proposal* for the two new fields | `overlay-window.md` | work area of the notch's screen (S2.2) |
| facts `CardAnswered`, `CardTimedOut`, `CardRefused`, `CardDismissed` of the achievements card | `notch-cards.md` | S8.5 |
| facts `SettingsSynced(changed names)`, `TrophiesSynced(merged)` | `account-sync.md` | new real values, passed on as `SettingsChanged(names, Synced)` (S5.8); achievements from the account |
| facts `ChatUnread(sum)`, `RequestsWaiting(n)`, `NeedsClick(SettingName, bool)` *proposal* | chat, friends, the owner of the switch | badges, S6.3 |
| fact `OwnCard { face, name, status, badge }` *proposal* | `friends.md`: at `Started` and on every change of name, status, colour, picture or identity | own card (S3.5) |
| fact `HideHub(bool)` | `tools.md`, `tools-outside.md` | hide the window for a picker or scan, show it again (S6.9) |
| fact `AskReplace { name }` | `look.md` | the question of S4.6 |
| fact `RestartFailed` | `look.md` | the new process did not start (S6.7) |
| fact `KeysHeld(Option<n>)` | `media.md` | how many of the seven media keys Holm got (S5.7) |
| fact `AnimationsInForce(bool)` | `motion.md` M8.4 | kept: the real value of the `Animations` row; `HubView.feel` is made from it and the settings by `feel` of `holm-view` (`motion.md`, *Inputs and outputs*) |
| the counter facts of S8.2 | friends, chat, transfer, streams, tools, outside, media, look | achievements |

**Effects and facts** the area sends:

| Out | To | Meaning |
| --- | --- | --- |
| `Create(OpId, Hub, Normal)`, `Place`, `Show`, `Destroy`; `Activate(Hub)`, `SetMinimized(Hub, bool)`, `SetMaximized(Hub, bool)`, `BeginDrag(Hub, …)`, `SetMinSize(Hub, w, h)` (the last five *proposal*) | `OverlayWindow` | the window's life; `Activate` brings it to the front and gives it the focus once, never "always on top" |
| `SetBackdrop(Hub, backdrop)`, `SetCorners(Hub, radius)`; `Hide(Hub)` | `OverlayWindow` | the look at creation (S2.1); `HideHub` (S6.9) |
| fact `WindowShowing(Hub, Rect)` | overlay-window | in the batch of every `Show` of the window |
| `Platform::Autostart(OpId, on)`, `AutostartRead`, `TrimMemory` | platform | SET-008, S2.6; `TrimMemory` is accepted and does nothing on Windows (`platform-windows.md`, rule R9) |
| `Job::LockMatches(OpId, stored, password)`, `Job::LockHash(OpId, password)` | job | `crypto.md` F19 |
| `Disk::Save(Settings / Holm3 / Trophies, …)` | disk | `storage.md` |
| fact `HubWindow(Closed, Locked or Open; minimized)` | winter, chat, overlay-window, notifications, account-sync, friends | the window's state after every change |
| facts `PageShown(PageKey)`, `PageLeft(PageKey)` | the page's owner | start and stop the page (S3.3). Not the notch's `PageShown(Page)` of `notch-cards.md` |
| facts `TrophiesChanged { counters, unlocked, streak_day }` *proposal*, `KeptChanged(Trophies)` | account-sync | the first on `Loaded` and after every change of the trophies, the second only for a change made on this computer not for the `friends` counter alone and not on `TrophiesSynced` (S8.4). `counters` and `unlocked` are ordered lists of (name, value) in the order of `achievements.json` (`formats-account.md` 5, order rule) |
| fact `SettingsChanged(names, origin: User)` | every owner of a changed switch; `winter-and-verity.md` hears `ShowVerity`, `VerityInClosedNotch`, `WinterFeatures`, `WinterSidebarHat` | what was applied; `User` carries the proof of architecture 4.5. `names` are `settings.json` member names (plus `GifAutoLoad`). After a sync the hub sends it with origin `Synced` (S5.8) |
| facts `ProfileApplied(ProfileDraft)`, `RestartRequested`, `CloseNotch`, `StoreAnswer(bool)` | friends; `look.md`; notch-cards; `Data` | S5.5, S6.7 (`look.md` ends the run), S2.1, S6.9 |
| facts `AchievementUnlocked(id)`, `AchievementCount(n)`, `ReplaceAnswered(bool)` *proposal* | winter (Verity cheers); friends; `look.md` | S8, S4.6 |
| `Card(Request { kind: Achievement, id, .., line })` | notch-cards | S8.5 |
| `Hub::View(HubView)` | UI | the fields below |
| `Log::Error("hub", none, cause)`, cause `hub.window`, `hub.lock-job` or `hub.autostart` | log | *When something goes wrong* |

`HubView` holds, texts already translated:

- frame: `locked`, `maximized`, `feel` (`view-models.md`), version and island, badges, own card, page, its title and subtitle,
  `can_go_back`, the back button's hint;
- switch pages: for all seven draft pages every row as {row id, title, help, icon, real value, default, needs click, disabled
  reason}, rows hidden by the system left out, a `Jelly` row that does not show marked `hidden`, so that *Reset* can stage pages that are not shown; the five check boxes of the Start page;
  `ApplyError`; the `KeysHeld` line (S5.7); on Beam the line about the missing name (S6.5) while the setting `ProfileName` is
  empty; the restart line (S6.7) while `RestartLine` is set;
- lock: the screen's and the form's message line, `busy` (job running), "Status" on or off, the damaged line, and
  `taken: u32`, raised when a form of the lock page succeeded (the UI then empties its password fields);
- Start page: sections in order with hidden and mirrored, tool chips in order with hidden, switched off and, for clipboard
  history and AI usage while off, their hint (S6.6), `can_reset`;
- Language: the list with the ticked tag;
- Achievements: "{0} of {1} unlocked", the line below, the tiles in order (title, description, colour, icon, date or
  "{value}/{goal}" and share);
- `ask_replace: Option<name>` (S4.6).

The data lines of S6.9 and the content of other areas' pages are in those areas' views.

## Steps

### S1. Words

- **Row**: one switch line on a settings page. **Draft page**: General, Winter, Pop-outs, Calls and privacy, Beam, Friends,
  Weather (HUB-006). **At-once page**: every other page.
- **Real value**: what `settings.json` (or the system, for the sign-in entry) holds now. **Draft**: a staged value that differs
  from the real one.

### S2. The window

**S2.1 Opening (HUB-001).** On `OpenWindow(Hub(page, target))`: while `settings.json` or `holm3.json` is neither loaded nor failed, or no `NotchScreen`
has come, the request is kept in `PendingOpen` (the newest replaces an older one) and handled when all three are there, so the
lock and its running wait are never skipped and the size is never guessed. Then:

1. Fact `CloseNotch { stay_closed: true }`, for every way in.
2. `page` is a typed `PageKey`, so the chapter's "unknown page" cannot reach the hub.
3. `Closed`: `History` is empty. Send `Create`, `Place` (S2.2), `Show` with fact `WindowShowing(Hub, Rect)`, `Activate`. From the
   last `RunningLook`: `SetBackdrop(backdrop)`, and `SetCorners(radius)` when `window_corners` is set (`look.md` S4.3). `Window`
   leaves `Closed` in this same call; `WindowCreated` needs no state of its own, a failure sets `Closed` again. If the lock is on (S7.1) the window is `Locked`
   with the wanted page kept in `Page`; otherwise `Open` on the page. `SetMinSize` (S2.2) goes in the same batch. The effects
   of a batch are carried out in list order on the main thread and `Create` is answered there (`overlay-window.md`), so those
   after it act on the new window; after a failed `Create` they do nothing. The program gives the window `WindowId::Hub` the
   title "Holm" and Holm's icon.
4. Not `Closed`: `SetMinimized(false)` if minimized, then `Activate`. If `Open`, go to the page (S3.4). For Chat with a target,
   `chat.md` selects that friend or group even if Chat already shows (`chat.md` P6): it has kept the target from the same
   `OpenWindow` and opens it at `PageShown(Chat)`, or at once while the page shows, so the hub sends no second `PageShown`. If `Locked`, the page replaces the wanted page; the lock does not ask
   again. While `tools.md` or `tools-outside.md` has hidden the window for a picker, only `Page` changes; the window comes back
   when the picker ends.
5. Then the window is an ordinary window: other windows may cover it. It is never kept on top.

**S2.2 Frame and size (HUB-002).** Title "Holm", own frame, Holm's icon in the taskbar on both systems. The work area of the screen
that holds the notch is `W × H` in logical pixels: `NotchScreen.work` divided by `scaling`; a system that reports no work area
gives the whole screen (`overlay-window.md`). It is read when the window is created; a later screen change does not move the window.
All sizes here are logical pixels of the native window, the 16 px shadow margin of `look.md` included. For `Place`: `width` and
`height` are multiplied by `scaling` and rounded to the nearest device pixel; `x` = `work.x` + half of (`work.width` −
`width`), rounded down, `y` likewise.

- Width = min(980, W); height = min(740, H − 24). Minimum size = min(720, W) × min(520, H − 24): on a small screen the
  screen wins (HUB-002 (2)); `SetMinSize` is sent after `Create`. Centred in the
  work area. Size and place are never stored (owner default HUB-002 (b)).
- Resize edges 6 px, corners 12 px; sidebar 232 wide. Dragging the brand row or the header moves the window.
- Two round 30 px buttons, top right: "Maximize" / "Restore" and "Close (Esc)". A double-click on the header or the first button
  toggles `maximized` (`ToggleMaximize`, S2.4); maximized there is no margin, no round corner and no resize edge; restoring gives back the former size.
- Without a compositor on Linux the frame has no transparent or blurred part. Designs change only the look (`look.md`).

**S2.3 One window only.** There is at most one hub window. A second start of Holm reaches the running core through `first-start.md`
as `OpenWindow(Hub(general))`; the second process ends there.

**S2.4 Minimize.** Only the system minimizes (taskbar); the hub hears it as `WindowState`. `maximized` too is set only by
`WindowState`; `ToggleMaximize` sends `SetMaximized(Hub, not maximized)`. No `PageLeft` is sent, so the page stays alive (Active now keeps asking), but its drawing stops (`winter-and-verity.md`
for snow). Restoring does not ask for the lock.

**S2.5 Capture (HUB-009).** `overlay-window.md` step 12 owns it for every Holm window: exclusion while a share runs, and black
in the shared picture where the system cannot exclude. The hub adds one rule: during a share the exclusion and the black rectangle
are in force before the hub's first pixel (the rectangle is that of its `Place`, or, when shown again, `ShownAt`).

**S2.6 Closing (HUB-008, HUB-029).** The UI first does the draft check of S5.3. `Close`, and `Back` with an empty `History`, then:

1. `History` and an `ApplyError` that is set now are emptied (one that arrives later, after *Apply and close*, stays for the
   next opening); `PendingCards` stay. `PageLeft` for the shown page if the window was `Open`; `HubWindow(Closed)`.
2. `Destroy(Hub)`; decoded GIFs and the hub's pictures and glyph cache are dropped; winter and motion stop for the hub.
3. `TrimTimer` is armed for 5 s. When it fires: if the hub was opened again meanwhile, nothing. If the notch is open
   (`NotchOpened` seen, no `Closed(how)` yet), the trim waits for `Closed`. Otherwise `Platform::TrimMemory`, which does nothing
   on both systems, and no document arms a trim of a resting notch; if one is ever added, it does not run while the hub is
   open.
4. The call window, the stream viewer, the "Holm LIVE" badge and file pickers that belong to another area stay open (S9).

Closing the hub never ends Holm. `WindowLost` and a failed `WindowCreated` do steps 1 and 3 and drop what step 2 drops, without
`Destroy`. `Ending` runs none of these steps: `Window` becomes `Closed` without a fact, an effect or a timer, the program
drops the window, and every page owner ends its own work on `Ending`.

**S2.7 The first account offer (HUB-021).** `account-sync.md` U2 owns this; the hub arms no timer and only handles the
`OpenWindow`. At every start, if `AccountOffered` is false, the settings are loaded, the build has an
account service and the user is not signed in, a 4 s timer of area `Account` opens the hub on `profile`; it is armed the first time all of this
holds, looked at when the sign-in state is first known, when the settings load and on `PermitChanged(Open)`, with the permit
`Open` or the start new (`account-sync.md` U2). `Account` sends
`OpenWindow(Hub(profile))` and its view draws the offer. The saved `AccountOffered` waits for the write permit like every change;
whoever has had the offer has it true. If the hub is already open it goes to Profile. *Not now* and the
cross send `Close`, with the draft check of S5.3 like every close. The offer never repeats.

**S2.8 Window states.** Op = `OpenWindow`, Cl = `Close`, Ok / No = `LockChecked` true / false, Mi = `WindowState` (minimized, maximized or restored),
Lost = `WindowCreated` failed or `WindowLost`, Tr = `TrimTimer`, En = `Ending`.

| State \ Event | Op | Cl | Ok | No | Mi | Lost | Tr | En |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Closed` | lock on → `Locked`, else → `Open` | nothing | orphaned job: reset the wait, nothing opens | orphaned job: wrong try (S7.3) | nothing | ignored | trim (S2.6) | nothing |
| `Locked` | activate, replace wanted page | → `Closed` (`Back` is ignored) | → `Open` on wanted page; orphaned job: reset the wait, stays `Locked` | message, wait (S7.3); orphaned job: wrong try, no message | stays `Locked` | → `Closed` | ignored | → `Closed` |
| `Open` | activate, go to page | → `Closed` | form job (S7.5) | form job (S7.5) | stays `Open` | → `Closed` | ignored | → `Closed` (S2.6); drafts are lost |

The remaining events. `Back` with a `History` goes back only in `Open` (S3.4). `Resumed` and `ClockChanged` change no window
state (S7.3, S8.3). `WorkerDied` changes no window state; a lost lock job follows S7.5, a lost `Autostart` S5.6. `HideHub` in
`Open` or `Locked` hides or shows the window and keeps the state; in `Closed` it does nothing. `Go` outside `Open` is ignored.

### S3. Sidebar, pages, history

**S3.1 Navigation.** The sidebar holds, top to bottom: brand row, own card, and the groups FRIENDS, TOOLS, SETTINGS with the entries
and page keys of the chapter's navigation tree, in its order. No entry is ever hidden. Chat, Add a friend, Profile with its account
card, Authenticator, Start page and Design are drawn by their owners' view models inside the hub's page area; the Holm account has
no entry of its own.

**S3.2 Brand row (HUB-003).** "Holm", under it `<x.y.z> • <island>` from the build (the program passes both into the core when
it makes it); without an island only `<x.y.z>`. The island
is not a setting.

**S3.3 Page life (HUB-004).** The open page is marked; entries light up under the pointer; the sidebar scrolls when too high. The
header shows the page's title and subtitle (the instrument layout hides subtitles and row icons, `look.md`). `PageShown` is sent
(in the fact list these two are `HubPageShown` and `HubPageLeft`, because `notch-cards.md` has a `PageShown` of its own)
when a page starts to show: the window opens unlocked, the lock is passed, or the user or a request (S2.1 step 4) goes to
another page. `PageLeft` is sent when it stops showing: another page or close. Neither is sent while `Locked`, nor for minimize,
restore or `HideHub`. When a page is left
its owner cancels its timers, requests and workers in the same batch, so Active now asks nobody more and the speed test stops.
The switch pages and Profile keep their view state while the window is open; every other page is built again each time it is
opened.

**S3.4 History and back (HUB-005).** Going to a page appends the page left to `History`, unless it is the
same page. `Back`, Alt+Left and the mouse back button go to the last entry and remove it; with an empty `History` they are
`Close`. While `Locked` they do nothing: only Esc, *Close* and the cross (also Alt+F4) close. There is no forward. The back button's hint is "Back to {0} (Alt+Left)" with the previous page's title, or
"Close (Esc)" when `History` is empty. Esc: first a question (S4), in Chat first message editing (`chat.md`), else `Close`.
While a question is shown, no key and no mouse button changes the page.

**S3.5 Own card and badges.** All of it is the last `OwnCard` of `friends.md`, which decodes the picture, knows the developer
keys and takes the computer's account name when there is no profile name. The own card shows picture or initials (on a colour made from the name, `friends.md`), the real
profile name or, without one, the computer's account name, the status or "Set a status", and for Holm's developers the ring and
"Dev" or "Admin" (`friends.md`). Click: Profile, hint "Edit your profile". A newly applied name shows at once (`friends.md` sends `OwnCard` on `ProfileApplied`). Badges: Chat from
`ChatUnread`, Add a friend from `RequestsWaiting`; above 99 "99+", at 0 none.

### S4. Questions (HUB-007)

1. A question is a card 460 wide with buttons at the bottom right, over the window, which is blurred, dimmed and disabled. It is not
   a system dialog. No settings page opens a system message box.
2. The UI keeps one queue. It holds the questions the UI raises itself (S5.3, S5.4, confirmations of a click on account, chat and
   group pages) and the open question of an area, which that area's view carries (account: "Which friend code?"). A new one is
   appended in the order the UI sees it; the first is shown; when it is answered or dismissed the next one shows. An area's
   question stays in its view until answered or dismissed, so it waits through `Locked` and `Closed` and shows after the next
   unlock or open.
3. Each button closes the card and does what it says. Esc dismisses it without a choice; for an area's question the UI sends that
   area's dismiss intent. While a question is shown the window does not close (the UI sends no `Close`), and the focus stays
   among its buttons.
4. At the window's or the program's end the UI's own questions are dropped, which is "no": nothing is discarded by an answer,
   nothing is reset. An area's question stays unanswered, and its owner says what that means.
5. Two questions of the same kind and subject are kept once.
6. On fact `AskReplace { name }` the queue gets "Replace the design “{name}”?" with *Replace* / *Cancel* (*proposal*,
   `look.md` S8). The core keeps `ReplaceName` and carries it in the view until `AnswerReplace`, also through `Locked` and
   `Closed`; a second `AskReplace` replaces the name. Unlike other area questions, Esc and *Cancel* answer no, and so does the
   end of the program (on `Ending` the hub raises the answer itself). The answer goes back to `look.md` as fact
   `ReplaceAnswered(bool)`.

### S5. Drafts and Apply (HUB-006, SET-009 to SET-011)

S5.1 to S5.4 run in the UI, in a plain type that is tested without a window.

**S5.1 Flipping (HUB-005).** Only the left mouse button flips (and Space or Enter on a focused switch); the whole row is the switch
(icon, title, help text), it lights up and shows a hand under the pointer. A button inside a row does not flip it. Rows are at
least 40 high, 56 with a help text. The knob slides in 240 ms by back ease-out (`motion.md` M10), at once with Animations off.
On a draft page the new value is the opposite of the shown one (draft if present, else real). If it equals the real value, the
draft is removed; otherwise it is stored. Nothing is sent.

**S5.2 Profile drafts.** Picture, name, status and colour are staged when they differ from the real value. Enter in the name or
status field is *Apply*. *Reset to defaults* never touches the profile.

**S5.3 Footer and close question.** The footer with *Reset to defaults* and *Apply* shows only on the seven draft pages and on
Profile. *Apply* is active only while a draft exists. A draft page is one of General, Winter, Pop-outs, Calls and privacy, Beam,
Friends, Weather. When the user closes (cross, Esc, back with no history, Alt+F4) and a draft exists, the UI queues "Unapplied
changes" / "Your changes have not been applied. Apply them before closing, or discard them?" with *Keep editing* (nothing),
*Discard* (drafts cleared, `Close`) and *Apply and close* (`Apply`, then `Close`). A `HubView` that ends drops the drafts and the UI's questions.

**S5.4 Reset (SET-010).** *Reset to defaults* queues "Reset settings?" / "Restore the switches to their defaults? Click Apply
afterwards to save them." with *Cancel* and *Reset to defaults*. The second stages, for every switch row of the seven draft pages
(from the view), its default, also the sign-in row as off and `Jelly` as off (its row is in the view with a `hidden` mark
while it does not show; a disabled row is staged too; a row the system cannot do is not in the view and keeps its value,
SET-011); a default equal to the real value removes a draft
instead. So after a reset with everything at its default *Apply* stays inactive and closing asks nothing. Nothing is written until
*Apply*. Reset never reaches: the profile, the Start page and its five check boxes, bounce strength, sizes, position, design,
language, lock, shortcut, and everything chosen only in the notch's menus.

**S5.5 Apply.** The UI sends one `Apply` with every staged switch and the profile draft, then removes the drafts it sent (a
check box of the Start page sends only its row and leaves the other drafts). The core:

1. Takes the items in the order of the switch table. A row the system cannot do (S5.7) is skipped.
2. Writes each value to where the row is stored (*State*). The sign-in row is asynchronous (S5.6).
3. A `settings.json` member is changed by `Setting::Set(name, value, origin)`, here with origin `User`: it writes the core's one copy of the settings, raises
   `SettingWritten(name, origin)` and, unless the origin is `Synced` and only for one of the 76 synced names (`account-sync.md`), `KeptChanged(Setting(name))`, and saves the part's complete value with due 0 (`storage.md` S4; not for origin `Synced`: `account-sync.md` J1 carries the file), so
   a change still waiting for the disk is never lost. All changes of one call give one save. `GifAutoLoad` saves `Holm3`.
4. Sends one fact `SettingsChanged(names, User)`, where `names` are the members of every row applied, also one whose stored
   value did not change (`Animations` shown off by the system and flipped on: `motion.md` then sets `MotionChosen`), and for a profile draft `ProfileApplied` (`friends.md` saves it, sends it to
   friends and restarts nearby discovery if the name changed). Each owner acts on its switch.

The real value of the `Animations` row is the fact `AnimationsInForce` (`motion.md` M8.4); applying a change of it sets
`MotionChosen`. Effects take place at once, without a restart, except where S6 says. Only the sign-in entry can refuse a switch. A `SaveFailed`
keeps the values in memory and is shown by `storage.md`'s message; the drafts are not brought back. An `Apply` that holds a
profile draft or a row of a draft page empties `ApplyError` first; one of an at-once check box (S6.6, S6.8) leaves it.
*Beam in the tool bar* only shows or hides the tool and never switches Beam on or off.

**S5.6 Start at sign-in (SET-008).** The row's real value comes from `AutostartRead`, sent when a window opens and on `Focused` (SET-009): on only if the system's
entry names this very program. It is not in `settings.json` and never synced. Applying sends `Platform::Autostart(op, on)`; while
the write permit is not `Open` the change waits and is sent on `PermitChanged(Open)` (`first-start.md` P2, step 3). A test run
without a permit for good (self-test) neither reads nor writes the entry and shows the row off. `AutostartDone(op, Err(cause))`
sets the row back to the last `AutostartState`, sends `AutostartRead` and sets `ApplyError`: "Holm could not change the start
at sign-in: {0}." with the system's name of the cause (*proposal*), above the footer. A lost worker (`WorkerDied` naming the
operation) has no cause and does the same with "Holm could not change the start at sign-in." (*proposal*). The line shows
above the footer of every page that has one; it goes when such a page that showed it is left, or at the next footer *Apply*.
After *Apply and close* it shows on the first such page of a later opening. `AutostartDone(op, Ok(state))` with another state than asked (Windows' own switch is off) sets
the row to `state` and sets `ApplyError`: asked on, read off, "Holm could not change the start at sign-in: it is switched off
in the system's settings."; asked off, read on, "Holm could not change the start at sign-in: the entry is still there." (both
*proposal*). Until `AutostartState` has answered the row shows off; while a change waits for the permit it shows the
asked value. With on applied there is one entry that names this program, so Holm starts once at the next sign-in (a second
start ends, S2.3); with off applied the entry is removed. `platform-windows.md` and `platform-linux.md` own the entry itself.

**S5.7 What shows where (SET-011).** A row is hidden only when the system cannot do it: "Volume and media only in the notch"
while `Capability(MediaKeys)` is `Missing` (Linux without an X display); "Set up weather using approximate location" on
Windows while `Capability(Location)` is `Missing`. On Linux that row always shows, also without GeoClue (SET-011, TLB-004).
`Limited` shows the row. A
hidden row keeps its stored value and still syncs. Rows that need another switch or a program stay visible and say so in their
help text. The help of "Copy text from screenshots" reads "Uses Windows OCR." on Windows and "Requires Tesseract." on Linux. No
help text of a row shown on Linux names Windows, in any of the six languages. `Jelly`'s row shows while `JellyShown` or the
real value of `Jelly` is on (`motion.md` M7.5, HUB-012). With `KeysHeld(Some(n))` of `media.md` the row "Volume and media
only in the notch" shows the line "Holm got {n} of the 7 keys. The others are held by another program." (catalogue, six
languages); `HubView` carries it.

**S5.8 Values changed elsewhere and sync.** When a real value changes while the hub is open (the notch's menu, the Start page, the
account, a sync), the view carries it and the row shows it (the hub builds the view again on `SettingWritten`, `SettingsSynced`, `AutostartState`,
`AnimationsInForce` and `NeedsClick`). Its draft, if any, stays; if the draft now equals the real value the
UI drops it. Such a change is never a draft and *Apply* never undoes it. A sync keeps all drafts; a draft wins when applied. On
`SettingsSynced(names)` the hub sends `SettingsChanged(names, Synced)`, the only way the owners of switches hear of a sync. A
synced switch never starts a program or opens a system page by itself (S6.3, S6.4).

### S6. The pages

**S6.1 General (HUB-011).** 14 rows as the chapter's table, one hidden until it shows (S5.7) (`Jelly`; the hidden word and `JellyShown` are
`motion.md` M7.5; the core applies it to `TypedKey`). Help of `AiRings`: "Requires AI usage on the Start page. Only hides the
rings; reading goes on while AI usage is on." (*proposal*, `ai-usage.md`). The two help texts with `{0}` always name the current `HotKeyCombo`; a change redraws them at once. "Reset
Position" and "Change…" act at once through `overlay-window.md`. "Hide the notch" keeps the shortcut working even when the shortcut
switch is off; if the shortcut is taken, the notch stays visible and says so (`notch-cards.md`, OVL-040).

**S6.2 Shortcut dialog (HUB-013, the same feature as OVL-039).** `overlay-window.md` step 11 owns the whole process: recording,
the accepted combinations, the red hint, trying, saving, and the lines "{0} is taken by another app" / "The shortcut stays {0}"
(6 s) and "Shortcut: {0}" (4 s). The dialog is a window of its own, 380 wide, centred on the hub, made and destroyed by
`overlay-window.md`, with "Press the new shortcut" / "It opens and closes the notch from anywhere. Ctrl, Alt or Win with a
letter, a digit, F1–F12 or Space. Esc cancels.", the current shortcut large, and "Now: {shortcut}". While
`ShortcutDialogView.open` the hub is disabled. `HubWindow(Closed or Locked)` cancels the recording.

**S6.3 Pop-outs (HUB-015).** 13 rows. Applying "All notifications in the notch" on (origin `User`) makes `notifications.md` ask
the system for access and open the system's page if access was refused. A synced switch that still needs a click here (ACC-025:
`NeedsClick(row, true)`) shows as on, with the line "Needs a click on this computer." and a button "Allow here" (both
*proposal*). The button sends `ConfirmHere(row)`; the hub sends `SettingsChanged(row, User)` without changing the value, and the
owner does what a click does. Flipping the row switches it off as usual. The Teams and Spotify rows work only with all notifications on, and their help texts say so. "Mute
pop-outs" is the same value as in the notch's menu (S5.8).

**S6.4 Calls and privacy (HUB-016).** 8 rows. Applied by the user: clipboard history off empties the list (`tools.md`); "Clear
copied passwords" off cancels a waiting wipe; Dictation on lets `tools-outside.md` look for Handy and start or offer it. From a
sync: no start and no offer until the user clicks "Allow here" (as S6.3). Calls off ends "In a call" for friends (`friends.md`).

**S6.5 Beam, Friends, Weather (HUB-017).** Beam 5 rows, all drafts, in this order: the four of the chapter's switch table, then *Beamed text goes
to the clipboard* (`BeamText`, default on, synced, icon as the page, `E724`, help "Off, received text is saved as a file in
Downloads." (*proposal*); BEA-018, answer "both places"). Friends 5 (with "Load GIFs by
themselves", not synced), Weather 2. The Start page and "Beam in the tool bar" change the same value. Beam off stops sharing,
friends, chat and calls together (`transfer.md`); the friends pages stay and ask to turn Beam on. While the setting
`ProfileName` is empty, the Beam page shows "Set a name in your profile so others can recognise this computer." (BEA-008, *proposal*). The location row's
help text is the one `tools-outside.md` gives (TLB-006). While `RunningLook.wash` is false the switch *Sky colours* is shown
disabled with the reason "Sky colours need a design with cover colours." (`look.md` S11).

**S6.6 Start page (OVL-034, HUB-018).** At-once page. A preview 236 px wide, drawn with the open notch's layout, (09:41, 18 degrees, 85 %, no music) and the lists of sections
and tool chips with drag (from 4 px), arrows, eye and mirror, with the texts of OVL-034. A clicked chip is chosen (UI page
state): below is the check box "Show {0} in tool bar"; for clipboard history and AI usage while their feature is off it is
disabled and their hint of OVL-034 stands under it while that chip is chosen. Every change to sections or chips is one `StartLayout(change)` (*Reset to default* is one too):

1. `place` in `MoveSection` and `MoveTool` is the index in the list after the moved item is taken out, cut to the list. Read the
   current layout from the real settings (so a sync in between is not overwritten), apply the change, normalise (also
   done whenever the layout is read for the preview): unknown
   names dropped, duplicates ignored, missing ones inserted after their usual predecessor (usual sections `tools, main, today, live, shelf, status`; usual tools
   as `notch-cards.md` step 11.1); only tools, today and status can be
   hidden, only main, today and status mirrored; the usual order is stored as empty lists.
2. Save at once by `Setting::Set` of every list that changed (`HomeSections`, `HomeHidden`, `HomeSwapped`, `HomeTools`,
   `HomeHiddenTools`). Showing a tool whose feature is off also sets its switch on: `Notes` (tool `notes`), `Reminders`
   (`reminders`), `Calculator` (`calculator`), `WebSearch` (`search`), `AppVolume` (`mixer`), `ColorPicker` (`color`), these six
   without a hub row, `Totp` (`totp`) and `AirDrop` (`beam`). Then one `SettingsChanged(names, User)` with every list and switch
   set, so the notch applies it at once (OVL-034). Clipboard history and AI usage show their hint instead; `chats` and
   `settings` have no switch.
3. Pointing at a section's row frames that section in the preview in the accent colour until the pointer leaves. Hidden sections:
   45 % and " (hidden)"; hidden or switched-off chips 40 %; a row being dragged 70 %.
4. "Reset to default" sets the usual layout; it is enabled only when the layout differs. It does not touch the five check boxes.

The help of the `AiUsage` check box is "Reads Claude Code, Codex, Gemini CLI, Antigravity, GitHub Copilot, Pi and Cursor on this
computer and asks Anthropic, GitHub, Cursor and the Antigravity app for your limits; may start agy" (*proposal*, `ai-usage.md`).

The five check boxes below send `Apply` with their one row at once and are not reached by the hub's reset. Media controls off also ends the sleep timer
(`media.md`).

**S6.7 Language (HUB-019).** A list with a tick: System default, English, Deutsch, Español, Italiano, Français, Schwiizerdütsch. A
click on another entry sends `SetLanguage`; the hub does `Setting::Set(Language, tag)` and raises `SettingsChanged([Language],
User)` at once; the page shows "Restart Holm to apply your changes." with
*Restart now*. The banner is page state of the UI: leaving and coming back hides it. Only a language choice sets it. *Restart now*: with drafts, the close
question first (*Keep editing* stops the restart; the other two answers go on to restart, after their `Apply` if any). Then
`Restart`; the hub sends `RestartRequested` (while an `Autostart` operation is live, it sets `RestartWaits` and sends it after
`AutostartDone`, or after the `WorkerDied` that names the operation, so a restart right after *Apply* does not cut the change
off; a change that still waits for the write permit is not waited for,
it is dropped with the run and the row shows the system's entry next time), and `look.md` S7 asks for the end of the run (`RequestEnd`) and describes the
restart with `--restart`. The Design page's banner is `look.md`'s (its S6, step 6): it is computed and stays while the saved and the running
design or accent differ (DSN-002). Its button sends the same `Hub::Restart`. If the new process cannot be started,
`look.md` raises `RestartFailed`; the hub sets `RestartLine` and shows "Holm couldn't restart. Quit it and start it again."
(*proposal*) on the open page until that page is left or the window closes, and Holm runs on.

**S6.8 Updates (HUB-020).** The page shows "Holm {version}", the check box `CheckForUpdatesAutomatically` (at once), the status line,
the buttons and the reason with the link to the release page, all as view state from `update.md`, which owns the texts, the intents
and the work. The hub only places them. The check box sends `Apply([(CheckForUpdatesAutomatically, on)], None)` at once;
the hub saves it and raises `SettingsChanged`. `update.md` has no intent for it.

**S6.9 Pages owned elsewhere.** Winter: a draft page whose rows and effects are `winter-and-verity.md`'s, with a second line under
the subtitle, "Winter effects show in December." (*proposal*, all year). Wi-Fi, Color picker,
Authenticator, Chat, Add a friend, Profile and its account card, Active now, Design: their owners' views; the hub starts and stops
them by S3.3. The Color picker and the QR scan hide the hub while they run and show it again afterwards (`tools.md`,
`tools-outside.md`): `HideHub(true)` sets `PickerHides` and sends `Hide(Hub)`; `HideHub(false)` ends it and sends `Show`
with `WindowShowing(Hub, ShownAt)`, where the window was, then `Activate(Hub)`, so the hub is in front (HUB-023); neither does anything while the window is `Closed`.

**Data lines.** `first-start.md` and `storage.md` S6 put lines "on the page of that part". They stand above the page's content,
with the texts and buttons of those documents: settings, data folder, failing saves, `first.*` messages, the full path of the
backup (no backup, no line) and the Store offer on General; chats on Chat; identity on Add a friend; account on Profile; codes on
Authenticator; trophies on Achievements. No page is added to the sidebar. On General, while a settings question is open
(`storage.md` S3 step 15): one row per setting (name, value in the file, value in use, *Use the file* preselected / *Keep my
change*; the name is the label of that setting's row, or the member name if it has none, and the column headings are "In the
file" and "In Holm", *proposals*) and one button *Apply*, which sends `Data::SettingsChoice`.

### S7. Settings lock (HUB-010, SET-012, CRY-030)

**S7.1 When it asks.** The lock is on when `SettingsLockEnabled` is true **and** `SettingsLockHash` is a text that is not empty. It
asks each time the window is newly opened, never for a window that is open or minimized. While `settings.json` is `Failed`, Holm
runs on defaults, so the lock is off. The notch, its chat cards and its menu need no password. The lock is never synced.

**S7.2 The lock screen.** The whole hub, sidebar included, is covered by "Settings locked" / "Enter your password to open Holm
Settings." with a password field, *Unlock* and *Close*. Enter is *Unlock*. Esc, *Close* and the cross close the window. While
locked, chat messages do not count as read (`chat.md` hears `HubWindow`).

`Unlock(password)`, and the same first two checks for every "current password" field:

1. Wait running (`now < LockWait.Until`): "Too many attempts. Try again in {n}s." with `n` the whole seconds left, rounded up (the text does not count down);
   no job, no try counted.
2. Empty password: a wrong try without a job (an empty password matches nothing, `formats-files.md` 5.4). On the Disable form this
   includes the empty "Current password".
3. Otherwise `Job::LockMatches(op, hash, password)` (a damaged hash simply answers false); the password bytes are UTF-8 as typed. The field is disabled while the job
   runs, the window keeps drawing. A second request while one runs is ignored; a window opened while an orphaned job runs shows
   `busy` until it answers.
4. `LockChecked(op, true)`: `LockWait` = {0, 0}, saved; `Window` = `Open` on the wanted page.
5. `LockChecked(op, false)`: a wrong try (S7.3); "Incorrect password."

**S7.3 Wrong tries and the wait.** Each wrong try adds 1 to `Tries`. When `Tries` ≥ 5, `Until` = now + `wait(Tries)` where
`wait(5) = 5 s` and each further try doubles it: 5, 10, 20, 40, 80, 160, then 300 s for every try after that. `LockWait` is saved
to `holm3.json` at once (`due 0`). The right password resets it to {0, 0}. Closing the hub does not end the wait. At the load of
`holm3.json` and on `ClockChanged`, `Until` more than 300 s ahead of `now` (a clock set back, or an old Holm wrote last) is cut
to now + 300 s. While `holm3.json` is `Failed` the stored wait is unknown: `LockWait` starts at {0, 0} and counts in memory,
so the user is not locked out by a file that cannot be read; when the part loads later, the higher `Tries` and the later
`Until` of the two win and are saved.

**S7.4 The page "Settings lock".** At-once page. "Status: Off" or "Status: Locked with password" heads it. It starts with
"Require a password each time Holm Settings is opened on this computer (off by default). This locks the Settings window only; it
does not encrypt settings.json on disk." and ends with "Forgot it? Quit Holm and remove `SettingsLockEnabled` and
`SettingsLockHash` from settings.json." Order of checks for each form, as in 2.10.1. "Length" counts UTF-16 code units; there is
no upper limit of its own.

| Form | Checks, in order | Success |
| --- | --- | --- |
| Off: "New password", "Confirm password", *Enable password lock* | 1. length ≥ 4, else "Use at least 4 characters."; 2. equal, else "Passwords do not match." | `Job::LockHash`; on `LockHashed(Ok)`: save `SettingsLockEnabled` true and the hash; "Settings lock enabled. It will ask for your password next time you open Settings." |
| On: "Current password", "New password", "Confirm new password", *Change password* | 1. wait running → wait text; 2. current matches (S7.2), else wrong try, "Current password is incorrect."; 3. length of new ≥ 4; 4. new equal, else "New passwords do not match." | `Job::LockHash`, save; "Password updated." |
| On: *Disable lock* | 1. wait running → wait text; 2. current matches (S7.2), else wrong try, "Enter your current password to disable the lock." | save `SettingsLockEnabled` false and `SettingsLockHash` null; "Settings lock disabled." |

A right current password resets the wait, also when a later check fails. Enter in the last field of *Enable* and *Change* presses
its button. The "current password" fields share `LockWait` with the lock screen (HUB-010 (1)). The wait text is translated.

Each form's message line, and the lock screen's, is emptied by the next intent of the lock, by leaving the page and by closing.
The *Enable* form asks for no current password, so no wait applies to it.

A stored hash for which `lock_is_damaged` (`crypto.md` F19, a pure check) is true is "damaged": every try is wrong, because
`lock_matches` answers false and never an error (`LockChecked` is then `Ok(false)`), and the screen and page add
"The stored password is damaged. See the Settings lock page." (*proposal*). Counting stays the same.

**S7.5 Lock states.** Ev: Un = `Unlock` or a form button, Ck+ / Ck- = check answer true / false, Hs = `LockHashed`, Die = the job
fails or its worker dies, Wt = the wait ends (no event: only `now` is compared), Cl = window closed, Rs = `Started`.

`Un` in this table means that the checks of S7.2 or S7.4 have passed and a job is needed; a refused check changes no state
(except that an empty password counts as a wrong try).

| State \ Event | Un | Ck+ | Ck- | Hs | Die | Wt | Cl | Rs |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Idle` | enable: `Hashing`; else `Checking` | stale, ignored | stale, ignored | stale, ignored | stale, ignored | nothing | nothing | read `LockWait` |
| `Checking` | ignored | reset; unless orphaned, unlock: open; disable: save; change: `Hashing` | `Tries`+1; ≥ 5 → `Waiting`, else `Idle` | stale, ignored | `Idle`, nothing counted | nothing | job marked orphaned | lost with the program |
| `Hashing` | ignored | stale, ignored | stale, ignored | save (orphaned: nothing), `Idle`; error: line, `Idle` | `Idle`, nothing saved | nothing | job marked orphaned | lost with the program |
| `Waiting` | wait text, no job (*Enable*: `Hashing`) | stale, ignored | stale, ignored | stale, ignored | stale, ignored | → `Idle` (`Tries` kept) | wait kept | wait kept, cut to 300 s |

An orphaned job (its window closed): a wrong answer still counts, a right one resets the wait; nothing else happens: no window
opens and no lock setting is changed. A new window is `Locked`, and its *Unlock* is ignored until the orphaned job has answered.

### S8. Achievements (HUB-024, HUB-025)

**S8.1 Data and loading.** `achievements.json` as `formats-files.md` 9: `Counters`, `Unlocked` (seconds), `StreakDay`. The 22
achievements, their counters and goals are the chapter's table, kept as a constant table. An unknown id or counter in the file is
kept and written back, and is counted neither in "{0} of {1}" nor in the number friends see.

While the `Trophies` part is not `Loaded` (not read yet, or `Failed`), facts go into `Waiting`: a sum per added counter; per
set counter the last quiet value and the last loud value that came after it; and the set of days of S8.3 with the night flag. On `Loaded` (or after *Start fresh...* on defaults), in
this order: (1) check all stored counters and unlock quietly; (2) apply `Waiting` as if the facts came now, for a set counter the quiet
value first (unlocks quietly) and then the loud one. A `Failed` file is
never written (`storage.md` S6); the page shows `storage.md`'s line. A missing write permit drops nothing: changes wait in memory
and are saved when the permit opens. The self-test runs no core (`ci.md` S2), so it records no achievement.

A second `Loaded` (`storage.md` S3, step 14) while `Trophies` already holds values: every fact counted since the last
`Written(Trophies)` is also in `Unsaved`. The hub takes the file's content, keeps from memory the earlier unlock times and the
later `StreakDay`, applies `Unsaved` as in step (2) but quietly, runs S8.4 quietly and saves. `Written(Trophies)` empties
`Unsaved`. While the file is `Failed` and never was loaded, the page shows every tile at 0 and `storage.md`'s line.

**S8.2 Counting.** The counter rules are the chapter's table "How the counters move". "Add" adds, "set" replaces.

| Counter | Fact | From | Effect |
| --- | --- | --- | --- |
| `friends` | `FriendsCount { n, quiet }` *proposal* | `friends.md`: at start and after an account merge (quiet), and on every change | set |
| `profile-picture` | `ProfilePictureSaved { quiet }` *proposal* | `friends.md`: at start if a picture exists (quiet), and when one is saved | set 1 |
| `files-sent`, `mb-sent` | `SentForAchievements { files, mib }` | `transfer.md` | add |
| `messages` | `MessageCounted` | `chat.md` | add 1 |
| `waves` | `WaveCounted` *proposal* | `friends.md`: a delivered wave | add 1 |
| `streams`, `stream-minutes`, `watched` | `WentLive`, `StreamedMinutes(n)`, `FirstPictureWatched` | `streams-and-calls.md` | add |
| `timers`, `reminders`, `colors` | `Counted(name, n)` | `tools.md` | add |
| `notes` | `Counted("notes", 1)` | `tools.md` | set 1 |
| `screenshots`, `songs`, `verity` | `Counted(name, 1)` | `tools-outside.md`, `media.md`, `winter-and-verity.md` | add; `verity` at most 1 |
| `streak`, `night` | the hub's own (S8.3) | | |

**S8.3 Streak and night owl (HUB-024 (a)).** On `Started` and on each `NotchOpened`:

1. `day` = the local calendar date of `now.wall`. Same as `StreakDay`: nothing for the streak.
2. `StreakDay` is the day before `day`: `streak` + 1. Otherwise (older, later, unreadable, null): `streak` = 1. `StreakDay` = `day`,
   written `yyyy-MM-dd` in the Gregorian calendar.
3. Local time 02:00 to 03:59: `night` = 1.

A clock set back makes `StreakDay` later than `day`: the streak starts at 1, as a missed day.

**S8.4 Unlock.** After every change of a counter: each achievement of that counter whose goal is reached and that is not in
`Unlocked` gets `Unlocked[id] = now` in seconds and `AchievementCount` is sent (never before
`Trophies` is loaded). Every change of a counter, of `Unlocked` or of `StreakDay`, unlock or not, is saved (after at most 5 s)
and raises `TrophiesChanged`, and `KeptChanged(Trophies)` as *Inputs and outputs* says. One change
can unlock several. An unlocked one stays when its counter falls. Quiet unlocks (no card, no cheer): the check at load, a fact
with `quiet`, and everything from `TrophiesSynced`. All others are loud, also a streak or night owl reached at start
(HUB-025). Every loud unlock sends `AchievementUnlocked`, also with `AchievementPopups` off.

**S8.5 The card.** A loud unlock with `AchievementPopups` on joins `PendingCards`, and the hub sends `notch-cards.md` one card
holding all of them; before `NotchReady` it only collects them and sends the card when `NotchReady` comes. A newer request
replaces the achievements card that is held or showing. The request is `Card(Request { kind: Achievement, id: 0, look, buttons,
auto_hide: 8 s, waits: false, running: false, line })`: `look` is the first achievement's symbol in its colour (the member
`icon_colour` of `CardLook`, *proposal*), "Achievement unlocked"
/ "{title} · {description}" for one, "{0} achievements unlocked" / the first one's for several; button 0 *Show*, button 1 *OK*;
`line` is the heading and only the first title, 5 s. `notch-cards.md` holds the card while the notch is open and applies its
silence table (none over a fullscreen app or with the notch hidden). `PendingCards` is emptied by every end of the card:
`CardAnswered`, `CardTimedOut`, `CardRefused`, `CardDismissed`. While another card has the slot `notch-cards.md` shows the line
and ends the request with `CardTimedOut`. `CardAnswered` with button 0 runs S2.1 as
`OpenWindow(Hub(achievements))` does.

**S8.6 The page.** The area sends the fact `AchievementCount(n)` when the count changes and when `Trophies` becomes `Loaded`. "{0} of {1} unlocked" with a bar; below it "You have them all." at 22 of 22, else "Your friends see how many you
have." while `ShareActivity` is on, else nothing. Tiles 203 wide, wrapping: unlocked first, newest first, "Unlocked " and the date
as day, short month, year (the same second: table order); then the rest by value divided by goal, highest first, ties in
table order, with a bar and
"{value}/{goal}". Colours and icons from the chapter. An open page redraws on every unlock. Friends get only the number, through
`friends.md`, and none while sharing is off.

**S8.7 Sync.** `account-sync.md` merges (higher counter, earlier unlock, later streak day win; ACC-014) and sends
`TrophiesSynced(merged)`. The hub merges these values into its memory by the same three rules, so a count not yet saved is kept,
then runs S8.4 quietly and saves. `account-sync.md` merges only while `achievements.json` is `Loaded`; a `TrophiesSynced` in
any other state is ignored, and the next sync merges again.

### S9. Other windows (HUB-029)

Besides the hub, Holm has: the shortcut dialog (S6.2), the fullscreen colour picker and QR selection, the call window, the stream
viewer and the "Holm LIVE" badge, and the system's file pickers (profile picture, design, authenticator import, chat and Beam files,
AI app). Each belongs to its owner; closing the hub closes only the shortcut dialog (the hub itself opens no file picker). A picker
that answers after the hub closed is handled by its owner.

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S2.1 | The window cannot be created (cause `hub.window`) | nothing new | all state; the notch runs | at the next `OpenWindow` |
| S2.1 | The system destroys the window (`WindowLost`) | the window is gone; drafts are lost | core state, `Window` = `Closed` | at the next `OpenWindow` |
| S2.5 | Capture exclusion refused | nothing; the area is black in the stream | the window | `overlay-window.md` |
| S2.6 | Memory trim refused by the system | nothing | everything | at the next close |
| S5.5 | `SaveFailed(Settings)` | `storage.md`'s message | values in memory | `storage.md`'s retry |
| S5.6 | The sign-in entry cannot be written, or its worker dies (cause `hub.autostart`) | the row goes back; the line of S5.6 | the system's entry as it was | when the user applies again |
| S6.2 | Shortcut taken | "{0} is taken by another app" / "The shortcut stays {0}" | the old shortcut | at the next "Change…" |
| S6.7 | The new process cannot be started | "Holm couldn't restart. Quit it and start it again." (*proposal*; `look.md` S7) | the saved language; Holm runs on | *Restart now* again |
| S7.2 | `LockChecked` is an error or the worker dies (cause `hub.lock-job`) | no message; the field is enabled again and nothing counts | `LockWait` | the user presses again |
| S7.4 | `LockHashed` is an error, of any cause | "Couldn't save the password." (*proposal*) | the old lock state | when the user presses again |
| S5.5 | `SaveFailed(Holm3)` for `GifAutoLoad` | `storage.md`'s message | the value in memory | `storage.md`'s retry |
| S7.4 | `SaveFailed(Settings)` for the lock | `storage.md`'s message | the new lock state in memory; lost if the run ends first | `storage.md`'s retry |
| S7.3 | `SaveFailed(Holm3)` for `LockWait` | nothing more | the wait in memory | at the next change of `LockWait` |
| S8.1 | `achievements.json` cannot be read or is damaged | `storage.md`'s card and line, "Holm can't read your trophies. The file is kept." | the file, byte for byte; counts in memory | *Try again* or *Start fresh...* |
| S8.4 | `SaveFailed(Trophies)` | nothing | counters in memory | the next save of `Trophies` |

A crash before *Apply* loses the drafts and nothing else: drafts are never on disk. A crash between a wrong try and the save of
`LockWait` loses that try; at most one try per crash. Sleep: the wait runs on `Wall`, so it ends on time after sleep.

## Limits

| What | Value | Set by |
| --- | --- | --- |
| Window default, minimum | 980 × 740, 720 × 520, never above work area height − 24 or width | HUB-002 |
| Resize edges, corners, sidebar, round buttons | 6, 12, 232, 30 px | HUB-002 |
| Question card width | 460 | HUB-007 |
| Shortcut dialog width | 380 | HUB-013 |
| Knob slide | 240 ms | HUB-005 |
| Row height | 40, 56 with help text | HUB-005 |
| Trim after closing | 5 s | HUB-008 |
| First account offer | 4 s after a start, once (S2.7) | HUB-021 |
| Badge | "99+" above 99 | HUB-004 |
| Password length | at least 4 characters | HUB-010 |
| Wait | from the 5th wrong try: 5, 10, 20, 40, 80, 160, 300 s; at most 300 s from now at start | HUB-010, SET-012 |
| Hash | PBKDF2-HMAC-SHA256, 600,000 rounds, 16-byte salt, 32 bytes, in a job | `formats-files.md` 5.4, CRY-030 |
| Achievement card, line | 8 s, 5 s | HUB-025 |
| Shortcut lines | 4 s success, 6 s taken | HUB-013 |
| Achievement tiles | 203 wide | HUB-025 |
| Night owl | 02:00 to 03:59 local time | HUB-024 |
| Start page preview, drag start | 236 px, 4 px | OVL-034 |
| Save delays | settings at once on Apply; `achievements.json` 5 s; `LockWait` at once | `storage.md`, this document |

## Windows and Linux

| What | Windows | Linux |
| --- | --- | --- |
| Sign-in row | "Start with Windows", Run key of the current user | "Start at sign-in", XDG autostart `holm.desktop`; a link is neither changed nor deleted |
| Capture | excluded from capture | painted black by `streams-and-calls.md` |
| Frame | own frame; Prism's clipped outline only here | own frame; without a compositor no transparent or blurred part |
| "Volume and media only in the notch" | shown | shown only with an X display |
| "Copy text from screenshots" help | "Uses Windows OCR." | "Requires Tesseract."; shown even without Tesseract |
| Weather location row | shown while `Location` is not `Missing` | always shown |
| Update button | "Update to {0} and restart" | "Get {0}", opens the release page |
| Screen reader | Narrator | Orca (`widgets-and-text.md`) |

Nothing else differs. A capability the backend lacks hides its row (S5.7) and never splits the build.

## Tests

Core tests run with a fake clock, fake disk and fake platform; "real" marks tests that need a desktop.

| Test | Proves |
| --- | --- |
| H1 | Minimized on Chat, `Open(general)`: same `WindowId`, restored, raised, page General (HUB-001) |
| H2 | Second start: one process; the first shows General (HUB-001; with `first-start.md`) |
| H3 | Real: another window clicked covers the hub (HUB-001) |
| H4 | Work area 700 high at scale 1: window 676 high; 900 wide: inside the screen; header double-clicked twice: maximized, then former size (HUB-002) |
| H5 | Version 3.0.0 with island X: "3.0.0 • X"; no island: "3.0.0" (HUB-003) |
| H6 | 120 unread: "99+"; 0: no badge; leaving Active now cancels its ops; applied name on the own card at once (HUB-004) |
| H7 | General then Beam, Alt+Left twice: General, then closed; right or middle click on a help text: no change; mouse back with a question open: page stays (HUB-005) |
| H8 | UI store: Animations draft, Esc: question, no intent sent; Discard: only `Close`, `settings.json` unchanged (HUB-006, SET-009) |
| H9 | UI store and core: Reset confirmed on Weather, Apply: General's changed rows at defaults; profile, start page, shortcut unchanged; all at defaults: Apply inactive (HUB-006, SET-010) |
| H10 | UI store: draft on General, synced value in the view: draft kept, Apply active (HUB-006) |
| H11 | No draft, Authenticator shown via Start page: closing asks nothing, the row shows on (HUB-006) |
| H12 | Three switches applied, the sign-in entry refused: two saved, the row back, the line gives the cause; after *Apply and close* it shows on the next page with a footer (SET-009, HUB-006) |
| H13 | UI store: Esc on a question: nothing done; "Unapplied changes" open, "Which friend code?" appears in a view: both shown in turn; the same twice: once (HUB-007) |
| H14 | Chat with GIFs, close: GIF cache empty, notch alive; ten open/close cycles: 5 s after the last one no `Hub` timer is left in the scheduler (HUB-008) |
| H15 | Real, both systems: stream running, hub opened and moved: no hub pixel in the stream (HUB-009) |
| H16 | Lock on, hub closed, "Reply": lock screen; right password: that chat (HUB-010) |
| H17 | 5 wrong tries, restart (new core with the saved `holm3.json`): wait still applies; close and open again: still applies (HUB-010, SET-012) |
| H18 | 5 wrong "Current password" entries: the 6th refused with the wait text, translated (HUB-010, CRY-030) |
| H19 | Vector F3 of `formats-files.md` and a hash written by 2.10.1 in CI: `test` unlocks; a new hash is accepted by 2.10.1 (HUB-010, SET-012, CRY-030) |
| H20 | Same password set twice: hashes differ, both match; empty password matches nothing; a damaged hash matches nothing and shows the damaged line (CRY-030, SET-012) |
| H21 | Second signed-in computer: lock not present after sync (SET-012) |
| H22 | "Hide the notch" applied: shortcut shows the notch open; shortcut changed to Ctrl+Alt+N: both help texts name it; refused sign-in entry: row off and line with cause (HUB-011, SET-008) |
| H23 | Shortcut dialog: Ctrl+Alt+N free → `HotKeyCombo` "Ctrl+Alt+N" and it opens the notch; taken → old works, notch says so; K alone → hint, dialog open (HUB-013) |
| H24 | Linux without `DISPLAY`: media row absent; with it: present; location row on Linux present, also with `Location` `Missing`; no help text names Windows on Linux in six languages (HUB-015, SET-011) |
| H25 | Access refused, "All notifications" applied: system page opened once; granted: nothing; from sync: nothing opens until "Allow here" (HUB-015) |
| H26 | 5 clipboard entries, history applied off: empty; Dictation from sync: Handy neither started nor offered until "Allow here" (HUB-016) |
| H27 | Beam off: Add a friend asks to turn Beam on; Linux Weather page has two rows (HUB-017) |
| H28 | Start page: AI usage unticked: saved without Apply, rings gone; `HomeTools` = `["settings","phone"]`: "phone" dropped, all tools present; usual layout: five empty lists; pointer on the shelf row: shelf framed; a section hidden: one `SettingsChanged` naming `HomeHidden`; showing the Beam tool with Beam off names `AirDrop` (HUB-018, OVL-034) |
| H29 | Deutsch, *Restart now*: one Holm comes back in German; with a draft: question first, *Keep editing* stops it (HUB-019) |
| H30 | Updates page with `update.md`'s fakes: "You're up to date · {version}"; a copy that cannot replace itself: button disabled, reason visible, release link (HUB-020) |
| H31 | Fresh data folder: hub on Profile 4 s after `Started`; restart: not again (HUB-021; with `account-sync.md`) |
| H32 | Streak 6, `StreakDay` yesterday, no restart, `NotchOpened` today: `streak-7`; `NotchOpened` at 02:30: `night-owl`; at 04:00: not; 5 friends, one removed: `friends-5` stays (HUB-024) |
| H33 | Counter already at its goal at start: unlocked, no card; streak reaching 7 at start: card; facts before `Loaded` are counted after it; a damaged file is not written (HUB-024) |
| H34 | Notch open, two unlocks: after closing one card "2 achievements unlocked"; 22 of 22: "You have them all."; sharing off: no number to friends and no claim on the page (HUB-025) |
| H35 | A call window open, hub closed: call window still open (HUB-029) |
| H36 | `achievements.json` A1 of `formats-files.md` read and written back with the same members (HUB-024) |
| H37 | Window closed while a check runs: a wrong answer counts; a pending *Disable lock* changes nothing (HUB-010) |
| H38 | A count not yet saved, then `TrophiesSynced`: the higher value stays (HUB-025) |
| H39 | `OpenWindow` before the settings are loaded, lock on: nothing shows, then `Locked`; Alt+Left there does nothing (HUB-010) |
| H40 | Quiet `FriendsCount` of 5 before `Loaded`: unlocked, no card. Card shown, then dismissed or timed out: the next unlock's card names only the new one (HUB-025) |
| H41 | `SettingsSynced` with a switch: one `SettingsChanged(.., Synced)`; `AutostartDone(Ok(false))` after "on": row off with a line (HUB-011) |
| H42 | Stored `Animations` on, in force off, row flipped on and applied: `SettingsChanged` names `Animations`; a Start page check box applied with a draft on General: the draft stays (HUB-006, HUB-018) |
| H43 | Damaged hash: any try is wrong and counted, the damaged line shows; `OpenWindow` before `holm3.json` is loaded waits, then the running wait applies; with `holm3.json` `Failed` five wrong tries still start a wait (CRY-030, HUB-010) |
| H44 | Two settings applied while an earlier save is pending: the saved value holds all of them; `WindowLost` sends `PageLeft` (SET-009, HUB-008) |
| H45 | A counter changes without an unlock: saved, `TrophiesChanged` sent; `OwnCard` with a badge shows it on the own card (HUB-024, HUB-004) |
| H46 | Hub moved, `HideHub` on and off during a share: `Show` with the moved rectangle; a second `Loaded` of the trophies with an unsaved count: file plus that count (HUB-009, HUB-024) |

## Not in this document

- Window creation, raising, capture exclusion as system calls: `overlay-window.md`, `platform-windows.md`, `platform-linux.md`.
  Painting the hub black in a stream: `streams-and-calls.md`.
- Page state and drafts in general, focus order, screen reader names: `view-models.md`, `widgets-and-text.md`.
- Jelly, Winter, Wi-Fi, Color picker, activity, Active now, waves: their owners named under *Features*.
- Chat, friends, account, authenticator, design and update pages: their owners. The account merge of settings and achievements:
  `account-sync.md`. The data lines of S6.9: `first-start.md` and `storage.md` give texts and buttons, this area only places them.
- The hash function and its vectors: `crypto.md` F19, `formats-files.md` 5.4. The files and members: `storage.md`.
- Left open: HUB-002, HUB-006 (1), HUB-010 (2) and HUB-014 are built with their defaults; the *proposal* texts wait for the owner.
