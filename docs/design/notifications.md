# Notifications: messages, counts, downloads, dots, network and battery notices

Design document, one draft (Phase 2, step 6). Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`
chapters 2.1, 3.5, 6 and 9, `docs/open-decisions.md`, the feature chapter `docs/features/notifications.md` (NTF) and HUB-022 in
`docs/features/hub.md`. It leans on `events-and-effects.md` (message shapes, scheduler, operations), `storage.md` and
`formats-files.md` (the settings members), and `dialler.md` (the speed test host). It never repeats them.

**Conflicts for the planner**

1. **Battery reading every minute at rest.** NTF-023 reads the level "every minute"; the rest table of `events-and-effects.md`
   (*Limits*) lists only checks "each longer than 1 minute". This draft arms `Notify(BatteryMinute)` every 60 s with 5 s
   tolerance, and only on a computer with a battery. One more wake-up a minute fits the budget of 10 (Linux) and 50 (Windows),
   but the table needs the row.
2. **Who owns the silence table.** NTF-028 is owned by `notch-cards.md`, which is not written yet. This document only says which
   *kind* each of its pop-outs is (section *Steps*, N1). If `notch-cards.md` names the kinds differently, its names win.
3. **NTF-024 lines on Linux.** The decision is "build, driven by the system's events". `docs/architecture.md` 6.1 lists `Bluetooth`
   for both systems, but whether every BlueZ device sends a level change as an event is not stated anywhere in `docs/`. This draft
   relies on a `BatteryChanged` event per device on both systems; `platform-linux.md` must confirm it or name a poll.
4. **NTF-006 on Windows.** `open-decisions.md` keeps the undocumented notification database as the source of badge counts
   (WIN-038, question 25), "with a clean 'no numbers' if it breaks". The chapter gives no text for that state. This draft shows
   nothing new in that case (the hint of NTF-008 does not change) and writes one `diag.log` line; a visible text would need an
   entry in `open-decisions.md`.
5. **Unknown app name in NTF-015.** `open-decisions.md` settles NTF-015 with "An app is using the camera" when the app cannot be
   found. The chapter has no microphone form; this draft uses "An app is using the microphone" by the same pattern. It is a new
   visible text and needs a place in the text catalogue of `widgets-and-text.md`.

## Purpose

Holm tells the user what happens on the computer without opening a window: new messages and unread counts of six messengers,
downloads, who records with the microphone or camera, Caps Lock, lost internet, VPN, USB drives, a nearly full disk and the
battery. The Holm window's "Wi-Fi" page shows the details of the connection and runs a speed test on request. Holm only observes:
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
| NTF-010 | *Steps*, N1 (kinds); the rule itself is in `notch-cards.md` |
| NTF-011 | *Steps*, N1 and N8 (time parsing, exceptions) |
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
| NTF-023 | *Steps*, S7 |
| NTF-024 | *Steps*, S8; the lines are built (decision of NTF-024) |
| NTF-025 | *Steps*, W1 |
| NTF-026 | *Steps*, W2 and its state table |
| NTF-027 | not built: dead in 2.10.1 (rule R4, `open-decisions.md`); nothing is designed for it |
| HUB-022 | *Steps*, W1 and W2 (the page is the "Wi-Fi" page of the Holm window; the hub frame is in `hub.md`) |

## State

All state lives in the core (`holm-core`, area `Notify`); the rules that need no state of the core (messenger table, VPN words,
time parsing, size texts, download names) live in `holm-tools` as pure functions. The platform backends only report.

| What | Type | On disk | Lost at the end |
| --- | --- | --- | --- |
| Settings of this area: `TeamsMessages` (*Messages*), `MutedApps`, `AllNotifications`, `TeamsPopups`, `SpotifyPopups`, `ClosedNotchMessages`, `MutePopOuts`, `QuietHours`, `QuietFrom`, `QuietUntil`, `QuietVips`, `Downloads`, `Privacy`, `CapsLock`, `Connectivity`, `Vpn`, `UsbDrives`, `DiskWarning` | members of `settings.json` | yes, `formats-files.md`; owned by `storage.md` | no |
| Read marks | list of `ReadMark { id: u32, app: MessengerKey, utc_ticks: i64 }`, newest 256 | `ReadToasts` in `settings.json` | no |
| Disk warned | bool | `DiskWarned` in `settings.json` | no |
| Unread messages | per `MessengerKey`: list of `Unread { id, sender, text, time, from_browser: bool }` | no | yes |
| Badge state | per `MessengerKey`: `Badge { last: Option<u32>, seen: u32, extra: u32 }` (see N4) | no | yes |
| Notification ids seen in this run | set of `(id, content hash)` | no | yes |
| Recent senders for quiet-hour exceptions | up to 8 names, newest first, case-folded unique | no | yes |
| Running downloads | map path → `Download { shown_name, size, speed, began: Wall, first_seen: Mono }` | no | yes |
| Download leftovers | set of temporary file paths present at the start | no | yes |
| Recording apps | per sensor: list of `Recorder { app_name, since: Mono }` | no | yes |
| Online state | `Online`, `GoneUnsaid { since }`, `GoneTold { since }`, `Quiet { until }` (S2 table) | no | yes |
| VPN | `Option<VpnName>` | no | yes |
| USB drives | list of `Drive { id, name, size, free }`, eject in progress per drive | no | yes |
| Battery | last level, plugged in, levels already warned (20, 10, 5) | no | yes |
| Bluetooth devices | map device id → last level, warned at 15 % | no | yes |
| Network page | last `NetDetails`, "Copied" row, speed test state and last complete result | no | yes |

Nothing of a message (sender, text) is ever written to disk or log; read marks hold only id, app and time (NTF-007).

## Inputs and outputs

All messages are variants of `Event::Notify`, `Effect::Notify`, `Intent::Notify` and `ViewUpdate::Notify` of
`events-and-effects.md`. Platform events come from the traits `Notifications`, `Screens`, `Privacy`, `Keyboard`, `Connectivity`,
`Drives`, `Power`, `Bluetooth` and `Shell` of `docs/architecture.md` 6.1.

**Events in**

| Event | From | Carries |
| --- | --- | --- |
| `Toast { id, app_id, app_name, lines, arrived: Wall, old: bool }` | `Notifications` | one notification; `old` is true for those found by the first look |
| `ToastGone { id }` (Windows only) | `Notifications` | a notification left the system; it changes nothing in Holm (NTF-004) |
| `BadgeCount { app_id, count: Option<u32> }` | `Notifications` | `None` is a badge that is only a symbol or vanished as a symbol; a vanished badge is `Some(0)` |
| `NotifyAccess(Capability)` | `Notifications` | `Available`, `Missing(reason)`, `Limited(badges only)` |
| `FrontWindow { program, on_notch_display: bool }` | fact from `Overlay` | sent on every change and every 1.5 s tick (OVL-011) |
| `DownloadFile { path, kind: Created, Grew(size), Renamed(to), Deleted }` | `Shell` folder watch | changes directly in the Downloads folder |
| `DownloadsFolder { path: Option<path> }` | `Shell` | the folder now exists or is gone |
| `Recording { sensor, apps: Vec<RecorderId> }` | `Privacy` | the full list each time it changes |
| `MicMuted(bool)`, `MicMuteDone { op, result }` | `Privacy` / `AudioControl` | state, and the answer to a mute request |
| `CapsLock(bool)` | `Keyboard` | one per press, already debounced |
| `Online(bool)`, `Adapters(Vec<Adapter>)` | `Connectivity` | the system's verdict; the list of adapters that are up |
| `DriveAdded(Drive)`, `DriveGone(id)`, `EjectDone { op, result }` | `Drives` | |
| `DiskSpace { op, total, free }` | job | answer to a disk check |
| `Battery { level, plugged }`, `BatteryChanged { device, level }`, `DeviceConnected { device, name, level }` | `Power`, `Bluetooth` | |
| `NetDetails { op, details }`, `SpeedProgress { op, phase, ping, down, up, ip, colo }`, `SpeedDone { op, result }` | job, `Net` | |
| `Timer(TimerKey::Notify(..))`, `Started`, `Resumed`, `ClockChanged`, `WorkerDied`, `Ending` | `System` | as in `events-and-effects.md` |
| `SettingChanged { key, from_sync: bool }` | fact from `Data` / `Account` | |

**Intents**: `OpenRow(app)`, `DismissRow(app)`, `ClearAll`, `OpenDownload(path)`, `ShowDownload(path)`, `OpenDrive(id)`,
`EjectDrive(id)`, `ToggleMic`, `CleanUp`, `CopyNetValue(row)`, `SpeedStart`, `SpeedStop`, `PageLeft(page)`, and the switches of
the right-click menu and the pages "Pop-outs" and "Calls and privacy" (`ToggleSetting(key)`, `SetQuiet(from, until)`,
`ToggleVip(entry)`).

**Effects out**: `Platform(Watch(topics))` (the `WantedEvents` of `docs/architecture.md` 6.1), `Platform(AskNotifyAccess)`,
`Platform(OpenSettingsPage(uri))`, `Shell(Open(target))`, `Shell(Reveal(path))`, `Platform(MuteMic(bool))`,
`Platform(Eject(id))`, `Job(DiskCheck)`, `Job(NetDetails)`, `Net(SpeedTest)`, `Platform(Copy(text))`, `Cancel(OpId)`,
`Data(MarkChanged(settings))`, `Log { .. }`, and the fact `PopOut { kind, view }` to `notch-cards.md`, which decides whether and
where it shows.

## Steps

### N1. Kinds of pop-out

Every pop-out of this area is sent as `PopOut { kind, view }`. `notch-cards.md` holds the one silence table (NTF-028) and
decides; this area never checks quiet hours, mute or fullscreen itself, except where a step below says what happens when the
card could not be seen.

| Kind | Sent by | Line or card |
| --- | --- | --- |
| `Message { app, sender }` | N3, N4 | line 350 × 54, 5 s |
| `OtherApp { title }` | N3 | line, 5 s |
| `DownloadDone` | D4 | card, 6 s, or line "Downloaded <name>" if another card shows |
| `Usb` | S4, S5 | card 8 s; eject result line 5 s or 8 s |
| `DiskWarning` | S6 | card 20 s; waits until seen |
| `Status` | P2, S1, S2, S3, S7, S8 | line |

The answer `PopOutShown { kind }` or `PopOutDropped { kind }` comes back as a fact; only S2 and S6 use it.

### N2. Messenger matching (NTF-001)

`holm-tools::messengers::match(app_id, app_name, lines) -> Option<MessengerKey>`, in this order:

1. If the id is unsafe (over 256 characters, leading `-`, `..`, a control character, or one of `/ \ = " ' ; | & $` and the
   backtick), return none.
2. Take the id, or the display name if the id is empty. Lower-case it. Walk the table of NTF-001 in its order (WhatsApp,
   Discord, Outlook, Telegram, Signal, Slack); the first messenger whose id part is contained wins.
3. Else, if there are at least two lines and the last has at most 60 characters, look for a web address of the table in that
   line, in the same order. On Linux the line that contains the address is taken as the last line wherever it stands. A match
   marks the message `from_browser` and removes that line from what is shown.
4. Teams (`MSTeams`, `MicrosoftTeams`, `squirrel.Teams`, `Teams`, `Microsoft Teams`, any case) and `teams.microsoft.com` never
   match a messenger.

`match_front(program)` compares the program name without `.exe` exactly with the third column first, then by id parts; on Linux
a name cut to 15 characters matches if it is a prefix of length 15 of a listed name.

### N3. A notification arrives (NTF-002, NTF-007, NTF-009)

For each `Toast`, in order:

1. If neither *Messages* nor `AllNotifications` is on, drop it (the platform watch is off then anyway, N7).
2. If `(id, content hash)` was seen in this run, drop it. The same id with other content is new (NTF-002).
3. Clean the text: runs of blanks and line breaks become one blank. First line is the sender or title, second the text.
   Without lines, the title is the app's name and there is no second line.
4. `key = match(..)` (N2).
5. **Messenger** (`key` is some): if *Messages* is off or `key` is in `MutedApps`, drop it. If a read mark with the same id, app
   and time exists, drop it (NTF-007). If the messenger is the front program on the notch's display (N4), add a read mark and
   drop it. Else add it to the unread list of `key`, remember the sender among the recent senders, disarm `Notify(BadgeWait(key))`
   and, unless `old` is true or a newer `Toast` waits in the same batch, send `PopOut { Message }` with logo, sender, text.
6. **Other app** (`key` is none): if `AllNotifications` is off, or `old` is true, drop it. If it is Teams and `TeamsPopups` is
   off, or contains `Spotify` and `SpotifyPopups` is off, drop it. If it replaces an id already seen, drop it. Cut the text at
   200 characters plus "…", join the further lines with " · ", and send `PopOut { OtherApp }` with the app's icon (28 px; without
   one a chat sign on `#5B5FC7`), unless a newer one waits in the same batch. It never counts and leaves no row.
7. Of several messages in one batch only the newest pops out; all are counted (NTF-002).

### N4. Badges and the look at the app (NTF-005, NTF-006)

Per messenger the core keeps `last` (the last number seen), `seen` (the number at the last look) and the unread list.
`unread_count = max(len(texts), last - seen)`; if `last - seen` is higher than the texts, the difference is one entry without text
whose line names the whole `last - seen` ("5 unread messages").

| State \ Event | `BadgeCount(n)` higher than `last` | `BadgeCount(n)` equal (Windows) | `BadgeCount(n)` lower, `n > 0` | `BadgeCount(0)` or badge gone | `BadgeCount(None)` (symbol) | `Toast` for this app | `Timer(BadgeWait)` | Look at the app (front on notch display) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| No badge yet | `last = n`, `seen = 0`; counts, no pop-out (first number) | (cannot happen) | (cannot happen) | stays | stays | N3 | nothing | mark texts read; `seen = 0` |
| Known | `last = n`; arm `BadgeWait` 1.5 s | `last - seen += 1` by setting `seen = seen - 1` floored at 0; arm `BadgeWait` 1.5 s | `last = n`; `seen = min(seen, n)`; texts stay; no pop-out | all of the app read; `last = 0`, `seen = 0` | nothing, `last` stays | N3; disarm `BadgeWait` | pop-out with the app's name as title: "1 unread message" or "{0} unread messages" with `last - seen` | texts read; `seen = last` |

Linux sends no equal number, so the second column never happens there. A muted messenger (`MutedApps`) or *Messages* off ignores
every badge. The look comes from the fact `FrontWindow`, at every change and every 1.5 s; a browser tab never counts as the app.

### N5. Count and rows (NTF-003, NTF-004)

The view model `NotifyCounts { total, apps: Vec<MessengerKey> }` (apps by newest message first, an update's logo last) goes to
`notch-cards.md`, which places it. The number stands left of the logos in every layout (decision of NTF-003). Above 99 the text is
`99+`, also per row. With `ClosedNotchMessages` off, the closed notch gets no count unless an update waits (UPD-005); the rows stay.

Rows in the open notch: one per messenger with unread, newest first, built by `holm-view` from the unread list.

- `OpenRow(app)`: mark the app read (N6), close the notch, then try in order `https://<web address>` if the newest came from a
  browser, the app by its id (Windows) or desktop entry (Linux), the link scheme of NTF-001. Each try is one `Shell(Open)`; a
  failure answer tries the next. If none works: `Status` line "Can't open <app>" (U+E783).
- `DismissRow(app)`: mark the app read; the notch stays open; nothing is opened.
- `ClearAll`: mark every messenger read; the update row stays.

### N6. Marking read and read marks (NTF-007)

Marking an app read removes its unread list and its badge entry, sets `seen = last`, and adds one `ReadMark` per message that
came from the system's store (Windows) to `ReadToasts`. The list keeps the newest 256 by time. Then `Data(MarkChanged(settings))`.
Read marks are not synced (ACC-012). On Linux no read mark is written, because nothing comes back after a restart.

### N7. Switches and access (NTF-008, NTF-009)

1. The watch topic `Notifications` is on while *Messages* or `AllNotifications` is on; badges stay on while *Messages* is on.
2. *Messages* switched off: clear every unread list and badge state at once, also while `AllNotifications` stays on.
3. On Windows at the first start and when a local switch is turned on: `AskNotifyAccess`. If the answer is refused and the user
   switched it here, `OpenSettingsPage("ms-settings:privacy-notifications")`. While access is missing and *Messages* is on, each
   opening of the notch asks again without a question to the user.
4. A change with `from_sync: true` takes effect at once and never sends `AskNotifyAccess` or `OpenSettingsPage`.
5. Hints in the menu by `NotifyAccess`: refused on Windows "Allow notification access…" (opens the page); not offered on Windows
   "Windows doesn't share notification text here – app badge counts only"; Linux bus refused "Session D-Bus monitoring is
   unavailable – app badge counts only". No hint while *Messages* is off.
6. Linux: when the session bus connection breaks the backend sends `NotifyAccess(Missing)` and tries again by the restart pauses
   of `events-and-effects.md` part E; on `Available` new messages show again.

### N8. Quiet hours parsing (NTF-011)

`holm-tools::quiet::parse(text) -> Option<Minutes>` accepts `h:mm` or `hh:mm` with blanks around, hours 0 to 23, minutes 0 to 59.
`is_quiet(now, from, until)`: none if either does not parse or both are equal; else `from <= now < until`, passing midnight when
`from > until`. Exceptions: `app:<key>` equals a messenger key in any case; `who:<name>` matches the title as whole words, case
folded, literal text; an empty name or another prefix matches nothing. The core gives `notch-cards.md` the function, the settings
and the `app` and `title` of the pop-out; the table there decides. The open-notch notes ("Quiet until {0}", "… · VIPs still pop
out", "Pop-outs muted · right-click to switch back on") are view texts of this area.

### D1 to D4. Downloads (NTF-012, NTF-013)

1. **D1 Start.** On `Started` with `Downloads` on, ask `Shell` for the folder (Windows: the folder set in Windows, else `Downloads`
   in the user's folder; Linux: `user-dirs.dirs`, else `~/Downloads`). Every temporary file present now is a leftover. If the
   folder is missing, watch its parent; `DownloadsFolder(Some)` starts the watch (NTF-012 fix).
2. **D2 Recognise.** A file directly in the folder whose name ends in `.crdownload`, `.part`, `.partial`, `.opdownload` or
   `.download` (any case) and is not a leftover is a download. The shown name is the name without that ending; a name without a
   dot whose last word is only digits shows "Downloading…".
3. **D3 Tick.** While a download runs, `Notify(DownloadTick)` every 500 ms: speed = 0.6 × old + 0.4 × new, shown from 1024 B/s.
   One download: "<name> · 12.4 MB · 3 MB/s"; several: "{0} downloads" with the sums. The line shows for 4 s even over music
   (`PopOut { Status }` once at the start), afterwards whenever no music plays. Size text: B without, KB and MB with up to one, GB
   with up to two decimals, decimal sign of the system's language.
4. **D4 End.** `Renamed(to)`: finished. `Deleted`: arm `Notify(DownloadFinish(path))` 1 s; then finished if the final file exists,
   is not empty and was changed no earlier than `began - 2 s`; else cancelled, the row goes without a message. Finished sends
   `PopOut { DownloadDone }` with Open and Show, or Show and OK if the file is risky by SET-024, and arms `Notify(DiskCheck)` 10 s.

### P1 to P3. Microphone and camera (NTF-014 to NTF-016)

1. **P1 Dots.** With `Privacy` on, every `Recording` sets the dots: orange `#FF9F0A` microphone, green `#30D158` camera, 7 px,
   orange first, 4 px apart. `notch-cards.md` places them and keeps the notch from the slim bar.
2. **P2 Line.** For each app that is in the new list and was not in the old one: line "{app} is using the microphone" (U+E720) or
   "… the camera" (U+E714); one per batch, camera first. Not for the lists of the first report after `Started` or after `Privacy`
   was switched on, not for a call's microphone shown by CAL-026, not for Handy while `Dictation` is on, never for Holm itself. The
   backend gives the user-facing app name; if it can find only a service, the text is "An app is using the camera" (decision of
   NTF-015).
3. **P3 Rows.** One row per sensor: names, "· microphone · for 12 min" ("just now" under one minute, "for {0} h {1} min" from 60),
   the longest time of the apps; a call's microphone is left out. `ToggleMic` sends `MuteMic(!muted)`; Windows mutes the default
   and the default communication microphone together. The button is hidden when the capability is `Missing`.

### S1 to S8. Status notices

1. **S1 Caps Lock (NTF-017).** `CapsLock(true)`: "Caps Lock on", "ABC" in orange, 2 s; `false`: "Caps Lock off", dimmed "abc",
   1.5 s. None before the first change after `Started`.
2. **S2 Internet (NTF-018).** State table:

   | State \ Event | `Online(false)` | `Online(true)` | `Timer(OutageGrace)` | `Resumed` | `Timer(WakeQuiet)` | `PopOutDropped(Status)` |
   | --- | --- | --- | --- | --- | --- | --- |
   | `Online` | `GoneUnsaid`, arm `OutageGrace` 2 s | stays | (none armed) | `Quiet`, arm `WakeQuiet` 45 s | (none armed) | nothing |
   | `GoneUnsaid` | stays | `Online`, disarm | line "No internet" (U+EB63, red icon) 5 s; `GoneTold` | `Quiet`, disarm `OutageGrace`, arm `WakeQuiet` | (none armed) | nothing |
   | `GoneTold` | stays | line "Back online" (U+E774, green) with "after <duration>" 4 s; `Online` | (none armed) | `Quiet`, arm `WakeQuiet`; the outage is never told back | (none armed) | stays `GoneTold`: counts as told |
   | `Quiet` | stays, offline noted | stays, online noted | (none armed) | re-arm `WakeQuiet` | `Online` or a silent outage that ends without a line | nothing |

   At `Started` the state is `Online` or a silent outage. Duration is cut: "1 s" at least, "40 s", "3 min", "1 h", "1 h 5 min".
3. **S3 VPN (NTF-019).** On every `Adapters` arm `Notify(VpnSettle)` 1.5 s; on its timer compute `holm-tools::vpn::name(adapters)`
   by the word list of NTF-019 (never-list first, then the words in their order; Linux interface names `wg…`, `ppp…`, `tun…`,
   `utun…` with IPv4). Tailscale counts only with an address in `100.64.0.0/10` or `fd7a:115c:a1e0::/48`; it is "Tailscale · exit
   node" when the default route goes through it, which the backend reports in `Adapter.default_route`. A full VPN wins over
   Tailscale without exit node. A change sends "VPN connected" with the name or "VPN disconnected"; the first value after
   `Started` or after switching `Vpn` on sets the lock only.
4. **S4 USB (NTF-020).** `DriveAdded`: row; a `Usb` card "29.8 GB · 12 GB free" with Open and Eject for 8 s, unless it was there
   at the start or another card or the share view shows. `DriveGone`: card and row go. Size texts as in NTF-020.
5. **S5 Eject (NTF-021).** `EjectDrive`: line "Ejecting <name>…" until `EjectDone`; then "Safe to remove" 5 s or "Can't eject
   <name>" with the reason 8 s. The backend checks that the drive is still removable and gives the reason texts of NTF-021.
6. **S6 Disk (NTF-022).** `Notify(DiskCheck)` fires 10 s after `Started`, after each finished download and after `Resumed`, and
   every hour. On `DiskSpace`: low if free < 10 % or free < 10 GiB; unknown total is never low. If low, `DiskWarning` on and
   `DiskWarned` false: `PopOut { DiskWarning }` "Your drive is almost full", "8.4 GB free · 6 %", buttons "Clean up" and OK. Only on
   `PopOutShown(DiskWarning)` set `DiskWarned = true` and save. If free ≥ 12 % **and** ≥ 12 GiB, set `DiskWarned = false`. Text:
   one decimal below 10 GB, cut to whole GB above, percentage cut, decimal point always.
7. **S7 Battery (NTF-023).** On `Battery`: plugged in now and not before: "Charging" with the percentage in green. On battery:
   the lowest of 20, 10, 5 that the level reached or passed and that was not warned yet gives one line "Low battery <level>%" in
   red, and every level passed counts as warned; plugging in clears the warned set. Read on change, every 60 s
   (`Notify(BatteryMinute)`, conflict 1) and when the notch opens. Nothing at the start; nothing without a battery.
8. **S8 Bluetooth (NTF-024).** Chips in the open notch from `Power` and `Bluetooth`. `DeviceConnected` after the first report:
   line with name and level. `BatteryChanged` from above 15 to 15 or less: red line once; above 15 again re-arms it.

### W1 and W2. The "Wi-Fi" page (NTF-025, NTF-026, HUB-022)

1. **W1 Details.** On opening the page and 1 s after each `Adapters` change while it is open, send `Job(NetDetails)` with a limit
   of 3 s (LNX-021). The backend picks the one adapter that holds the default route and returns all rows from it. Rows without a
   value are left out; no network: "Not connected to a network." `CopyNetValue(row)` sends `Copy`; only on success the row's name
   says "Copied" for 1.5 s. The hint "Name hidden by Windows (location is off)" is not a value and is not copyable.
2. **W2 Speed test.** Host and limits come from `dialler.md`. State table:

   | State \ Event | `SpeedStart` | `SpeedProgress` | `SpeedDone(ok)` | `SpeedDone(failed)` | `SpeedStop` or `PageLeft` or hub closed | `Ending` |
   | --- | --- | --- | --- | --- | --- | --- |
   | Idle | `Net(SpeedTest)`; Running | dropped (late) | dropped | dropped | nothing | nothing |
   | Running | ignored | live values shown | result kept in memory; Idle, button Again | last complete result back, text "The test server couldn't be reached. Check the connection and try again."; Idle | `Cancel(op)`; last result back, "Stopped."; Idle | `Cancel(op)` |

   The worker: 9 requests `GET /__down?bytes=0`, the first not counted, each with 5 s limit; ping is the median of 8; the public
   address is the `cf-meta-ip` header if it is an IP address; the location is the last part of `cf-ray` after `-` if it is 3 or 4
   capital letters. Then download (`GET /__down?bytes=25000000`) and upload (`POST /__up` with 8,000,000 zero bytes), each 7 s or
   300 MB, four connections, the first 1.5 s not counted. A part fails only if no byte came through.

## When something goes wrong

| Step | What fails | What the user sees | Kept | Tried again |
| --- | --- | --- | --- | --- |
| N3, N7 | access to notifications refused or withdrawn | menu hint of N7; badge counts go on | unread lists | at each opening of the notch (Windows); by restart pauses (Linux bus) |
| N4 | Windows database cannot be read or has an unknown form | nothing new; one `diag.log` line (`Notify`, `HM-X00`) per cause | last counts | next folder event or the safety look (60 s) |
| N5 | no way to open the app | "Can't open <app>" | the row is already read | no |
| N6 | `settings.json` cannot be written | what `storage.md` shows | read marks in memory | at the next save |
| D1 | Downloads folder missing | nothing | — | when the folder appears |
| D4 | final file cannot be checked | download counts as cancelled | — | no |
| P3 | mute fails | button keeps its state | — | on the next click |
| S5 | eject fails or the tool hangs 20 s (Linux) | "Can't eject <name>" with the reason | the row | on the next click |
| S6 | disk check job fails | nothing | `DiskWarned` | at the next check |
| W1 | system answer over 3 s | the rows it has | last details | on the next change or opening |
| W2 | no data, no ping answer for 5 s | the error text of W2 | last complete result | on the user's click only |
| any | worker dies (`WorkerDied`) | as for a failure of that step | everything in the core | worker restart, `events-and-effects.md` part E |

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
| Badge wait | 1.5 s | NTF-006 |
| Linux badge values / apps | 0 to 9999 / 256 | NTF-006 |
| Read marks | 256 newest | NTF-007 |
| Recent senders offered | 8 | NTF-011 |
| Download tick, smoothing, minimum speed | 500 ms, 60/40, 1024 B/s | NTF-012 |
| Download line over music | 4 s | NTF-012 |
| Copy check after delete | 1 s, changed ≥ began − 2 s | NTF-013 |
| Download card | 6 s | NTF-013 |
| Dot size, gap | 7 px, 4 px | NTF-014 |
| Caps Lock lines | 2 s on, 1.5 s off | NTF-017 |
| Outage grace, wake quiet | 2 s, 45 s | NTF-018 |
| Offline / online lines | 5 s / 4 s | NTF-018 |
| VPN settle | 1.5 s | NTF-019 |
| USB card | 8 s | NTF-020 |
| Eject: Windows tries, Linux tool limit | 3 × 0.5 s, 20 s | NTF-021 |
| Disk low / recovered | < 10 % or < 10 GiB / ≥ 12 % and ≥ 12 GiB | NTF-022 |
| Disk card, checks | 20 s; 10 s after start, download, wake; 1 h | NTF-022 |
| Battery levels, reading | 20, 10, 5 %; 60 s | NTF-023 |
| Bluetooth low | 15 % | NTF-024 |
| Network details limit, "Copied" | 3 s, 1.5 s | NTF-025, LNX-021 |
| Speed test | 9 pings, 5 s each; 7 s or 300 MB per part; 1.5 s warm-up; 4 connections; 25 MB down, 8 MB up | NTF-026 |

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Notifications | the listener after consent; old ones found at the first look (`old: true`), `ToastGone` | bus monitor; only those sent while Holm runs; portal notifications not seen; no read marks |
| Badges | the system's notification database, compared 0.7 s and 2.5 s after a folder event, safety look every 60 s (`docs/architecture.md` 3.5) | launcher counts; equal numbers never come |
| Front program | process name | X11 and XWayland windows only; names cut to 15 characters |
| Open the app | app id | desktop entry |
| Privacy | known-app list, then program description (30 characters), then file name | process name; the user's own programs only; level meters left out |
| VPN | adapter name and description | also interface names `wg`, `ppp`, `tun`, `utun` |
| USB | drives Windows calls removable, "Label (E:)" | mounts under `/run/media/<user>` or `/media/<user>`, also if the folder appears later |
| Clean up | `ms-settings:storagesense` | first of baobab, filelight, qdirstat, else the home folder |
| Network page | DHCP row; name may be hidden | no DHCP row; Wi-Fi details need `nmcli` |

A capability that is `Missing` hides its switch's effect and, where the chapter gives one, shows its hint; it never ends Holm.

## Tests

All core tests run on `ScriptedPlatform` (`docs/architecture.md` 6.4) and need no real system.

| Acceptance | Test |
| --- | --- |
| NTF-001 (all three) | `messengers::match` table test with the ids, a browser last line, Teams, unsafe ids |
| NTF-002 | scripted `Toast`s: one Slack, three in one batch, one without text; check `PopOut` and count |
| NTF-003 | view model test: 2 + 1 gives `3` and two logos; music layout number first; 100 gives `99+`; switch off keeps rows |
| NTF-004 | intents `OpenRow`, `DismissRow`, `ClearAll` on scripted rows; no effect towards the system's centre |
| NTF-005 | `FrontWindow` fact for Slack on the notch display clears within one tick |
| NTF-006 | badge state table, one test per cell, with the four acceptance lines |
| NTF-007 | start with three `old` toasts; restart with a read mark; `settings.json` text has no sender or text |
| NTF-008 | muted Discord; refused access hint; sync change without `OpenSettingsPage`; switch off clears; Linux bus reconnect |
| NTF-009 | calendar pop-out without count; Spotify held back; local switch opens the page, synced does not |
| NTF-010, NTF-011 | `quiet::parse` and `is_quiet` table; the silence itself is tested in `notch-cards.md` |
| NTF-012, NTF-013 | scripted folder events for Chrome, Firefox, a copying browser, a cancel, a leftover, a missing folder |
| NTF-014 to NTF-016 | scripted `Recording` lists; Holm's own call; a PipeWire service name; mute both microphones |
| NTF-017 | two `CapsLock` events give two lines; none at start |
| NTF-018 | S2 table, one test per cell, with the 1 s, 3 min and wake cases |
| NTF-019 | `vpn::name` table: WireGuard, Hyper-V, unconnected, Tailscale with and without exit node, NordVPN with Tailscale |
| NTF-020, NTF-021 | scripted drives; eject success and failure |
| NTF-022 | sizes 9 of 500, 13 of 500, 13 % and 12 GiB, fullscreen then shown |
| NTF-023 | 21 to 20, 21 to 19, plugging in |
| NTF-024 | connect line, 16 to 15 % line once |
| NTF-025, HUB-022 | recorded answers of two adapters on Linux; `nmcli` timeout; copy fails silently |
| NTF-026, HUB-022 | speed worker against a local test server (never the real host, rule 3 of the onboarding); stop and page leave cancel |

Needs a real system, on the manual list per release: notification consent on Windows, a real messenger badge on both systems,
a real USB stick eject, a real Bluetooth device, a real VPN, and microphone mute on both default devices.

## Not in this document

- Which pop-out shows, the slots and the silence table: `notch-cards.md` (NTF-010, NTF-011 and NTF-028 rules there).
- The update's count and row: `update.md` (UPD-005).
- Call detection and the call's microphone row: `streams-and-calls.md` (CAL-026). Dictation: `tools-outside.md` (TLB-013).
- System calls behind each event: `platform-windows.md` (WIN-030 to WIN-038), `platform-linux.md` (LNX-018 to LNX-026).
- Settings members and their bytes: `storage.md`, `formats-files.md`. Speed test host and its limits: `dialler.md`.
- Risky file rule: SET-024 in `storage.md`.
- NTF-027 is not built (rule R4). The second question of NTF-009 (a Do Not Disturb button) and the switch for battery pop-outs of
  NTF-023 are not built: their decisions are "fix only".
