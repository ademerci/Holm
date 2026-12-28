# Media

Conflicts for the planner:

1. **Behaviour described twice, with two owners.** MED-006 and MED-007 are also DSN-008 and DSN-029 (owner `look.md`);
   MED-012 is also TLA-012 (owner `tools.md`); MED-019, MED-020 and MED-021 are also NTF-023 and NTF-024 (owner
   `notifications.md`); MED-026 is also TLA-033. This document builds each of them once, in the `Media` area, and the
   other owners refer here. The numbers are the same in both chapters, so nothing differs for the user; the planner
   confirms who builds and moves the other line to "refers to `media.md`".
2. **Where the 120 ms merge runs.** Architecture 4.1 puts it into the backend. MED-004 also asks that two readings never
   overlap and that a failed reading makes the next one read everything. This document keeps the merge in the backend
   (step M1) and the comparison in the core (step M3), as architecture 4.1 says.
3. **MED-020 and MED-021 wait for NTF-023 and NTF-024.** `docs/open-decisions.md` settles NTF-024 as "build, driven by
   the system's events" and lists MED-020 and NTF-023 among the exceptions still open. This document builds the
   crossing rule of MED-020 as the chapter writes it, without a switch; a switch from NTF-023 would be one more setting.
4. **Sleep timer by the wall clock.** MED-024 says the timer goes by the clock and pauses on waking.
   `events-and-effects.md` C.7 and C.8 give exactly that for a `Wall` entry; nothing else is needed.

## Purpose

Holm shows what plays on the computer, in the closed notch as a pill with cover and equalizer and in the open notch as a
player with progress, buttons and, on request, synced lyrics. Around it the user has the system volume, a mixer per app,
the choice of output device, a Bluetooth menu, battery chips and peeks, a sleep timer, a pause for calls and Holm's two
sounds. This document says how the `Media` area of the core decides all of this from platform events, so that two
developers build the same thing on Windows and Linux.

## Features

| ID | Explained in |
| --- | --- |
| MED-001 | *Steps* M5 (pill content); the pill's size and priority are in `notch-cards.md` |
| MED-002 | *Steps* M2 (player choice, both systems) |
| MED-003 | *Steps* M1 (app name) |
| MED-004 | *Steps* M1 (merge window, upper limit) and M3 (comparison) |
| MED-005 | *Steps* M4 (track key, cover asks, limits) |
| MED-006 | *Steps* C1 (wash, numbers) and C3 (fades) |
| MED-007 | *Steps* C2 (accent, numbers) and C4 (where it is used) |
| MED-008 | *Steps* E1 to E4 (equalizer) |
| MED-009 | *Steps* P1 (player in the open notch) |
| MED-010 | *Steps* P2 (progress and seeking) |
| MED-011 | *Steps* P3 (buttons) |
| MED-012 | *Steps* P5 (music bar of the large clock) |
| MED-013 | *Steps* V1 and V2 (volume pop-out) |
| MED-014 | *Steps* V3 (slider and mute) |
| MED-015 | *Steps* K1 to K4 (keys) |
| MED-016 | *Steps* X1 to X4 (mixer) |
| MED-017 | *Steps* O1 to O3 (output device) |
| MED-018 | *Steps* B1 to B3 (Bluetooth menu) |
| MED-019 | *Steps* B4 (battery chips) |
| MED-020 | *Steps* B5 (charging and low-battery peeks) |
| MED-021 | *Steps* B6 (Bluetooth device peeks) |
| MED-022 | *Steps* L4 and L5 (lyrics card) |
| MED-023 | *Steps* L1 to L3 (lookup, cleaning, matching) |
| MED-024 | *Steps* S1 to S3 (sleep timer) |
| MED-025 | *Steps* A1 to A3 (pause for calls) |
| MED-026 | *Steps* N1 and N2 (alarm and chime) |
| MED-027 | *Steps* M6 (achievement, activity, Verity) |
| MED-028 | *Steps* P4 (click opens the player) |
| MED-029 | *Steps* B1 and O1 (second click closes) and S1 |
| MED-030 | *Steps* M7 ("Media controls" off) |
| MED-031 | *Steps* M4 (web cover, Linux) |

## State

All state below is owned by the `Media` area of the core, on the main thread. Nothing of it is written to disk by this
area; the settings it reads are members of `settings.json` (`formats-files.md` 5) owned by `storage.md`. Everything here
is lost when Holm ends, including a running sleep timer (MED-024) and the lyrics memory (MED-023).

| Name | Content | Start value |
| --- | --- | --- |
| `players` | the last snapshot per player: id, app name, title, artist, album, length, position with its time, speed, status (`Playing`, `Paused`, `Stopped`), buttons offered, can seek, can raise, cover reference | empty |
| `shown` | id of the shown player, or none | none |
| `track` | the track key of the shown player: (app, title, artist) after text cleaning | none |
| `cover` | `None`, `Asking { attempt, op }`, `Ready { pixels, wash, shade, accent }` | `None` |
| `wash_fade` | old and new wash with the start time of the fade | none |
| `lyrics_cache` | up to 64 entries: (title, artist, album, length) → `Found(lines)` or `NotFound` | empty |
| `lyrics` | `Off`, `Looking(op)`, `RetryAt`, `Shown(lines)`, `None` | `Off` |
| `volume` | level 0..1, muted, output id, readable or not | unreadable |
| `outputs` | list of outputs with id, name, kind; the current id | last known, empty at start |
| `mixer` | page open or closed, rows, drag in progress | closed |
| `bluetooth` | radio present, on or off, paired devices with link and battery, a reading in progress | unknown |
| `power` | has battery, level, plugged in, last level seen | unknown |
| `keys` | switch on, keys held (Windows: hook on; Linux: which of the seven were granted) | none |
| `sleep` | `Off` or `Running { end: Wall, length }` | `Off` |
| `call_pause` | `None` or `Paused { player, at }` | `None` |
| `equalizer` | curve, peak, four bar heights, source (`Sound` or `Bounce`), retry delay | bounce |
| `menus` | which of the Bluetooth, output and moon menus is open, and which closed in the same click | none |

Pixels of a cover are kept behind a handle made by `holm-media` (architecture 8.5); the state holds the handle, not bytes.

## Inputs and outputs

All messages are variants of `media::Event`, `media::Effect`, `media::Intent` and the view updates of the `Media` area
(`events-and-effects.md`, *The four top types*). Names are proposals of this document until `events-and-effects.md` lists
them. Every effect that answers later carries a fresh `OpId`; every answer carries it first.

**Events from the platform (target `Platform`)**

| Event | Meaning |
| --- | --- |
| `PlayersChanged(Vec<PlayerSnapshot>)` | the merged reading of all players (step M1); also sent when a player quits |
| `PlayersFailed` | a reading failed; the next one is complete |
| `VolumeChanged { level, muted, output, by_holm }` | the system volume or mute changed; `by_holm` is set when it answers Holm's own `SetVolume` or `SetMute` |
| `VolumeUnavailable(reason)` | no output, or the sound library or server is missing |
| `OutputsRead(OpId, Vec<Output>, current)` and `OutputSet(OpId, Result)` | answers for O1 and O2 |
| `DefaultOutputChanged(id)` | the system's default output changed |
| `AppVolumes(OpId, Result<Vec<AppSound>>)` and `AppVolumesChanged` | mixer reading and the hint that something changed |
| `Loudness(Block)` | one block of 10 ms; bounded queue (`events-and-effects.md`, *Limits*) |
| `LoudnessFailed` | the sound cannot be read |
| `BluetoothChanged(BtState)` | radio, devices, links or batteries changed (system event, no poll) |
| `BluetoothDone(OpId, Result)` | answer to connect, disconnect, radio on or off |
| `PowerChanged(PowerState)` | battery level or plug changed |
| `MediaKey(Key)` | a taken key was pressed; repeats arrive as further events |
| `KeysGranted(set)` | Linux: which of the seven keys Holm got |
| `PlayerRaised(OpId, Result)` | answer to P4 |

**Events from jobs and the network**

| Event | Meaning |
| --- | --- |
| `CoverReady(OpId, CoverPictures)` | decoded cover, scaled, with wash, shade and accent (C1, C2) |
| `CoverFailed(OpId, reason)` | no picture yet, refused or error |
| `LyricsReady(OpId, LyricsAnswer)` | `Found(lines)`, `NotFound` or `Failed(kind)` |

**Events from other areas** (as facts in the same queue): `Calls` call started and ended (CAL-026), `Overlay` notch
opened, closed, hidden, shape at rest or moving, fullscreen, `Look` animations on or off, `Tools` timer running,
`Outside` Focumon session, `Data` settings changed (also through the account, ACC-012), `System::Timer`,
`System::Resumed`, `System::ClockChanged`.

**Intents** (`Event::Ui`): `Transport(Play|Pause|Next|Previous|Shuffle|Repeat)`, `SeekDrag(pos)`, `SeekRelease(pos)`,
`SeekClick(pos)`, `LyricsLineClicked(i)`, `OpenPlayer`, `VolumeDrag(level)`, `MuteClicked`, `OutputButton`,
`OutputPicked(id)`, `BluetoothButton`, `BluetoothSwitch`, `BluetoothDevice(id)`, `BluetoothSettings`, `MoonButton`,
`SleepPicked(Off|15|30|60)`, `MoonSwitch`, `MixerOpened`, `MixerClosed`, `MixerDrag(app, level)`, `MixerMute(app)`.

**Effects**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Control(player, Command)` | `Platform` | play, pause, next, previous, shuffle, repeat mode, seek to a position |
| `Raise(OpId, player)` | `Platform` | bring the player to the front (P4) |
| `SetVolume(level)`, `SetMute(bool)` | `Platform` | keep the balance (V3) |
| `ReadOutputs(OpId)`, `SetOutput(OpId, id)` | `Platform` | O1, O2 |
| `ReadAppVolumes(OpId)`, `SetAppVolume(app, level)`, `SetAppMute(app, bool)` | `Platform` | X1 to X3 |
| `WatchAppVolumes(bool)` | `Platform` | follow changes only while the page is open |
| `Loudness(on: bool, output)` | `Platform` | start or stop reading the sound (E1) |
| `Bluetooth(OpId, BtCommand)` | `Platform` | connect, disconnect, radio on, radio off |
| `OpenSettings(Bluetooth)` | `Platform` | Windows only (B1) |
| `TakeKeys(set)`, `ReleaseKeys` | `Platform` | K1 to K3 |
| `DecodeCover(OpId, CoverSource)` | `Job` | C1 and C2 in `holm-media` |
| `FetchCover(OpId, url)` | `Net` | Linux web cover through the dialler, kind *named* (`dialler.md`) |
| `FetchLyrics(OpId, LyricsQuery)` | `Net` | lrclib.net, kind *fixed* (`dialler.md`); request and answer as `formats-neighbours.md` 7 |
| `Play(Alarm)`, `Play(Chime)`, `StopSound` | `Sound` | N1, N2 |
| `Cancel(OpId)` | the original target | a lookup or a decode no longer needed |

View updates: `ClosedNotch::Media` and `ClosedNotch::Volume` (inputs to `notch-cards.md`), `Player`, `Lyrics`,
`StatusRow` (volume, outputs, Bluetooth, chips, moon), `Mixer`, `ClockMusicBar`, `Peek` requests (text, colour, symbol),
`Equalizer` (four heights). Achievements, activity and Verity get core facts, not views (M6).

## Steps

### M. Players and the track

**M1. Reading (backend).** The backend merges player events: it reads all players 120 ms after the last event, and at
the latest 1 s after the first event of a burst. Two readings never overlap; an event during a reading causes exactly one
more reading after it. It sends `PlayersChanged` with plain snapshots, or `PlayersFailed`. App name: on Windows the table
of MED-003 (with `308046B0AF4A39CB` as Firefox), otherwise the app id with a capital first letter; on Linux the player's
own name, otherwise the part of the bus name after `org.mpris.MediaPlayer2.` up to the next `.`, with a capital first
letter (empty rest: empty name). Linux artists: a list is joined with ", " without empty entries; plain text is taken as
it is. Lengths and positions in any number type are read; text is not a time. Windows: without an artist, the album
artist.

**M2. Choice (core).** Order of checks:
1. Players with an empty title are passed over if any player has a title.
2. Windows: the system's current player if it plays; else the first that plays; else the current one; else the first.
   If only players without a title are left, none is shown.
3. Linux: a playing player before one with a track, before any other; among equals the one now shown stays; else the
   first by bus name. If only players without a title are left, one that plays or is paused shows with an empty title; a
   stopped one does not.
4. A playing player always wins over a paused one.

**M3. Comparison.** The core cleans the texts (`formats-basics.md` text cleaning) and compares with the last snapshot of
the shown player. The position counts as unchanged when the length is equal and the position is less than 500 ms from
the position the core computes (P2). Nothing changed: no view update. After `PlayersFailed` the next snapshot is compared
with an empty one, so everything is taken again.

**M4. Track and cover.** The track key is (app, title, artist); another album alone is no new track.
1. New key: `cover` becomes `None` at once and a `DecodeCover` goes out. An older decode still running is cancelled and
   its answer dropped by its `OpId`.
2. No cover yet: asks again at 350, 900, 1800 and 3500 ms after the track change (`Media(CoverRetry)`, tolerance 0).
3. Same key, the player names another cover: a new decode; when it is ready it replaces the shown one (MED-005 fix).
4. Limits in the job, before decoding: 8 MiB, 8192 px on a side, 32,000,000 pixels; an incomplete picture is accepted.
   Windows: a cover not delivered within 10 s is given up. Linux: a path is read only if it is a regular file (no link,
   folder or pipe); `data:` with base64 up to 8 MiB; reading ends after 6 s; a failed load is tried again 3 s later at
   the earliest; a loaded cover is kept.
5. Linux web cover (MED-031): only `https`, no user name in the address; `FetchCover` through the dialler as a *named*
   host (public addresses only, no redirect, 6 s, 8 MiB). Once per address per run. Behind a proxy the cover stays empty
   (`dialler.md`).

**M5. Pill.** The core gives `notch-cards.md` the fact "music plays" (shown player `Playing` and M7 allows it) with
cover handle, bars or the timer or Focumon text in their place (timer first). Without a cover the square is `#262628`.

**M6. Facts for others.** A new track key with a title that changes to `Playing` raises the Songs counter once (HUB-024);
pause and resume do not count. Activity for friends gets title and artist, or title and app name (FRD-014). Verity gets
"music plays" and volume changes (DSN-022). These go on with "Media controls" off.

**M7. "Media controls" off** (`MediaControls`): the core treats the shown player as absent for every view of this
document: no pill, no equalizer (E1 stops), no cover colours, no player, no lyrics (L lookup stops), no moon and no
sleep-timer entry; a running sleep timer and a call pause are forgotten. Volume, mixer, keys, achievement and activity go
on. Switched on during music, the pill is back in the same batch.

### C. Cover colours

**C1. Wash** (in the job, `holm-media`): scale the cover to 24x24, linear with mipmaps, channels 0..1, transparent as
black; three times a box blur across, then down, radius 2, edges repeated; gray = 0.2126 r + 0.7152 g + 0.0722 b; L =
mean gray before saturation; channel = gray + (channel - gray) x 1.35, limited 0..1, x 255, rounded half to even, fully
opaque; shade = 1 - 0.22 / max(L, 0.01), limited 0.25..0.8.

**C2. Accent** (same job): scale to 16 wide and round(16 x h / w) high, limited 1..64, same method; per pixel sat =
(max - min) / max (0 for black), weight = 0.02 + sat² x max / 255; weighted mean colour to hue, saturation, value;
saturation below 0.18 gives (235, 235, 240); else saturation = min(s x 1.15, 0.8), value 1, back to RGB, bytes cut off.

**C3. Fade.** In cover-colour designs (`look.md`) the wash shows while music plays or while the notch is open with a
player. A new wash fades in over 700 ms (sine, slowing down); none fades out in 500 ms (linear). A newer cover during
the fade replaces the target; the newest stays. "Animations" off: instant. The black layer has opacity shade x the
design's shade (1, Album 0.55, imported `coverShade` 0.2..1.5).

**C4. Use of the accent.** Bars, progress bar, lit shuffle and repeat, the volume bar of the pop-out while music plays,
the lyrics card's gradient, and the clock colour "Auto": the cover accent in cover-colour designs (white until a cover is
there), the design accent otherwise. The status row slider: design accent, ink colour in cover-colour designs. December
with `MediaColors`: 35 % accent and 65 % ice (`#C5E9F7` dark, `#286783` light), bytes cut off; without a cover plain ice
(`winter-and-verity.md`).

### E. Equalizer

**E1. When sound is read.** The core sends `Loudness(on: true, output)` only while all hold: the pill shows, the shape is
at rest, "Animations" is on, `ReactiveEqualizer` is on, nothing stands in the bars' place, M7 allows music. `output` is
the device whose volume Holm shows (V1). Any of them ends: `Loudness(on: false)` in the same batch.

**E2. Level.** Per `Loudness` block: v = RMS x 4 (Windows: all channels together; Linux: an 8 kHz mono mix), limited
0..1, not finite gives 0; peak = max(v, peak x 0.995, 0.02); level = 0 if v < 0.0005, else (v / peak)^0.8; the curve
moves 0.7 of the way up or 0.15 down.

**E3. Bars.** While the pill shows, `Media(Equalizer)` fires every 40 ms (tolerance 0). Bar i shows the curve 40 ms x
(3 - i) old; the rightmost is newest. Target = 0.22 + 0.78 x curve; per frame a bar moves 1 - e^(-18 dt), dt limited
0.001..0.1 s; drawn height limited 0.05..1. Bars 3 px wide, 14 px high, radius 1.5, 2 px apart, from the middle.
Bounce (setting off or `LoudnessFailed`): low + (1 - low) x (0.5 - 0.5 cos(pi t / s)), low 0.3, 0.4, 0.25, 0.35, s 0.42,
0.55, 0.37, 0.49 s, same smoothing. Animations off or shape moving: 0.45, 0.85, 0.6, 0.75 and no timer.

**E4. Errors and device change.** After `LoudnessFailed` the bars bounce and the core asks again after 0.5 s, 1 s, 2 s,
4 s, then every 5 s (`Media(LoudnessRetry)`). After `DefaultOutputChanged` the core sends `Loudness` for the new device;
Windows follows within 1.5 s.

### P. Player

**P1. Open notch.** With `MediaControls` on and a shown player (playing or paused) the open notch shows the player
instead of clock and today cards: cover 58x58 (radius 12, instrument 4), title 15 with "…", artist 13 (hidden if none),
third line "Album · App" or the one that exists (11); no cover: note symbol 22. Clock with date at the upper left,
weather beside the moon. Cross-fade 220 ms opacity and 10 px slide in 360 ms, instant with "Animations" off. While a
weather place is chosen the player steps aside.

**P2. Progress.** Position now = reported position + (now - reported time) x speed (speed ≤ 0 counts as 1), limited 0..
length, only while `Playing`. `Media(Progress)` every 500 ms while the notch is open (tolerance 0). Format `m:ss` or
`h:mm:ss`, remaining with "-". Hidden when the length is unknown or ≤ 1 s. Bar 4 px, 7 px under the mouse and while
dragging. `SeekDrag` moves only the bar and freezes updates; `SeekRelease` (also a lost mouse) or `SeekClick` sends one
`Control(Seek)`. No drag when the player cannot seek; on Linux also when it names no usable track id.

**P3. Buttons.** Shuffle 34, previous 42, play/pause 46, next 42, repeat 34 px. Repeat cycles off, all, one, off. The
play symbol flips at once (the core keeps the pressed state until the next snapshot). Previous, play, next recoil 0.90 to
1 in 280 ms; when not offered they are at 30 % and do nothing. Shuffle and repeat not offered: invisible, space kept.
Windows player without a list of controls: play/pause works. Linux player that does not say `CanControl`: controllable.

**P4. Open the player** (MED-028). A click on cover, title or artist (also in the clock's music bar) sends `Raise` and
closes the notch. `PlayerRaised` with an error: peek "Can't open <player>". Where the platform reports that the player
cannot be raised (`can raise` false), no hand cursor and no click.

**P5. Clock music bar** (MED-012). Shown if `ClockShowMedia` and `MediaControls` are on: cover 38x38, title, artist,
previous, play/pause, next. No player: "Not playing" / "No active media", buttons do nothing. No title: app name, then
"Playing". No artist: app name.

### V. Volume

**V1. Source.** One output: the system default for music. Windows: the level Windows keeps for the device. Linux: the
loudest channel, above 100 % shown as 100 %. The equalizer (E1) reads the same output.

**V2. Pop-out.** `VolumeChanged` with `by_holm` false, notch closed and visible (not hidden by choice or fullscreen):
`ClosedNotch::Volume` with symbol, bar and "NN%" or "Muted" (bar at 0). Symbols: muted or below 0.5 %, below 34 %, below
67 %, above. `Media(VolumeHide)` 1.6 s after the last change; a change while it shows pulses it. No pill for Holm's own
slider or for an output change; keys taken by Holm (K) do give it. In the open notch only the slider moves; with the
status row hidden a 218x34 display shows. A click elsewhere, the shortcut, opening the notch or a card with buttons end
it (`notch-cards.md`). Linux sound server gone: the backend connects again after 2 s, doubling, at most 30 s apart,
without end.

**V3. Slider.** Mute button and 84 px slider; `VolumeDrag` sends `SetVolume` while dragging, with balance kept, and also
`SetMute(false)` when moved above 0 while muted. Muted: the slider stands at 0. `Media(VolumeRead)` every 500 ms while
open. No output: slider at 35 %, still there.

### K. Keys

**K1. When taken.** `NotchOnlyPopups` on, notch not hidden by choice. Windows: volume keys always, media keys only while
a player is known, nothing while hidden for a fullscreen app, volume and mute passed on while no output is readable.
Linux (X11 only, `DISPLAY` set; otherwise the switch is hidden): all seven grabbed, each also with Caps Lock and Num
Lock, kept in fullscreen (decision MED-015 a). Notch hidden by choice: `ReleaseKeys`. Switch off: `ReleaseKeys`.

**K2. Actions.** Volume up or down: mute off, then the next even percent (41 → 42 up, 40 down), limits 0 and 100; mute
toggles; next, previous, play/pause to the shown player; stop pauses. Repeats arrive as further events.

**K3. Report.** `KeysGranted` with fewer than seven: the settings page says how many of the seven Holm got. A refused key
never ends Holm.

### X. Mixer

**X1.** The tool "Volume per app" (`AppVolume`) opens the page. `MixerOpened` sends `ReadAppVolumes` and
`WatchAppVolumes(true)`; `MixerClosed` stops watching after the last drag value is sent. `AppVolumesChanged` bursts are
read once 150 ms after the last (`Media(MixerRead)`). The list does not change during a drag. `DefaultOutputChanged` with
the page open: read again for the new device.

**X2. Rows.** One per program file, letter case ignored; unknown files apart. Level = loudest of its sounds (Linux: a
sound's level is the average of its channels); muted only if all are. Name: first given name, else (Windows) the file
description, else the file name without `.exe`; a Windows name beginning with "@" is not used. Playing first, then by
name, at most 6. Left out: system sounds, ended sounds, Holm itself; Linux: sounds without a process id. Icon 22 px; Linux
icons PNG, 48 px first, names with a path refused.

**X3. Changes.** A drag sends `SetAppVolume` every 35 ms, on release and on close; a change goes to all sounds of the app.
A click on the icon toggles mute (tooltip "Mute" / "Unmute"). A muted app at 35 % icon opacity, dimmed slider; dragging it
shows the percentage and then "Muted" again.

**X4. Texts.** Empty list: "No app is playing sound right now." Not reachable, or Linux without `libpulse.so.0`: "This
system doesn't let other apps change an app's volume."

### O. Output device

**O1.** The button shows only with more than one output, with the current output's symbol (speakers, headphones,
headset, display) and its name as tooltip. The notch opens at once with the last known list; `ReadOutputs` goes out at
each opening; the answer may add or remove the button and the height follows; an answer after the notch closed is
dropped. `OutputButton` while the menu is open closes it and nothing opens in the same click (MED-029).

**O2.** The menu lists the outputs (names cut at 260 px) with a mark at the current one and keeps the notch open. Picking
the current one does nothing; another sends `SetOutput`. Windows sets all three default roles; Linux the default sink.

**O3.** `OutputSet` with an error: mark and symbol stay at the old device and the message from `notifications.md` shows
in the open notch; on Windows it offers the system's sound settings (WIN-017).

### B. Bluetooth and batteries

**B1. Button.** Only if `bluetooth` reports a radio; pale with tooltip "Bluetooth is off" when off. Second click while
the menu is open closes it (MED-029). The menu opens from the last `BluetoothChanged` state; if the notch closed
meanwhile, none.

**B2. Menu.** Switch "Bluetooth"; paired devices, connected first and ticked, then by name, with battery % if known,
tooltip "Connect" or "Disconnect", names cut at 220 px; "Bluetooth settings" (Windows only). Off: only switch and settings
entry. No devices: "No paired devices". Windows: devices that are not sound devices are greyed out with "Connects by
itself when it's on and nearby" or "Connected". Linux: the first adapter.

**B3. Commands.** A device click or the switch sends `Bluetooth`. A failed `BluetoothDone` shows in the open notch, and as
a peek when closed: "Can't connect …", "Can't disconnect …", "Can't turn Bluetooth on", "Can't turn Bluetooth off".
After a link change the next `BluetoothChanged` brings devices and batteries.

**B4. Chips.** In the status row: the computer battery (red `#FF453A` at 20 % or less; green `#30D158` with a bolt while
plugged in, also when full) and each connected device with a known battery (symbol, name up to 100 px, percent). The
notch opens with the last values. `PowerChanged`, a full minute (`Tools(ClockMinute)`, shared) and opening read the
battery again. Only one Bluetooth reading at a time; an unchanged result redraws nothing; duplicates (two adapters) show
once without error; chips wrap and the notch grows. Symbols: Windows by class, then by the word lists of MED-019,
keyboards before mice; Linux by the BlueZ kind. Linux: several batteries give the average, half rounded up; a mouse
battery is never the computer's.

**B5. Charging and low battery.** Plugging in: peek "Charging NN%" in green, also at 100 %. On battery, when the previous
reading was above 20, 10 or 5 % and this one is at or below it: one peek "Low battery NN%" in red with the real level.
Nothing at the first reading, on unplugging or when full; nothing without a battery.

**B6. Device peeks.** A device with a known battery connects: peek with symbol, name and level; if the level comes later
the peek waits for it (up to the limit). Level falls from above 15 % to 15 % or less: the same line in red. Devices
connected at start: none. Both in one reading: only the connection. Open notch: the chip changes instead.

Peeks in B3 to B6 go to `notch-cards.md`, which shows none while the notch is open or hidden.

### L. Lyrics

**L1. Lookup.** `Lyrics` on and `MediaControls` on, at each track change with title and artist, also while closed. Cache
key (title, artist, album, length); a hit is used without a request. Otherwise `FetchLyrics` exact (title, artist,
album, length; length left out if unknown or below 5 s). No synced lyrics: a search with the cleaned title (L2) and the
first artist (up to the first `,`, `;` or `&`). Switching off cancels and removes the card.

**L2. Cleaning.** Remove a part in round or square brackets starting with `feat`, `ft`, `remaster`, `remastered`, `live`,
`deluxe`, `radio edit`, `bonus track`, `explicit`, `clean` or `version`; remove from ` - ` on if `remaster(ed)`, `live`,
`single version`, `radio edit` or `feat` follows; any case; empty result gives the original. A plain scan, no
backtracking (MED-023 "never fails on a busy computer").

**L3. Matching and errors.** Results with synced lyrics only: the first within 1.5 s of the length, else the closest
within 12 s; a result without a length matches perfectly; length unknown: the first. Parsing as `formats-neighbours.md` 7
(2 to 2000 lines, 512 KiB, 8 s). `NotFound` is cached; `Failed` is not: Holm goes on to the search where the exact
request failed, otherwise asks once more after `Media(LyricsRetry)` while the same track plays.

**L4. Current line.** A line is current from 120 ms before its time. Words lit = ceil(n x elapsed / (0.88 x max(gap,
400 ms))), at least one; gap to the next line, the last lasts to the track end or 5 s. "•••" before the first line.

**L5. Card.** Previous (12.5), current (16.5 bold), next two (14 and 13 semibold), line height 1.24, 6 px apart, empty
lines hidden. `Media(LyricsFrame)` every 60 ms only while open, visible and playing. A click on a line seeks if the player
can. Cover-colour designs: gradient of C4.

### S. Sleep timer

**S1. Start.** Moon button (left or right click, same menu; second click closes) or the right-click entry: "15
minutes", "30 minutes", "1 hour", "Off (… left)". A pick sets `Running { end = now + length }` (a new pick replaces it)
and arms `Media(Sleep)` as `Wall`, `Once`, tolerance 0, and shows peek "Sleep timer / 15 min" (none while open).

**S2. Display.** Moon orange `#FF9F0A`, minutes left rounded up ("29 min", last minute "< 1 min"), tooltip "Pauses the
music in …", entry "Sleep timer · 29 min", length ticked. `Media(SleepLabel)` fires 15 ms after the shown minute changes.
`SleepTimer` switch (only in the right-click menu) shows or hides the moon at once, also after a sync; the entry and a
running timer stay.

**S3. End.** On `Media(Sleep)` (also fired once after `Resumed` or `ClockChanged` if past): if the shown player plays,
one `Control(Pause)` and peek "Sleep timer / Music paused"; otherwise nothing. `Off` after it.

### A. Pause for calls

**A1.** `PauseForCalls` and `MediaControls` on; a call starts (CAL-026) and a named player plays: `Control(Pause)`,
`call_pause = Paused { player, at }`, peek "Music paused for the call". A change of call app is still one call.

**A2.** A `Playing` report from that player within 1 s of `at` is ignored. After that, play by the user or another player
playing clears `call_pause`.

**A3.** Call ends: if `call_pause` is set and that player is still paused, `Control(Play)`. Switching either setting off
during the call clears it. Works with `Calls` off.

### N. Sounds

**N1. Alarm** for a timer end and a due reminder: Windows `%WINDIR%\Media\Alarm01.wav`, else the exclamation sound; Linux
the first of `alarm-clock-elapsed`, `complete`, `bell` in the freedesktop theme, else three beeps of 880 Hz, 0.12 s each,
0.10 s apart.

**N2. Chime** (bundled WAV) for a file offer, a phone file and a ringing friend call; for a call every 3 s while it
rings, silent in quiet hours. Plays with system sounds off. Linux: a private temporary copy, deleted at the end; no player
program: silent. No switch, no volume.

### State tables

**Cover** (`cover`):

| State \ Event | new track key | `CoverReady` own op | `CoverReady` old op | `CoverFailed` own op | `Media(CoverRetry)` | same key, new cover named |
| --- | --- | --- | --- | --- | --- | --- |
| `None` | decode, `Asking 0` | not possible | dropped | not possible | not armed | decode, `Asking 0` |
| `Asking n` | cancel, decode, `Asking 0` | `Ready` | dropped | n < 4: arm retry; else `None` | decode, `Asking n+1` | cancel, decode, `Asking n` |
| `Ready` | cancel nothing, `None` then decode, `Asking 0` | not possible | dropped | not possible | not armed | decode; on `Ready` replace, on fail keep |

**Sleep timer** (`sleep`):

| State \ Event | pick length | pick Off | `Media(Sleep)` | `Resumed` past end | `MediaControls` off |
| --- | --- | --- | --- | --- | --- |
| `Off` | `Running` | stays | not armed | nothing | stays |
| `Running` | new end, `Running` | disarm, `Off` | pause if playing, `Off` | fires once, `Off` | disarm, `Off` |

**Call pause** (`call_pause`):

| State \ Event | call starts, player plays | call starts, nothing plays | `Playing` within 1 s | user play or other player | call ends | setting off |
| --- | --- | --- | --- | --- | --- | --- |
| `None` | pause, `Paused` | stays | stays | stays | stays | stays |
| `Paused` | stays (one call) | stays | ignored | `None` | play if still paused, `None` | `None` |

**Lyrics** (`lyrics`):

| State \ Event | track change | `Found` | `NotFound` | `Failed` | `Media(LyricsRetry)` | switch off |
| --- | --- | --- | --- | --- | --- | --- |
| `Off` | stays | not possible | not possible | not possible | not armed | stays |
| `Looking` | cancel, new lookup | `Shown` | search, or `None` after search | search, or arm retry once | not armed | cancel, `Off` |
| `RetryAt` | disarm, new lookup | not possible | not possible | not possible | lookup, `Looking` | disarm, `Off` |
| `Shown` | new lookup, `Looking` | not possible | not possible | not possible | not armed | `Off` |
| `None` | new lookup, `Looking` | not possible | not possible | not possible | not armed | `Off` |

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| M1 | player reading fails | the last shown player | last snapshots | next event; the next reading is complete |
| M4 | cover too large, broken, slow, a link or pipe on Linux | no cover, `#262628` square, no wash | track and texts | at 350, 900, 1800, 3500 ms; Linux after 3 s at the earliest |
| M4 | web cover refused or behind a proxy | no cover | | next track |
| E1 | sound cannot be read | bars bounce | | 0.5 s, 1 s, … at most every 5 s |
| V2 | sound server gone (Linux) or no `libpulse.so.0` | no pop-out; slider pale | last level | 2 s, doubling, at most 30 s apart, without end |
| O3 | system refuses the output | old output stays ticked, a message in the open notch | old default | when the user picks again |
| B3 | connect, disconnect or radio fails | "Can't …" with the name | old state | when the user clicks again |
| X1 | sound system not reachable | "This system doesn't let other apps change an app's volume." | | next opening, or the next change event |
| L3 | service or network error | no card | cache untouched | once, while the track plays |
| P4 | player cannot be raised | peek "Can't open <player>" | | next click |
| K1 | a key is held by another program (Linux) | the settings page shows how many of seven | the other keys | next time the switch is turned on |
| N1, N2 | no sound file and no player program (Linux) | silence | | next sound |

Every failure goes to the log as one `Log` effect with an error code (`storage.md`); no text of a title, lyric or device
name goes into a log (architecture 9.3). Nothing in this area writes to disk, so a full disk changes nothing here.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Merge of player events | 120 ms after the last, at most 1 s after the first | MED-004 |
| Unchanged position | under 500 ms difference, same length | MED-004 |
| Cover asks | 350, 900, 1800, 3500 ms | MED-005 |
| Cover size | 8 MiB, 8192 px a side, 32,000,000 pixels | MED-005 |
| Cover time | Windows 10 s; Linux file 6 s, retry after 3 s; web 6 s and 8 MiB | MED-005, MED-031 |
| Wash fade | in 700 ms sine, out 500 ms linear | MED-006 |
| Equalizer | 40 ms frame, 10 ms blocks, retry up to 5 s, device switch 1.5 s | MED-008 |
| Progress tick, volume read | 500 ms while open | MED-010, MED-014 |
| Volume pop-out | 1.6 s after the last change | MED-013 |
| Linux reconnect | 2 s first, at most 30 s apart | MED-013 |
| Mixer | 150 ms merge, 35 ms drag, 6 rows | MED-016 |
| Lyrics | 64 cached tracks, 1.5 s and 12 s match, 5 s short length, 8 s, 512 KiB, 2..2000 lines, 60 ms frame, 120 ms early, 88 %, 400 ms | MED-022, MED-023 |
| Sleep timer | 15, 30, 60 min; label 15 ms after the minute | MED-024 |
| Call pause | late `Playing` ignored for 1 s | MED-025 (*proposal*: the chapter says "right after pausing") |
| Bluetooth peek | waits for the level up to 10 s | MED-021 (*proposal*: the chapter says "a few seconds") |
| Low battery | 20, 10, 5 %; device 15 % | MED-020, MED-021 |
| Alarm beeps | 3 x 880 Hz, 0.12 s, 0.10 s apart | MED-026 |
| Chime for a call | every 3 s | MED-026, CAL-013 |

All timer entries of this area are disarmed while their cause is absent; at rest with nothing playing this area has no
entry (`events-and-effects.md`, *Scheduler entries at rest*).

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Players | system media sessions; current player first | MPRIS over D-Bus; the shown one stays among equals |
| App name | fixed table, else app id | player's name, else bus name |
| Cover | from the system, 10 s | file, `data:` or HTTPS address (MED-031) |
| Sound reading | loopback of the volume's device | 8 kHz mono through `libpulse.so.0`; without it: bounce |
| Volume | the device's own level | loudest channel, max 100 %; without `libpulse.so.0` no volume, slider pale (LNX-001 decides hiding) |
| Keys | hook; passes keys on in fullscreen, while hidden and without output | X11 grabs; kept in fullscreen; hidden without X11; "N of 7" |
| Output | three roles set | default sink; moving running sounds is up to the server |
| Mixer | program file description as name | process id needed; PNG icons; without the library the "not possible" text |
| Bluetooth | only sound devices connect; settings entry | any device; first adapter; no settings entry |
| Battery | system battery status | UPower or `/sys`; average, no mouse battery |
| Alarm | `Alarm01.wav` or exclamation | freedesktop sound or three beeps |
| Raise player | where the session allows | only players that say they can be raised |

The platform traits are `MediaControl`, `AudioControl`, `AudioStreams`, `Power`, `Bluetooth` and `Keyboard`
(architecture 6.1). A missing ability is a capability `Missing(reason)` or `Limited(what)`; the core hides or explains it
(architecture 6.2). System calls are in `platform-windows.md` and `platform-linux.md`.

## Tests

Core tests feed events and check effects and views, with a test clock; no real player, sound or network.

| Test | Proves |
| --- | --- |
| T1 choice tables, both systems | MED-002 all four lines, MED-003 both lines |
| T2 ten events in 100 ms; one every 50 ms; a position that runs as expected | MED-004 |
| T3 cover late, browser title before picture, 20 MB cover; Linux pipe and link (real files in a temp folder) | MED-005 |
| T4 vectors for wash and accent (white, black, grey, red), computed by an independent script | MED-006, MED-007 |
| T5 silence falls to 0.22; no `Loudness(on)` while open, stopped, failed or behind Focumon | MED-008 |
| T6 open notch views, paused player, "Media controls" off | MED-009, MED-030 |
| T7 "1:30" / "-2:30"; one seek on release; Linux without track id | MED-010 |
| T8 repeat cycle, hidden shuffle keeps space | MED-011 |
| T9 clock bar without player | MED-012 |
| T10 pop-out at 40 %, none for Holm's slider, Linux 60/30 shows 60, reconnect within 35 s after 5 min | MED-013 |
| T11 slider at 30 % unmutes; balance kept | MED-014 |
| T12 41 → 42; fullscreen, hidden, no output on Windows; "N of 7"; switch off releases all | MED-015 |
| T13 three sounds one row; eight apps six rows; drag then close; no library text; device change | MED-016 |
| T14 one output no button; pick changes; refusal keeps the mark; slow answer does not block | MED-017 |
| T15 failed connect, Linux radio refusal, battery after connect, Windows mouse not clickable | MED-018 |
| T16 average 71 %; no computer battery with a mouse; one reading at a time; "MX Keys" and "MX Master 3"; chip appears | MED-019 |
| T17 21 → 19 → 18; 21 → 9; start at 8 % | MED-020 |
| T18 connection peek once; 16 → 15 red; no events, no work | MED-021 |
| T19 9.9 s and 9.8 s; seven words at 12 s; plain lyrics no card | MED-022 |
| T20 the three cleaned titles; 184/220 for 180; none for 230; 503 then success; help text | MED-023 |
| T21 15 min once; moon switch; 30 replaces 15; sync hides the moon; wake after the end | MED-024 |
| T22 pause and resume; paused before; play during the call | MED-025 |
| T23 Linux three beeps WAV; chime once for an offer | MED-026 |
| T24 counter once, not on resume; activity with "Spotify" | MED-027 |
| T25 click raises and closes; failure peek | MED-028 |
| T26 second click closes for all three menus | MED-029 |
| T27 refused web cover addresses (no request leaves); HTTPS cover shown with a local test server | MED-031 |

Needs a real system, in the platform test jobs: player sessions and MPRIS, loopback and PulseAudio streams, default
output change, Bluetooth connect, key grabs under X11, raising a player, playing sounds. These use test players and never
real user data; T27 and T20 use a local server, never lrclib.net.

## Not in this document

- Size, priority and closing of the pill, pop-out and peeks: `notch-cards.md`. Springs and frames: `motion.md`.
- Cover-colour designs and the ice colours: `look.md`, `winter-and-verity.md`.
- Proxy, address rules and certificate check of `FetchCover` and `FetchLyrics`: `dialler.md`; the lrclib request and
  answer bytes: `formats-neighbours.md` 7.
- System calls behind each trait: `platform-windows.md`, `platform-linux.md`.
- How a call is recognised: `streams-and-calls.md` (CAL-026). Quiet hours: `notifications.md`.
- Achievements and activity sharing: `hub.md`, `friends.md`.
- Handing memory back after music stops and the 60 s Bluetooth poll are not built (chapter *Not carried over*).
- Left open: whether Holm's own video calls pause music (CAL-027); a switch for low-battery peeks (NTF-023).
