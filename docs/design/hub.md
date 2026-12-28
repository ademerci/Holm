# Hub

Draft 1 (Phase 2, step 6). Owner of the Holm window ("the hub"): its life, its pages, drafts with *Apply*, questions, the
settings lock and the achievements.

**Conflicts for the planner**

1. **Messages not yet in `events-and-effects.md`.** That document gives the area `Hub` all four columns but lists no messages.
   Every `Hub::` name in *Inputs and outputs* is a *proposal*; `LockChecked(OpId, bool)` is already proposed by `crypto.md`.
   The facts other areas send for achievements (`Hub::Event::Count`) must be added by their owners too.
2. **Drafts are not "page state".** Architecture 5.1 keeps "text drafts" in the UI. HUB-006 needs the core to know every switch
   draft and the profile draft: they survive a page change, *Apply* applies all pages together, the close question and
   *Restart now* depend on them, and a sync must not touch them. This document keeps them in the core (`Drafts`, *State*). Only
   the text of a field being typed stays in the UI until the field sends it (S5.2).
3. **Achievements live in `holm-tools` but are owned here.** Architecture section 2 puts the achievement rules into the crate
   `holm-tools`; README section 3 gives the features to this document. This document describes them under the area `Hub`; the
   code sits in `holm-tools` as a module that `hub` calls. The planner confirms the crate or moves it.
4. **Texts the chapters ask for but do not give.** HUB-006 (3) "the user is told which one failed", SET-008 "the user is told"
   when the sign-in entry is refused, and SET-012 "Holm says that it is damaged" give no wording. The texts in S5.5, S5.6 and
   S7.4 are *proposals* and need an entry in `open-decisions.md` (rule 5 of `ONBOARDING.md` section 8).
5. **HUB-002 limits that contradict.** The minimum 720 × 520 and "never larger than the work area" cannot both hold on a small
   screen. This document lets the screen win (S2.2); the minimum then shrinks. A guess until the owner answers HUB-002 (2).
6. **First account offer and the write permit.** HUB-021 opens the hub 4 s after the very first start; `first-start.md` opens the
   write permit later on a take-over start. The offer waits for `PermitChanged(Open)` and then 4 s (S2.7), so `AccountOffered`
   can be saved. A take-over start is not a "very first start" and shows no offer.
7. **Store offer.** `first-start.md` passes the answer to its Store offer through a `Hub` intent. This document forwards
   `Hub::Intent::StoreAnswer` unchanged to `Data` (S3.6) and owns nothing else of it.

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
| `Page`: the page key shown (navigation tree of the chapter), for Chat also the friend or group | core | no | lost |
| `History`: page keys visited since the window opened, newest last | core | no | lost; emptied when the window closes |
| `Questions`: queue of questions, the first one shown (S4) | core | no | lost; a question has a default answer for the end (S4.4) |
| `Drafts`: map setting name → staged value, for the switches of the seven draft pages, plus `ProfileDraft` {picture, name, status, colour, each optional} and `ResetStaged: bool` | core | no | lost; the close question protects them while Holm runs |
| `Real`: the values the rows compare against; a view of `settings.json` as `storage.md` holds it | `storage.md` | `settings.json` | kept |
| `JellyShown: bool` | core | no | lost; derived again from `Jelly` when a window opens (S6.1) |
| `LockWait` {`Until` time, `Tries` whole number} | core | `holm3.json` member `LockWait` (`storage.md`) | kept |
| `SettingsLockEnabled`, `SettingsLockHash` | core | `settings.json` (`formats-files.md` 5.4) | kept |
| `LockJob`: the `OpId` of a running hash check, and which form sent it | core | no | lost |
| `RestartDue: bool` (Language or Design was chosen) | core | no | lost with the program, which is the point |
| `Trophies`: counters, unlock times, `StreakDay` | core | `achievements.json` (`formats-files.md` 9) | kept |
| `PendingCards`: unlocks waiting for the notch to close | core | no | lost; the page still shows them |
| `TrimTimer`: the 5 s timer after closing | scheduler | no | lost |
| Window handle, its pixels, glyph cache, decoded pictures | program `holm`, main thread | no | dropped at close (S2.6) |
| Focus, scroll, hover, open menus, the text being typed in a field | UI | no | lost |

`AccountOffered` (HUB-021) and `HotKeyCombo` are setting members owned by `storage.md`; this document only reads and sets them.

## Inputs and outputs

Types as in `events-and-effects.md`. Names marked *proposal* must be added there (conflict 1).

**Intents** (`Hub::Intent`, *proposal*):

| Intent | From |
| --- | --- |
| `Open(PageKey, Option<ChatTarget>)` | notch tool, right-click menu, a card's *Show* / *Reply*, Active now's *Message*, the authenticator's "+", second start (through `first-start.md`) |
| `Go(PageKey)`, `Back`, `Close`, `Minimize`, `ToggleMaximize` | sidebar, back button, Alt+Left, mouse back button, Esc, the two round buttons, a header double-click |
| `Flip(SettingName)` | left click on a row, Space or Enter on a focused switch |
| `SetField(ProfileField, value)` | the Profile page when a field loses focus or Enter is pressed |
| `Apply`, `ResetAsked` | footer buttons; Enter in Profile's name or status field is `Apply` |
| `Answer(QuestionId, Choice)`, `Dismiss` | a question's buttons; Esc on a question |
| `Unlock(password)`, `LockEnable(new, confirm)`, `LockChange(current, new, confirm)`, `LockDisable(current)` | lock screen and lock page |
| `ResetPosition`, `ShortcutStart`, `ShortcutKeys(Combo)`, `ShortcutCancel` | General page and shortcut dialog |
| `StartLayout(Change)`, `StartCheck(SettingName, bool)`, `StartReset` | Start page |
| `Language(Tag)`, `RestartNow` | Language page and its banner |
| `TypedLetter(char, modifiers)` | General page, outside a text field (for HUB-012, passed to `motion.md`'s rule) |
| `StoreAnswer(…)` | first-start's Store offer, forwarded to `Data` (conflict 7) |

**Events** the area handles:

| Event | From | Meaning |
| --- | --- | --- |
| `System::Started`, `System::Timer(TimerKey::Hub(…))`, `System::Resumed`, `System::ClockChanged`, `System::Ending` | `events-and-effects.md` | as there |
| `DiskEvent::Loaded(Settings / Holm3 / Trophies, …)`, `Written`, `SaveFailed`, `PermitChanged` | `storage.md`, `first-start.md` | real values, results of saves |
| `Hub::Event::LockChecked(OpId, bool)` | crypto job F19 | password matched or not |
| `Hub::Event::LockHashed(OpId, Result<text>)` *proposal* | crypto job F19 `lock_hash` | a new hash, or `Random` failure |
| `Hub::Event::AutostartDone(OpId, Result<bool>)` *proposal* | platform `Autostart` | entry written or removed, or refused with a cause |
| `Hub::Event::AutostartState(bool)` *proposal* | platform `Autostart` | whether the entry names this program (read when a window opens) |
| `Hub::Event::Count { counter, by }` and `Hub::Event::Level { counter, value }` *proposal* | friends, chat, transfer, streams, tools, media, look | achievement facts (S8.2) |
| `Overlay` fact `NotchOpened`, `NotchClosed`, `NotchReady` | `overlay-window.md`, `notch-cards.md` | streak day (S8.3), card waiting (S8.5) |
| `Account` fact `SettingsSynced(changes)`, `TrophiesSynced` | `account-sync.md` | new real values; quiet merged achievements |
| `Overlay::Event::CaptureResult(OpId, WindowId::Hub, …)` | `overlay-window.md` S7 | capture exclusion done or refused |
| `Chat` fact `ChatUnread(sum)`, `Friends` fact `RequestsWaiting(n)` | `chat.md`, `friends.md` | sidebar badges |

**Effects** the area sends:

| Effect | Target | Meaning |
| --- | --- | --- |
| `Platform::WindowShow / Raise / Restore / Hide / Destroy(WindowId::Hub)` | Platform | through `overlay-window.md`'s `OverlayWindow` |
| `Platform::ExcludeFromCapture(OpId, WindowId::Hub, bool)` | Platform | `overlay-window.md` S7 |
| `Platform::Autostart(OpId, on)`, `Platform::AutostartRead` *proposal* | Platform | SET-008 |
| `Platform::TrimMemory` *proposal* | Platform | give unused memory back (S2.6) |
| `Job::LockMatches(OpId, stored, password)`, `Job::LockHash(OpId, password)` | Job | `crypto.md` F19 |
| `Disk::Save(Settings / Holm3 / Trophies, …)` | Disk | `storage.md` |
| `Overlay::Card(...)`, `Overlay::Line(...)` | Ui / core of `notch-cards.md` | achievement cards and shortcut lines; `notch-cards.md` decides if they show |
| `Hub::View(HubView)` | Ui | the view model, once per batch |
| `System::Log { area: "hub", code, number }` | Log | failures in S10 |
| `Data` effects for a restart | Data | `first-start.md`'s ending with `--restart` |

Applying a switch sends the effect of the area that owns the switch (for example `Notify` asks for notification access); the
hub sends that area's intent `Setting::Applied(name, value, by_user: true)` *proposal* and does not know its inside.

## Steps

### S1. Words

- **Row**: one switch line on a settings page. **Draft page**: General, Winter, Pop-outs, Calls and privacy, Beam, Friends,
  Weather (HUB-006). **At-once page**: every other page.
- **Real value**: what `settings.json` (or the system, for the sign-in entry) holds now. **Draft**: a staged value that differs
  from the real one.

### S2. The window

**S2.1 Opening (HUB-001).** On `Open(page, target)`:

1. The open notch is closed first (an `Overlay` intent).
2. An unknown page key: if the window is `Closed`, it becomes `activity` (Active now); if not, the intent is ignored.
3. `Closed`: if the lock is on (S7.1), the window opens `Locked` with the wanted page kept in `Page`; otherwise `Open` on the page.
   `History` is empty. The window is created at the default place and size (S2.2), shown, raised and given the focus.
4. Not `Closed` (open, minimized or locked): the same window is restored if minimized, raised and focused. If `Open`, it goes to
   the page (S3.4) and, for Chat with a target, selects that friend or group even if Chat already shows. If `Locked`, the page
   replaces the wanted page; the lock does not ask again for an open window.
5. Then the window is an ordinary window: other windows may cover it. It is never kept on top.

**S2.2 Frame and size (HUB-002).** Title "Holm", own frame, Holm's icon in the taskbar on both systems. The work area of the screen
that holds the notch is `W × H` in logical pixels.

- Width = min(980, W); height = min(740, H − 24). Minimum size = min(720, W) × min(520, H − 24) (conflict 5). Centred in the
  work area. Size and place are never stored (owner default HUB-002 (b)).
- Resize edges 6 px, corners 12 px; sidebar 232 wide. Dragging the brand row or the header moves the window.
- Two round 30 px buttons, top right: "Maximize" / "Restore" and "Close (Esc)". A double-click on the header or the first button
  toggles `maximized`; maximized there is no margin, no round corner and no resize edge; restoring gives back the former size.
- Without a compositor on Linux the frame has no transparent or blurred part. Designs change only the look (`look.md`).

**S2.3 One window only.** There is at most one hub `WindowId`. A second start of Holm reaches the running core as `Open(general)`
through `first-start.md`; the second process ends there.

**S2.4 Minimize.** `Minimize` hides the window into the taskbar; the page stays alive but its drawing stops (`winter-and-verity.md`
for snow). Restoring does not ask for the lock.

**S2.5 Capture (HUB-009).** Each time the hub window is created the core sends `ExcludeFromCapture(op, Hub, true)` before the first
show. A stream that starts later needs nothing more: exclusion lasts as long as the window. When the answer is `Refused` (Linux, or a
system that cannot), the hub window's rectangle is reported to `streams-and-calls.md`, which paints it black and follows it at least
every 100 ms. The hub never shows unprotected while that answer is outstanding: if a stream runs, the first show waits for the
answer.

**S2.6 Closing (HUB-008, HUB-029).** `Close` (cross, Esc, back with an empty history):

1. A question is open: nothing; Esc only dismisses the question (S4.3).
2. Drafts exist and the window is `Open`: the question "Unapplied changes" (S5.3) is queued; nothing else happens now.
3. Otherwise: the shown page is stopped (S3.3), `History`, `Questions` that belong to the window (S4.4) and `PendingCards` stay
   as they are; the window is destroyed; decoded GIFs and the hub's pictures and glyph cache are dropped; winter and motion stop for
   the hub. `TrimTimer` is armed for 5 s.
4. `TrimTimer` fires: if the hub was opened again meanwhile, nothing. If the notch is open, the trim waits for `NotchClosed`.
   Otherwise `Platform::TrimMemory`. While the hub is open the regular trim of a resting notch does not run.
5. The call window, the stream viewer, the "Holm LIVE" badge and file pickers that belong to another area stay open; their owner
   decides (S9).

Closing the hub never ends Holm.

**S2.7 The first account offer (HUB-021).** On a first start with no data folder before (`first-start.md`'s kind `New`), and only if
`AccountOffered` is false, the build has an account service, and the user is not signed in: after `PermitChanged(Open)` a 4 s
timer opens the hub on `profile`. `AccountOffered` is set to true and saved when the offer shows. "Not now" on the offer closes the
hub (S2.6). The offer never repeats.

**S2.8 Window states.** Ev: Op = `Open`, Cl = `Close`, Ok / No = `LockChecked` true / false, Qa = a question queued, An = a
question answered or dismissed, Tr = `TrimTimer`, Mi = `Minimize`, En = `Ending`.

| State \ Event | Op | Cl | Ok | No | Qa | An | Tr | Mi | En |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Closed` | lock on → `Locked`, else → `Open` | nothing | stale, ignored | stale, ignored | kept in the queue, shown at next open (S4.4) | cannot happen | trim (S2.6, 4) | nothing | nothing |
| `Locked` | restore, raise, replace wanted page | → `Closed` (no question: drafts cannot exist) | → `Open` on wanted page | message, wait (S7.3) | queued, shown after unlock | cannot happen: none shown | ignored, window open | minimized, stays `Locked` | → `Closed` |
| `Open`, no question | restore, raise, go to page | drafts → Qa; else → `Closed` | stale (form job, S7.5) | stale (form job, S7.5) | shown, window disabled behind it | cannot happen | ignored | minimized | drafts lost (S4.4), → `Closed` |
| `Open`, question shown | restore, raise; page change waits until the queue is empty | ignored | as left | as left | appended | next question or none; its choice acts | ignored | minimized | default answer (S4.4), → `Closed` |

### S3. Sidebar, pages, history

**S3.1 Navigation.** The sidebar holds, top to bottom: brand row, own card, and the groups FRIENDS, TOOLS, SETTINGS with the entries
and page keys of the chapter's navigation tree, in its order. No entry is ever hidden. Chat, Add a friend, Profile with its account
card, Authenticator, Start page and Design are drawn by their owners' view models inside the hub's page area; the Holm account has
no entry of its own.

**S3.2 Brand row (HUB-003).** "Holm", under it `<x.y.z> • <island>` from the build; without an island only `<x.y.z>`. The island
is not a setting.

**S3.3 Page life (HUB-004).** The open page is marked; entries light up under the pointer; the sidebar scrolls when too high. The
header shows the page's title and subtitle (the instrument layout hides subtitles and row icons, `look.md`). When a page is left
its timers, requests and workers are cancelled in the same core call (`Cancel(OpId)` for each), so Active now asks nobody more and
the speed test stops. The switch pages and Profile keep their view state while the window is open; every other page is built
again each time it is opened.

**S3.4 History and back (HUB-005).** Going to a page appends the page left to `History` (not if it is the same page). `Back`, Alt+
Left and the mouse back button go to the last entry and remove it; with an empty `History` they are `Close`. There is no forward.
The back button's hint is "Back to {0} (Alt+Left)" with the previous page's title, or "Close (Esc)" when `History` is empty. Esc:
first a question (S4.3), in Chat first message editing (`chat.md`), else `Close`. While a question is shown, no key and no mouse
button changes the page.

**S3.5 Own card and badges.** The own card shows picture or initials (on a colour made from the name, `friends.md`), the real
profile name or, without one, the computer's account name, the status or "Set a status", and for Holm's developers the ring and
"Dev" or "Admin" (`friends.md`). Click: Profile, hint "Edit your profile". A newly applied name shows at once. Badges: Chat from
`ChatUnread`, Add a friend from `RequestsWaiting`; above 99 "99+", at 0 none.

### S4. Questions (HUB-007)

1. A question is a card 460 wide with buttons at the bottom right, over the window, which is blurred, dimmed and disabled. It is not
   a system dialog. No settings page opens a system message box.
2. Questions form a queue. A new one is appended; the first is shown; when it is answered or dismissed the next one shows. A
   question raised while the hub is `Locked` or `Closed` waits and shows after the next unlock or open.
3. Each button closes the card and does what it says. Esc dismisses it without a choice. While a question is shown the window does
   not close, and the focus stays among its buttons.
4. Every question names what happens at the program's end: "Unapplied changes" discards; "Reset settings?" cancels; questions of
   other areas (account "Which friend code?", chat and group confirmations) give their own default, set by their owners.
5. Two questions that are the same (same kind, same subject) are kept once.

### S5. Drafts and Apply (HUB-006, SET-009 to SET-011)

**S5.1 Flipping (HUB-005).** Only the left mouse button flips; the whole row is the switch (icon, title, help text), it lights up
and shows a hand under the pointer. A button inside a row does not flip it. Rows are at least 40 high, 56 with a help text. The
knob slides in 240 ms with a slight overshoot, at once with Animations off (`motion.md`).

`Flip(name)` on a draft page: the shown value is `Drafts[name]` if present, else the real value. The new value is its opposite. If
it equals the real value, the draft is removed; otherwise it is stored. On an at-once page `Flip` applies at once (S5.5, one item).

**S5.2 Profile drafts.** `SetField` stores picture, name, status or colour in `ProfileDraft` when it differs from the real value.
The text being typed stays in the UI until the field sends it; Enter in the name or status field sends it and then `Apply`.
*Reset to defaults* never touches the profile.

**S5.3 Footer and close question.** The footer with *Reset to defaults* and *Apply* shows only on the seven draft pages and on
Profile. *Apply* is active only while `Drafts` or `ProfileDraft` is not empty or `ResetStaged` is set. `Close` with drafts queues
"Unapplied changes" / "Your changes have not been applied. Apply them before closing, or discard them?" with *Keep editing*
(nothing), *Discard* (drafts cleared, window closes) and *Apply and close* (S5.5, then the window closes; a switch that failed does
not keep it open).

**S5.4 Reset (SET-010).** `ResetAsked` queues "Reset settings?" / "Restore the switches to their defaults? Click Apply afterwards to
save them." with *Cancel* and *Reset to defaults*. The second stages, for every switch of the seven draft pages, its default from
the chapter's switch table, also "Start with Windows" / "Start at sign-in" as off and `Jelly` as off; a default equal to the real
value removes a draft instead. `ResetStaged` is set. Nothing is written until *Apply*. Reset never reaches: the profile, the Start
page and its five check boxes, bounce strength, sizes, position, design, language, lock, shortcut, and everything chosen only in
the notch's menus.

**S5.5 Apply.** One `Apply`:

1. Take all drafts in the order of the switch table, then the profile draft.
2. For each switch: check it can work here (S5.7); send its owner `Setting::Applied(name, value, by_user: true)`; set the real value.
   The sign-in switch is asynchronous (S5.6).
3. One `Disk::Save(Settings, change, due 0)` carries every changed member (`storage.md` S4). The profile change also goes to
   `friends.md`, which sends it to friends and restarts nearby discovery.
4. A switch whose owner answers with a refusal goes back to its real value; the others stay applied. After all answers the hub
   shows one line above the footer: "Some changes could not be applied: {0}." with the row titles (*proposal*, conflict 4).
5. `Drafts`, `ProfileDraft` and `ResetStaged` are cleared. Effects take place at once, without a restart, except where S6 says.

A `SaveFailed` from the disk keeps the values in memory and is shown by `storage.md`'s message; the drafts are not brought back.

**S5.6 Start at sign-in (SET-008).** The row's real value comes from `AutostartRead` when a window opens: on only if the system's
entry names this very program. It is not in `settings.json` and never synced. Applying sends `Platform::Autostart(op, on)`;
`AutostartDone(op, Err(cause))` turns the row back and shows "Holm could not change the start at sign-in." (*proposal*, conflict
4) below the row. `platform-windows.md` and `platform-linux.md` own the entry itself.

**S5.7 What shows where (SET-011).** A row is hidden only when the system cannot do it: "Volume and media only in the notch" on
Linux without an X display; "Set up weather using approximate location" where the platform's `Location` reports no service. A
hidden row keeps its stored value and still syncs. Rows that need another switch or a program stay visible and say so in their
help text. The help of "Copy text from screenshots" reads "Uses Windows OCR." on Windows and "Requires Tesseract." on Linux.
`Jelly`'s row shows while `JellyShown` (S6.1).

**S5.8 Values changed elsewhere and sync.** When a real value changes while the hub is open (the notch's menu, the Start page, the
account, a sync), the row shows the new real value. Its draft, if any, stays; if the draft now equals the real value it is removed.
Such a change is never a draft and *Apply* never undoes it. A sync keeps all drafts; a draft wins when applied. A synced switch never
starts a program or opens a system page by itself (S6.3, S6.4): the owner gets `by_user: false`.

### S6. The pages

**S6.1 General (HUB-011).** 14 rows as the chapter's table, one hidden (`Jelly`). The two help texts with `{0}` always name the
current `HotKeyCombo`; a change redraws them at once. "Reset Position" empties `NotchPosition` at once and moves the notch to the
middle. "Change…" opens S6.2. "Hide the notch" keeps the shortcut working even when the shortcut switch is off; if the shortcut is
taken, the notch stays visible and says so (`notch-cards.md`, OVL-040). Switching Verity on the first time sets the counter
`verity` (S8). `JellyShown` is true when a window opens with `Jelly` on, or after `motion.md`'s rule recognises the typed word.

**S6.2 Shortcut dialog (HUB-013).** A dialog window 380 wide, centred on the hub, which is disabled meanwhile: "Press the new
shortcut" / "It opens and closes the notch from anywhere. Ctrl, Alt or Win with a letter, a digit, F1–F12 or Space. Esc cancels.",
the current shortcut large, and "Now: {shortcut}". While it is open the old shortcut rests (`overlay-window.md`).

1. Only modifiers: preview.
2. A combination of A–Z, 0–9, F1–F12 or Space with Ctrl, Alt or Win, Shift allowed; or an F key alone: accepted. Anything else:
   "Add Ctrl, Alt or Win (or use an F-key)" in red, keep waiting.
3. Accepted and equal to the current one, or Esc: close, nothing changes.
4. Shortcut switch off and notch not hidden: save `HotKeyCombo` only; it is neither tried nor active.
5. Otherwise try to register it (`overlay-window.md`). Taken: the old one stays and the notch shows "{0} is taken by another app" /
   "The shortcut stays {0}" for 6 s. Free: save `HotKeyCombo` and, unless "Hide the notch" is on, show "Shortcut: {0}" / "Opens
   and closes the notch from anywhere" for 4 s.

**S6.3 Pop-outs (HUB-015).** 13 rows. Applying "All notifications in the notch" on with `by_user: true` makes `notifications.md` ask
the system for access and open the system's page if access was refused. From a sync the row says this computer still needs a click
(ACC-025) and nothing opens. Teams and Spotify rows need it and say so. "Mute pop-outs" is the same value as in the notch's menu
(S5.8).

**S6.4 Calls and privacy (HUB-016).** 8 rows. Applied by the user: clipboard history off empties the list; "Clear copied passwords"
off cancels a waiting wipe; Dictation on lets `tools-outside.md` look for Handy and start or offer it. From a sync: no start and no
offer until the user confirms on this computer. Calls off ends "In a call" for friends (`friends.md`).

**S6.5 Beam, Friends, Weather (HUB-017).** Beam 4 rows, Friends 5 (with "Load GIFs by themselves", stored in `holm3.json`
`GifAutoLoad`, not synced), Weather 2. "Beam in the tool bar" is the `beam` entry of `HomeHiddenTools`; the Start page and this row
change the same value. Beam off stops sharing, friends, chat and calls together (`transfer.md`); the friends pages stay and ask to
turn Beam on. The Beam rows include *Beamed text goes to the clipboard* (BEA-018). While no profile name is set, the Beam page shows
a line suggesting one (BEA-008; the wording is still missing and waits for the owner). The location row's help text is the one
`tools-outside.md` gives (TLB-006).

**S6.6 Start page (OVL-034, HUB-018).** At-once page. A 236 px preview (09:41, 18 degrees, 85 %, no music) and the lists of sections
and tool chips with drag (from 4 px), arrows, eye and mirror, with the texts of OVL-034. Every change is one `StartLayout(change)`:

1. Read the current layout from the real settings (so a sync in between is not overwritten), apply the change, normalise: unknown
   names dropped, duplicates ignored, missing ones inserted after their usual predecessor; only tools, today and status can be
   hidden, only main, today and status mirrored; the usual order is stored as empty lists.
2. Save at once. Showing a tool whose feature is off switches the feature on (an at-once change of that switch, S5.8), except
   clipboard history and AI usage, which show their hint instead.
3. Pointing at a section's row frames that section in the preview in the accent colour until the pointer leaves. Hidden sections:
   45 % and " (hidden)"; hidden or switched-off chips 40 %; a row being dragged 70 %.
4. "Reset to default" sets the usual layout; it is enabled only when the layout differs. It does not touch the five check boxes.

The five check boxes below act at once and are not reached by the hub's reset. Media controls off also ends the sleep timer
(`media.md`).

**S6.7 Language (HUB-019).** A list with a tick: System default, English, Deutsch, Español, Italiano, Français, Schwiizerdütsch. A
click on another entry saves it at once and sets `RestartDue`; the page shows "Restart Holm to apply your changes." with *Restart
now*. The banner belongs to the page: leaving and coming back hides it. *Restart now*: with drafts, the close question first;
*Keep editing* stops the restart. Then `first-start.md` ends this Holm and starts the new one with `--restart`. Design changes
behave the same (`look.md`).

**S6.8 Updates (HUB-020).** The page shows "Holm {version}", the check box `CheckForUpdatesAutomatically` (at once), the status line,
the buttons and the reason with the link to the release page, all as view state from `update.md`, which owns the texts and the
work. The hub only places them and passes the button intents.

**S6.9 Pages owned elsewhere.** Winter: a draft page whose rows and effects are `winter-and-verity.md`'s. Wi-Fi, Color picker,
Authenticator, Chat, Add a friend, Profile and its account card, Active now, Design: their owners' views; the hub starts and stops
them by S3.3. The Color picker and the QR scan hide the hub while they run and show it again afterwards (`tools.md`,
`tools-outside.md`). The data page shows lines from `first-start.md`: the full path of the backup (no backup, no line); each
`first.*` message that still holds; the Store offer with *Use it* and *Start new*.

### S7. Settings lock (HUB-010, SET-012, CRY-030)

**S7.1 When it asks.** The lock is on when `SettingsLockEnabled` is true **and** `SettingsLockHash` is not null. It asks each time
the window is newly opened, never for a window that is open or minimized. The notch, its chat cards and its menu need no password.
The lock is never synced.

**S7.2 The lock screen.** The whole hub, sidebar included, is covered by "Settings locked" / "Enter your password to open Holm
Settings." with a password field, *Unlock* and *Close*. Enter is *Unlock*. Esc, *Close* and the cross close the window. While
locked, chat messages do not count as read (`chat.md` asks `Window`).

`Unlock(password)`:

1. Wait running (`now < LockWait.Until`): "Too many attempts. Try again in {n}s." with `n` the whole seconds left, rounded up;
   no job, no try counted.
2. Empty password: "Incorrect password.", counted as a wrong try (an empty password matches nothing, `formats-files.md` 5.4).
3. Otherwise `Job::LockMatches(op, hash, password)`; the password bytes are UTF-8 as typed. The field is disabled while the job
   runs, the window keeps drawing. A second `Unlock` while one runs is ignored.
4. `LockChecked(op, true)`: `LockWait` = {0, 0}, saved; `Window` = `Open` on the wanted page.
5. `LockChecked(op, false)`: a wrong try (S7.3); "Incorrect password."

**S7.3 Wrong tries and the wait.** Each wrong try adds 1 to `Tries`. When `Tries` ≥ 5, `Until` = now + `wait(Tries)` where
`wait(5) = 5 s` and each further try doubles it: 5, 10, 20, 40, 80, 160, then 300 s for every try after that. `LockWait` is saved
to `holm3.json` at once (`due 0`). The right password resets it to {0, 0}. Closing the hub does not end the wait. At start,
`Until` more than 300 s ahead of `now` (a clock set back, or an old Holm wrote last) is cut to now + 300 s.

**S7.4 The page "Settings lock".** At-once page. It starts with "Require a password each time Holm Settings is opened on this
computer (off by default). This locks the Settings window only; it does not encrypt settings.json on disk." and ends with "Forgot it?
Quit Holm and remove `SettingsLockEnabled` and `SettingsLockHash` from settings.json." Order of checks for each form:

| Form | Checks, in order | Success |
| --- | --- | --- |
| Off: "New password", "Confirm password", *Enable password lock* | 1. length ≥ 4 characters, else "Use at least 4 characters."; 2. equal, else "Passwords do not match." | `Job::LockHash`; on `LockHashed(Ok)`: save `SettingsLockEnabled` true and the hash; "Settings lock enabled. It will ask for your password next time you open Settings." |
| On: "Current password", "New password", "Confirm new password", *Change password* | 1. wait running → wait text; 2. length of new ≥ 4; 3. new equal, else "New passwords do not match."; 4. `LockMatches(current)`, false → wrong try, "Current password is incorrect." | `LockHash(new)`, save; "Password updated." |
| On: *Disable lock* | 1. current empty → "Enter your current password to disable the lock."; 2. wait running → wait text; 3. `LockMatches`, false → wrong try, "Current password is incorrect." | save `SettingsLockEnabled` false and `SettingsLockHash` null; "Settings lock disabled." |

"Status: Off" or "Status: Locked with password" heads the page. Enter in the last field of a form presses its button. The
"current password" fields share `LockWait` with the lock screen (owner default HUB-010 (1)). The wait text is translated.

A stored hash that does not have the form of `formats-files.md` 5.4 is "damaged": every try is wrong and the screen and page add
"The stored password is damaged. See the Settings lock page." (*proposal*, conflict 4). Counting stays the same.

**S7.5 Lock states.** Ev: Un = `Unlock` or a form button, Ck+ / Ck- = check answer true / false, Wt = the wait ends (no event: only
`now` is compared), Cl = window closed, Rs = `Started`.

| State \ Event | Un | Ck+ | Ck- | Wt | Cl | Rs |
| --- | --- | --- | --- | --- | --- | --- |
| `Idle` (no job, no wait) | → `Checking` | stale, ignored | stale, ignored | nothing | nothing | read `LockWait` |
| `Checking` | ignored | → `Idle`, reset, open or act | `Tries`+1; ≥ 5 → `Waiting`, else `Idle` | nothing | job result still counts; window stays closed | cannot happen: lost with the program |
| `Waiting` | wait text, no job | cannot happen | cannot happen | → `Idle` (`Tries` kept) | wait kept | wait kept, cut to 300 s |

### S8. Achievements (HUB-024, HUB-025)

**S8.1 Data.** `achievements.json` as `formats-files.md` 9: `Counters`, `Unlocked` (seconds), `StreakDay`. The 22 achievements, their
counters and goals are the chapter's table, kept as a constant table. An unknown id or counter in the file is kept and written back.
Saves wait up to 5 s (`storage.md`). A damaged file is set aside and the user is told (`storage.md`, SET-017); old progress is read as
it is.

**S8.2 Counting.** Facts from other areas move the counters as the chapter's table "How the counters move" says: `Count { counter,
by }` adds, `Level { counter, value }` sets (`friends` can fall; `profile-picture`, `verity` set 1). Self-tests and test runs count
nothing: in a self-test there is no write permit and no `Count` is applied.

**S8.3 Streak and night owl (owner default HUB-024 (a)).** On `Started` and on each `NotchOpened`:

1. `day` = the local calendar date of `now.wall`. Same as `StreakDay`: nothing for the streak.
2. `StreakDay` is the day before `day`: `streak` + 1. Otherwise (older, later, unreadable, null): `streak` = 1. `StreakDay` = `day`,
   written `yyyy-MM-dd` in the Gregorian calendar.
3. Local time 02:00 to 03:59: `night` = 1.

A clock set back makes `StreakDay` later than `day`: the streak starts at 1, as a missed day.

**S8.4 Unlock.** After every change of a counter: each achievement of that counter whose goal is reached and that is not in
`Unlocked` gets `Unlocked[id] = now` in seconds. One change can unlock several. An unlocked one stays when its counter falls. On
`Started`, after the file is loaded, all counters are checked once and their unlocks are quiet (owner default HUB-024 (2)): no card,
the page shows them. Unlocks from `TrophiesSynced` and those found at start (friends or a picture already there) are quiet too.

**S8.5 The card.** A loud unlock with `AchievementPopups` on goes to `PendingCards`. When the notch is closed and ready (`NotchReady`
after start, `NotchClosed` otherwise), the hub hands `notch-cards.md` one card for all pending ones: one unlock "Achievement
unlocked" / "{title} · {description}", several "{0} achievements unlocked" naming the first; *Show* opens the Achievements page, *OK*
closes it; 8 s. If the notch is busy, `notch-cards.md` shows a 5 s line with the heading and only the title. Over a fullscreen app or
with the notch hidden no card shows; the page has it. Verity cheers for every loud unlock even with cards off (`winter-and-verity.md`).
No pending card is dropped.

**S8.6 The page.** "{0} of {1} unlocked" with a bar; below it "Your friends see how many you have." only while `ShareActivity` is on,
and "You have them all." at 22 of 22. Tiles 203 wide, wrapping: unlocked first, newest first, "Unlocked " and the date as day, short
month, year; then the rest, closest to the goal first, with a bar and "{value}/{goal}". Colours and icons from the chapter. An open
page redraws on every unlock. Friends get only the number, through `friends.md`, and none while sharing is off.

**S8.7 Sync.** `account-sync.md` merges (higher counter, earlier unlock, later streak day win; ACC-014) and sends `TrophiesSynced`;
the hub reloads and runs S8.4 quietly.

### S9. Other windows (HUB-029)

Besides the hub, Holm has: the shortcut dialog (S6.2), the fullscreen colour picker and QR selection, the call window, the stream
viewer and the "Holm LIVE" badge, and the system's file pickers (profile picture, design, authenticator import, chat and Beam files,
AI app). Each belongs to its owner; closing the hub closes only the shortcut dialog and the file pickers it opened. A file picker that
answers after the hub closed is ignored.

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| S2.1 | The window cannot be created | nothing new; one `error.log` line (`hub`, `WindowFailed`) | all state; the notch runs | at the next `Open` |
| S2.5 | Capture exclusion refused | nothing; the area is painted black in the stream | the window | at the next creation |
| S2.6 | Memory trim refused by the system | nothing | everything | at the next close |
| S5.5 | One switch refused by its owner | the switch goes back; "Some changes could not be applied: {0}." | the other applied switches | when the user applies again |
| S5.5 | `SaveFailed(Settings)` | `storage.md`'s message | values in memory | `storage.md`'s retry |
| S5.6 | The sign-in entry cannot be written | the row goes back; the line of S5.6 | the system's entry as it was | when the user applies again |
| S6.2 | Shortcut taken | "{0} is taken by another app" / "The shortcut stays {0}" | the old shortcut | at the next "Change…" |
| S7.2 | Hash job fails (`Library`) or dies (`WorkerDied`) | "Incorrect password." is **not** shown; the field is enabled again and nothing counts | `LockWait` | the user presses *Unlock* again |
| S7.4 | `LockHashed(Err(Random))` | "Couldn't save the password." (*proposal*) | the old lock state | when the user presses again |
| S7.3 | `SaveFailed(Holm3)` for `LockWait` | nothing more | the wait in memory | at the next change of `LockWait` |
| S8.1 | `achievements.json` damaged | `storage.md`'s message (SET-017) | the copy set aside | not: counting starts from zero |
| S8.4 | `SaveFailed(Trophies)` | nothing | counters in memory | the next save of `Trophies` |
| S6.7 | The restart fails | `first-start.md`'s message | the saved language | the user clicks *Restart now* again |

A crash between a draft and *Apply* loses the drafts and nothing else: drafts are never on disk. A crash between a wrong try and the
save of `LockWait` loses that try; at most one try per crash. Sleep: the wait runs on `Wall`, so it ends on time after sleep.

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
| Capture black-out follows | at least every 100 ms | HUB-009 |
| First account offer | 4 s after the permit opens | HUB-021 |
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
| Weather location row | shown when `Location` has a service | the same |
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
| H8 | Animations draft, Esc: question, `settings.json` bytes unchanged; Discard: still unchanged (HUB-006, SET-009) |
| H9 | Reset confirmed on Weather, Apply: General's changed rows at defaults; profile, start page, shortcut unchanged (HUB-006, SET-010) |
| H10 | Draft on General, `SettingsSynced`: draft kept, Apply active (HUB-006) |
| H11 | No draft, Authenticator shown via Start page: closing asks nothing, the row shows on (HUB-006) |
| H12 | Three drafts, one refused: two saved, the third back, the line names it (SET-009, HUB-006) |
| H13 | Esc on a question: nothing done; "Unapplied changes" open, "Which friend code?" raised: both shown in turn (HUB-007) |
| H14 | Chat with GIFs, close: GIF cache empty, notch alive; ten open/close cycles: no `Hub` timer left in the scheduler (HUB-008) |
| H15 | Real, both systems: stream running, hub opened and moved: no hub pixel in the stream (HUB-009) |
| H16 | Lock on, hub closed, "Reply": lock screen; right password: that chat (HUB-010) |
| H17 | 5 wrong tries, restart (new core with the saved `holm3.json`): wait still applies; close and open again: still applies (HUB-010, SET-012) |
| H18 | 5 wrong "Current password" entries: the 6th refused with the wait text, translated (HUB-010, CRY-030) |
| H19 | Vector F3 of `formats-files.md` and a hash written by 2.10.1 in CI: `test` unlocks; a new hash is accepted by 2.10.1 (HUB-010, SET-012, CRY-030) |
| H20 | Same password set twice: hashes differ, both match; empty password matches nothing; a damaged hash matches nothing and shows the damaged line (CRY-030, SET-012) |
| H21 | Second signed-in computer: lock not present after sync (SET-012) |
| H22 | "Hide the notch" applied: shortcut shows the notch open; shortcut changed to Ctrl+Alt+N: both help texts name it; refused sign-in entry: row off and line shown (HUB-011, SET-008) |
| H23 | Shortcut dialog: Ctrl+Alt+N free → `HotKeyCombo` "Ctrl+Alt+N" and it opens the notch; taken → old works, notch says so; K alone → hint, dialog open (HUB-013) |
| H24 | Linux without `DISPLAY`: media row absent; with it: present; location row on Linux present; no help text names Windows on Linux in six languages (HUB-015, SET-011) |
| H25 | Access refused, "All notifications" applied: system page opened once; granted: nothing; from sync: nothing opens (HUB-015) |
| H26 | 5 clipboard entries, history applied off: empty; Dictation from sync: Handy neither started nor offered (HUB-016) |
| H27 | Beam off: Add a friend asks to turn Beam on; Linux Weather page has two rows (HUB-017) |
| H28 | Start page: AI usage unticked: saved without Apply, rings gone; `HomeTools` = `["settings","phone"]`: "phone" dropped, all tools present; usual layout: five empty lists; pointer on the shelf row: shelf framed (HUB-018, OVL-034) |
| H29 | Deutsch, *Restart now*: one Holm comes back in German; with a draft: question first, *Keep editing* stops it (HUB-019) |
| H30 | Updates page with `update.md`'s fakes: "You're up to date · {version}"; a copy that cannot replace itself: button disabled, reason visible, release link (HUB-020) |
| H31 | Fresh data folder: hub on Profile 4 s after the permit opens; restart: not again (HUB-021) |
| H32 | Streak 6, `StreakDay` yesterday, no restart, `NotchOpened` today: `streak-7`; `NotchOpened` at 02:30: `night-owl`; at 04:00: not; 5 friends, one removed: `friends-5` stays (HUB-024) |
| H33 | Counter already at its goal at start: unlocked, no card (HUB-024 (2)) |
| H34 | Notch open, two unlocks: after closing one card "2 achievements unlocked"; 22 of 22: "You have them all."; sharing off: no number to friends and no claim on the page (HUB-025) |
| H35 | A call window open, hub closed: call window still open (HUB-029) |
| H36 | `achievements.json` A1 of `formats-files.md` read and written back with the same members (HUB-024) |

## Not in this document

- Window creation, raising, capture exclusion as system calls: `overlay-window.md`, `platform-windows.md`, `platform-linux.md`.
  Painting the hub black in a stream: `streams-and-calls.md`.
- The view models `HubView` and intents in detail, focus order and screen reader names: `view-models.md`, `widgets-and-text.md`.
- Jelly, Winter, Wi-Fi, Color picker, activity, Active now, waves: their owners named under *Features*.
- Chat, friends, account, authenticator, design and update pages: their owners. The account merge of settings and achievements:
  `account-sync.md`. The backup line on the data page: `first-start.md` gives the path, this page area only shows it.
- The hash function and its vectors: `crypto.md` F19, `formats-files.md` 5.4. The files and members: `storage.md`.
- Left open: owner questions HUB-002, HUB-006 (1), HUB-010 (2), HUB-014 are built with their defaults; the proposal texts of
  conflict 4 wait for the owner.
