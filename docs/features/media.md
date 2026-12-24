# Media, audio, mixer, lyrics, Bluetooth devices, sleep timer (MED)

Holm shows what is playing on the computer and lets the user control it. The closed notch shows the cover and a small equalizer; the open notch shows cover, title, artist, progress and buttons, on request with synced lyrics. The same area shows the volume when it changes, offers a volume slider, a mixer per app, a choice of output device, a Bluetooth menu, battery levels, a sleep timer that pauses the music, and plays Holm's own few sounds.

Features: 31 (4 from the delta or the second pass). Owner decisions: 26 (20 features; MED-015 has four questions, MED-016, MED-017 and MED-023 two each).

Words used here: a *cover-colour design* is a design that lets the cover's colours into the notch: Classic, Festive, Album, and imported designs with `coverColors` on. A *peek* is the one-line pop-out of the closed notch (OVL-022). *Status row* is the row with batteries and volume in the open notch. A setting's name in `code` is its name in `settings.json`.

## Features

### MED-001 Closed notch while music plays
- **Behaviour:** While a player is playing, the closed notch is a media pill: 220 px wide, 32 px high, corner radius 16. The cover (20x20, corners 5 px, in the instrument layout 3 px, cropped to fill the square) is on the left, four equalizer bars on the right. No title or artist shows while closed. There is no setting for the pill alone.
- **Edge cases:**
  - Paused music gives no pill.
  - The pill is 21 px wider for each notification logo beyond two.
  - A running Holm timer takes the place of the bars; otherwise a Focumon session does.
  - Without a cover the square is plain `#262628`.
  - Everything above "media" in the order of OVL-007 wins, for example a call, a pop-out or the volume. A running download wins only when it has just started.
  - With "Minimize over browser tabs" (`HideOverBrowsers`, default off) a maximized browser in front shrinks the pill to the slim bar, unless the microphone or camera is in use (OVL-010).
- **Platform:** both.
- **Acceptance:**
  - Given music plays and nothing of higher priority is active, when the notch is closed, then it is 220x32 (before scaling and side additions) with the cover left and the bars right.
  - Given the pill shows, when the music is paused, then the pill goes away.
  - Given a Holm timer runs during music, then the time left stands where the bars were.
- **Status:** keep
- **Source:** `analysis/media.md MED-001`; `P2T` S-017; size and priority OVL-007, OVL-008. What "Media controls" off should do to the pill: MED-030.

### MED-002 Player choice when several play
- **Behaviour:** Exactly one player shows. A playing one always wins over a paused one.
  - Windows: the system's current player if it plays, else the first that plays, else the current one, else the first.
  - Linux: a playing player before one that has a track, before any other; among equals the one already shown stays; otherwise the first by name.
- **Edge cases:**
  - A player without a title is passed over if another player has one. If only players without a title are left, none shows on Windows; on Linux one that is playing or paused shows with an empty title, a stopped one does not.
  - Without an artist, Windows shows the album artist. Linux joins several artists with ", ", leaves out empty ones, and also accepts plain text.
  - When the shown player quits, the next one shows without polling.
- **Platform:** both; rules differ as above.
- **Acceptance:**
  - Given A is paused and B plays, then B shows.
  - Given Linux, A and B both play and A shows, then A stays.
  - Given Windows' current player has an empty title and another one plays "Song", then "Song" shows.
  - Given the Linux artists "A", "" and "B", then the artist line reads "A, B".
- **Old behaviour:** on Windows, if the chosen player had no title, no player showed at all, even if another one was playing. On Linux a playing one without a title won over a paused one with a title.
- **Status:** keep, fix (a player without a title no longer hides another)
- **Source:** `analysis/media.md MED-002`; WIN-020, LNX-016; `LinuxPlatformTests.Artists_are_joined_and_a_plain_string_is_taken_as_it_is`

### MED-003 App name of the player
- **Behaviour:** The player has a readable name. Windows knows Chrome, Edge, Firefox, Spotify, Media Player, VLC, Opera, Brave, Discord, Apple Music, TIDAL, Deezer and Amazon Music; any other name is made from the app's id with a capital first letter. Linux takes the name the player gives, else one made from its bus name.
- **Edge cases:** Firefox can also appear on Windows as id `308046B0AF4A39CB`. On Linux `org.mpris.MediaPlayer2.firefox.instance_1_23` gives "Firefox"; an empty rest gives an empty name.
- **Platform:** both.
- **Acceptance:** Given Edge plays a video on Windows, then the app is called "Edge". Given a Linux player without a name of its own on `org.mpris.MediaPlayer2.spotify`, then it is called "Spotify".
- **Status:** keep
- **Source:** `analysis/media.md MED-003`; `LinuxPlatformTests.A_player_without_a_name_is_called_after_its_bus_name`

### MED-004 No needless work for player updates
- **Behaviour:** A burst of player events is read once, 120 ms after the last one. The notch is redrawn only when something visible changed.
- **Edge cases:**
  - Two readings never overlap; an event during a reading causes exactly one more.
  - The position counts as unchanged if the length is equal and the position is less than 500 ms from where the notch already puts it. Players such as Spotify repeat it every few seconds, also while paused.
  - After a failed reading the next one reads everything again.
  - A player that sends events without a pause must not hold the update back: it comes at the latest 1 s after the first event.
- **Platform:** both.
- **Acceptance:**
  - Given ten events within 100 ms, then the player is read once.
  - Given a player that reports the expected position every second, then the notch is not redrawn for it.
  - Given a player that sends an event every 50 ms, when the title changes, then the new title shows within about 1 s.
- **Status:** keep, fix (upper limit for the delay; the 1 s is the planner's value)
- **Source:** `analysis/media.md MED-004`; `P2C` C046; `P2T` T-047

### MED-005 Track change and cover
- **Behaviour:** App, title and artist together identify a track. On a new track the old cover goes at once and the new one is loaded. If there is none yet, Holm asks again after 350, 900, 1800 and 3500 ms. If the player later delivers another cover for the same track, the new cover replaces the old one.
- **Edge cases:**
  - Another album alone is not a new track.
  - A cover is refused above 8 MiB, above 8192 px on a side, or above 32,000,000 pixels. An incomplete picture is accepted. Any error means no cover, never a crash or a hang.
  - Windows: a cover that does not arrive within 10 s is given up.
  - Linux: the cover may be a local file or part of the message (`data:` with base64, at most 8 MiB). Only regular files are read, no links, folders or pipes. Reading a cover is given up after 6 s. A failed load is tried again after 3 s at the earliest; a loaded cover is kept. Covers from web addresses: MED-031.
- **Platform:** both, with the differences above.
- **Acceptance:**
  - Given a player that delivers its cover one second after the title, then the cover appears without another event from the player.
  - Given a browser that reports the new title first and the new picture a second later, then the new picture shows in the end, not the one of the previous video.
  - Given Linux and a cover path that is a named pipe or a symbolic link, then no cover shows and nothing hangs.
  - Given a cover of 20 MB, then no cover shows.
- **Old behaviour:** once a track had any cover, another one for the same track was never picked up, so the previous video's picture could stay.
- **Status:** keep, fix (a late cover replaces a stale one)
- **Source:** `analysis/media.md MED-005`; `P2C` C289, C338; `P2T` T-047; WIN-020, LNX-017; `LinuxPlatformTests.A_cover_is_read_from_a_file_or_a_data_url`, `.A_cover_that_cannot_be_read_is_no_cover`, `.Linux_cover_files_must_be_regular_and_not_symlinks_or_FIFOs`, `.A_failed_cover_load_can_recover_after_a_short_cooldown`; `SecurityRemediationTests.LinuxMedia_LoadCoverAsync_rejects_oversized_data_uri`

### MED-006 Cover wash behind the notch
- **Behaviour:** In cover-colour designs the blurred cover fills the notch (cropped, not stretched) while music plays, or while the notch is open with a player. A new cover fades in over the old one in 700 ms (sine, slowing down); without a cover it fades out in 500 ms (linear). A black layer on top keeps the text readable.
- **Edge cases:**
  - "Animations" off: the change is instant.
  - If another cover arrives during the fade, the newest one stays.
  - Opacity of the black layer = the cover's shade (below) x the design's shade: 1 by default, 0.55 for Album, 0.2 to 1.5 for imported designs (`coverShade`).
- **Exact numbers (visible result, keep):**
  1. Scale the cover to 24x24 pixels (linear, with mipmaps), channels as 0 to 1. Transparent parts count as black.
  2. Three times: box blur across, then down, radius 2 (5 pixels), edges repeated.
  3. gray = 0.2126 r + 0.7152 g + 0.0722 b. L = the mean gray of the blurred picture, before step 4.
  4. Each channel = gray + (channel - gray) x 1.35, limited to 0 to 1, x 255, rounded half to even. Fully opaque.
  5. Shade = 1 - 0.22 / max(L, 0.01), limited to 0.25 to 0.8.
- **Platform:** both.
- **Acceptance:**
  - Given an all-white cover, then L is 1 and the shade 0.78. Given a black cover, then the shade is 0.25.
  - Given the design Instrument, when a song with a cover plays, then the notch keeps its own background.
- **Status:** keep
- **Source:** `analysis/media.md MED-006`; the same behaviour is DSN-008; `P2C` C002; no old test (`P2X` list of untested files), so reference vectors are needed

### MED-007 Accent colour from the cover
- **Behaviour:** The equalizer bars, the progress bar and the lit shuffle and repeat buttons take a colour from the cover in cover-colour designs, and the design's accent in all others. The volume bar of the pop-out takes the same colour while music plays. The volume slider in the status row takes the design's accent; in cover-colour designs it stays in the ink colour.
- **Edge cases:**
  - In cover-colour designs: white until the cover is there. Shuffle and repeat that are off have the faint ink colour.
  - In December, with the winter effect for media colours on (`MediaColors`), the colour is 35 % cover accent and 65 % ice (`#C5E9F7` on dark, `#286783` on light designs), in all designs, bytes cut off; without a cover it is plain ice (DSN-029).
- **Exact numbers (visible result, keep):**
  1. Scale the cover to 16 px wide and round(16 x height / width) high, limited to 1 to 64, by the same method as in MED-006.
  2. Per pixel: sat = (max - min) / max (0 for black); weight = 0.02 + sat² x max / 255. Take the weighted mean colour.
  3. Mean colour to hue, saturation, value. Saturation below 0.18: the result is RGB (235, 235, 240).
  4. Otherwise saturation = min(saturation x 1.15, 0.8), value = 1, back to RGB, bytes cut off, not rounded.
- **Platform:** both.
- **Acceptance:** Given a grey cover, then the accent is (235, 235, 240). Given a pure red cover, (255, 0, 0), then the accent is (255, 50, 50). Given the design Neon, then the progress bar has the design's accent.
- **Status:** keep
- **Source:** `analysis/media.md MED-007` (corrected: it gave the slider the cover's colour and left out the bars); DSN-008, DSN-029; `Holm.App/NotchWindow.Winter.cs:109-121`

### MED-008 Equalizer that follows the sound
- **Behaviour:** The four bars of the media pill follow the sound of the output whose volume Holm shows. Settings › General › "Equalizer follows the music" (`ReactiveEqualizer`, default on). Switched off, or if the sound cannot be read, the bars bounce by a formula. Only the loudness is computed; no audio is kept, and no microphone is opened.
- **Edge cases:**
  - Sound is read only while the pill shows, the shape is at rest, "Animations" is on and nothing takes the place of the bars (timer, Focumon). Otherwise no recording runs.
  - Animations off, or while the shape moves: the bars stand at 0.45, 0.85, 0.6, 0.75 of their height.
  - After a change of the output device the bars follow the new one, on Windows within about 1.5 s.
  - After an error Windows tries again after 0.5 s, 1 s and so on, at most every 5 s; the bars bounce meanwhile.
- **Exact numbers (visible result, keep):**
  - Bars 3 px wide, 14 px high, radius 1.5, 2 px apart, growing from the middle, redrawn every 40 ms.
  - Per 10 ms of sound: v = RMS x 4 (Windows: over all channels together; Linux: of an 8 kHz mono mix), limited to 0 to 1 (any value that is not a finite number: 0). peak = max(v, peak x 0.995, 0.02). level = 0 if v < 0.0005, else (v / peak)^0.8. The curve moves 0.7 of the way up or 0.15 of the way down to the level.
  - Each bar shows the curve 40 ms later than the bar to its right; the last bar is the newest.
  - Target height = 0.22 + 0.78 x curve; per frame the bar moves 1 - e^(-18 dt) of the way, dt limited to 0.001 to 0.1 s; drawn height limited to 0.05 to 1.
  - Bounce: low + (1 - low) x (0.5 - 0.5 cos(pi t / s)), low = 0.3, 0.4, 0.25, 0.35, s = 0.42, 0.55, 0.37, 0.49 seconds, t counted from the start of the movement. The same smoothing per frame applies.
- **Platform:** both. Linux without the PulseAudio library (`libpulse.so.0`): bounce only.
- **Acceptance:**
  - Given music plays with the setting on, when the sound goes silent, then the bars fall to 0.22 of their height.
  - Given the notch opens or the music stops, then no sound is being read.
  - Given the sound cannot be read, then the bars bounce instead of standing still.
  - Given a Focumon session stands in the bars' place, then no sound is being read.
- **Old behaviour:** behind a Focumon session the sound was read although no bars showed. On Windows the bars could listen to another device than the one the volume belongs to, if the user had set different default devices.
- **Status:** keep, fix (same device as the volume; nothing read unseen)
- **Source:** `analysis/media.md MED-008`; WIN-018, LNX-013, DSN-037; `P2C` C156; `P2T` S-012, T-031; no old test, so reference vectors are needed

### MED-009 Player in the open notch
- **Behaviour:** With Settings › Start page › "Media controls" (`MediaControls`, default on) and any player, playing or paused, the open notch shows the player instead of the clock and the today cards: cover 58x58 (corners 12 px, in the instrument layout 4 px), title (size 15, cut with "…"), artist (13) and a third line "Album · App", or whichever of the two exists (11). A small clock with the date stands at the upper left, the weather beside the moon at the upper right.
- **Edge cases:**
  - Without an artist that line is hidden. Without a cover a note symbol (size 22) shows.
  - While the user chooses a weather place, the player steps aside and comes back afterwards.
  - The start page can put the cover on the other side of the text (OVL-034).
  - Player and clock cross-fade: 220 ms opacity and a slide of 10 px in 360 ms; instant with "Animations" off.
- **Platform:** both.
- **Acceptance:** Given a paused player, when the notch opens, then title and play button are visible. Given "Media controls" is off, when the notch opens during music, then the clock shows.
- **Status:** keep
- **Source:** `analysis/media.md MED-009`; `P2C` C001, C022, C121; `P2T` S-017

### MED-010 Progress bar and seeking
- **Behaviour:** Under the title: elapsed time, bar, and remaining time with a minus sign, as `m:ss` or `h:mm:ss`. It moves on every 500 ms while the notch is open. Dragging moves only the bar; the jump is sent once, on release. A plain click on the bar jumps there too. The bar is 4 px thick, 7 px under the mouse and while dragging.
- **Edge cases:**
  - Between two reports of the player the position runs on by itself with the playing speed, never below 0 or past the end. A speed of 0 or less counts as 1.
  - The row is hidden when the length is 1 s or less or unknown.
  - The bar cannot be dragged when the player cannot seek. On Linux that includes a player that names no usable track id, because it would ignore the jump.
  - While dragging, updates do not move the bar. Losing the mouse during the drag also counts as release.
  - Linux players may send times in any number type; text is not a time.
  - In December, `FrostedProgress` draws an icy rim (DSN-029).
- **Platform:** both.
- **Acceptance:**
  - Given a 4:00 track at 1:30, then it reads "1:30" and "-2:30".
  - Given a drag to the middle, then the player gets exactly one jump, on release.
  - Given a Linux player that says it can seek but gives no track id, then the bar cannot be dragged.
- **Old behaviour:** on Linux without a usable track id the bar could be dragged and nothing happened.
- **Status:** keep, fix (no bar that pretends to seek)
- **Source:** `analysis/media.md MED-010`; `P2S` I023; LNX-016; `LinuxPlatformTests.Lengths_are_read_whatever_number_type_the_player_sends`

### MED-011 Transport buttons
- **Behaviour:** Shuffle, previous, play/pause, next, repeat, 34, 42, 46, 42 and 34 px wide. Repeat goes off, all, this song, off. Shuffle and repeat are lit when on. The play symbol flips at once, before the player confirms. Previous, play and next recoil when clicked (scale 0.90 to 1 in 280 ms).
- **Edge cases:**
  - Previous, play and next are dimmed (30 %) and do nothing when the player does not offer them.
  - Shuffle and repeat become invisible but keep their space.
  - If a Windows player reports no list of controls, play/pause works. On Linux a player that does not say whether it can be controlled counts as controllable.
- **Platform:** both.
- **Acceptance:** Given repeat is off, when it is clicked three times, then it is all, one, off. Given a player without shuffle, then the other buttons stand where they always stand.
- **Status:** keep
- **Source:** `analysis/media.md MED-011`; `P2C` C001, C021; `P2S` I024

### MED-012 Music bar in the large clock
- **Behaviour:** The large clock has a bar with cover (38x38), title, artist and previous, play/pause, next. It shows if the clock's own "Music" switch (`ClockShowMedia`, default on) and "Media controls" are on.
- **Edge cases:** No player: "Not playing" / "No active media" with disabled buttons. No title: the app's name, then "Playing". No artist: the app's name. The clock colour "Auto" (`sky`) takes the cover's accent while a cover shows.
- **Platform:** both.
- **Acceptance:** Given no player, when the large clock opens, then the bar reads "Not playing" and its buttons do nothing.
- **Status:** keep
- **Source:** `analysis/media.md MED-012` (there marked "maybe unnecessary": a further place with the same buttons; kept because it has its own switch); the same behaviour is TLA-012; `P2S` T135, I030; `P2T` S-083

### MED-013 Volume pop-out
- **Behaviour:** When the system's volume or mute changes outside Holm, the closed notch shows a pill (250x34, radius 17) with a symbol, a bar and "NN%" or "Muted". It goes 1.6 s after the last change.
- **Edge cases:**
  - Muted: the bar is at 0. Speaker symbols: muted or below 0.5 %, below 34 %, below 67 %, above.
  - Another change while it shows makes the pill pulse.
  - In the open notch only the slider moves. If the slider is not visible (status row hidden), a 218x34 display shows there instead.
  - Changes made with Holm's slider give no pill. A change of the output device gives none either. Keys that Holm handles (MED-015) do show it.
  - Nothing shows while the notch is hidden, by choice or for a fullscreen app.
  - A click elsewhere, the shortcut, opening the notch or a card with buttons end it.
  - Linux: above 100 % shows as 100 %; the level is that of the loudest channel *(proposal)*. If the sound server goes away, Holm connects again, at first after 2 s and then less and less often, but never with more than 30 s between two tries, and does not give up *(proposal)*. Both are decided with LNX-012. Windows: the level is the one Windows itself keeps for the whole device.
- **Platform:** both. Linux without `libpulse.so.0`: no volume at all.
- **Acceptance:**
  - Given the notch is closed, when another program sets the volume to 40 %, then "40%" shows and goes 1.6 s after the last change.
  - Given the volume is changed with Holm's slider, then no pill shows.
  - Given Linux and an output at 80 % left and 40 % right, when another program changes it to 60 % and 30 %, then "60%" shows.
  - Given the Linux sound server is away for five minutes, when it is back, then within 35 s volume changes show again without a restart of Holm.
- **Old behaviour:** on Linux Holm gave up after six failed connections in a row, with pauses of 2, 4, … 12 s; the volume then stayed dead until the next start. The level shown there was the average of the channels.
- **Status:** keep, fix (Linux connects again for as long as it takes, and shows the loudest channel)
- **Source:** `analysis/media.md MED-013`; OVL-025, WIN-016, LNX-012; `P2C` C020, C264; `P2S` T251; `P2T` T-028, T-041

### MED-014 Volume slider and mute in the open notch
- **Behaviour:** At the right of the status row (at the left if that row is mirrored) are a mute button and an 84 px slider that sets the volume while it is dragged. The level is read again every 500 ms while the notch is open.
- **Edge cases:**
  - Without an output the slider is pale (35 %); button and slider stay. So it is in 2.10.1 on Linux without `libpulse` too; hiding them there is decided in LNX-001.
  - While muted the slider stands at 0. Moving it above 0 also switches mute off.
  - A changed volume keeps the balance between left and right.
- **Platform:** both.
- **Acceptance:**
  - Given a muted output on Windows or Linux, when the slider is moved to 30 %, then sound is audible at 30 %.
  - Given Linux with the left channel louder than the right, when the slider is moved, then the left one is still louder.
- **Old behaviour:** on Linux moving the slider left the sound muted, and it set all channels to the same level, so the balance was lost.
- **Status:** keep, fix (Linux: mute goes off, balance stays)
- **Source:** `analysis/media.md MED-014`; WIN-016, LNX-012; `P2S` I025

### MED-015 Volume and media keys handled by Holm
- **Behaviour:** Settings › Pop-outs › "Volume and media only in the notch" (`NotchOnlyPopups`, default off), help text "Replaces the system volume and media pop-ups." Switched on, Holm takes the volume, mute, next, previous, stop and play/pause keys and does the action itself, so only the notch shows it. Switched off, the system has every key back.
- **Edge cases:**
  - Volume up and down first switch mute off, then go to the next even percent: 41 % becomes 42 % up and 40 % down; limits 0 and 100.
  - The stop key pauses. Holding a key repeats it.
  - Windows: volume keys are always taken, media keys only while a player is known. While the notch is hidden for a fullscreen app nothing is taken.
  - Linux: a key cannot be handed on once Holm has it. So in 2.10.1 the volume still changes in fullscreen, without any display, and media keys without a player do nothing. That stays so.
  - Linux: each key is asked for on its own, also together with Caps Lock and Num Lock. A key the desktop holds (GNOME, KDE) stays with the desktop. If Holm did not get all seven keys, the settings page says how many of the seven it got.
  - While the notch is hidden by choice ("Hide the notch") Windows gets its keys as if the switch were off; on Linux Holm lets go of them *(proposal)*.
  - Without a readable output the volume and mute keys go to the system where that is possible *(proposal)*.
- **Platform:** both. Linux needs X11 (`DISPLAY` set); under Wayland the keys arrive only while an X11 window has the keyboard. Without X11 the switch is hidden.
- **Acceptance:**
  - Given the switch is on and the volume is 41 %, when volume-up is pressed, then it is 42 % and only the notch shows it.
  - Given Windows and a fullscreen game, when a volume key is pressed, then Windows handles it.
  - Given Linux/X11 and another program holds play/pause, then that key keeps working there and the others work in Holm.
  - Given Linux/X11, when the switch is turned off, then another program can take all seven keys.
  - Given Windows and "Hide the notch" on, when a volume key is pressed, then Windows handles it and shows its own display.
  - Given Windows without an output device, when mute is pressed, then the key reaches Windows.
  - Given any of the six languages, then the help text does not name Windows.
- **Old behaviour:** before 2.10.1 Windows only. The user was never told that keys stayed with the desktop. With the notch hidden by choice, Holm took the keys and showed nothing. Without a readable output it swallowed the volume and mute keys.
- **Status:** decide (which keys Holm takes and when it gives them back, on both systems; also for OVL-025, WIN-015 and LNX-033)
- **Source:** `analysis/media.md MED-015` (its "Windows only" is outdated); `DLT-007`, `DLT-008`, LNX part of `DLT-009`; `P2C` C183, C368; `P2T` S-065, N-029, E-015; `P2S` I048; WIN-015, OVL-025; `CrossPlatformMediaKeysTests.A_volume_key_moves_two_percent`, `.Fallback_platforms_report_unsupported`; `LinuxMediaKeysTests.Every_media_key_has_one_distinct_keysym`

### MED-016 Volume per app (mixer)
- **Behaviour:** The tool "Volume per app" (`AppVolume`, default on; the start page can hide it) opens a page "Volume per app" with one row per app: its icon (22 px; a click mutes or unmutes, tooltip "Mute" or "Unmute"), name, "62 %" or "Muted", and a slider. It follows changes only while the page is open.
- **Edge cases:**
  - One row per program file, whatever the letter case; programs whose file is unknown stay apart.
  - The row shows the loudest of the app's sounds; it is muted only if all are; a change goes to all of them. Linux: a sound's level is the average of its channels, and a change sets them all alike (keeping the balance is decided in LNX-015).
  - Muted: the icon is at 35 % opacity and the slider is dimmed. Moving the slider of a muted app does not unmute it: the percentage shows while dragging, then "Muted" again.
  - Name: the first name the app gives, else on Windows the description in the program file ("Google Chrome"), else the program's name without `.exe`. On Windows a given name beginning with "@" is not used.
  - Playing apps first, then by name, at most 6 rows. Left out: system sounds, sounds that ended, Holm itself.
  - Bursts are read once after 150 ms. A drag is sent every 35 ms and once more on release and on closing the page. The list does not change during a drag.
  - Nothing plays: "No app is playing sound right now." Sound system not reachable: "This system doesn't let other apps change an app's volume." *(proposal)* On Linux without the PulseAudio library that text shows too.
  - If the output device changes while the page is open, the page follows it *(proposal)*.
- **Platform:** both. Linux: sounds without a process id do not appear; icons are PNG files in a fitting size (48 px first), and names with a path in them are refused.
- **Acceptance:**
  - Given a browser with three sounds, then there is one row, and its slider changes all three.
  - Given eight apps, then six rows show, the playing ones first.
  - Given a drag and closing the page at once, then the last value is applied.
  - Given Linux without the PulseAudio library, then "No app is playing sound right now." never shows: the page says that it is not possible.
  - Given the page is open, when the default output changes on Windows, then the page shows the apps of the new device.
- **Old behaviour:** the tool was always offered. On both systems the page said "No app is playing sound right now." also when the sound system could not be reached (Linux without the library or the sound server; Windows without an output or after an error). On Windows the page stayed with the old device until it was opened again.
- **Status:** keep, fix (true message, follows the device)
- **Source:** `analysis/media.md MED-016`; WIN-019, LNX-015; `P2C` C100; `P2S` T177, T178, T295, I021; `P2T` S-050, T-038; `AppVolumeTests` (all 9), `LinuxAppVolumeTests` (both)

### MED-017 Choosing the output device
- **Behaviour:** Beside the volume is a button with the symbol of the current output (speakers, headphones, headset, display) and its name as tooltip. It is there only with more than one output. It opens a list with a mark at the current one; a choice becomes the system's default for music, games and calls.
- **Edge cases:**
  - The notch opens at once with the last known button. The outputs are read afterwards; the notch adjusts its height if the button comes or goes. If the notch closed meanwhile, nothing happens.
  - Names are cut at 260 px. The open list keeps the notch open. Picking the current one does nothing.
  - If the system refuses the change, the old device stays the default for everything, the mark and the symbol stay with it, and Holm says so; on Windows it offers the system's sound settings *(proposal, decided with WIN-017)*.
- **Platform:** both. Windows lists active devices by name and sets all three default roles. Linux sets the default output; whether running sounds move is up to the sound server.
- **Acceptance:**
  - Given one output, then there is no button.
  - Given two, when the other is picked, then the system's default changes and the symbol follows.
  - Given Windows refuses the change, then the old output stays ticked and a message says so.
  - Given a Linux sound server that answers after 3 s, when the notch opens, then it opens and moves without a pause.
- **Old behaviour:** on Linux the whole notch stood still until the sound server had answered. A refused change was silent. Windows' three defaults (system sounds, then music, then calls) are set one after another; a refusal stopped there and left the earlier ones changed.
- **Status:** keep, fix (reading the list never blocks the notch; a refusal is shown)
- **Source:** `analysis/media.md MED-017`; `P2C-015` (C172), C061; WIN-017, LNX-014; `P2S` I032. A second click on the button: MED-029.

### MED-018 Bluetooth menu
- **Behaviour:** A Bluetooth button beside the volume, only if the computer has Bluetooth, pale with the tooltip "Bluetooth is off" when it is off. Its menu has the switch "Bluetooth", the paired devices (connected ones first and ticked, then by name, with battery % if known, tooltip "Connect" or "Disconnect") and "Bluetooth settings". A click on a device connects or disconnects it.
- **Edge cases:**
  - Off: only the switch and the settings entry. No devices: "No paired devices". Names are cut at 220 px.
  - If the notch closed while the devices were being listed, no menu opens.
  - A failure is always visible, also in the open notch: "Can't connect …", "Can't disconnect …", "Can't turn Bluetooth on", "Can't turn Bluetooth off".
  - After connecting or disconnecting, the devices and batteries are read again when the link has changed.
- **Platform:** both. Windows can connect only sound devices; the others are greyed out with "Connects by itself when it's on and nearby" or "Connected". Linux can connect any device and has no settings entry; with several Bluetooth adapters it uses the first.
- **Acceptance:**
  - Given paired headphones that are switched off, when they are clicked in the open notch, then "Can't connect" with their name shows.
  - Given Linux refuses to switch Bluetooth on, when the switch is clicked, then "Can't turn Bluetooth on" shows.
  - Given headphones get connected through the menu, then their battery shows without opening the notch again.
  - Given a mouse on Windows, then its row cannot be clicked.
- **Old behaviour:** failure messages were peeks, which never show while the notch is open, so the user saw nothing. Linux reported success even if the switch had failed. After connecting, no new battery was read.
- **Status:** keep, fix (failures visible, batteries follow)
- **Source:** `analysis/media.md MED-018`; WIN-023, LNX-019; `P2C` C064, C065; `P2S` T181, T182, T183, I031. A second click on the button: MED-029.

### MED-019 Battery chips in the open notch
- **Behaviour:** In the status row: the computer's battery, and each connected Bluetooth device with a known battery (symbol, name up to 100 px, battery, percent). The battery is red (`#FF453A`) at 20 % or less, and green (`#30D158`) with a bolt while the computer is plugged in.
- **Edge cases:**
  - The notch opens with the last known values; new ones follow. A slow Bluetooth reading never delays opening, and only one runs at a time. An unchanged result redraws nothing.
  - The computer's battery is read again when the system reports a change, every full minute, and when the notch opens.
  - A device that is listed twice (two adapters) shows without error.
  - Chips wrap onto another line and the notch grows.
  - "Plugged in" counts, not "is charging": a full battery on the charger is green too.
  - Symbols: headphones, mouse, keyboard, controller, pen, phone, computer, other. Windows goes by the device's class, then by words in the name, keyboards before mice: `keyboard|tastatur|keys|clavier|teclado`; `mouse|maus|^mx |trackball|trackpad`; `buds|pods|head|kopfh|ear|anc|crusher|wh-|wf-|bose|beats|jbl|sony|sennheiser|jabra`; `controller|xbox|dualsense|gamepad`; `pen|stift`. Linux goes by the kind BlueZ names (LNX-019).
  - A device that connects or whose level changes while the notch is open updates its chip.
- **Platform:** both. Linux shows the average of several batteries, half rounded up, and never counts a mouse's battery as the computer's.
- **Acceptance:**
  - Given Linux and batteries at 100 % and 41 %, then 71 % shows.
  - Given a desktop computer with a wireless mouse, then no computer battery shows.
  - Given a Bluetooth reading that takes 3 s, when the notch is opened twice, then it opens at once both times and only one reading runs.
  - Given a Bluetooth LE device "MX Keys" without a class, then it has the keyboard symbol; "MX Master 3" has the mouse.
  - Given the notch is open, when headphones connect, then their chip appears.
- **Old behaviour:** Bluetooth was read only at the start and each time the notch opened.
- **Status:** keep, fix (chips stay current while the notch is open)
- **Source:** `analysis/media.md MED-019`; the same behaviour is NTF-024; `P2C-010` (C193), `P2C-015` (C068, C172), C067; WIN-022, LNX-018, LNX-019; DSN-036; `LinuxPlatformTests.Two_batteries_show_their_average`, `.A_mouse_battery_is_not_the_computers`

### MED-020 Charging and low-battery peeks
- **Behaviour:** Plugging in shows "Charging NN%" in green. On battery, "Low battery NN%" shows in red when the level crosses 20, 10 or 5 % downwards. There is no setting.
- **Edge cases:**
  - Crossing means: the reading before was above the threshold, this one is at it or below. If one reading crosses several, one peek shows, with the real level.
  - Nothing at the first reading, on unplugging, or when the battery becomes full. Plugging in at 100 % does show "Charging 100%".
  - As with all peeks, nothing shows while the notch is open or hidden; the open notch has the red battery instead.
- **Platform:** both. Nothing on a computer without a battery.
- **Acceptance:**
  - Given 21 % on battery, when the next reading is 19 %, then "Low battery 19%" shows once; when 18 % follows, then nothing shows.
  - Given 21 %, when the next reading is 9 %, then one peek with 9 % shows.
  - Given Holm starts at 8 %, then no peek shows.
- **Old behaviour:** the warning came only if a reading was exactly 20, 10 or 5 %; a jump from 21 to 19 gave none.
- **Status:** keep, fix (crossing instead of exact value)
- **Source:** `analysis/media.md MED-020`; the same behaviour is NTF-023; `P2C` C003; `P2S` T146

### MED-021 Bluetooth device peeks
- **Behaviour:** When a Bluetooth device with a known battery connects, the closed notch shows its symbol, name and level. When a device's battery falls from above 15 % to 15 % or less, the same line shows in red.
- **Edge cases:** Devices that are already connected when Holm starts cause no peek. If one reading brings both a new connection and a low battery, only the connection shows. The level often arrives a few seconds after the connection; the peek waits for it. Nothing shows while the notch is open; the chip appears there (MED-019). Holm listens for the system's Bluetooth events and does not poll.
- **Platform:** both.
- **Acceptance:**
  - Given the notch is closed, when headphones connect, then their name and battery show once.
  - Given a connected mouse at 16 %, when it falls to 15 %, then a red line shows once.
  - Given nothing changes, then Holm does no Bluetooth work.
- **Old behaviour:** practically never seen. Up to 1.12.11 (Windows) Holm looked every 60 s and 1.5 s and 8 s after a device change. Since the move to Avalonia it looks only at the start and when the notch opens, and peeks are dropped while it is open.
- **Status:** decide (with NTF-024; promised since 1.0.0, lost in the Avalonia move)
- **Source:** `analysis/media.md MED-021`; the same behaviour is NTF-024; `P2C` C004; old code `v1.12.11:WinNotch/MainWindow.xaml.cs:129-131, 219, 333-336`

### MED-022 Synced lyrics
- **Behaviour:** Settings › General › "Synced lyrics" (`Lyrics`, default off; needs "Media controls"). Under the buttons is a card with four lines: the previous one (size 12.5), the current one (16.5, bold) and the next two (14 and 13, semibold). Long lines wrap (line height 1.24), empty ones are hidden, 6 px lie between lines. The words of the current line light up one after another, from dimmed to the ink colour. A click on another line jumps there if the player can seek. Before the first line, "•••" stands in the middle.
- **Edge cases:**
  - Needs a title and an artist. Only lyrics with real time stamps show; plain lyrics never do.
  - A line becomes current 120 ms early. Its words are lit after 88 % of the time to the next line; that time counts as at least 400 ms. The last line lasts until the end of the track, or 5 s if the length is unknown. The number of lit words is rounded up, at least one. The word timing is an estimate from the line's time.
  - It moves (every 60 ms) only while the notch is open, the card is visible and music plays.
  - Lyrics are looked up at each track change, also while the notch is closed. Switching the setting off stops a running lookup and removes the card.
  - In cover-colour designs the card has a gradient of the cover's accent, icy in December (MED-007).
- **Platform:** both.
- **Acceptance:**
  - Given lines at 10 s and 20 s, when the position is 9.9 s, then the first line is current; at 9.8 s it is not.
  - Given a line of ten words from 10 to 14 s, when the position is 12 s, then seven words are lit.
  - Given only lyrics without time stamps, then no card shows.
- **Status:** keep
- **Source:** `analysis/media.md MED-022`; `P2C` C326; `P2T` S-127, T-035; `P2S` I026; `LyricsServiceTests.FindActive_TracksExactLineAndWordProgress`, `SettingsTests.Synced_lyrics_preference_defaults_off_and_round_trips`

### MED-023 Lyrics lookup and matching
- **Behaviour:** Lyrics come from lrclib.net. Holm first asks for exactly this title, artist, album and length. If that finds no synced lyrics, it searches with the cleaned title and the first artist (up to the first `,`, `;` or `&`). Of the results with synced lyrics the first that is at most 1.5 s off wins, else the closest one, if it is at most 12 s off. A result without a length counts as a perfect match. The switch's help text names everything that is sent: title, artist, album and length.
- **Edge cases:**
  - The cleaned title loses a part in round or square brackets that starts with `feat`, `ft`, `remaster(ed)`, `live`, `deluxe`, `radio edit`, `bonus track`, `explicit`, `clean` or `version`, and everything from ` - ` on if `remaster(ed)`, `live`, `single version`, `radio edit` or `feat` follows. Any letter case. If nothing is left, the original title is used.
  - The clean-up never fails on a busy computer.
  - Length unknown or below 5 s: the length is not sent, and the first result with synced lyrics is taken.
  - Two versions of a song with different lengths are different songs.
  - The answers for the last 64 tracks are kept until Holm closes, also "nothing found".
  - An error of the service or the network is not remembered as "nothing found". Holm goes on to the search where that makes sense, and otherwise tries again once after a pause while the track still plays.
  - Lyrics format: `[m:ss]` with an optional fraction of one to three digits after `.` or `:`; several stamps on a line give several lines; lines without text are left out; sorted by time; at least 2 and at most 2000 lines; `[offset:]` is ignored. Answers above 512 KiB are ignored; a request is given up after 8 s.
- **Platform:** both.
- **Acceptance:**
  - Given "Blinding Lights - Remastered 2020", then the search asks for "Blinding Lights"; "Stay (feat. Justin Bieber)" gives "Stay"; "Midnight [Deluxe Edition]" gives "Midnight".
  - Given results of 184 s and 220 s for a 180 s track, then the first is used. Given results of 200 s and 260 s for a 230 s track, then none is used.
  - Given the service answers once with error 503, when it works again while the track still plays, then the lyrics appear.
  - Given the settings page, then the help text names album and length too.
- **Old behaviour:** after any error other than "not found" there were no lyrics until the track changed. The help text named only title and artist, although album and length are sent. Two versions of a song shared one answer.
- **Status:** keep, fix (honest help text, second try after an error, versions apart)
- **Source:** `analysis/media.md MED-023`; `P2X` sentence for MED-023; `P2C` C326, C356; `P2S` T207; `LyricsServiceTests` (`ParseLrc_*`, `CleanTitle_StripsRemasterAndFeatSuffixes`, `ParseExactResponse_RequiresSyncedLyrics`, `ParseSearchResponse_PicksClosestDurationWithinTolerance`, `BuildUrls_UseHttpsLrclibAndPrimaryArtist`)

### MED-024 Sleep timer
- **Behaviour:** The moon button at the upper right of the open notch and "Sleep timer" in the notch's right-click menu pause the music after "15 minutes", "30 minutes" or "1 hour". Starting shows the peek "Sleep timer / 15 min". While it runs, the moon is orange (`#FF9F0A`) with the minutes left under it, the chosen length is ticked, the right-click entry reads "Sleep timer · 29 min", and the menu offers "Off (… left)". At the end the music is paused and a peek says "Sleep timer / Music paused".
- **Edge cases:**
  - As with all peeks, nothing shows while the notch is open or hidden, so a start from the moon button shows none.
  - Minutes are rounded up ("29 min"); the last one reads "< 1 min". The label changes 15 ms after the shown minute changes, not on a fixed tick. The moon's tooltip says "Pauses the music in …".
  - A left and a right click on the moon open the same menu; a second click closes it.
  - The moon is shown or hidden with "Moon button in the player" (`SleepTimer`, default on). This switch is only in the right-click menu, under "Sleep timer". It hides the button only: the menu entry and a running timer stay.
  - "Media controls" off hides the moon and the menu entry and cancels a running timer.
  - Starting again replaces the time. If nothing plays at the end, nothing happens.
  - The timer goes by the clock: after the computer slept past the end, the music is paused on waking. A restart of Holm loses it. There is no fade-out.
  - If the switch changes through the account, the moon follows at once.
- **Platform:** both.
- **Acceptance:**
  - Given 15 minutes are chosen, then the moon reads "15 min", and after 15 minutes a playing player is paused exactly once.
  - Given the moon is hidden, when "Moon button in the player" is ticked in the right-click menu, then it is back.
  - Given 15 minutes run, when 30 minutes are chosen, then the 30 minutes count from now.
  - Given two computers with one account, when the moon is hidden on one, then after the sync it is gone on the other without a restart.
- **Old behaviour:** after a sync the moon stayed as it was until something else redrew it.
- **Status:** keep, fix (the moon follows a sync)
- **Source:** `analysis/media.md MED-024`; `P2S-011` (T219, I033, I034); `P2T-001` (the part about the moon), S-038, T-042; `P2X` sentence for MED-024; `P2C` C101; `SleepTimerTests` (all 6)

### MED-025 Music pauses for a call
- **Behaviour:** Settings › Calls and privacy › "Pause music during calls" (`PauseForCalls`, default on; needs "Media controls"). When a call starts, the playing player is paused and a peek says "Music paused for the call"; after the call it plays on. How calls are recognised: CAL-026. In 2.10.1 only calls in other apps do this; whether Holm's own video calls should too is decided in CAL-027.
- **Edge cases:**
  - Holm resumes only what it paused itself, and only if the same player is still paused.
  - If the user presses play or uses another player during the call, Holm keeps its hands off. A late "playing" report right after pausing is not taken for the user.
  - Changing from one call app to another is still one call.
  - Works with the call display (`Calls`) off. Switching this setting or "Media controls" off during the call forgets the pause; the music then stays paused.
  - A player without a name is never paused.
- **Platform:** both, as far as calls are recognised.
- **Acceptance:** Given Spotify plays, when a call starts and ends, then it is paused and plays again. Given it was paused before the call, then it stays paused. Given the user pressed play during the call, then nothing happens at its end.
- **Status:** keep
- **Source:** `analysis/media.md MED-025`; the same behaviour is CAL-027; `P2C` C102; `P2S` T125; `P2T` S-034; `P2F` seam "a call pauses music"; `CallPauseTests` (all 8)

### MED-026 Sounds Holm plays
- **Behaviour:** Holm has two sounds. The alarm plays when a Holm timer ends and when a reminder is due. A short bundled chime plays for an incoming file offer, a file offered by the phone, and an incoming call from a friend.
- **Edge cases:**
  - Alarm on Windows: `%WINDIR%\Media\Alarm01.wav`, else the system's exclamation sound.
  - Alarm on Linux: the first of `alarm-clock-elapsed`, `complete`, `bell` of the freedesktop sounds, else three beeps (880 Hz, 0.12 s each, 0.10 s apart).
  - The chime is part of the app, so it also plays with the system's sounds switched off. For a call it repeats every 3 s while it rings (CAL-013), and is silent in quiet hours.
  - Linux without any program to play sounds stays silent. The chime's temporary copy there is private and deleted when Holm ends.
  - There is no switch or volume of its own.
- **Platform:** both.
- **Acceptance:** Given Linux without a sound theme but with a WAV player, when a timer ends, then three beeps sound. Given an incoming file offer, then the chime sounds once.
- **Status:** keep
- **Source:** `analysis/media.md MED-026` and its unknown about call events, settled in `Holm.App/NotchWindow.VideoCall.cs:370-373`; TLA-033, BEA-022, CAL-013, LNX-031; `P2C` C085; `LinuxSoundTests.The_fallback_beeps_are_a_playable_wav`

### MED-027 What else follows the music
- **Behaviour:** Each new track with a title that starts playing counts for the Songs achievement. With "Share my activity" (`ShareActivity`, default on) friends see title and artist, or the app if there is no artist. Verity reacts to music and volume.
- **Edge cases:** Pause and resume do not count again. For friends the order is stream, call, game, music, timer. This also goes on with "Media controls" off.
- **Platform:** both.
- **Acceptance:** Given a new track starts, then the counter rises by one; when it is paused and resumed, then it does not. Given sharing is on and a song without an artist plays in Spotify, then friends see its title and "Spotify".
- **Status:** keep
- **Source:** `analysis/media.md MED-027`; HUB-024, HUB-026, FRD-014, DSN-022; `P2F` seams. Its memory trim: *Not carried over*.

### MED-028 Click on the cover or title opens the player
- **Behaviour:** A click on the cover, or on title and artist, in the open notch closes the notch and brings the player to the front. The same in the music bar of the large clock. The cover has the tooltip "Open the player" and both show a hand.
- **Edge cases:** If the player cannot be brought forward, a peek says "Can't open <player>".
- **Platform:** both wanted; it needs a new ability on each system. Where a system or player offers no way (Linux: players that cannot be raised), there is no hand and no click.
- **Acceptance:** Given Spotify plays, when the cover in the open notch is clicked, then the notch closes and Spotify is in front. Given the player cannot be opened, then the peek names it.
- **Old behaviour:** nothing happens on a click. Promised in 1.2.0 and present up to 1.12.11 (Windows).
- **Status:** restore?
- **Source:** `P2C-001` (C023); old code `v1.12.11:WinNotch/MainWindow.xaml.cs:1442-1452`, `v1.12.11:WinNotch/MainWindow.xaml:631-637, 1014-1020`

### MED-029 Second click closes a button's menu
- **Behaviour:** A click on the Bluetooth, output or moon button while its menu is open closes the menu and does not open it again.
- **Edge cases:** The next click opens it again as usual, also a quick one.
- **Platform:** both.
- **Acceptance:** Given the output menu is open, when its button is clicked, then the menu closes and stays closed. The same for Bluetooth and the moon.
- **Old behaviour:** only the moon does it; the menus of Bluetooth and output open again at once (read from the code, not tried). Promised in 1.7.3 for all three and present up to 1.12.11.
- **Status:** restore?
- **Source:** `P2C-005` (C124); old code `v1.12.11:WinNotch/MainWindow.MenuToggle.cs`

### MED-030 "Media controls" off hides the music everywhere
- **Behaviour:** With Settings › Start page › "Media controls" (`MediaControls`) off, Holm shows no music at all: no media pill, no equalizer, no cover, no cover colours, no player, no lyrics. The closed and the open notch look as if nothing played.
- **Edge cases:** Sleep timer, pause for calls and lyrics are off too. The volume display, the mixer and the volume and media keys go on working. Achievements and the activity for friends go on (MED-027). Switching it on during music brings the pill back at once.
- **Platform:** both.
- **Acceptance:** Given music plays and "Media controls" is on, when it is switched off, then the closed notch becomes the idle notch and no sound is read for the equalizer. When the notch opens, then it has no cover colours.
- **Old behaviour:** the closed pill, the equalizer and the cover colours stay; only the open player goes. Up to 1.12.11 it worked as described; 1.7.3 promises "without track details, artwork or album backgrounds".
- **Status:** restore?
- **Source:** `P2C` C119 and its table of contradictions; `P2T` S-017; `analysis/media.md MED-001`; old code `v1.12.11:WinNotch/MainWindow.xaml.cs:903-906`

### MED-031 Cover from a web address (Linux)
- **Behaviour:** On Linux a player may name a web address as the cover, as Spotify does. Holm loads it from any public HTTPS host, once per address.
- **Edge cases:**
  - Never loaded: plain `http`, addresses with a user name, private, local or link-local addresses, also if a public name leads there. Redirects are not followed. Limit 6 s and 8 MiB.
  - The host that is asked sees the user's IP address and that this cover was asked for. Nothing about the user or Holm's settings is sent.
- **Platform:** Linux only. Windows gets the picture from the system.
- **Acceptance:** Given a cover address on 127.0.0.1, on 169.254.169.254, with plain http or with a user name, then nothing is requested and no cover shows. Given Spotify's own HTTPS cover address, then the cover shows.
- **Status:** decide
- **Source:** split from `analysis/media.md MED-005` (*Network endpoints*); LNX-017, SET-025; `P2C` C289; `SecurityRemediationTests.LinuxMedia_LoadCoverAsync_rejects_unsafe_remote_urls`

## Cross-area behaviour

Described twice, build once:

| Here | Also in | Note |
| --- | --- | --- |
| MED-006, MED-007 | DSN-008, DSN-029 | the numbers are the same |
| MED-008 | DSN-037, WIN-018, LNX-013 | |
| MED-012 | TLA-012 | |
| MED-013, MED-015 | OVL-025, WIN-015, WIN-016, LNX-012, LNX-033 | which keys Holm takes and when it gives them back: decided with MED-015 for all chapters |
| MED-014, MED-017 | WIN-016, WIN-017, LNX-012, LNX-014 | |
| MED-016 | WIN-019, LNX-015 | |
| MED-018 | WIN-023, LNX-019 | |
| MED-019, MED-021 | NTF-024, WIN-022, LNX-019 | one decision, NTF-024, for the lines; they worked up to 1.12.11 |
| MED-020 | NTF-023 | one decision, NTF-023 |
| MED-025 | CAL-027 | |
| MED-026 | TLA-033, BEA-022, LNX-031 | |

Seams:

- A Holm timer takes the place of the equalizer in the media pill: TLA-005. A Focumon session does the same: TLB-023.
- Message badges, AI rings and Verity widen the media pill: OVL-028, NTF-003.
- A fullscreen app hides pill, volume display and peeks: OVL-011. "Hide the notch" does too: OVL-040.
- The volume display, peeks and the open notch close on a click elsewhere: OVL-016.
- Order, sides and visibility of the player, status row and mixer button come from the start page: OVL-034.
- The weather stands beside the moon while a player shows: TLB-007. The sky colours show only when no player does: DSN-024.
- The VPN lock stands in front of the battery chips: NTF-019. The AI button stands beside the volume: AI-015.
- "Animations" off stops the equalizer, the cover fade and the player's cross-fade: OVL-019.
- Settings changed by the account sync must act like settings changed here: ACC-012.
- Names for screen readers on the player, volume, Bluetooth and moon buttons ("Play", "Pause", …) are missing in the old app; they belong to HUB-005 and OVL-051 (`P2C-006`, `P2S-012`).
- On Linux the shortcut and the media keys share one rule: a refused key affects only that key and never ends Holm (LNX, `DLT-009`).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| MED-002 | If the system's current player has no title but another one plays, should Holm show the other one? | show the other / show nothing, as before | show the other |
| MED-004 | Show a player's change after about 1 s at the latest? | limit / leave | limit |
| MED-005 | Should a cover that arrives late replace the wrong old one? | replace / leave | replace |
| MED-008 | Should the equalizer always listen to the device whose volume Holm shows, and stop listening when its bars are covered? | fix / leave | fix |
| MED-010 | Some Linux players cannot jump although they say so. Make their bar fixed? | fixed bar / bar that does nothing | fixed bar |
| MED-013 | Decided with LNX-012: on Linux, keep looking for the sound service, and show the louder side? | see LNX-012 | as LNX-012 |
| MED-014 | On Linux moving the slider leaves the sound muted. Make it switch mute off, as on Windows? (The left/right balance: decided with LNX-012.) | fix / leave | fix |
| MED-015 | "Volume and media only in the notch": on Linux Holm cannot pass a single key press on. In fullscreen the volume therefore changes without a display, and media keys do nothing without a player. What should the new Holm do there? (Also decides OVL-025, WIN-015 and LNX-033.) | (a) offer it and keep the keys, as today / (b) offer it, but let go of all keys during fullscreen and of the media keys while no player is known / (c) do not offer it on Linux | Decided by the planner: (a), as in 2.10.1, and no extra key logic |
| MED-015 | If the desktop or another program keeps some of the seven keys on Linux, should the settings page say so? Before, nothing was said. | (a) say how many Holm got / (b) say which are missing / (c) stay silent | Decided by the planner: (a). One number is the smallest honest answer |
| MED-015 | While the user has hidden the notch, Holm took these keys and showed nothing. Give them back to the system for that time? | give back / keep them, as before | give back |
| MED-015 | Without an output device Holm swallowed the volume and mute keys. Pass them on to the system where that is possible (Windows)? | pass on / leave | pass on |
| MED-016 | Should the mixer say honestly when it cannot reach the sound system, and follow a change of the output device? | fix / leave | fix |
| MED-016 | On a Linux computer without the sound library the mixer can never work. Today it opens and says that no app is playing. What should the new Holm do? | (a) the tool stays and its page says that it is not possible / (b) the tool is not offered / (c) as today | Decided by the planner: (a). The tool stays where it was, only the untrue sentence goes |
| MED-017 | On Linux the notch can freeze while it asks for the output devices. Ask in the background? | background / leave | background |
| MED-017 | Decided with WIN-017: if the system refuses to switch the output, should Holm say so? | see WIN-017 | as WIN-017 |
| MED-018 | A failed Bluetooth connection shows no message today. Show it in the open notch? | show / leave silent | show |
| MED-019 | Should battery chips update while the notch is open, not only when it opens? | update / only on opening | update |
| MED-020 | Decided with NTF-023: the low-battery warning when the level jumps over 20, 10 or 5 %, and a switch for it. | see NTF-023 | as there |
| MED-021 | Decided with NTF-024: build the lines "headphones connected" and "mouse battery low" so that they work, or drop them? | see NTF-024 | as there |
| MED-023 | Say in the settings that album and length are sent to lrclib.net too, and try again after an error? | fix both / send only title and artist / leave | fix both |
| MED-023 | Two versions of a song with different lengths (single and album) shared one set of lyrics. Look them up separately? It costs one more lookup at lrclib.net per version. | separately / shared, as before | separately |
| MED-024 | The moon follows a sync at once (fix). Should its switch, today only in the right-click menu, also be on the start page? | fix only / fix and move the switch to the start page | fix only |
| MED-028 | Bring back "click on the cover or title opens the player"? | bring back / leave out | bring back |
| MED-029 | Should a second click on the Bluetooth or output button close its menu again? | yes / leave | yes |
| MED-030 | Should "Media controls" off hide the music in the closed notch too, as the changelog promises? | hide everywhere / only the open player | hide everywhere |
| MED-031 | On Linux, from which web addresses may Holm load covers? The host that is asked sees the user's IP address. | any public HTTPS host / only known music services / never | any public HTTPS host, with the limits above |

## Not carried over

- **Handing memory back 6 s after the music stops:** a workaround for the old runtime; nothing the user sees. The idle budget belongs to UPD-015.
- **A second set of cover limits** in the old code (`MaxCoverSide`, `MaxCoverPixels`): never used; the limits in MED-005 are the ones that counted.
- **A query for the default device's id** in the old Windows volume code (`DefaultId`): never used.
- **"Add a device…" in the Bluetooth menu:** removed in 1.5.7, because "Bluetooth settings" does the same.
- **Looking for Bluetooth devices every 60 s** (up to 1.12.11): replaced by listening for the system's events (MED-021).
