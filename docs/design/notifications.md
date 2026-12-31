# Notifications: messages, counts, downloads, dots, network and battery notices

Design document, one draft (Phase 2, step 6). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 2.1, 3.5, 6 and 9, `docs/open-decisions.md`, the feature chapter `docs/features/notifications.md` (NTF) and HUB-022 in
`docs/features/hub.md`. It leans on `events-and-effects.md` (message shapes, scheduler, operations), `storage.md` and
`formats-files.md` (the settings members), and `dialler.md` (the speed test host). It never repeats them.

**Conflicts for the planner**

1. **Messages the other documents do not have yet.** In *Inputs and outputs* a `†` marks each message or field that the
   named neighbour must add before this area can be built. This document fixes what they carry.
2. **Unknown app name for the microphone.** `open-decisions.md` settles NTF-015 with "An app is using the camera". The chapter
   has no microphone form; this draft uses "An app is using the microphone" by the same pattern. It is a new visible text and
   needs an entry in `open-decisions.md`.
3. Settled between shared asks: the Windows database watch and its timers stay inside the backend (`events-and-effects.md`,
   conflict 5), so this area has no `NotifyDbTouched`, `Notify(Compare)`, `Notify(SafetyLook)` or `CheckNotifyDb`; it gets
   `NotificationsChanged`. This behaves as 2.10.1 with the fewest parts. `platform-windows.md` has to say the same.
4. Settled between shared asks: a recorder is `{ name, key, since }`; `key` is the `program` of `platform-windows.md` and
   `streams-and-calls.md`. Both platform documents must send the camera list with the same three members as the microphone list.
5. An app that cannot be named is "An app" in the rows of NTF-016. `open-decisions.md` has no entry for that word either.
6. The looks of `notch-cards.md` cannot carry all colours of this area. This document needs, † in *Inputs and outputs*, one
   colour set for `PeekLook.icon_colour`, `PeekLook.value_colour` and a new `CardLook.icon_colour`: `Ink`, `Dim`, `Accent`
   (the design's accent), `Orange` `#FF9F0A`, `Green` `#30D158`, `Red` `#FF453A`.

## Purpose

Holm tells the user what happens on the computer without opening a window: new messages and unread counts of six messengers,
downloads, who records with the microphone or camera, Caps Lock, lost internet, VPN, USB drives, a nearly full disk and the
battery. The Holm window's "Wi-Fi" page shows the details of the connection and runs a speed test on request. Holm only
observes:
it never marks, removes or changes anything in the system or in another app, except muting the microphone and ejecting a drive
when the user clicks for it.

## Features

| ID | Where explained |
| --- | --- |
| NTF-001 | *Steps*, N2 (messenger table and matching) |
| NTF-002 | *Steps*, N3 |
| NTF-003 | *Steps*, N5 (count view); place beside music settled as "number first" |
| NTF-004 | *Steps*, N5 (rows, open, dismiss, clear all) |
| NTF-005 | *Steps*, N4 |
| NTF-006 | *Steps*, N4 and the badge state table |
| NTF-007 | *Steps*, N3 (first look) and N6 (read marks) |
| NTF-008 | *Steps*, N7 |
| NTF-009 | *Steps*, N3, branch "other app" |
| NTF-012 | *Steps*, D1 to D3 |
| NTF-013 | *Steps*, D4 |
| NTF-014 | *Steps*, P1 |
| NTF-015 | *Steps*, P2 |
| NTF-016 | *Steps*, P3 |
| NTF-017 | *Steps*, S1 |
| NTF-018 | *Steps*, S2 and its state table |
| NTF-019 | *Steps*, S3 |
| NTF-020 | *Steps*, S4 |
| NTF-021 | *Steps*, S5 |
| NTF-022 | *Steps*, S6 |
| NTF-023 | `media.md` B4 and B5 (*Steps*, S7) |
| NTF-024 | `media.md` B4 and B6 (*Steps*, S7) |
| NTF-025 | *Steps*, W1 |
| NTF-026 | *Steps*, W2 and its state table |
| NTF-027 | not built: dead in 2.10.1 (rule R4, `open-decisions.md`); nothing is designed for it |
| HUB-022 | *Steps*, W1 and W2 (the page is the "Wi-Fi" page of the Holm window; the hub frame is in `hub.md`) |

## State

All state lives in the core (`holm-core`, area `Notify`). The messenger table, the VPN words and the download names and sizes
are
pure functions of `holm-tools` (modules `messengers`, `vpn`, `downloads`); the USB and disk size texts and the address choice
are
private functions of the core area. The platform backends only report.

| What | Type | On disk | Lost at the end |
| --- | --- | --- | --- |
| Settings of this area: `TeamsMessages` (*Messages*), `MutedApps`, `AllNotifications`, `TeamsPopups`, `SpotifyPopups`, `ClosedNotchMessages`, `Downloads`, `Privacy`, `CapsLock`, `Connectivity`, `Vpn`, `UsbDrives`, `DiskWarning` | members of `settings.json` | yes, `formats-files.md`; owned by `storage.md` | no |
| Read marks | list of `ReadMark { id: u32, app: MessengerKey, utc_ticks: i64 }`, newest 256 | `ReadToasts` in `settings.json` | no |
| Disk warned | bool | `DiskWarned` in `settings.json` | no |
| Unread messages | per `MessengerKey`: list of `Unread { id, app_id, sender, text, ticks, site: Option<web address> }` | no | yes |
| Last badges | app id → `(Option<u32>, at)` as last reported, also for badges that are ignored (N4) | no | yes |
| Badge state | per `MessengerKey`: `Badge { app_id, last: Option<u32>, seen: u32, extra: u32, at: Option<Wall> }` (N4) | no | yes |
| Last message time | per `MessengerKey`: `Mono` of the last message added to the unread list (for note 1 of N4) | no | yes |
| Newest activity | per `MessengerKey`: `Wall` of the newest text added (arrival) or badge rise (first number included, the badge's `at`, on Linux the arrival); orders logos and rows | no | yes |
| Notification reading | `watch_since` (when the watch was turned on), a read in flight, "read again", "asked by the user", "asked for the start", "*All notifications* came on by sync" | no | yes |
| Waits for a click (ACC-025) | `AllNotifications` came on by sync and access is missing (Windows) | `Answers` † in `holm3.json`, not synced | no |
| Toast waiting for its logo | one `OpId` and the pop-out it belongs to | no | yes |
| Cards | `u64` card ids: the disk warning always uses 0; downloads and drives draw from one counter that starts at 1, a drive keeps its id while it is plugged in, so a repeated request replaces its card; card id → `{ final path, dangerous }` of a finished download; drive id → card id | no | yes |
| Notifications seen in this run | set of `(id, app_id, ticks, hash of the lines)` | no | yes |
| Running downloads | map path → `Download { shown_name, size: Option, speed, began: Wall, first_seen: Mono }` | no | yes |
| Download leftovers | set of temporary file paths present at the start | no | yes |
| Recording apps | per sensor: list of `Recorder { name, key, since }`; new apps not yet announced; `CallApp`; Handy busy | no | yes |
| Online state | `Start`, `Online`, `GoneUnsaid { since }`, `GoneTold { since }`, `Silent`, `Quiet { offline }` (S2), and the last verdict | no | yes |
| VPN | the last `Adapters` list, `Option<VpnName>`, "the next value is the first" | no | yes |
| USB drives | list of `Drive { id, label, free, total }`; per drive id an eject record `{ card id, shown name, done: bool, gone: bool }` (S5) | no | yes |
| Network page | open or not, last `LinkInfo`, "Copied" row, speed test state and last complete result | no | yes |

Battery and Bluetooth state belong to `media.md` (S7). Nothing of a message (sender, text) is ever written to disk or log; read
marks hold only id, app and time (NTF-007).

## Inputs and outputs

All messages are variants of `Event::Notify`, `Effect::Notify`, `Intent::Notify` and `ViewUpdate::Notify` of
`events-and-effects.md`. The program converts each backend report into the event below. `†`: see conflict 1.

**Events in**

| Event | From | Carries |
| --- | --- | --- |
| `Notifications(op, Result<Vec<SystemToast>, AccessRefused, NoListener or Failed>)` (Windows) | `platform-windows.md` | the whole list, answer to `RefreshNotifications`. `SystemToast { id: u32, app_id, app_name, lines, ticks†: i64 }`; `ticks` is the creation time in .NET UTC ticks (100 ns), the unit of `ReadToasts` |
| `NotificationsChanged` (Windows) | `platform-windows.md` | read again; † sent after every change of the database, also when the badges cannot be read |
| `Notification(SystemToast)` (Linux) † | `platform-linux.md` N | one `Notify` call. `id` is its `replaces_id` (0 means none), `ticks` the arrival time in the same .NET UTC ticks |
| `NotifyAccess(Capability)` † (Linux) | `platform-linux.md` N | whether notification texts can be read; † sent at every start of the topic `Notifications` and at each change. Windows never sends it and says it with the capability `NotificationTexts` |
| `NotificationAccess(op, granted)` † | platform | answer to `AskNotificationAccess`; † Linux answers `granted: true` at once, so the core never asks which system it runs on |
| `Badges(Vec<(app_id, Option<u32>, at: Wall)>)` (Windows) | `platform-windows.md` | the whole set, one entry per app. † `None` is a badge that is only a symbol; an app without any badge is not in the set; nothing is sent while the database cannot be read. † Sent once at every start of the topic (also if empty) and after each change |
| `Badge(app_id, count: u32)` (Linux) † | `platform-linux.md` N.4 | one app; `count-visible` false arrives as 0 |
| `Logo(op, Option<picture>)` | platform | answer to `AppLogo`, on both systems † |
| `Capability(name, ..)` for `NotificationTexts`, `Notifications`, `BadgeCounts`, `DiskEject`, `MicMute` | `System` | as the platform documents say |
| `FolderListing(Vec<path>)` †, `FileAppeared(path)` †, `FileRenamed(from, to)` †, `FileDeleted(path)` † | platform folder watch | the files directly in the Downloads folder: the list when the watch starts, then each change. † If the folder is missing at the start, the list is empty and sent at once; when the folder appears, each file in it comes as `FileAppeared` |
| `FileFacts(op, Vec<Option<{ size, modified: Wall, head: Option<first 256 bytes>, link: bool, folder: bool }>>)` † | job | answer to `ReadFileFacts`; `head` serves SET-024 and is absent if the content could not be read (`storage.md` S11 rule 5), empty for a folder or a link; `link` † says the path is a link (links are not followed) |
| `Recording(Vec<{ name, key, since }>)` (microphone), `Camera(Vec<{ name, key, since }>)` † | `Privacy` (both systems) | the full list of one sensor, once when the topic starts (also if empty) and at each change. `key` is the program or package name, `name` the shown name (empty if the app cannot be named). † Holm's own process is left out |
| `MicMuted(Option<bool>)` | `AudioControl` | `None`: it cannot be muted or there is no microphone |
| `MicMuteDone { op, result }` | `AudioControl` | answer to `MuteMic` |
| `CapsLock(bool)` † (area `Notify` on both systems) | `Keyboard` | one per press, already debounced |
| `Online(Online, Offline or Unknown)` † | `Connectivity` | the system's verdict (`Unknown` is ignored: it changes neither the state nor the last verdict), † at every start of the topic and at each change |
| `Adapters(Vec<Adapter>)` † | `Connectivity` | the adapters that are up, † at every start of the topic and at each change. `Adapter { name, description, windows_vpn: bool, tunnel: bool, addresses, default_route: bool }`; `windows_vpn` is a connection made in Windows' own VPN settings, `name` then the user's name for it |
| `Link(op, Option<LinkInfo>)` | `Connectivity` | answer to `ReadLink`, within 3 s with what is known; `None` is no network. † `LinkInfo { wifi: bool, name: Known, Hidden or none, bars, link_bps, addresses with a temporary flag, gateways, dns, dhcp: Option<bool>, dns_suffix, mac, adapter }`, all of one adapter |
| `DriveArrived(Drive)`, `DriveGone(id)`, `Ejected(op, Ok or Err(reason))` | `Drives` | `Drive { id (the drive's root `E:\` on Windows, the mount folder on Linux), label (without a drive letter), free, total, at_start†: bool }` |
| `SystemDisk(op, Option<{ free, total }>)` † | job | the system drive: `%SystemDrive%` on Windows, `/` on Linux |
| `Opened(op)`, `OpenFailed(op)` | `Shell` | answer to `Open`, `Activate`, `ShowInFolder` |
| `ClipboardWritten(op, Ok(seq) or Busy)` | platform | answer to `WriteClipboard` (names of `tools.md`) |
| `SpeedProgress(op, { phase, ping, down, up, ip, colo })`, `SpeedDone(op, Result<{ ping, down, up, ip: Option, colo: Option }, ()>)` | job, `Net` | progress at each new phase and about four times a second during download and upload |
| `Loaded(Holm3)`, `LoadFailed(Holm3, reason)` | `Disk` (`storage.md`) | the stored wait for a click (N7) is known, or cannot be read |
| `Loaded(Settings)` | `Disk` (`storage.md`) | only after `Started.settings` had failed: a later read worked (N7) |
| `Suspending` | platform (`System`) | the computer goes to sleep (S2) |
| `Timer(..)`, `Started`, `Resumed { slept }`, `WorkerDied`, `Ending` | `System` | as in `events-and-effects.md` |

**Facts in:** `SettingsChanged(names, origin: User or Synced)` (`hub.md`, `Data`, this area); `NotchOpened` †
(`notch-cards.md`, add this
area to its hearers); `CardShown(kind, id, sound)`, `CardRefused(kind, id, verdict)`, `CardAnswered`, `CardTimedOut`,
`CardDismissed`, `PopoutShown(kind, sound)`, `PopoutRefused(kind, verdict)` (`notch-cards.md`); `FrontWindow { program,
on_notch_display }` (`overlay-window.md`: on change, on Windows also at its 1.5 s check); `HubPageShown(Network)`,
`HubPageLeft(Network)` (`hub.md`, also when the Holm window closes); `MicIsHandy(bool)` (`tools-outside.md`);
`CallApp(Option<program>)` † (`streams-and-calls.md`); `SourceChanged(update_available)` and `UpdateInstalling(bool)` †
(`update.md`, add this area to the second's hearers).

**Intents:** `OpenRow(app)`, `DismissRow(app)`, `ClearAll`, `OpenDrive(id)`, `EjectDrive(id)`, `ToggleMic`,
`CopyNetValue(row)`, `SpeedStart`, `SpeedStop`, and from the right-click menu `ToggleMessages`, `ToggleMuted(MessengerKey)`
and `OpenAccessSettings`. The switches of the pages "Pop-outs" and "Calls and privacy" are drafts of `hub.md`; this area only
hears their `SettingsChanged`. A menu switch calls `Setting::Set(TeamsMessages or MutedApps, value)` and raises
`SettingsChanged(name, User)` itself.

**Effects out** (all to target `Platform` unless said): `Want(topic, bool)` for `Notifications`, `Privacy`, `CapsLock`,
`Connectivity`, `Drives` (this area is their only wanter for `Connectivity`; it never wants `Front`, which `overlay-window.md`
keeps on); `RefreshNotifications(op)` (sent only on Windows: the core's `System` value, `events-and-effects.md`),
`AskNotificationAccess(op)`, `AppLogo(op, app_id)`; `WatchFolder†(Downloads, on)`,
`ReadFileFacts†(op, paths)`; `Open(op, target)`, `Activate(op, app_id)`, `ShowInFolder(op, path)`, `OpenStorage†(op)`;
`MuteMic(op, bool)`; `Eject(op, drive)`; `ReadSystemDisk†(op)`; `ReadLink(op)`; `WriteClipboard(op, Text(text), None)`;
`Net(SpeedTest(op))`; `Cancel(op)`; `Disk::Save(Holm3, ..)` (`Answers`); `Log::Diag`. Settings members (`ReadToasts`,
`DiskWarned`,
`TeamsMessages`, `MutedApps`) are written with `Setting::Set`, which is a function of the core (`storage.md`) and adds the
save itself.

**Facts out:** `Popout(Request { kind, look, length, sender })` for lines, `Card(Request { kind, id, line, .. })` and
`CardDone(kind, id)` to `notch-cards.md`, which decides whether and where they show; `SourceChanged` for `download`, `unread`
(the number of unread messages without the update, the number of messengers with unread, † their senders, newest first, for
the menu of its 15.4), `mic_in_use`,
`camera_in_use`; `SettingsChanged` (menu switches); `CloseNotch { stay_closed: false }` † (`OpenRow`, `OpenDrive` from the open
notch's row); `MessagesMenu { shown: bool, muted: Vec<MessengerKey>, hint: Option<{ text, clickable }> }` † to
`notch-cards.md`, at `Started` and at each change; `MicUse(list)` † (the microphone list only) to `streams-and-calls.md`;
`NeedsClick(AllNotifications, bool)` † to `hub.md` (N7).

**Views** (`ViewUpdate::Notify(NotifyView)`; every text is finished, an absent part is `None` or an empty list):

| Part | Members |
| --- | --- |
| `counts` | `NotifyCounts { total: Option<text>, logos: Vec<MessengerKey or Update { installing: bool }> }` (N5, what the closed notch shows) |
| `rows` | `Vec<MessageRow { app: MessengerKey, title, text, count, tooltip }>`; "Clear all" shows while it is not empty |
| `download` | `Option<{ name, info }>`, closed view and open row (D3) |
| `privacy` | `Vec<PrivacyRow { sensor, names, detail, mute: Option<{ label, muted: bool, tooltip }> }>` |
| `drives` | `Vec<DriveRow { id, name, info, can_eject: bool }>` |
| `vpn` | `Option<{ tooltip }>`; present means the locks show |
| `network` | `Option<{ rows: Vec<{ row: NetRow, label, value, copyable, copied }>, empty_text: Option<text>, speed: { big, big_label, ping, down, up, line, button: Start, Stop or Again } }>`, present while the page is open |

## Steps

### N1. Kinds of pop-out

This area never checks quiet hours, mute or fullscreen. The silence table of `notch-cards.md` 15 is the only rule (NTF-028).

| Request | Kind | Sent by | Look and time |
| --- | --- | --- | --- |
| `Popout`, message look | `Message`, with `sender { app, title }` | N3, N4 | logo, title, text, 5 s |
| `Popout`, message look | `OtherApp`, with `sender { title }` | N3 | logo, title, text, 5 s |
| `Popout`, peek | `Status` | P2, S1, S2, S3 | as each step says |
| `Popout`, peek | `ToolLine` | N5 ("Can't open <app>"): it answers the user's click | 3 s |
| `Card` | `DownloadDone` | D4 | 6 s; `line` "Downloaded <name>" |
| `Card` | `Usb` | S4, S5 | as S4 and S5 say |
| `Card` | `DiskWarning` | S6 | 20 s |

The download that is running is not a pop-out. It is the source `download` of `notch-cards.md` (its rank R9, which gives the 4 s
over music).

### N2. Messenger matching (NTF-001)

`holm-tools::messengers::match_app(app_id, app_name, lines, site_anywhere) -> Option<(MessengerKey, site, lines)>`. The table
(order, id parts, program names, web addresses, link scheme) is that of NTF-001. Colours: WhatsApp `#25D366`, Discord
`#5865F2`, Outlook `#0F6CBD`, Telegram `#2AABEE`, Signal `#3A76F0`, Slack `#E01E5A`. In this order:

1. If the id is not empty and is unsafe (over 256 characters, leading `-`, `..`, a control character, or one of
   `/ \ = " ' ; | & $` and the backtick), return none.
2. If the id is not empty, walk the table and take the first messenger one of whose id parts the id contains, ignoring case.
   If the id is empty, take the first whose name the display name contains.
3. Else, if there are at least two lines: look for a web address of the table, contained in the line, in a line of at most 60
   characters. The line looked at is the last one. With `site_anywhere` (Linux) it is the first line after the title that holds
   an address. The matched address is kept as `site`, and the line is removed from what is shown.
4. Teams (an id that contains `MSTeams`, `MicrosoftTeams` or `squirrel.Teams`, or is exactly `Teams` or `Microsoft Teams`,
   any case; the display name is tested the same way only if the id is empty) and `teams.microsoft.com` never match a messenger.

`match_front(program)` compares the program name without `.exe`, ignoring case, with the program names; then by id parts. A
name of exactly 15 characters also matches if it is the start of a listed name (Linux).

Linux markup: before matching, each line loses every `<…>` of 1 to 200 characters, then HTML character references are decoded.
The pure function `plain(text)` does this.

### N3. A notification arrives (NTF-002, NTF-007, NTF-009)

**Reading (Windows).** `RefreshNotifications` is sent when the watch is turned on, on `NotificationsChanged`, and at each
`NotchOpened` while *Messages* is on (WIN-037). Only one read is in flight; a request that comes meanwhile sets "read again".
The answer is handled
toast by toast, oldest first. `Failed` (any other error): nothing changes, the read is over, and a waiting "read again" or the
next cause reads again. A toast that is no longer in the list changes nothing (NTF-004). `AccessRefused` or `NoListener`:
empty every unread list (not the badge state, not the read marks) and set the hint of N7. `NotificationTexts`
`Limited("no access")` (only Windows says this text) does the same: all notification texts go, counts stay. So withdrawn texts
are gone at the next opening. On Linux each `Notification` is one toast, and a `NotifyAccess` that is not `Available` keeps the
texts already received: nothing was withdrawn, and they could not be read again.

**Reading anew.** When *Messages* goes on or off, a messenger is muted or unmuted, or access is lost, the seen set is emptied,
`watch_since` is set to now and, while the topic is wanted, the list is read again (lost access: at the next successful read).
So toasts that are still in the system count again and do not pop out; read marks keep the read ones away.

For each toast:

1. If neither *Messages* nor `AllNotifications` is on, drop it.
2. Windows: if `(id, app_id, ticks, lines)` was seen in this run, drop it, else remember it. The same id with other content is
   new (NTF-002). `old` is true if it was created before `watch_since`: it was there when Holm began to read.
3. Clean the text: runs of blanks and line breaks become one blank; empty lines go.
4. `key = match_app(..)` (N2). The first remaining line is the title, the second the text. Without lines the title is the toast's `app_name` and there is no second line.
5. **Messenger** (`key` is some): if *Messages* is off or `key` is in `MutedApps`, drop it. If a read mark has the same id,
   `key`
   and ticks, drop it (NTF-007). If the messenger is in front (N4), add a read mark and drop it. Else add it to the unread list
   of `key` (replacing: on Windows an entry with the same id is replaced, not added; on Linux, where the id is `replaces_id`,
   an entry
   of the same app id with the same id is replaced if the id is not 0, and one of the same app id with the same lines is
   replaced
   whatever the id; else the toast is added. So a replacement of a toast that came with id 0 and other lines counts anew, as in
   2.10.1), note the message time and newest activity of `key`, disarm `Notify(BadgeWait(key))` and, unless `old`, send
   `Popout { Message }`.
   The Linux backend sends one `Notification` per `Notify` call and keeps no list; on Linux the unread lists together hold at
   most 60 texts,
   the oldest goes first (LNX-023). Only messenger texts fill the 60, so no text is dropped for another app's toast.
6. **Other app** (`key` is none): if `AllNotifications` is off, or `old`, drop it. If it is Teams and `TeamsPopups` is off,
   or its app id (its `app_name` only if the id is empty) contains `Spotify` in any case and `SpotifyPopups` is off, drop it. If it replaces one, drop it: on
   Windows an
   earlier toast of the same app and id was seen in this run; on Linux its id is not 0. Join the lines after the title with "
   · ", cut that at 200 characters
   plus "…", and send `Popout { OtherApp }` with the app's logo (28 px; without one the chat sign U+E8BD on `#5B5FC7`). It never
   counts and leaves no row.
7. **Several at once** (NTF-002): on Windows only the newest toast of one answer that would pop out sends its `Popout`; all are
   counted. On Linux they come one by one and `notch-cards.md` keeps only the newest in its one slot.

**Logos.** The six messenger marks are drawn from outlines (`look.md` S12 step 5), white on the brand colour with corners of
0.28 × size; they are never
asked from the system. The `logo` of a `MessageLook` † is one of `Mark(MessengerKey)`, `Picture(decoded pixels)` or `ChatSign`
(U+E8BD on `#5B5FC7`); the UI draws all three. For another app, `AppLogo(op, app_id)` is sent first and the `Popout` goes out
with the `Logo` answer,
with `ChatSign` if the answer is none or the worker dies. A later toast of another app that pops out cancels the waiting
operation and replaces it.

### N4. Badges and the look at the app (NTF-005, NTF-006)

A badge's app id is matched to a messenger by N2; of several badges for one messenger the newest `at` counts. Badges of other
apps, of a muted messenger, and all badges while *Messages* is off are ignored. Per messenger:
`by_badge = (last - seen) + extra` (0 while `last` is none), and `unread = max(number of texts, by_badge)`. If `by_badge` is
higher than the number of texts, there is one extra entry without text whose line names all of it: "1 unread message" or
"{0} unread messages". `n` below is the new number. A Windows entry with the same number and the same `at` as stored is no
event. A Linux number has no `at`.

The first number is the first one seen while the messenger has no badge state. An app without a badge is not in the Windows set
and gets no state from it, so its first badge counts without a pop-out, also long after the start (as 2.10.1). The core keeps
the last badge of every app, also an ignored one. When *Messages* is switched on or a messenger is unmuted, the kept badge is
applied as a first number; no new report is needed. A state that exists takes a missing app as `n = 0`.

| State \ Event | `n` higher than `last` | `n` equal to `last`, newer `at` (Windows) | `n` lower, `n > 0` | `n = 0`, or the app left the Windows set | symbol (`None`) | a text arrives for this messenger | `Timer(BadgeWait)` | look at the app |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| No badge yet | `last = n`, `seen = 0`; counts, no pop-out (first number) | cannot happen | cannot happen | if `n = 0` arrived: `last = 0`, mark read (N6) | stays | N3 | nothing | mark read (N6) |
| Known | `last = n`; arm `BadgeWait` (note 1) | `extra += 1`; arm `BadgeWait` (note 1) | `last = n`; `seen = min(seen, n)`; `extra = 0`; texts stay; no pop-out; disarm `BadgeWait` | mark read (N6); `last = 0`, `seen = 0`; disarm `BadgeWait` | nothing | N3; disarm `BadgeWait` | if `by_badge > 0`: `Popout { Message }`, title the app's name, "1 unread message" or "{0} unread messages" with `by_badge` | mark read (N6); disarm `BadgeWait` |

Note 1: `BadgeWait` (1.5 s) is not armed if a text of this messenger arrived in the last 3 s. Windows sees a badge up to 3 s
late, so the notification is often there first. A badge that rises while the wait runs does not restart it. A badge that
arrives while the app is in front is applied first and then looked at.

`Capability(BadgeCounts)` that is not `Available`: forget every badge state and kept badge (no numbers); texts and read marks
stay. Linux sends
no `at`, so an equal number changes nothing there.

**The look.** A messenger is in front when the last `FrontWindow` fact has `on_notch_display` true and `match_front` of its
program names it (NTF-005). The core looks at every `FrontWindow` (on Windows the front-window check of OVL-011 runs every
1.5 s) and at every arriving toast and badge, so it
needs no timer of its own. A browser tab never counts as the app.

### N5. Count and rows (NTF-003, NTF-004)

The view model `NotifyCounts { total, logos }` holds the sum of `unread`, plus 1 while an update is offered, and the messengers
by newest activity first (a messenger with only a badge takes part with the time of its last rise); the update's logo goes
last, and first with a progress ring while it installs. It is drawn so: in the
closed badge the red number pill, then the logos (20 px, 3 px apart); beside music the number first, then the logos (18 px),
before the timer and the equalizer (decision of NTF-003). The instrument layout shows only the number. Above 99 the text is
`99+`, also per row. With `ClosedNotchMessages` off, the closed notch gets no count; if an update waits (UPD-005) it shows
`1` and the
update logo only. The rows stay. `notch-cards.md` decides the closed view.

Rows in the open notch: "Clear all" (icon U+E894, tooltip "Clear message notifications"), then one per messenger with unread,
newest first: logo 28 px, the newest title (without one
the app's name), the newest text (or the line of the extra entry), the number on a pill in the brand colour, tooltip "Open
<app>". While the pointer is on a row a close cross takes the number's place (tooltip "Dismiss notification").

- `OpenRow(app)`: mark the app read (N6), send `CloseNotch`, then try in order: `https://<site>` if the newest text has one;
  `Activate` with the app id of the newest text, else of the badge (the desktop entry on Linux); the link scheme of NTF-001.
  Each try is one effect; `OpenFailed` tries the next. If none is left: peek "Can't open <app>" (U+E783).
- `DismissRow(app)`: mark the app read; the notch stays open; nothing is opened.
- `ClearAll`: mark every messenger read; the update row stays.

### N6. Marking read and read marks (NTF-007)

Marking an app read empties its unread list, sets `seen = last` (0 if none) and `extra = 0`. The badge state itself stays, so
that later numbers count from here. On Windows one `ReadMark` per removed text goes to `ReadToasts`; the list keeps the newest
256 by time; then `Setting::Set(ReadToasts, ..)`. Read marks are not synced (ACC-012). On Linux no read mark is written,
because nothing comes back after a restart.

### N7. Switches and access (NTF-008, NTF-009)

1. The topic `Notifications` is wanted while *Messages* or `AllNotifications` is on. Badges are used while *Messages* is on.
2. *Messages* switched off: empty every unread list and badge state at once, also while `AllNotifications` stays on. A
   messenger added to `MutedApps` loses its texts and badge state the same way.
3. `AskNotificationAccess` is sent in two cases only. (a) `SettingsChanged` with `origin: User` switched *Messages* or
   `AllNotifications` on. (b) One of them was on at `Started`: once, when `Loaded(Holm3)` or `LoadFailed(Holm3, ..)` arrives,
   and not if only `AllNotifications` is on and it waits for a click (point 7) or `holm3.json`
   cannot be read. If `Started.settings` failed, the area runs on the default values (`storage.md`) and asks nothing. The first
   `Loaded(Settings)` then counts as the start: topics and folder watch follow its values, and rule (b) is applied to them
   (at once if `holm3.json` was already answered). A synced change never sends it, also when it is what first wants the
   topic; reading then answers
   `AccessRefused` where access is missing, and the menu hint of point 5 is the way in. `NotificationAccess(granted: true)`
   reads
   at once. `granted: false` after case (a): `Open("ms-settings:privacy-notifications")`. While access is missing and *Messages*
   is on, each `NotchOpened` reads again (N3), without a question to the user. (Linux answers `granted: true`.)
4. A change with `origin: Synced` takes effect at once and never asks or opens a page.
5. Hints in the menu: refused on Windows "Allow notification access…" (opens the page); not offered on Windows "Windows doesn't
   share notification text here – app badge counts only"; Linux bus refused "Session D-Bus monitoring is unavailable – app badge
   counts only". The last two cannot be clicked. No hint while *Messages* is off. "Refused" is `NotificationTexts`
   `Limited("no access")`, "not offered" is `Missing`, the Linux case is a `NotifyAccess` that is not `Available`. Once a
   `NotifyAccess` has arrived in this run, only it decides the hint. The hint and
   the check marks reach the menu as the fact `MessagesMenu`; `OpenAccessSettings` sends `Open` of the page.
6. Linux: the backend reconnects a broken bus connection by itself (`platform-linux.md`); new messages then show again.
7. ACC-025 (Windows in effect): when `AllNotifications` comes on with `origin: Synced`, remember that in memory until a read
   succeeds. While remembered, if a read answers `AccessRefused`, or `NotificationTexts` is or becomes `Limited("no access")`,
   store that it waits for a click (`Answers["all-notifications"]` † with `Yes: false`, so it lasts over a restart) and send
   `NeedsClick(AllNotifications, true)`. At `Loaded(Holm3)` with `AllNotifications` on and a stored `Yes: false`, send
   `NeedsClick(AllNotifications, true)` again. The click (*Allow here*, or switching it on) is
   `SettingsChanged(AllNotifications, User)`: it does the steps of point 3, ends the waiting (`Yes: true`) and sends
   `NeedsClick(AllNotifications, false)`. A successful read or the switch going off ends it too.

Quiet hours and *Mute pop-outs* (NTF-010, NTF-011) belong to `notch-cards.md`, with their menu notes and time parsing. This
area only gives `sender { app, title }` with each request and the unread senders.

### D1 to D4. Downloads (NTF-012, NTF-013)

1. **D1 Start.** With `Downloads` on, send `WatchFolder(Downloads, true)`. The backend finds the folder (Windows: the one set in
   Windows, else `Downloads` in the user's folder; Linux: `user-dirs.dirs`, else `~/Downloads`), waits for it if it is missing
   (NTF-012 fix), and sends `FolderListing` (empty if the folder is missing, so files that come with the folder are new and no
   leftovers). Every temporary file in a listing that is not already a running download is a leftover. A path leaves the
   leftovers
   when it is deleted or renamed, or another file is renamed onto it, so a later download with that name is seen. A running
   download
   that a new listing (after a worker restart) no longer holds is handled as `FileDeleted`.
2. **D2 Recognise.** A file directly in the folder whose name ends in `.crdownload`, `.part`, `.partial`, `.opdownload` or
   `.download` (any case) and is not a leftover is a download. It starts on `FileAppeared` of such a name, or on
   `FileRenamed(from, to)` where `from` is no running download and `to` is such a name. A `FolderListing` never starts one.
   The shown name is the name without that ending; a name without a
   dot whose last word is only digits shows "Downloading…". Each new one sets `SourceChanged(download { started })`.
3. **D3 Tick.** A new download sends `ReadFileFacts` at once; then, while a download runs, `Notify(DownloadTick)` every 500 ms
   does (none while one is unanswered). The first answer for a download only stores its size (until then the info has no size
   and
   no speed); from the second on, `new` is the growth in bytes (never below 0) divided by the `Mono` time since the last
   answer (bytes per second); speed = `new` on the first sample
   that has grown, later 0.6 × old + 0.4 × new, shown from 1024 B/s; a size that did not change with a speed under 1024 B/s
   sets it to 0. One download: "<name> · 12.4 MB · 3 MB/s";
   several: "{0} downloads" with the sums. The view's `name` is the shown name or "{0} downloads"; `info` is size and speed
   joined with " · " (the speed left out below 1024 B/s), empty before any size is known. The same text is in the closed view
   and in the open notch row (U+E896, blue; name
   semibold 12, size dim 12). Sizes, base 1024, rounded: "B" without decimals, "KB" and "MB" with up to one, "GB" with up to
   two; decimal sign of the system's language. When the last download ends, the source `download` is cleared.
4. **D4 End.**
   - `FileRenamed(from, to)` of a download: if `to` is again a temporary name, it is the same download with a new shown name
     (a browser naming its placeholder). Else it is finished, and `to` is the final file.
   - `FileDeleted` of a download: arm `Notify(DownloadFinish(path))` 1 s; then `ReadFileFacts` for the name without the ending.
     Finished if that file exists, is not empty and was changed no earlier than `began - 2 s`; else cancelled, and the row goes
     without a message.
   - Finished: `ReadFileFacts` gives size and `head` of the final file (if the facts are already there, use them). Send `Card
     { DownloadDone }`: title "Downloaded" (check U+E73E, icon `Green`), "<name> · <size>" (`<name>` is the final file's
     name), `line` "Downloaded <name>" (peek with U+E896 and no value, 3 s), buttons Open (id 1) and Show (id 2), or Show (id
     2) and OK (id 3)
     if SET-024 (`storage.md` S11, with `link` for its rule 4) calls the file dangerous, 6 s. `CardAnswered`: Open sends
     `Open(path)`,
     Show `ShowInFolder(path)`, both with the path kept under the card id. If `Open` or `ShowInFolder` fails, nothing shows.
     With `DiskWarning` on, arm `Notify(DiskCheck)` 10 s.
5. `Downloads` switched off: `WatchFolder(Downloads, false)`, forget all downloads, disarm the timers, clear the source.

### P1 to P3. Microphone and camera (NTF-014 to NTF-016)

The topic `Privacy` is wanted while `Privacy`, `Calls` or `PauseForCalls` is on. Each `Recording` and `Camera` replaces that
sensor's list; a `Recording` is
also passed on as `MicUse`. A recorder without a `since` from the backend counts from when the core first saw it.

1. **P1 Dots.** `mic_in_use` and `camera_in_use` are true while `Privacy` is on and the list is not empty: orange `#FF9F0A`
   microphone, green `#30D158` camera. `notch-cards.md` draws and places them.
2. **P2 Line.** A `key` that is in the new list and was not in the old one is noted, and `Notify(SensorLine)` is armed 300 ms
   (if not armed). The first report of each sensor after the topic was turned on notes nothing. When the timer fires, drop from
   the noted ones: those no longer recording; the microphone of the program named by `CallApp`; `handy` (any case) while
   `MicIsHandy` is true. Recorders without a name share the empty `key`, so they are one app here. With `Privacy` on, one
   line for what is left, camera before microphone and of one sensor the first
   in its list: `Popout { Status }` "{app} is
   using the camera" (U+E714) or "… the microphone" (U+E720). An empty `name` gives "An app is using the …" (decision of
   NTF-015). The backend gives the user-facing name and never reports Holm; on Linux the backend also brings `key` and `name` to
   one spelling † (`google-chrome` is `chrome`, shown "Chrome"), so the core shows and compares them as they come.
3. **P3 Rows.** One row per sensor with `Privacy` on: names (each once, joined with ", "; an empty name is "An app"), "·
   microphone · for 12 min" or
   "· camera · …" ("just now" under one minute, "for {0} h {1} min" from 60), the longest time of the apps. While a row exists,
   `Notify(SensorAge)` is armed for the next full minute of that time, and each firing rebuilds the view. The app whose `key` is
   `CallApp` is left out of the microphone row. The button says "Mute" (tooltip "Mute the microphone for every app") or, while
   muted, "Unmute" in red (tooltip "The microphone is muted for every app"). `ToggleMic` sends `MuteMic(op, !muted)`; the
   label follows the next `MicMuted`. With `MicMuted(None)` or the capability `MicMute` `Missing` there is no button.

### S1 to S7. Status notices

1. **S1 Caps Lock (NTF-017).** The topic is wanted while `CapsLock` is on. `CapsLock(true)`: peek without an icon, text "Caps
   Lock on",
   value "ABC" (`Orange`), 2 s; `false`: "Caps Lock off", value "abc" (`Dim`), 1.5 s. None before the first press.
2. **S2 Internet (NTF-018).** The topic `Connectivity` is wanted while `Connectivity` or `Vpn` is on or the "Wi-Fi" page is
   open.
   The last verdict is always kept. `Resumed { slept: false }` (screen unlocked) changes nothing. While `Connectivity` is off
   the state stays `Start`: `Online`, `Resumed` and the timers change nothing, only the verdict is kept. In the table
   `Offline` is `Online(Offline)` and `Online` is `Online(Online)`.
   Two guards against sleep, whatever order the reports of a wake come in: `Suspending`, in every state while `Connectivity` is
   on, gives `Quiet`, disarms `OutageGrace` and arms `WakeQuiet` 45 s; and an `OutageGrace` that fires 10 s or more after the
   `Offline` verdict (`Mono` counts sleep) says nothing and does the same.

   | State \ Event | `Offline` | `Online` | `Timer(OutageGrace)` | `Resumed { slept: true }` | `Timer(WakeQuiet)` |
   `Connectivity` off |
   | --- | --- | --- | --- | --- | --- | --- |
   | `Start` | `Silent` | `Online` | not armed | `Quiet`, arm `WakeQuiet` 45 s | not armed | stays |
   | `Online` | `GoneUnsaid`, arm `OutageGrace` 2 s | stays | not armed | `Quiet`, arm `WakeQuiet` | not armed | `Start` |
   | `GoneUnsaid` | stays | `Online`, disarm | peek "No internet" (U+EB63, icon `Red`) 5 s; `GoneTold` | `Quiet`, disarm
   `OutageGrace`, arm `WakeQuiet` | not armed | `Start`, disarm |
   | `GoneTold` | stays | peek "Back online" (U+E774, icon `Green`) with "after <duration>" 4 s; `Online` | not armed |
   `Quiet`, arm `WakeQuiet`; the outage is never told back | not armed | `Start` |
   | `Silent` | stays | `Online`, no line | not armed | `Quiet`, arm `WakeQuiet` | not armed | `Start` |
   | `Quiet` | note offline | note online | not armed | arm `WakeQuiet` anew | `Silent` if the last verdict is offline, else
   `Online` | `Start`, disarm |

   Switching `Connectivity` on applies the last verdict to `Start`. An outage counts as told when its line was sent, whether
   or not it could show. Duration is the time since the `Offline` verdict, cut: "1 s" at least, "40 s", "3 min", "1 h",
   "1 h 5 min".
3. **S3 VPN (NTF-019).** With `Vpn` on, each `Adapters` arms `Notify(VpnSettle)` 500 ms anew (the backend has already waited
   1 s after the last change, so the sum is 1.5 s) (the list is also kept); on its timer `holm-tools::vpn::name(adapters,
   unix_names)` gives the VPN (`unix_names` is true when the core's `System` value is `Linux`). Per adapter: skip it if the
   never-list of NTF-019 matches name or
   description. If it says `tailscale`, it counts only with an address in `100.64.0.0/10` or `fd7a:115c:a1e0::/48`. Else
   `windows_vpn` gives its `name`; else the first word of NTF-019 that fits; else, on Linux (`unix_names`), the interface name
   decides: `wg…` is WireGuard, `ppp…` is "VPN", and `tun…` and `utun…` are "VPN" with an IPv4 address and no VPN without one
   (their `tunnel` flag does not count); else `tunnel` gives "VPN". Of several VPNs the first in list order is named.
   Tailscale is "Tailscale · exit node" when its adapter has `default_route`, and then wins over any other VPN; without it
   any other VPN wins over it. A change of
   the name sends peek "VPN connected" (lock U+E72E, icon `Green`) with the name as its `value` (if the name is only "VPN",
   the line still shows, without a name), or "VPN disconnected" (lock, icon `Ink`, no value). The first value after `Started`
   or after switching `Vpn` on sets the lock only; if `Connectivity` was already wanted at the
   switch, that value is made at once from the kept list, without the settle wait. While connected the view shows a dim 10 px
   lock in the idle view's right group, after the status item (TLA-027) and before Verity, with an 8 px left margin; the
   privacy dot column stays to its right, and the slim bar draws no lock. It also shows a green lock beside the battery
   chips, tooltip "VPN connected: {name}" (without
   a name "VPN connected"). `Vpn` off: no lock, timer disarmed.
4. **S4 USB (NTF-020).** The topic `Drives` is wanted while `UsbDrives` is on. `DriveArrived` drops any eject record of that
   id and adds a row (no Eject button, here or on the card, while `DiskEject` is `Missing`): name, "29.8 GB · 12 GB free",
   buttons Open and Eject. The shown name is `label` on Linux and "{label} (E:)" on Windows, `E` being the first character of
   `id`; the core builds it and uses it everywhere below. Unless `at_start`, it also sends `Card { Usb, id of the drive }`
   with U+E88E (icon `Accent`), the same texts
   and buttons, 8 s. Card buttons: Open (id 1), Eject (id 2, `stays`, so S5 replaces the card in place). A card refused
   (another card shows) leaves the row. Open (button or row) sends `Open(drive root or mount
   folder)`; from the row it also sends `CloseNotch`; a failed `Open` shows nothing. `DriveGone`: the row goes. Without an
   eject record it also sends `CardDone`; with one, the card stays (S5). Size text, base 1024, rounded, decimal point
   always: under 1 GB in "MB" without decimals, from 100 GB "GB" without decimals, else at most one. A full drive shows only
   its size; an
   unknown size "Removable drive"; an empty label "USB drive". `UsbDrives` off: rows and card go.
5. **S5 Eject (NTF-021).** `EjectDrive` (row or card button), if the drive has no eject record or a `done` one: make the
   record (card id and shown name), send `Eject(op, drive)` and `Card { Usb }` "Ejecting <name>…", `running`, so it stays. `Ejected(Ok)` and
   `DriveGone` come in either order. `Ejected(Ok)`: the same card (U+E88E, icon `Green`) becomes "Safe to remove" with the
   name as second line, no buttons, 5 s; set `done`. `DriveGone` sets `gone`. The record is dropped when both `done` and
   `gone` are set, so "Safe to remove" is never taken away by the drive's going. `Err(reason)`: "Can't eject <name>" (icon
   `Red`) with the reason as second line, no buttons, 8 s; drop the record. This card is sent also when the drive is already gone. Each request carries the same words as its `line`,
   shown if the card slot is busy. The backend checks that the drive is still removable and gives the reason texts of NTF-021.
   If the worker dies the reason is "It didn't let go".
6. **S6 Disk (NTF-022).** With `DiskWarning` on, `Notify(DiskCheck)` fires 10 s after `Started`, after each finished download
   and after `Resumed { slept: true }`, and then every hour. It sends `ReadSystemDisk`. Low if free < 10 % or free < 10 GiB; an
   unknown or zero total is never low. If low and `DiskWarned` is false: `Card { DiskWarning }` (U+EDA2, icon `Orange`) "Your
   drive is almost full", "8.4 GB free · 6 %", buttons "Clean up" (id 1) and OK (id 2), 20 s. `notch-cards.md` keeps it
   waiting while it cannot show. Only on
   `CardShown(DiskWarning)` set `DiskWarned = true` and save. "Clean up" sends `OpenStorage`; if that fails, nothing shows.
   If free ≥ 12 % **and** ≥ 12 GiB, set
   `DiskWarned = false` and send `CardDone(DiskWarning)`. Text: below 10 GB one decimal, rounded; from 10 GB cut to whole GB;
   percentage cut; decimal point always. Switching `DiskWarning` on arms the check 10 s later; switching it off disarms it and
   sends `CardDone(DiskWarning)`; `DiskWarned` stays.
7. **S7 Battery and Bluetooth (NTF-023, NTF-024).** Built once, in the `Media` area: `media.md` B4 (chips), B5 ("Charging",
   "Low battery" at 20, 10 and 5 %, reading on change, every minute and on opening) and B6 (device connected, device at 15 %).
   This area holds no battery state and sends no battery line. In short, so
   that the two features are whole here: each system or device battery with a known level is a chip in the open notch; peeks say
   "Charging NN%" when mains power comes on, "Low battery" when the level passes down to or over 20, 10 or 5 %, and name a
   Bluetooth device and its level when it connects and when it falls to 15 % or less. `media.md` holds the exact texts and
   order.

### W1 and W2. The "Wi-Fi" page (NTF-025, NTF-026, HUB-022)

1. **W1 Details.** On `HubPageShown(Network)`, and at each `Adapters` while the page is open (the backend sends it 1 s after
   the last change), send `ReadLink`. Until the first `Link` answer there are no rows and no empty text. Rows in this order,
   a row without a value left out: Connection ("Wi-Fi" or "Ethernet"), Network, Signal ("4 of 5
   bars"), Link speed ("866 Mbps"; "1 Gbps" for whole thousands), IPv4 address, IPv6 address, Gateway, DNS servers, DHCP ("On"
   or "Off (fixed address)"), DNS suffix, MAC address (`A4-5E-60-12-AB-CD`, left out if all zero), Adapter. One IPv4 and one
   IPv6 address: never loopback or link-local, a temporary one only if there is no other. Several gateways or DNS servers are
   joined with ", ". A hidden Wi-Fi name shows "Name hidden by Windows (location is off)", which cannot be copied. No network:
   "Not connected to a network." Under the rows: "Click a value to copy it."; tooltip "Click to copy". `CopyNetValue(row)` sends
   `WriteClipboard(op, Text(value), None)`; only on `ClipboardWritten(op, Ok)` the row's name says "Copied" for 1.5 s
   (`Notify(Copied)`).
2. **W2 Speed test.** Host and port come from `dialler.md`. State table:

   | State \ Event | `SpeedStart` | `SpeedProgress` | `SpeedDone(ok)` | `SpeedDone(failed)` | `SpeedStop` |
   `HubPageLeft(Network)` | `Ending` |
   | --- | --- | --- | --- | --- | --- | --- | --- |
   | Idle | `Net(SpeedTest)`; Running | dropped (late) | dropped | dropped | nothing | nothing | nothing |
   | Running | ignored | live values shown | result kept in memory; Idle | last complete result back, "The test server
   couldn't be reached. Check the connection and try again."; Idle | `Cancel(op)`; last result back, "Stopped."; Idle |
   `Cancel(op)`; last result back; Idle | `Cancel(op)` |

   The page: a big number with "Mbps", and Ping, Download, Upload; "–" before a value exists. Before the first test: "Tests ping
   and speed in about 15 seconds." and "Cloudflare speed test. Uses up to 600 MB." While running: "Measuring ping…", "Measuring
   download…" or "Measuring upload…", button "Stop". The big number is the download, during the upload the upload. 1 Mbps is
   1,000,000 bits per second. Ping shows
   when measured, Download after its part, Upload at the end. At the end the big number's label is "Download" and the line says
   "Via Cloudflare (ZRH) · public IP <address>" (each part left out if unknown). The button is then "Again", or "Start" while no
   test was ever completed. Mbps: no decimals from 100, one from 10, two below. Ping in ms: one decimal below 10, else none.
   All rounded.

   The worker is a job of `holm-net` (module `speed`, *proposal*). Upload bytes count when written to the connection, download
   bytes when read. The worker: 9 requests `GET /__down?bytes=0`, the first not counted, each with 5 s limit; ping is the
   median of 8; the public address is the `cf-meta-ip` header if it is an IP address; the location is the last part of
   `cf-ray` after `-` if it is 3 or 4 capital letters. Both are taken from any of the 9 answers, the last one that has a
   usable value winning. Then download (`GET /__down?bytes=25000000`) and upload (`POST /__up` with 8,000,000 zero bytes),
   each 7 s or
   300 MB, four connections. A speed, live or final, is the bytes counted since the first 1.5 s ended over the time since
   then, if that time is at least 1 s; else all bytes of the part over the whole part. Bodies are counted and thrown away. A
   ping with an error status fails the test. A download
   answer with an error status is not counted; a connection with any error stops, the others go on. A part fails only if no byte
   was counted.

## When something goes wrong

| Step | What fails | What the user sees | Kept | Tried again |
| --- | --- | --- | --- | --- |
| N3, N7 | access to notifications refused or withdrawn | texts gone at the next opening; menu hint of N7; badge counts go on | badge state, read marks | at each opening of the notch (Windows); by the backend's bus retries (Linux) |
| N4 | Windows database cannot be read or has an unknown form | no numbers; one line in `diag.log` by the backend | texts and read marks | at its next change, at most once a minute (`platform-windows.md` C.18) |
| D4, S4, S6 | `Open`, `ShowInFolder` or `OpenStorage` fails | nothing; one line in `diag.log` | the card or row | on the next click |
| N5 | no way to open the app | "Can't open <app>" | the row is already read | no |
| N6 | `settings.json` cannot be written | what `storage.md` shows | read marks in memory | at the next save |
| D1 | Downloads folder missing | nothing | — | when the folder appears |
| D4 | final file cannot be read | after a delete: counts as cancelled; after a rename: card with Show and OK, no size | — | no |
| P3 | mute fails | the button keeps its state | — | on the next click |
| S4 | drive size unreadable | "Removable drive" | the row | no |
| S5 | eject fails or the tool hangs 20 s (Linux) | "Can't eject <name>" with the reason | the row | on the next click |
| S6 | disk reading fails | nothing | `DiskWarned` | at the next check |
| W1 | system answer not complete after 3 s | the rows it has | last details | on the next change or opening |
| W2 | no data, no ping answer for 5 s | the error text of W2 | last complete result | on the user's click only |
| any | worker dies (`WorkerDied`) | as for a failure of that step | everything in the core | worker restart, `events-and-effects.md` part E; the backend applies the wanted topics and the folder watch again itself (part E), and the area sends nothing for them; a read in flight is forgotten and the next cause reads again |

No text of this area carries an `HM-` error code (`storage.md` S10 covers transfers, streams and calls); a failure that is
logged writes one `diag.log` line.

No message text, sender, file name, drive name or VPN name is written to a log (`docs/architecture.md` 9.3).

## Limits

| Limit | Value | Source |
| --- | --- | --- |
| App id length | 256 characters | NTF-001 |
| Web address line | at most 60 characters, at least two lines | NTF-001 |
| Message line / other app line | 5 s / 5 s | NTF-002, NTF-009 |
| Other app text | 200 characters plus "…" | NTF-009 |
| Count text | `99+` above 99 | NTF-003, NTF-004 |
| Front window check | 1.5 s | NTF-005, OVL-011 |
| Badge wait | 1.5 s; not armed within 3 s after a text | NTF-006 (seen within about 3 s) |
| Linux badge values / apps | 0 to 9999 / 256 | NTF-006 |
| Read marks | 256 newest | NTF-007 |
| Unread texts, Linux | 60 newest, all messengers together | LNX-023 |
| Sensor line collects | 300 ms | one line, camera first (NTF-015) |
| Download tick, smoothing, minimum speed | 500 ms, 60/40, 1024 B/s | NTF-012 |
| Download line over music | 4 s | NTF-012 |
| Copy check after delete | 1 s, changed ≥ began − 2 s | NTF-013 |
| Download card | 6 s | NTF-013 |
| Dot size, gap | 7 px, 4 px | NTF-014 |
| Caps Lock lines | 2 s on, 1.5 s off | NTF-017 |
| Outage grace, wake quiet | 2 s, 45 s | NTF-018 |
| Offline / online lines | 5 s / 4 s | NTF-018 |
| VPN settle | 500 ms after the backend's 1 s | NTF-019 |
| File head read | 256 bytes | SET-024 |
| USB card | 8 s | NTF-020 |
| Eject: Windows tries, Linux tool limit | 3 × 0.5 s, 20 s | NTF-021 |
| Disk low / recovered | < 10 % or < 10 GiB / ≥ 12 % and ≥ 12 GiB | NTF-022 |
| Disk card, checks | 20 s; 10 s after start, download, wake; 1 h | NTF-022 |
| Battery and Bluetooth levels | `media.md` B5, B6 | NTF-023, NTF-024 |
| Network details limit, "Copied" | 3 s, 1.5 s | NTF-025, LNX-021 |
| Speed test | 9 pings, 5 s each; 7 s or 300 MB per part; 1.5 s warm-up; 4 connections; 25 MB down, 8 MB up | NTF-026 |

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Notifications | the listener after consent; the list is read again on each change; old ones count but do not pop out | bus monitor; only those sent while Holm runs; portal notifications not seen; no read marks |
| Badges | the system's notification database (`platform-windows.md` C.18) | launcher counts; equal numbers never come |
| Front program | process name | X11 and XWayland windows only; names cut to 15 characters |
| Open the app | app id | desktop entry |
| Privacy | known-app list, then program description (30 characters), then file name | process name; the user's own programs only; level meters left out |
| VPN | adapter name and description, Windows' own connections by their name | also interface names `wg`, `ppp`, `tun`, `utun` |
| USB | drives Windows calls removable, "Label (E:)" | mounts under `/run/media/<user>` or `/media/<user>`, also if the folder appears later |
| Clean up | `ms-settings:storagesense` | first of baobab, filelight, qdirstat, else the home folder |
| System drive | `%SystemDrive%` | `/` |
| Network page | DHCP row; name may be hidden | no DHCP row; Wi-Fi details need `nmcli` |

A capability that is `Missing` hides its switch's effect and, where the chapter gives one, shows its hint; it never ends Holm.

## Tests

All core tests run on `ScriptedPlatform` (`docs/architecture.md` 6.4) and need no real system.

| Acceptance | Test |
| --- | --- |
| NTF-001 (all three) | `messengers::match_app` table test with the ids, a browser last line, Teams, unsafe ids, Linux markup |
| NTF-002 | scripted notifications: one Slack, three in one answer, one without text, the same list read twice (no second pop-out); a Linux replacement (same lines: count stays; a matching non-zero id: replaced; otherwise added); *Messages* off and on (counted, silent) |
| NTF-003 | view model test: 2 + 1 gives `3` and two logos; music layout number first; 100 gives `99+`; switch off keeps rows |
| NTF-004 | intents `OpenRow`, `DismissRow`, `ClearAll` on scripted rows; no effect towards the system's centre |
| NTF-005 | `FrontWindow` fact for Slack on the notch display clears within one tick |
| NTF-006 | badge state table, one test per cell, with the four acceptance lines; toast before badge gives one pop-out; same set read twice; *Messages* off and on with a kept badge |
| NTF-007 | start with three toasts older than the watch; restart with a read mark; `settings.json` text has no sender or text |
| NTF-008 | muted Discord; refused access hint and texts gone; sync change without a question or a page, also as the first want; the wait restored from `holm3.json` after a restart; switch off clears; Linux bus reconnect |
| NTF-009 | calendar pop-out without count; Spotify held back; local switch opens the page, synced does not |
| NTF-012, NTF-013 | scripted folder events for Chrome (placeholder renamed to another temporary name), Firefox, a copying browser, a cancel, a leftover, a late folder, a new listing after a worker restart |
| NTF-014 to NTF-016 | scripted `Recording` and `Camera` lists; a call app; an unnamed app; mute label follows `MicMuted`; the backends' own-process filter and both microphones on a real system |
| NTF-017 | two `CapsLock` events give two lines; none at start |
| NTF-018 | S2 table, one test per cell, with the 1 s, 3 min, wake and unlock cases; a late grace timer and `Suspending` say nothing; `Unknown` ignored |
| NTF-019 | `vpn::name` table: WireGuard, Hyper-V, unconnected, Tailscale with and without exit node, NordVPN with Tailscale, a Linux `tun` without IPv4; `Vpn` switched on with a VPN up |
| NTF-020, NTF-021 | scripted drives; eject success and failure; `DriveGone` before and after `Ejected(Ok)` keeps "Safe to remove"; the "(E:)" name on the Windows side only |
| NTF-022 | sizes 9 of 500, 13 of 500, 13 % and 12 GiB; `DiskWarned` only after `CardShown` |
| NTF-023, NTF-024 | the tests of `media.md` B5 and B6 |
| NTF-025, HUB-022 | recorded answers of two adapters on Linux; `nmcli` timeout; copy fails silently |
| NTF-026, HUB-022 | speed worker against a local test server (never the real host, rule 3 of the onboarding): a dialler whose `wire` answers the lookup and connects to the local server, with a test root (`dialler.md`, *Tests*; no dev address); stop and page leave cancel |

Needs a real system, on the manual list per release: notification consent on Windows, a real messenger badge on both systems,
a real USB stick eject, a real Bluetooth device, a real VPN, and microphone mute on both default devices.

## Not in this document

- Which pop-out or card shows, the slots, the silence table, quiet hours, *Mute pop-outs* (NTF-010, NTF-011, NTF-028) and the
  place of the dots: `notch-cards.md`.
- Battery and Bluetooth chips and lines: `media.md`.
- The update's row and offer: `update.md` (UPD-005).
- How a call is recognised and the call's microphone row: `streams-and-calls.md` (CAL-026). Dictation: `tools-outside.md`
  (TLB-013).
- System calls behind each event: `platform-windows.md` (WIN-030 to WIN-038), `platform-linux.md` (LNX-018 to LNX-026).
- Settings members and their bytes: `storage.md`, `formats-files.md`. Speed test host: `dialler.md`.
- Risky file rule: SET-024 in `storage.md`.
- NTF-027 is not built (rule R4). The second question of NTF-009 (a Do Not Disturb button) and the switch for battery
  pop-outs of
  NTF-023 are not built: their decisions are "fix only".
- Choice between asks: the answer to the shell effects is `Opened` / `OpenFailed` and the effect is `ShowInFolder`, the names of
  the platform documents and `tools.md` (one set of names, behaves as 2.10.1), not `Reveal`.
