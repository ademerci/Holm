# Media

Conflicts for the planner:

1. **Behaviour described twice, with two owners.** MED-006 and MED-007 are also DSN-008 and DSN-029 (owner `look.md`);
   MED-012 is also TLA-012 (owner `tools.md`); MED-019, MED-020 and MED-021 are also NTF-023 and NTF-024 (owner
   `notifications.md`); MED-025 is also CAL-027 (`streams-and-calls.md`); MED-026 is also TLA-033. This document builds
   each of them once, in the `Media` area, and the other owners refer here. That includes the battery and device peeks
   and the pause for calls.
2. **Where the 120 ms merge runs.** Architecture 4.1 puts it into the backend. MED-004 also asks that two readings never
   overlap and that a failed reading makes the next one read everything. This document keeps the merge in the backend
   (step M1) and the comparison in the core (step M3), as architecture 4.1 says.
3. **Cover limits.** Architecture 8.5 names 10 MB and 1024 px for pictures of `holm-media`. A cover follows MED-005
   (8 MiB, 8192 px, 32,000,000 pixels).
4. **Message shapes.** The platform documents name some messages differently. *Inputs and outputs* below is the core's
   list (`events-and-effects.md`: each area's messages stand in its owning document); the backends report in these shapes.
5. **Paused and stopped players.** MED-002 ranks "a player that has a track" or "the current one" next after a playing
   one, without telling paused from stopped. MED-009 wants the player shown for any paused player. M2 therefore ranks a
   paused player above a stopped one, so that a stopped one never hides a paused one.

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
| `system` | `Windows` or `Linux`: a value the program hands to `Core::new` (chosen there by `cfg`). Every rule below that names a system reads it, so the core has no `cfg` and both tables are tested on either system | given at start |
| `players` | the last snapshot per player (see `PlayerSnapshot` below) | empty |
| `chosen` | id of the chosen player (M2), in any status, or none | none |
| `pressed` | play or pause shown before the player confirmed it (P3) | none |
| `track` | the track key of the shown player: (app, title, artist) after text cleaning, and the time of the change | none |
| `counted` | per player id, the last track key counted as a song (M6) | empty |
| `cover` | `shown: Option<CoverPictures>`, `op: Option<OpId>`, `url: Option<text>` (the web address of the running step: set with a `FetchCover` and kept through its `DecodeCover`), the newest `CoverRef`, the next ask (1 to 4) | all none |
| `web_covers` | by address, the last 8 pictures loaded from web addresses, decoded (`CoverPictures`; *proposal*), and `web_failed`: the addresses that gave no picture in this run | empty |
| `lyrics_cache` | up to 64 entries: (title, artist, album, length) → `Found(lines)` or `NotFound` | empty |
| `lyrics` | `Off`, `Looking { op, phase: Exact or Search, exact_failed }`, `RetryWait`, `Shown(lines)`, `Nothing`; and whether the one retry of this track is used | `Off` |
| `volume` | level 0..1 or unreadable, muted | unreadable |
| `outputs` | list of outputs with id, name, kind, current | empty, then last known |
| `message` | failure line of the open notch (O3, B3), or none | none |
| `mixer` | page open or closed, rows (not read yet, unreachable, or a list), drag in progress, rows held back during the drag | closed |
| `drag` | the slider being dragged (volume, progress with its position, or a mixer row), the time of the last level sent and a level not yet sent | none |
| `bluetooth` | radio (none, on, off), paired devices with link and battery, a reading in progress, a further reading asked | none |
| `device_peeks` | connected devices still waiting for a battery level, with the time of the connection | empty |
| `power` | level (none without a battery), plugged in, last level seen | unknown |
| `pending` | per `OpId` of a command still unanswered: player command (the player), raise (the player's name), output choice (the output's name), connect or disconnect (id, name, which), radio (on or off) | empty |
| `connect_wait` | the connects answered ok whose device is not yet reported connected: id, name, time limit (B3) | empty |
| `keys` | the set of keys Holm asked for; Linux: how many it got | empty |
| `sleep` | `Off` or `Running { end: Wall, length }` | `Off` |
| `call_pause` | `None` or `Paused { player, at }` | `None` |
| `equalizer` | curve, curve history (one value per 10 ms block, the last 13), peak, four bar heights, `Sound` or `Bounce` | `Sound`; bars 0.45, 0.85, 0.6, 0.75 |

Decoded pictures are `PixelsId` handles (`view-models.md`, view rule 4): the state holds the handle, not bytes, and a
picture is freed with its last holder, so no release effect and no `discard` function is needed. Open menus are page state
of the UI (`view-models.md`); the core does not track them.

## Inputs and outputs

All messages are variants of `media::Event`, `media::Effect`, `media::Intent` and the view updates of the `Media` area
(`events-and-effects.md`, *The four top types*). This list is the one the program's conversion file and both backends
follow. An effect that answers later carries a fresh `OpId`; its answer carries it first. `id` of a player, an output,
an app or a device is an opaque text of the backend.

`PlayerSnapshot`: `id`, `app_name`, `title`, `artist`, `album`, `length: Option<Ms>`, `position: Ms`, `at: Mono`,
`speed`, `status` (`Playing`, `Paused`, `Stopped`), the offered buttons, `can_seek`, `can_raise`, `is_current` (Windows:
the system's current player; Linux: false), `cover: Option<CoverRef>`. `id` on Linux is the bus name. On Windows it is the session's app id, with `#2`, `#3` for further sessions of the same app (`platform-windows.md` C.8). The offered buttons
are `play_pause` (Linux: `CanPlay` or `CanPause`), `previous` (`CanGoPrevious`), `next` (`CanGoNext`) (yes or no), `shuffle: Option<bool>` and `repeat: Option<Off, All or One>` (`Some`:
offered, with its state). `can_seek` on Linux is true only if the player can seek and names a usable track id. `at` is the moment `position` was true: the backend
turns Windows' "last updated" time into `Mono` (read time minus the age, never later than the read time); Linux uses the
read time. `CoverRef` is `Url(text)` (Linux: the address the player names) or `Revision(n)` (Windows: the player has a
picture; `n` rises each time the system reports new media properties).

**Events from the platform (target `Platform`)**

| Event | Meaning |
| --- | --- |
| `Players(Vec<PlayerSnapshot>)` | the merged reading of all players (step M1); also sent when a player quits |
| `PlayersFailed` | a reading failed; the next one is complete |
| `Cover(OpId, Option<CoverBytes>)` | answer to `ReadCover`: the encoded picture, at most 8 MiB, or none |
| `MediaCommandDone(OpId, ok)` | the player took or refused a command |
| `PlayerRaised(OpId, ok)` | answer to P4 |
| `Volume { level: Option<f32>, muted, cause: Read or Outside }` | `Read`: the first value, the value after a device change or a reconnect. `Outside`: another program or a system control changed it. Holm's own `SetVolume` and `SetMute` are not reported. `level` none: no output or not readable |
| `OutputsChanged(Vec<Output>)` | the outputs with the current one marked: after `ReadOutputs` and when the default or the list changes |
| `OutputChosen(OpId, ok)` | answer to O2 |
| `AppVolumes(Option<Vec<AppRow>>)` | `AppRow { app, name, level, muted, playing, icon: Option<Pixels> }`: the finished mixer rows (X2), after `Want(AppVolume, true)` and on each change; none: the sound system cannot be reached |
| `Loudness(f32)` | the RMS of one 10 ms block (E2), computed in the backend; bounded queue of 4, the oldest dropped |
| `LoudnessLost` | the sound cannot be read; the backend keeps trying (E4) |
| `BluetoothChanged` | a system notice: radio, devices, links or a battery may have changed. It carries nothing |
| `Radio(Option<bool>)` | radio present and on or off |
| `BluetoothList(OpId, Option<Vec<BtDevice>>)` | answer to `ReadBluetooth`; none: the reading failed and the last list is kept |
| `ConnectDone(OpId, ok)`, `RadioDone(OpId, ok)` | answers to B3 |
| `Power { percent: Option<u8>, charging, on_mains }` | computer battery (`percent` none: no battery), on each change and as answer to `ReadPower` |
| `MediaKey(key, repeat)` | a taken key was pressed |
| `MediaKeysHeld(n)` | Linux: how many of the seven keys Holm got |

**Events from jobs and the network**

| Event | Meaning |
| --- | --- |
| `CoverFetched(OpId, Option<CoverBytes>)` | answer to `FetchCover` |
| `CoverReady(OpId, CoverPictures)` | `CoverPictures { cover, wash, shade, accent, hash }` (C1, C2). `cover` is scaled down, never up, so that its shorter side is at most 174 px (*proposal*: 58 px at scale 3) |
| `CoverFailed(OpId, reason)` | refused or error |
| `LyricsReady(OpId, LyricsAnswer)` | `Found(lines of (time, text))`, `Nothing` or `Failed(kind)` of one request |

`Output { id, name, kind: Speakers, Headphones, Headset or Display, current }`. `BtDevice { id, name, kind, paired,
connected: Option<bool>, can_connect, battery: Option<u8> }` (`platform-windows.md`; Linux: `can_connect` true), `kind`
as the symbol list of MED-019 and *other*. `MediaKey`: `VolumeUp`, `VolumeDown`, `Mute` (the three *volume keys*), `Next`, `Previous`, `Stop`, `PlayPause` (the four *media keys*); `KeySet` is a set of them. `Command`: play, pause, next, previous, `Shuffle(bool)`, `Repeat(mode)`,
`Seek(Ms)`.

Names are cleaned as *one clean line* (`formats-basics.md` 7.3): title, artist and album at most 200, app, device and
output names at most 100 (*proposal*). Where 7.3 gives no result, the value here is the empty text.

**Facts from other areas** (same queue):

| Fact | From | Used for |
| --- | --- | --- |
| call started, call ended | `Calls` (CAL-026, and Holm's own calls, CAL-027) | A |
| `NotchOpened`, `Closed(how)`, `NotchVisibility(..)` | `notch-cards.md` | opening reads, open-only timers, K1 |
| `ClosedMediaShown(bool)` | `notch-cards.md` | "the pill shows" (E1, E3) means: this is true **and** the last `NotchVisibility` is `Shown`; a notch hidden for fullscreen or by choice shows no pill |
| `WinterColours(bool)` | `winter-and-verity.md`: December and `MediaColors`, on each change and once at start | C4 |
| `RunningLook { wash, accent, dark, instrument, .. }`, once at `Started` | `look.md` | whether the design has a wash, the running accent, the pill's corners (M5) |
| `PageShown(page)` | `notch-cards.md` | the mixer opens with `Tool(AppVolume)` and closes with any other page, also when the notch closes (X1) |
| `ShapeMoving`, `ShapeAtRest` | `motion.md` | E1 and E3 |
| `AnimationsInForce(bool)` | `motion.md` M8.4; wherever this document says "Animations" on or off, it means this value, not the stored setting | C3, E1, P1 |
| `SourceChanged(Timer(..))`, `SourceChanged(FocumonLive(..))` | `tools.md`, `tools-outside.md` (the same facts `notch-cards.md` hears) | E1: a running or paused timer, else a Focumon session, stands in the bars' place |
| settings changed | `Data` (also through the account, ACC-012) | |

Also `System::Capability` (`Volume`: `Missing` only where the system has no volume control at all; `Loudness`: `Missing`
counts as `LoudnessLost`, E4), `System::WorkerDied`, `System::Timer`, `System::Resumed` and `System::ClockChanged`.
`WorkerDied` ends each lost operation as its failure answer: cover `CoverFailed`, lyrics `Failed`, a Bluetooth reading
`BluetoothList` none, a command, raise, output choice, connect or radio "not ok".

**Intents** (`Event::Ui`): `Transport(Play|Pause|Next|Previous|Shuffle|Repeat)`, `SeekDrag(pos)`, `SeekRelease(pos)`,
`SeekClick(pos)` (`pos` 0..1 of the length), `LyricsLineClicked(i)`, `OpenPlayer`, `VolumeDrag(level)`,
`VolumeRelease(level)`, `MuteClicked`, `OutputPicked(id)`, `SoundSettings`, `BluetoothSwitch`, `BluetoothDevice(id)`,
`BluetoothSettings`, `SleepPicked(Off|15|30|60)`, `MoonSwitch`, `MixerDrag(app, level)`, `MixerRelease(app, level)`,
`MixerMute(app)`. A slider reports its final value as `...Release`, also when the drag is interrupted
(`widgets-and-text.md`, *Slider*).

**Menus.** The Bluetooth, output and moon menus are menus of `widgets-and-text.md`, built by the UI from the current view;
they send `Menu::Opened` and `Menu::Closed`, which keep the notch open (`notch-cards.md` 6.1). Opening and closing them
sends nothing to this area. A press on the button of an open menu closes it, and the same click does not open it again
(MED-029).

**Effects**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Want(topic, bool)` for `Media`, `Volume`, `Power`, `Bluetooth` | `Platform` | on from `Started`; `Media` stays on with `MediaControls` off (M6) |
| `Want(Loudness, bool)` | `Platform` | E1. The backend reads the output whose volume it reports and follows its changes |
| `Want(AppVolume, bool)` | `Platform` | while the mixer page is open (X1) |
| `MediaCommand(OpId, player, Command)` | `Platform` | play, pause, next, previous, shuffle, repeat mode, seek to a position |
| `ReadCover(OpId, player)` | `Platform` | the player's picture (M4) |
| `RaisePlayer(OpId, player)` | `Platform` | bring the player to the front (P4) |
| `SetVolume(level)`, `SetMute(bool)` | `Platform` | keep the balance (V3) |
| `ReadOutputs`, `ChooseOutput(OpId, id)` | `Platform` | O1, O2 |
| `SetAppVolume(app, level)`, `SetAppMute(app, bool)` | `Platform` | X3 |
| `ReadBluetooth(OpId)`, `SetRadio(OpId, on)`, `ConnectDevice(OpId, id, on)` | `Platform` | B1 to B6 |
| `ReadPower` | `Platform` | B4 |
| `Setting::Set(SleepTimer, bool)` | `Disk` | the moon switch (S2) |
| `OpenSettings(Bluetooth or Sound)` | `Platform` | Windows only (B2, O3) |
| `TakeKeys(set)` | `Platform` | K1; the empty set gives every key back. Windows: the take bits of the hook; Linux: a set that is not empty grabs all seven |
| `DecodeCover(OpId, CoverBytes)` | `Job` | C1 and C2 in `holm-media` |
| `FetchCover(OpId, url)` | `Net` | Linux web cover through the dialler, kind *named* (`dialler.md`) |
| `FetchLyrics(OpId, request: Get or Search)` | `Job` | the job builds the URL (`holm-tools`), asks lrclib.net through the dialler of `holm-net`, kind *fixed*, and parses the answer (`holm-tools`); `formats-neighbours.md` 7 |
| `Cancel(OpId)` | the original target | a lookup, read or decode no longer needed |

**View update** `ViewUpdate::Media(MediaView)`. All texts are finished (`view-models.md`, view rules); a member that is
`Option` is absent when its part does not show.

| Member | Fields |
| --- | --- |
| `pill: Option<..>` | `cover: Option<PixelsId>`. Present while M5 holds. The UI draws it when `NotchView` is in the media state, with `bars`; a timer or Focumon text in the bars' place comes from the views of `tools.md` and `tools-outside.md` |
| `player: Option<..>` | `cover`, `cover_right`, `title`, `artist: Option`, `third: Option`, `progress: Option<{ fraction, position, remaining, can_seek }>`, `playing` (the symbol), `previous`, `play`, `next` (enabled), `shuffle: Option<bool>`, `repeat: Option<Off, All or One>` (absent: invisible), `can_raise`, `moon: Option<{ label: Option, chosen: Option<15, 30 or 60>, off: Option, tooltip }>` |
| `lyrics: Option<..>` | `previous`, `current`, `next`, `after`: each `Option<{ line index, text }>`; `lit_words` of `current` |
| `clock_bar: Option<..>` | `cover`, `title`, `artist`, `playing`, `previous`, `play`, `next` (enabled), `can_raise` |
| `status` | `volume: Option<{ level: Option<f32>, muted }>` (none: no control; level none: pale); `outputs: Option<Vec<Output>>` (only with more than one); `bluetooth: Option<{ on, rows: Vec<{ id, name, symbol, ticked, battery: Option, tooltip, enabled }>, settings_entry }>`; `chips: Vec<{ id, symbol, name: Option, level, percent, colour: Normal, Red or Green, bolt }>`; `message: Option<{ text, settings_link }>` |
| `mixer: Option<..>` | while the page is open: `rows: Vec<{ app, name, icon: Option<PixelsId>, level, text, muted }>`, `note: Option<text>` (X4) |
| `colour` | `{ cover: Rgb, ice: Option<{ on_dark: Rgb, on_light: Rgb }> }` (C4) |
| `wash: Option<..>` | `{ picture: PixelsId, shade }` (C3) |
| `bars` | four heights 0..1 (E3) |

**Facts sent**

| Fact | To | When |
| --- | --- | --- |
| `SourceChanged(MediaPlaying(bool))` | `notch-cards.md` | "music plays" (M5) changes |
| `SourceChanged(PlayerShown(bool))` | `notch-cards.md`, `tools.md` | a shown player (playing or paused, M7 allows) appears or goes: main is the player, today hides |
| `SourceChanged(SliderDragged(bool))` | `notch-cards.md` | a volume, progress or mixer drag starts or ends |
| `MusicPlaying(bool)`, `VolumeLevel { level, muted }` | `winter-and-verity.md` | M6; each change of the known level |
| `NowPlaying(Option { title, artist, player })` | `friends.md` | M6 |
| `SettingsChanged([SleepTimer], User)` | `Data` first, as for every `Setting::Set` | the moon switch (S2) |
| `VolumeChanged { level, muted }` | `notch-cards.md` | a volume pop-out is due (V2) |
| `Popout(..)` | `notch-cards.md` | *Peeks* below |
| `CloseNotch { stay_closed: false }` | `notch-cards.md` | P4 |
| `SleepMenu(Option<{ left: Option<minutes>, chosen, moon }>)` | `notch-cards.md` | S2 |
| `KeysHeld(Option<n>)` | `hub.md` | K3 |
| the achievement and activity facts of M6 | `hub.md`, `friends.md` | M6 |

`notch-cards.md` takes `PlayerShown` as "media is known" (its main part) and `MediaPlaying` as "media plays"; there is no
third, combined `SourceChanged` variant, because `tools.md` hears `PlayerShown` alone and two facts already say both.

**Peeks.** Default length; none while the notch is open or hidden (`notch-cards.md`). Texts are catalogue texts. A peek's
look is `PeekLook { icon: Option, icon colour, text, value: Option, value colour, battery: Option<{ percent, charging }> }`.
Colours are ink unless named. The battery symbol is green with a bolt if `charging`, else red at 20 % or less, else ink.

| Peek | `PopoutKind` | Text, value | Icon, colours, battery |
| --- | --- | --- | --- |
| call pause | `Status` | "Music paused for the call" | pause |
| sleep started; ended | `SleepTimer` | "Sleep timer", "15 min"; "Sleep timer", "Music paused" | moon, orange at the start, dim at the end |
| player cannot be raised, Bluetooth failure, output refused | `ToolLine` | "Can't open <player>"; the texts of B3 and O3 | no icon (Bluetooth device: its symbol; no value) |
| charging; low battery | `Status` | "Charging", "NN%"; "Low battery", "NN%" | no icon; battery (`charging` in the first); value green; red |
| device connected; low device battery | `Status` | device name, "NN%" | device symbol; battery; value ink; red |

## Steps

### M. Players and the track

**M1. Reading (backend).** The backend merges player events: it reads all players 120 ms after the last event, and at
the latest 1 s after the first event of a burst. Two readings never overlap; an event during a reading causes exactly one
more reading after it. It sends `Players` with plain snapshots, or `PlayersFailed`.

App name on Windows, from the session's app id. (a) With a `!` (Store app, `package!app`): cut the package at its first
`_`; take the app part, or the package if the app part is `App` (any case); keep what follows the last `.`. (b) Without
`!`: the file name part of the id without `.exe`. (c) Look the result up, any letter case, whole name: `chrome` Chrome,
`msedge` Edge, `firefox` and `308046B0AF4A39CB` Firefox, `spotify` and `spotifymusic` Spotify, `zunemusic` Media Player,
`vlc` VLC, `opera` Opera, `brave` Brave, `discord` Discord, `applemusicwin` Apple Music, `tidal` TIDAL, `deezer` Deezer,
`amazonmusic` Amazon Music. (d) Not found: the result with a capital first letter; an empty id gives an empty name.
On Linux the player's
own name, otherwise the part of the bus name after `org.mpris.MediaPlayer2.` up to the next `.`, with a capital first
letter (empty rest: empty name). Linux artists: a list is joined with ", " without empty entries; plain text is taken as
it is. Lengths and positions in any number type are read; text is not a time. Windows: without an artist, the album
artist.

**M2. Choice (core).** The result is `chosen`, the *chosen player*, in any status; its app name, title and artist are the
cleaned ones. It is the *shown player* only while it plays or is paused. The pill, the open player, lyrics, sleep
timer and call pause speak of the shown player. Media keys, their "a player is known" (K1) and the clock's music bar (P5,
including its click to raise) speak of the chosen player. A player *has a track* if its cleaned title is not empty, whatever its status. Order of checks:
1. Players with an empty title are passed over if any player has a title.
2. Windows (`is_current`): the current player if it plays; else the first that plays; else the current one if paused; else
   the first paused; else the current one; else the first. If only players without a title are left, none is chosen.
3. Linux: a playing player before a paused one with a track, before any other with a track; among equals the one now
   chosen stays; else the first by bus name. If only players without a title are left, one that plays or is paused is
   chosen with an empty title; a stopped one is not.
4. A playing player always wins over a paused one, and a paused one over a stopped one.

**M3. Comparison.** The core cleans the texts (`formats-basics.md` text cleaning) and compares with the last snapshot of
the chosen player. Every member but `position` and `at` is compared exactly. The position counts as unchanged when the
length is equal and the position is less than 500 ms from the position the core computes (P2). The new snapshot is stored
in either case; nothing changed: no view update. After `PlayersFailed` the next reading is compared with an empty one for
the view only, so the whole view is sent again; `players` and `track` are kept, so the same track is no new track (no new
cover or lyrics lookup).

**M4. Track and cover.** The track key is (app, title, artist); another album alone is no new track. To *ask* for the
cover means: for `Url` with `https`, `FetchCover` (M4.5); otherwise `ReadCover`, also when the snapshot has no `CoverRef`
(a player may deliver its picture after the title without saying so; the answer is then none). The bytes that come back go to `DecodeCover` under a new `OpId`; `cover.op` always holds the number of the step
that runs.
1. New key: the shown picture is dropped at once, a running step is cancelled, the asks start again, the cover is asked
   for, and `Media(CoverRetry)` is armed (tolerance 0). One exception, here and in rule 3: a running `FetchCover` or
   `DecodeCover` whose `cover.url` is the very address that would be asked again is kept, and its result counts for the
   new track. `web_covers` and `web_failed` take the address from `cover.url`.
2. No picture yet: `Media(CoverRetry)` fires 350, 900, 1800 and 3500 ms after the track change. Each time, if no step
   runs, the cover is asked for with the newest `CoverRef`.
3. Same key, another `CoverRef`: a running step is cancelled and the cover is asked for again. The old picture stays
   until the new one is ready; if the new one fails, the old one stays. A decode with the same pixel hash changes nothing (the hash covers
   width, height and pixels of `cover`; it is never stored, so any non-cryptographic hasher does).
   This is how a late picture replaces a stale one (MED-005).
4. Limits, before decoding: 8 MiB, 8192 px on a side, 32,000,000 pixels; an incomplete picture is accepted. Formats:
   JPEG, PNG, GIF (first frame), WebP, BMP. Windows: a cover not delivered within 10 s is given up. Linux: a path is
   read only if it is a regular file (no link, folder or pipe); `data:` with base64 up to 8 MiB; reading ends after 6 s;
   a failed address is not read again for 3 s.
5. Linux web cover (MED-031): only `https`, no user name in the address, and its host passes the host rules of `storage.md` S12
   point 1 (dot in a name, no local ending; `dialler.md` step 4 applies them); `FetchCover` through the dialler as a *named*
   host (public addresses only, no redirect, 6 s, 8 MiB). A picture in `web_covers` is used without a request. An
   address in `web_failed` (no bytes, or bytes that `DecodeCover` refused) is not requested again in this run: asking does
   nothing. A cancelled request is not a failure. An address is requested again only after its picture left
   `web_covers`. Behind a proxy the cover stays empty (`dialler.md`).

**M5. Pill.** Closed pill: the cover at the left, 20x20 px, corners 5 px (instrument layout 3 px), cropped to fill the
square; four bars at the right; no title or artist. A paused player gives no pill. Size 220x32 and priority:
`notch-cards.md`. "Music plays" means: the shown player is `Playing` and M7 allows it; then `pill` is present and
`SourceChanged(MediaPlaying(true))` has been sent. What takes the bars' place (timer first, else Focumon) is decided by
`notch-cards.md` 1. Without a cover the square is ink `26` (`look.md` S4, DSN-011: it follows the design).

**M6. Facts for others.** A song counts (`Counted("songs", 1)`, HUB-024) when the shown player is `Playing` a track key
with a title that differs from the one in `counted` for that player; the key is then stored there. So pause and resume, and
switching back to a player on the same track, do not count; a track that arrives paused counts when it first plays.
`NowPlaying` goes to `friends.md` (O6) on every change of the shown playing track: title, artist and app name as `player`;
none while paused or without a shown player. The activity shows title and artist, or title and app name (FRD-014).
`MusicPlaying(bool)` goes to `winter-and-verity.md` on each change: the shown player is `Playing`. Verity also gets
`VolumeLevel` (DSN-022). All of these go on with "Media controls" off.

**M7. "Media controls" off** (`MediaControls`): the core treats the shown player as absent for every view of this
document: no pill, no equalizer (E1 stops), no cover colours, no player, no lyrics (L lookup stops), no moon and no
sleep-timer entry; a running sleep timer and a call pause are forgotten. Volume, mixer, keys, achievement and activity go
on. Switched on during music, the pill is back in the same batch.

### C. Cover colours

**C1. Wash** (in the job, `holm-media`): first `cover` is made from the decoded picture by the method below; then that
`cover`, not the original, is scaled to 24x24 for the wash, channels 0..1, transparent as
black (premultiplied). "Linear with mipmaps" is this (*proposal*): level 0 is the picture; each next level is half as wide
and high (floor, at least 1), each pixel the mean of its 2x2 block, in `f64` without rounding; lod = max(0, log2(max(width
/ 24, height / 24))); each target pixel is sampled bilinearly at its centre, edges clamped, in the levels floor(lod) and
ceil(lod), and the two are blended by the fraction of lod. C2 scales the same way to its size. Then three times a box blur across, then down, radius 2, edges repeated; gray = 0.2126 r + 0.7152 g + 0.0722 b; L =
mean gray before saturation; channel = gray + (channel - gray) x 1.35, limited 0..1, x 255, rounded half to even, fully
opaque; shade = 1 - 0.22 / max(L, 0.01), limited 0.25..0.8.

**C2. Accent** (same job): scale to 16 wide and round(16 x h / w) high, limited 1..64, same method; per pixel sat =
(max - min) / max (0 for black), weight = 0.02 + sat² x max / 255; weighted mean colour to hue, saturation, value (all in `f64` until the final cut);
saturation below 0.18 gives (235, 235, 240); else saturation = min(s x 1.15, 0.8), value 1, back to RGB on a 0..1 scale (the
channels are v, v(1 - s), v(1 - s f) and v(1 - s(1 - f))), then x 255, bytes cut off; pure red gives (255, 50, 50).

**C3. Wash and fade.** `wash` is present while there is a cover and music plays, or the notch is open with a player;
`Look` draws it only in cover-colour designs (`look.md` S9). A new wash fades in over 700 ms (sine, slowing down); none
fades out in 500 ms (linear); the fade is run by the UI (`motion.md` M10). A newer cover during the fade replaces the target; the
newest stays. "Animations" off: instant. The black layer is sent as `shade`, that of C1; the UI multiplies it by `LookView.shade` (`look.md` S9).

**C4. Colour.** `colour.cover` is the cover accent, white until a cover is there. `colour.ice` is set while the last
`WinterColours` is true: 35 % accent and 65 % ice, once with the ice `#C5E9F7` (`on_dark`) and once with `#286783` (`on_light`),
bytes cut off; without a cover the plain ice colours (`winter-and-verity.md`). Bars, progress bar, lit shuffle and repeat,
the volume bar of the pop-out while music plays, the lyrics card and the clock colour "Auto" use the ice colour that fits
the design if `ice` is set, else `cover` in cover-colour designs and the design accent in all others (the UI picks: it
knows the design). The status row slider: design accent, ink colour in cover-colour designs.

### E. Equalizer

**E1. When sound is read.** The core sends `Want(Loudness, true)` only while all hold: the pill shows, the shape is at
rest, "Animations" is on, `ReactiveEqualizer` is on, no timer (running or paused) and no Focumon session stands in the bars'
place, M7 allows music. When any of them
ends: `Want(Loudness, false)` in the same batch. At each start, curve, history and peak are reset (peak 0.02).

**E2. Level.** The backend computes, per 10 ms of sound, the RMS of the block (Windows: all channels together; Linux: of
an 8 kHz mono mix) and sends it as `Loudness`. While the stream is
open it sends one value for every 10 ms of time: a stretch for which the system delivers no sound (Windows loopback
delivers none while nothing plays) counts as 0. The core: v = RMS x 4, limited 0..1, not finite gives 0; peak = max(v,
peak x 0.995, 0.02); level = 0 if v < 0.0005, else (v / peak)^0.8; the curve moves 0.7 of the way up or 0.15 down.

**E3. Bars.** While the pill shows, the shape is at rest, "Animations" is on and no timer or Focumon session stands in the
bars' place, `Media(Equalizer)` fires every 40 ms (tolerance 0); this is the only equalizer entry, and otherwise it is
disarmed. Bar i shows the curve value 4 x (3 - i) blocks before the newest (40 ms per bar); the rightmost is newest. Target = 0.22 + 0.78 x curve; per frame a bar
moves 1 - e^(-18 dt), dt limited 0.001..0.1 s; drawn height limited 0.05..1. Bars 3 px wide, 14 px high, radius 1.5,
2 px apart, from the middle. Bounce (setting off or after `LoudnessLost`): low + (1 - low) x (0.5 - 0.5 cos(pi t / s)),
low 0.3, 0.4, 0.25, 0.35, s 0.42, 0.55, 0.37, 0.49 s, t from the moment the bounce
timer was last armed (mode or E3 conditions newly met), same smoothing. Animations off or
shape moving: 0.45, 0.85, 0.6, 0.75 and no timer.

**E4. Errors and device change.** Only the backend retries. After `LoudnessLost`, or `Capability(Loudness, Missing)`
(which changes no `Want`), the bars bounce (`Bounce` stays through `Want(Loudness, false)` and `true`); the backend tries again
(Windows: after 0.5 s, 1 s, 1.5 s and so on, at most every 5 s; Linux: the reconnect of V2). The first `Loudness` after
that switches back to `Sound`. A new default output is followed by the backend, on Windows within 1.5 s.

### P. Player

**P1. Open notch.** With `MediaControls` on and a shown player (playing or paused; a stopped one does not count) the open
notch shows the player
instead of clock and today cards (`SourceChanged(PlayerShown)`): cover 58x58 (radius 12, instrument 4), title 15 with "…", artist 13 (hidden if none),
third line "Album · App" or the one that exists (11); no cover: note symbol 22. Clock with date at the upper left,
weather beside the moon. Cross-fade 220 ms opacity and 10 px slide in 360 ms, instant with "Animations" off. While a
weather place is chosen the player steps aside. The start page can put the cover on the other side of the text
(OVL-034); `cover_right` carries that choice and is true when
`HomeSwapped` names `main` (`notch-cards.md` 10). The moon (S1) is part of the player, so without a player there is none. With
`ShowVerity` on, the head row ends in Verity's seat, 44 px wide and at least 32 px high (`winter-and-verity.md` V2). The UI knows this from `DecorView.verity_room` (`winter-and-verity.md`, *Inputs and outputs*).

**P2. Progress.** Position now = `position` + (now - `at`) x speed (speed ≤ 0 counts as 1), limited 0..
length, only while `Playing`. `Media(Progress)` every 500 ms while the notch is open (tolerance 0). Format `m:ss` or
`h:mm:ss` (the longer form from one hour, chosen for each of the two texts alone; seconds cut off, not rounded; remaining
is length minus position, then cut), remaining with "-". Hidden when the length is unknown or ≤ 1 s. Bar 4 px, 7 px under the mouse and while
dragging. `SeekDrag` moves only `progress.fraction` and freezes position updates; `SeekRelease` (also a lost mouse) or `SeekClick` sends one
`MediaCommand(Seek)`. After it the bar shows the computed position again, so it may stand at the old place until the player
reports. A new track key during a drag ends the drag and sends no `Seek` (*proposal*). No drag when the player cannot seek; on Linux also when it names no usable track id.

**P3. Buttons.** Shuffle 34, previous 42, play/pause 46, next 42, repeat 34 px. Repeat cycles off, all, one, off. The
play symbol flips at once: `pressed` holds the new state until the next reading of that player or a
`MediaCommandDone(ok: false)`; either one redraws the symbol from the player's state, also when nothing else changed. Previous, play, next recoil 0.90 to
1 in 280 ms; when not offered they are at 30 % and do nothing. Shuffle and repeat not offered: invisible, space kept.
Windows player without a list of controls: play/pause works. Linux player that does not say `CanControl`: controllable.

**P4. Open the player** (MED-028). A click on cover, title or artist (also in the clock's music bar) sends `RaisePlayer` and
closes the notch (in the clock's music
bar the player meant is the chosen one, in any status). The cover has the tooltip "Open the player", cover and title a hand cursor. `PlayerRaised` not ok: peek "Can't open <player>". Where the platform reports that the player
cannot be raised (`can raise` false), no hand cursor and no click.

**P5. Clock music bar** (MED-012). Shown if `ClockShowMedia` and `MediaControls` are on: cover 38x38, title, artist,
previous, play/pause, next. No chosen player (M2): "Not playing" / "No active media", buttons do nothing. No title: the app
name, or "Playing" without one. No artist: the app name (also when there is no title), and no second line if that is empty.

### V. Volume

**V1. Source.** One output: the system default for music. Windows: the level Windows keeps for the device. Linux: the
loudest channel, above 100 % shown as 100 %. The equalizer (E1) reads the same output.

**V2. Pop-out.** The core sends the fact `VolumeChanged` to `notch-cards.md` for a `Volume` with cause `Outside` and for a
volume or mute key that Holm handles (K2), with the level it sets. Never for cause `Read` (start, device change,
reconnect) and never for Holm's own slider. `notch-cards.md` owns the view: symbol, bar and "NN%" or "Muted" (bar at 0),
1.6 s after the last change, a pulse on a further change, nothing while hidden by choice or fullscreen, the 218x34 display
in the open notch when the status row is hidden, and what ends it. Symbols: muted or below 0.5 %, below 34 %, below 67 %,
above. Linux sound server gone: the backend connects again after 2 s, doubling, at most 30 s apart, without end.

**V3. Slider.** Mute button and 84 px slider; `VolumeDrag` sends `SetVolume` while dragging, at most one every 35 ms
(`Media(Drag)` sends the last level not yet sent), `VolumeRelease` sends the final one; balance is kept, and
`SetMute(false)` goes out when moved above 0 while muted. The core takes every value it set (slider, keys, mute button) as
the new level or mute state at once. Muted: the
slider stands at 0. `Volume` events keep it current while the notch is open. No output, or a sound server that
cannot be reached (`level` none): the slider is pale (35 % opacity), button and slider stay. `Volume` capability `Missing`
(Linux without `libpulse.so.0`, LNX-001): `status.volume` is absent.

### K. Keys

**K1. When taken.** `NotchOnlyPopups` on and the last `NotchVisibility` not `HiddenByChoice` (a notch opened by the
shortcut is `Shown`); the core sends `TakeKeys(set)` on each change.
Windows: volume keys (with mute) while an output is readable, media keys only while a player is chosen (M2), nothing while hidden for a
fullscreen app. Linux (X11 only, `DISPLAY` set; otherwise the switch is hidden): all seven grabbed, each also with Caps
Lock and Num Lock, kept in fullscreen (decision MED-015 a). Switch off or notch hidden by choice: `TakeKeys(empty)`.

**K2. Actions.** Volume up or down: mute off, then the next even percent above or below the current level rounded to a
whole percent (41 → 42 up, 40 down; 42 → 44 up), limits 0 and 100 (level none: nothing happens and no pop-out); mute toggles; next, previous, play/pause to the chosen
player (play/pause sends `Pause` if it plays, else `Play`; a command whose button the player does not offer is not sent);
stop pauses it. Repeats arrive with `repeat` set and act the same.

**K3. Report.** `MediaKeysHeld(n)` with `n` below seven sends `KeysHeld(Some(n))` to `hub.md`, which shows under the switch
"Holm got {n} of the 7 keys. The others are held by another program." (*proposal* for the words); seven, or the switch
off, sends `KeysHeld(None)`. A refused key never ends Holm.

**K4. Text.** The switch's help text is "Replaces the system volume and media pop-ups.", in all six languages without the
name of a system.

### X. Mixer

**X1.** The tool "Volume per app" (`AppVolume`) opens the page. `PageShown(Tool(AppVolume))` sends
`Want(AppVolume, true)`. Any other page or `Home` (also sent when the notch closes) sends a level not yet sent, then
`Want(AppVolume, false)`, and drops the rows. Before the first `AppVolumes` the page is empty, without a note. The backend
reads a burst of changes once, 150 ms after the last, and follows a change of the default output (it sends the rows of the
new device). The core writes every level and mute it sends (X3) into its own row at once, so it does not matter whether a
backend reports Holm's own changes. Rows that arrive during a drag are held; on `MixerRelease` they are applied and then
the released level is written over the dragged row.

**X2. Rows.** The backend's pure part builds the rows by these rules. One per program file, letter case ignored; unknown
files apart. Level = loudest of its sounds (Linux: a sound's level is its loudest channel, as for the output, V1); muted only if all are.
Name: first given name, else (Windows) the file description, else the file name without `.exe`; a Windows name beginning
with "@" is not used. Playing first, then by name, at most 6. Left out: system sounds, ended sounds, Holm itself; Linux:
sounds without a process id. Icon shown at 22 px; Linux icons PNG, 48 px first, names with a path refused.

**X3. Changes.** `MixerDrag` sends `SetAppVolume` at most once every 35 ms (`Media(Drag)` as in V3); `MixerRelease` and
closing the page send the last one; a change goes to all sounds of the app.
Linux keeps each sound's left/right balance (LNX-015). A click on the icon toggles mute (tooltip "Mute" / "Unmute"). A
muted app at 35 % icon opacity, dimmed slider; dragging it shows the percentage and then "Muted" again.
A row's `text` is the level as a whole number with a space before the sign ("62 %"), or "Muted".

**X4. Texts.** Empty list: "No app is playing sound right now." `AppVolumes(none)`, also on Linux without
`libpulse.so.0`: "This system doesn't let other apps change an app's volume."

### O. Output device

**O1.** The button shows only with more than one output, with the current output's symbol (speakers, headphones,
headset, display) and its name as tooltip. The notch opens at once with the last known list; `ReadOutputs` goes out at
each opening; `OutputsChanged` may add or remove the button and the height follows. A list that arrives after the notch
closed is only kept. A second click closes the menu (*Menus*).

**O2.** The menu lists the outputs (names cut at 260 px) with a mark at the current one and keeps the notch open. Picking
the current one does nothing; another sends `ChooseOutput`. Windows sets all three default roles; Linux the default sink.
With `ChooseOutput` `Missing` the button and menu stay, and a pick is answered not ok (O3).

**O3.** `OutputChosen` not ok: mark and symbol stay at the old device and the failure line shows: "Can't switch to <name>"
(*proposal* for the words). On Windows the line carries "Sound settings"; a click sends `OpenSettings(Sound)` (WIN-017).
An answer that comes while the notch is closed is a peek with the same text, without the settings link (as B3).

**The failure line** (O3, B3) is one line of text in the status row of the open notch (*proposal* for the place). It
goes after 5 s (`Media(Message)`), with a newer failure, or when the notch closes.

### B. Bluetooth and batteries

**B1. Button.** Only if `Radio` says a radio is there; pale with tooltip "Bluetooth is off" when off. The menu opens at once
from the last known list (*Menus*), so there is no listing to wait for, and it goes with the notch. `ReadBluetooth` goes out on `Started`, on each opening of the notch and on each `BluetoothChanged`. Only one reading
runs; a notice during a reading causes exactly one more after it. A reading that answers none changes nothing and ends the
reading like any other.

**Connected.** `connected: None` (the system does not say) counts as connected for chips and peeks, and as not connected
in the menu (no tick, "Connect"). "A device connects" means: it was `Some(false)` or not listed in the reading before and
is now `Some(true)` or `None`.

**B2. Menu.** Switch "Bluetooth"; paired devices, connected first and ticked, then by name, with battery % if known,
tooltip "Connect" or "Disconnect", names cut at 220 px; "Bluetooth settings" (Windows only, `OpenSettings(Bluetooth)`).
Off: only switch and settings entry. No devices: "No paired devices". Windows: devices that are not sound devices are
greyed out and cannot be clicked, with tooltip "Connects by itself when it's on and nearby" or "Connected". Linux: the first adapter.

**B3. Commands.** A device click sends `ConnectDevice`, the switch `SetRadio`. An answer not ok shows the failure line in
the open notch, or a peek when closed: "Can't connect <name>", "Can't disconnect <name>", "Can't turn Bluetooth on",
"Can't turn Bluetooth off". After a link change the system's notice brings devices and batteries.
A connect answered ok only says that the system took the request. The core puts it in `connect_wait` and arms
`Media(Connect)` 10 s later (*proposal*). A reading with the device connected ends the wait. When the time is up and the
last list says `Some(false)`, the failure "Can't connect <name>" shows as for an answer not ok; with `None` or `Some(true)`
nothing shows. A device no longer listed shows nothing either. A new connect click on the device replaces its wait; a
disconnect click removes it. One timer key holds one time: `Media(Connect)` is armed at the earliest limit still open,
handles every wait that is due, and is armed again for the next.

**B4. Chips.** In the status row: the computer battery (red `#FF453A` at 20 % or less; green `#30D158` with a bolt while
plugged in, also when full; green wins over red) and each connected device with a known battery (symbol, name up to 100 px, percent). The
notch opens with the last values. The computer battery is also read (`ReadPower`) on opening and, on a computer with a
battery, on each full minute (`Media(PowerRead)`, `Wall`, tolerance 5 s); a `Power` event updates it. "Plugged in" is
`on_mains`, not `charging`. An unchanged result redraws nothing; a device that two adapters list is two chips, each with
its own id, without error; chips
wrap and the notch grows. Symbols: Windows by class, then by the word lists of MED-019, keyboards before mice; Linux by
the BlueZ kind. Linux: several batteries give the average, half rounded up; a mouse battery is never the computer's.

**B5. Charging and low battery.** `on_mains` turns true: peek "Charging NN%" in green, also at 100 %. On battery, when the previous
reading was above 20, 10 or 5 % and this one is at or below it: one peek "Low battery NN%" in red with the real level.
Nothing at the first reading, on unplugging or when full; nothing without a battery. There is no switch (NTF-023).

**B6. Device peeks.** A device with a known battery connects: peek with symbol, name and level. A device that connects
without a level goes into `device_peeks`; `Media(DevicePeek)` reads again 2, 5 and 10 s after the connection, and the peek
shows as soon as a reading has the level. The answer of the reading asked at 10 s is the last one: without a level in it the
device is dropped (*proposal* for the three times). A device that disconnects or is no longer listed is dropped at once.
`Media(DevicePeek)` is armed at the earliest time still open of all waiting devices, serves all that are due, and is armed
again for the next. Level falls from
above 15 % to 15 % or less: the same line in red. Devices connected at the first reading: none. Both in one reading: only
the connection. Open notch: the chip changes instead.

Peeks in B3 to B6 go to `notch-cards.md`, which shows none while the notch is open or hidden.

### L. Lyrics

**L1. Lookup.** `Lyrics` on and `MediaControls` on, for the shown player's title and artist, also while closed: at each
track change, when the setting is switched on during a track, and once more if the length was unknown at the lookup and
becomes known. Cache key (title, artist, album, length in whole seconds); a hit is used without a request. Otherwise
`FetchLyrics(Get)` (title, artist, album, length; length left out if unknown or below 5 s).
Without a title or without an artist nothing is looked up and `lyrics` is `Off`. Switching off cancels and
removes the card.

**L2. Cleaning.** For the search: the cleaned title and the first artist (up to the first `,`, `;` or `&`). Remove a part
in round or square brackets starting with `feat`, `ft`, `remaster`, `remastered`, `live`, `deluxe`, `radio edit`,
`bonus track`, `explicit`, `clean` or `version`; remove from ` - ` on if `remaster(ed)`, `live`, `single version`,
`radio edit` or `feat` follows; any case; empty result gives the original. A plain scan, no backtracking (MED-023 "never
fails on a busy computer"). The exact rules and vectors are `formats-neighbours.md` 7.

**L3. Matching and errors.** Results with synced lyrics only: the first within 1.5 s of the length, else the closest
within 12 s; a result without a length matches perfectly; length unknown: the first. Parsing as `formats-neighbours.md` 7
(2 to 2000 lines, 512 KiB, 8 s). `Get` without synced lyrics, or `Get` failed: `Search`. *Nothing found* (404, or JSON without usable lyrics) and a failure
(another status, no answer, an empty, oversize or non-JSON body) are told apart as in `formats-neighbours.md` 7.1.
`NotFound` is cached only if `Get` and `Search` both answered without a failure. If one of them failed and no lyrics came, nothing is cached and the
whole lookup is made once more, 10 s later (`Media(LyricsRetry)`, *proposal*), if the same track is still chosen. The
settings help text of `Lyrics` names all that is sent: title, artist, album and length.

**L4. Current line.** A line is current from 120 ms before its time stamp. Words are the parts of the line between white
space. elapsed = position + 120 ms - the line's stamp;
gap = next stamp - this stamp (last line: track length - stamp, or 5 s if unknown). Words lit = ceil(n x elapsed /
(0.88 x max(gap, 400 ms))), at least 1, at most n. Example: ten words from 10 to 14 s at 12 s give 7. "•••" before the
first line: then `current` is "•••", `previous` is empty and `next`, `after` are the first two lines.

**L5. Card.** Previous (12.5), current (16.5 bold), next two (14 and 13 semibold), line height 1.24, 6 px apart, empty
lines hidden. `Media(LyricsFrame)` every 60 ms only while open, visible and playing. A click on the previous line or on one of
the next two sends `LyricsLineClicked` and, if the player can seek, one `Seek` to that line's time stamp; a click on the
current line or "•••" does nothing. Padding 14,12 and corners 14 (instrument 12,10 and 4), 1 px border. Lit words are ink; unlit words of the current
line ink `88`, the next line ink `78`, the previous and the one after ink `52` (Prism Glass: its dim colour for the first
two, its faint colour for the last). In cover-colour designs the background is a linear gradient from the top left to the
bottom right corner, from the colour of C4 (the ice colour if set, else `cover`) at alpha `46` to the same colour with each channel
halved at alpha `22`, border ink `18`. In other designs: Frutiger Aero and Prism Glass their action surface, instrument
layout none, else ink `14`; border: Frutiger Aero its edge colour, instrument layout the line colour, else ink `1C`.

### S. Sleep timer

**S1. Start.** Moon button (left or right click, the same menu, see *Menus*) or the right-click entry: "15 minutes",
"30 minutes", "1 hour", "Off (… left)". A pick sets `Running { end = now + length }` (a new pick replaces it) and arms
`Media(Sleep)` as `Wall`, `Once`, tolerance 0, and shows peek "Sleep timer / 15 min" (30 min, 60 min; none while open).

**S2. Display.** Moon orange `#FF9F0A`, minutes left rounded up ("29 min"; with 60 s or less "< 1 min"), tooltip "Pauses the
music in 29 min" (or "< 1 min"), menu entry "Off (29 min left)", entry "Sleep timer · 29 min", length ticked. Without a
running timer the moon has no label, its tooltip is "Sleep timer" and there is no "Off" entry. `Media(SleepLabel)` fires 15 ms after the shown minute changes.
`SleepTimer` switch (only in the right-click menu) shows or hides the moon at once, also after a sync; the entry and a
running timer stay. `MoonSwitch` sends `Setting::Set(SleepTimer, the other value)` and raises
`SettingsChanged([SleepTimer], User)`. The right-click menu is built by `notch-cards.md` 13: `Media` sends it the fact `SleepMenu` at
`Started` and whenever its content changes (also at each new minute label): none with
`MediaControls` off, else (minutes left rounded up, 0 meaning "< 1 min", or none without a timer; chosen length; moon switch); the entries send `SleepPicked` and
`MoonSwitch`.

**S3. End.** On `Media(Sleep)` (also fired once after `Resumed` or `ClockChanged` if past): if the shown player plays,
one `MediaCommand(Pause)` and peek "Sleep timer / Music paused"; otherwise nothing. `Off` after it.

### A. Pause for calls

**A1.** `PauseForCalls` and `MediaControls` on; a call starts (another app's, CAL-026, or a Holm call, CAL-027) and the
shown player plays and has an app name: `MediaCommand(Pause)`, `call_pause = Paused { player, at }`, peek "Music paused for the call". A
change of call app is still one call.

**A2.** A `Playing` report from that player within 1 s of `at` is ignored. `call_pause` is cleared by: Play sent by the
user through Holm (`Transport(Play)` or the play/pause key), the paused player reporting `Playing` after that second, or
another player changing to `Playing`. "Changing" means its snapshot in `players` was not `Playing` (or there was none), so
one that already played when the call began does not count.

**A3.** Call ends: if `call_pause` is set and that player is still paused, `MediaCommand(Play)`; then `None`. Switching
either setting off during the call clears it. Works with `Calls` off.

### N. Sounds

`Media` sends no sound effect and hears nothing for sounds: the area that has the cause sends `Play(Alarm)`,
`Play(Chime)` or `StopSound` (target `Sound`) itself (`tools.md`, `transfer.md`, `streams-and-calls.md`, which also own the
repeat while ringing and quiet hours). N1 and N2 say what the backends play.

**N1. Alarm** for a timer end and a due reminder: Windows `%WINDIR%\Media\Alarm01.wav`, else the exclamation sound; Linux
the first of `alarm-clock-elapsed`, `complete`, `bell` in the freedesktop theme, else three beeps of 880 Hz, 0.12 s each,
0.10 s apart
(22,050 Hz, 16 bit, mono, amplitude 0.35 of full scale, 5 ms fade in and out).

**N2. Chime** (`assets/incoming-file.wav`: the chime of 2.10.1, copied unchanged from the tag like the assets of
`look.md`; 16,000 Hz, 16 bit, mono, 0.36 s) once for a file offer and once for a phone file; for a ringing friend call every 3 s while it
rings, silent in quiet hours. Plays with system sounds off. Linux: a private temporary copy; the backend deletes it
when the player program ends and leaves none behind when Holm ends (MED-026); no player program: silent. No switch, no volume.

### State tables

**Cover.** `Empty`: no picture, no step. `Asking`: no picture, a step runs. `Shown`: picture, no step. `Replacing`:
picture, a step runs. "Ask" is the word of M4; a picture found in `web_covers` is shown at once (`Shown`). An ask that does nothing (an address in `web_failed`) leaves `Empty`, or `Shown` where a cell says `Replacing`; a step kept by M4 rule 1 stands for "cancel, ask". A snapshot whose `CoverRef` became none changes nothing. "Gone": no shown
player, or `MediaControls` off; it cancels a running step, drops the picture, disarms the retry and clears `track`.
So the next shown player, also the same one with the same track, is a new track key; so is `MediaControls` on with a
shown player.

| State \ Event | new track key | another `CoverRef` | bytes, own `OpId` | no bytes or `CoverFailed`, own `OpId` | `CoverReady`, own `OpId` | `Media(CoverRetry)` | any answer with an old `OpId` | gone |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Empty` | ask; `Asking` | ask; `Asking` | not possible | not possible | not possible | ask; `Asking` | dropped | stays |
| `Asking` | cancel, ask; `Asking` | cancel, ask; `Asking` | decode; `Asking` | `Empty` | show, disarm retry; `Shown` | stays | dropped | `Empty` |
| `Shown` | drop picture, ask; `Asking` | ask; `Replacing` | not possible | not possible | not possible | not armed | dropped | `Empty` |
| `Replacing` | cancel, drop picture, ask; `Asking` | cancel, ask; `Replacing` | decode; `Replacing` | `Shown` (old picture) | replace; `Shown` | not armed | dropped | `Empty` |

**Sleep timer** (`sleep`):

| State \ Event | pick length | pick Off | `Media(Sleep)` | `Resumed` past end | `MediaControls` off | `MediaControls` on | shown player gone |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `Running` | stays | not armed | nothing | stays | stays | stays |
| `Running` | new end, `Running` | disarm, `Off` | pause if playing, `Off` | fires once, `Off` | disarm, `Off` | not possible | stays |

**Call pause** (`call_pause`):

| State \ Event | call starts, player plays | call starts, nothing plays | `Playing` within 1 s | user play or other player | call ends | setting off | its player gone |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `None` | pause, `Paused` | stays | stays | stays | stays | stays | stays |
| `Paused` | stays (one call) | stays | ignored | `None` | play if still paused, `None` | `None` | `None` |

**Lyrics** (`lyrics`; "look up" = cache, else `Get` and `Looking`; "retry" = arm `LyricsRetry` and `RetryWait` if this
track's retry is unused, else `Nothing`). No shown player or `MediaControls` off acts as "switch off"; `MediaControls` on
as "switch on" (with `Lyrics` on); another shown player is a track change:

| State \ Event | track change | length becomes known | switch on | switch off | `Found` | `Nothing` | `Failed` | `Media(LyricsRetry)` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `Off` | `Lyrics` on: look up; off: stays | stays | look up | stays | not possible | not possible | not possible | not armed |
| `Looking` | cancel, look up | cancel, look up | stays | cancel, `Off` | cache, `Shown` | after `Get`: `Search`. After `Search`: cache `NotFound` and `Nothing`, or retry if `Get` failed | after `Get`: `Search`. After `Search`: retry | not armed |
| `RetryWait` | disarm, look up | disarm, look up | stays | disarm, `Off` | not possible | not possible | not possible | look up |
| `Shown` | look up | look up | stays | `Off` | not possible | not possible | not possible | not armed |
| `Nothing` | look up | look up | stays | `Off` | not possible | not possible | not possible | not armed |

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| M1 | player reading fails | the last shown player | last snapshots | next event; the next reading is complete |
| M4 | cover too large, broken, slow, a link or pipe on Linux | no cover, ink `26` square, no wash; a replacement that fails leaves the old picture | track and texts | at 350, 900, 1800, 3500 ms |
| M4 | web cover refused or behind a proxy | no cover | | the next address |
| P3 | player refuses a command | the play symbol goes back | player state | when the user clicks again |
| E1 | sound cannot be read | bars bounce | | by the backend, E4 |
| V2 | sound server gone (Linux) | no pop-out; slider pale | last level | 2 s, doubling, at most 30 s apart, without end |
| V2 | no `libpulse.so.0` (Linux) | no volume, no slider | | next start of Holm |
| O3 | system refuses the output | old output stays ticked, failure line | old default | when the user picks again |
| B1 | Bluetooth reading fails (`BluetoothList` none) | last values | last list | next notice or opening |
| B3 | connect, disconnect or radio fails, or a connect is not there after 10 s | "Can't …" | old state | when the user clicks again |
| X1 | sound system not reachable | "This system doesn't let other apps change an app's volume." | | next opening, or the next rows |
| L3 | service or network error | no card | cache untouched | once, 10 s later, same track |
| P4 | player cannot be raised | peek "Can't open <player>" | | next click |
| K1 | a key is held by another program (Linux) | the settings page shows how many of seven | the other keys | next time the switch is turned on |
| N1, N2 | no sound file and no player program (Linux) | silence | | next sound |

Every failure goes to the log as one `Log::Diag("media", what, number)` (`events-and-effects.md`), `what` one of
`player-read`, `cover`, `command`, `sound-read`, `output`, `bluetooth`, `lyrics`, `raise`, `keys`; no text of a title, lyric
or device name goes into a log (architecture 9.3). Nothing in this area writes to disk, so a full disk changes nothing here.

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Merge of player events | 120 ms after the last, at most 1 s after the first | MED-004 |
| Unchanged position | under 500 ms difference, same length | MED-004 |
| Cover asks | 350, 900, 1800, 3500 ms | MED-005 |
| Cover size | 8 MiB, 8192 px a side, 32,000,000 pixels | MED-005 |
| Cover time | Windows 10 s; Linux file 6 s, retry after 3 s; web 6 s and 8 MiB | MED-005, MED-031 |
| Wash fade | in 700 ms sine, out 500 ms linear | MED-006 |
| Equalizer | 40 ms frame, 10 ms blocks, queue of 4, retry up to 5 s, device switch 1.5 s | MED-008, WIN-018 |
| Progress tick | 500 ms while open | MED-010 |
| Failure line | 5 s | *proposal*; the length of a message in `notch-cards.md` |
| Volume pop-out | 1.6 s after the last change | MED-013 |
| Linux reconnect | 2 s first, at most 30 s apart | MED-013 |
| Mixer | 150 ms merge, 35 ms drag, 6 rows | MED-016 |
| Lyrics retry | 10 s | *proposal*; MED-023 says "after a pause" |
| Lyrics | 64 cached tracks, 1.5 s and 12 s match, 5 s short length, 8 s, 512 KiB, 2..2000 lines, 60 ms frame, 120 ms early, 88 %, 400 ms | MED-022, MED-023 |
| Sleep timer | 15, 30, 60 min; label 15 ms after the minute | MED-024 |
| Call pause | late `Playing` ignored for 1 s | MED-025 (*proposal*: the chapter says "right after pausing") |
| Bluetooth peek | reads again at 2, 5 and 10 s, then drops | MED-021 (*proposal*: the chapter says "a few seconds") |
| Connect wait | 10 s | *proposal*; MED-018 wants a failure for a device that is off |
| Low battery | 20, 10, 5 %; device 15 % | MED-020, MED-021 |
| Alarm beeps | 3 x 880 Hz, 0.12 s, 0.10 s apart | MED-026 |
| Chime for a call | every 3 s | MED-026, CAL-013 |

All timer entries of this area are disarmed while their cause is absent; at rest with nothing playing this area has no
entry except `PowerRead` on a computer with a battery (`events-and-effects.md`, *Scheduler entries at rest*).

## Windows and Linux

| Topic | Windows | Linux |
| --- | --- | --- |
| Players | system media sessions; current player first | MPRIS over D-Bus; the shown one stays among equals |
| App name | fixed table, else app id | player's name, else bus name |
| Cover | from the system, 10 s | file, `data:` or HTTPS address (MED-031) |
| Sound reading | loopback of the volume's device | 8 kHz mono through `libpulse.so.0`; without it: bounce |
| Volume | the device's own level | loudest channel, max 100 %; without `libpulse.so.0` no volume and no slider |
| Keys | hook; passes keys on in fullscreen, while hidden by choice, volume keys without output | X11 grabs; kept in fullscreen; hidden without X11; "N of 7" |
| Output | three roles set | default sink; moving running sounds is up to the server |
| Mixer | program file description as name | process id needed; PNG icons; without the library the "not possible" text |
| Bluetooth | only sound devices connect; settings entry | any device; first adapter; no settings entry |
| Battery | system battery status | UPower or `/sys`; average, no mouse battery |
| Alarm | `Alarm01.wav` or exclamation | freedesktop sound or three beeps |
| Raise player | the app behind the session, where one is found (`can_raise`) | only players that say they can be raised (`CanRaise`, `Raise`) |
| Bluetooth notices | device and radio notices; whether a falling battery level alone raises one is not measured, without one the 15 % line comes with the next notice | BlueZ signals, also for the level |

The platform traits are `MediaControl`, `AudioControl`, `AudioStreams`, `Power`, `Bluetooth` and `Keyboard`
(architecture 6.1). A missing ability is a capability `Missing(reason)` or `Limited(what)`; the core hides or explains it
(architecture 6.2). System calls are in `platform-windows.md` and `platform-linux.md`.

## Tests

Core tests feed events and check effects and views, with a test clock; no real player, sound or network.

| Test | Proves |
| --- | --- |
| T1 choice tables, both systems; app id table (Windows backend pure part) | MED-002 all four lines, MED-003 both lines |
| T2 backend merge with scripted signals (ten in 100 ms; one every 50 ms); core: a position that runs as expected | MED-004 |
| T3 cover late, browser title before picture, 20 MB cover (core and `holm-media`); Linux pipe and link (cover reader, real files in a temp folder) | MED-005 |
| T4 vectors for wash and accent (white, black, grey, red), computed by an independent script | MED-006, MED-007 |
| T5 silence falls to 0.22; no `Want(Loudness, true)` while open, stopped or behind Focumon; bounce after `LoudnessLost` | MED-008 |
| T6 pill content; open notch views, paused and stopped player, "Media controls" off | MED-001, MED-009, MED-030 |
| T7 "1:30" / "-2:30"; one seek on release; Linux without track id | MED-010 |
| T8 repeat cycle, hidden shuffle keeps space, refused play flips back | MED-011 |
| T9 clock bar without player | MED-012 |
| T10 fact at 40 %, none for `Read` or Holm's slider, Linux 60/30 shows 60, reconnect within 35 s after 5 min | MED-013 |
| T11 slider at 30 % unmutes; balance kept | MED-014 |
| T12 41 → 42; fullscreen, hidden, no output on Windows; "N of 7"; switch off releases all; help text in six languages | MED-015 |
| T13 three sounds one row; eight apps six rows (backend pure part); drag then close; no library text; rows of a new device | MED-016 |
| T14 one output no button; pick changes; refusal keeps the mark and shows the line; slow answer does not block | MED-017 |
| T15 failed connect, Linux radio refusal, battery after connect, Windows mouse not clickable | MED-018 |
| T16 average 71 %; no computer battery with a mouse; one reading at a time; "MX Keys" and "MX Master 3"; chip appears | MED-019 |
| T17 21 → 19 → 18; 21 → 9; start at 8 % | MED-020 |
| T18 connection peek once; late level; 16 → 15 red; no notices, no work | MED-021 |
| T19 9.9 s and 9.8 s; seven words at 12 s; plain lyrics no card | MED-022 |
| T20 the three cleaned titles; 184/220 for 180; none for 230; 503 then success; help text | MED-023 |
| T21 15 min once; moon switch; 30 replaces 15; sync hides the moon; wake after the end | MED-024 |
| T22 pause and resume; paused before; play during the call; Holm call | MED-025 |
| T23 Linux three beeps WAV; chime once for an offer | MED-026 |
| T24 counter once, not on resume; activity with "Spotify" | MED-027 |
| T25 click raises and closes; failure peek | MED-028 |
| T26 UI test: second click closes for all three menus and does not reopen | MED-029 |
| T27 refused web cover addresses (no request leaves); HTTPS cover shown: a test `wire` (`dialler.md`) answers the lookup with a public address and connects to a local test server whose test root certificate is on the runner (as `dialler.md` T7) | MED-031 |
| T28 | a failed Bluetooth reading does not block the next; `connected` none in chips and menu; connect answered ok, still off after 10 s | MED-018, MED-019 |
| T29 | `Loudness` `Missing` bounces; hidden notch reads no sound; mixer mute and release show at once | MED-008, MED-016 |
| T30 | two tracks with one web address: one request, kept while it runs; a failed address is not asked again | MED-031 |
| T31 | lyrics are looked up for the first track after start; after the player went and came back with the same track the cover and the card return | MED-005, MED-022 |
| T32 | a stopped player does not hide a paused one, both systems; two connect waits and two device peeks at once each end on time | MED-002, MED-009, MED-018, MED-021 |
| T33 | Windows loopback with nothing playing sends zeros and the bars fall (platform test job) | MED-008 |

Needs a real system, in the platform test jobs: player sessions and MPRIS, loopback and PulseAudio streams, default
output change, Bluetooth connect and notices, key grabs under X11, raising a player, playing sounds. These use test
players and never real user data; T27 and T20 use a local server, never lrclib.net.

## Not in this document

- Size, priority and closing of the pill, pop-out and peeks: `notch-cards.md`. Springs and frames: `motion.md`.
- A repeated volume reading every 500 ms while the notch is open (MED-014) is not built: both systems report each change,
  so the slider shows the same without the wake-ups.
- Cover-colour designs and the ice colours: `look.md`, `winter-and-verity.md`.
- Proxy, address rules and certificate check of `FetchCover` and `FetchLyrics`: `dialler.md`; the lrclib request and
  answer bytes: `formats-neighbours.md` 7.
- System calls behind each trait: `platform-windows.md`, `platform-linux.md`.
- How a call is recognised: `streams-and-calls.md` (CAL-026). Quiet hours: `notifications.md`.
- Achievements and activity sharing: `hub.md`, `friends.md`.
- Handing memory back after music stops and the 60 s Bluetooth poll are not built (chapter *Not carried over*).
- Left open: the numbers and words marked *proposal*; on Windows, how a player's app is found for `RaisePlayer` and
  which notice reports a falling device battery. Both need a test on a real system.
