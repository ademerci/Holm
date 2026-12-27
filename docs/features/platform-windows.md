# Platform services and the Windows backend (WIN)

Everything Holm needs from Windows: a notch above all windows that lets clicks through, players, volume, battery, Bluetooth, clipboard, notifications, camera and microphone notices, USB sticks, shortcuts, screen pictures, calls, and safe keeping of secrets. The user never sees this layer as such, only that the features behind it work and that a switch Windows cannot offer is hidden. A feature here is **one capability**; what the user sees with it is in the other chapters.

Features: 55 (6 from the delta or the second pass). Owner decisions: 26.

This is the one chapter that names operating-system interfaces, because the rewrite must use the same ones. Unless a feature says otherwise: it works from Windows 10 version 2004 (build 19041), needs no administrator rights and no permission from the user, and a failure of the Windows call never ends Holm. Class ids, property keys and the database queries are in the *Compatibility contract* of `analysis/platform-windows.md` and move to a specification in Phase 2.

"Event" means Windows calls Holm. "Poll" means Holm looks at an interval. "Call" means it runs only when the app asks.

## Features

### WIN-001 Only what this system can do is offered
- **Behaviour:** The app asks for each capability whether this system has it. A capability that is missing answers "not available" quietly, and its switch, button or menu entry is hidden. On an operating system other than Windows and Linux everything is absent and the notch still runs. Starting Holm does no Windows work for a capability until it is switched on or first used.
- **Edge cases:** On Windows, volume per app, volume and media keys, location and calls are always offered. Not everything missing is hidden: the switch for text recognition stays (WIN-029), and on a system without volume per app (neither Windows nor Linux in 2.10.1, see MED-016) its page says "This system doesn't let other apps change an app's volume." Windows also says that it can report when Handy listens (WIN-041) and that notifications outlive a restart (WIN-037); Linux has no such report and goes by Handy using the microphone. Text recognition depends on the languages installed (WIN-029), battery and Bluetooth on the hardware (WIN-021, WIN-023).
- **Platform:** both.
- **Acceptance:**
  - Given Windows, when Holm starts, then volume per app, media keys, location and calls are offered.
  - Given a system without any backend, when volume keys or location are asked for, then the answer is "not supported" and nothing fails.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-001`; P2T E-023; `CrossPlatformMediaKeysTests.Fallback_platforms_report_unsupported`

### WIN-002 One running copy, and waking it
- **Behaviour:** The app asks: "Am I the only Holm on this data folder? If not, wake the other one." Windows: the lock file `holm-app.lock` in the data folder is opened without sharing; the running copy waits on a named event `Local\Holm_Wake_<tag>` (event, no poll). The user's side is SET-007 and OVL-042.
- **Edge cases:**
  - The lock ends with the process, also after a crash.
  - A restart from inside Holm (`--restart`) waits up to 10 s for the old copy to let go.
  - Without the right to open the lock file, Holm starts anyway.
  - The Microsoft Store copy may see another data folder, so the lock does not catch it: the portable copy also looks in the same Windows session for a process `Holm` of the Store package. This check is skipped with a developer data folder.
  - The tag ignores a trailing separator and upper or lower case of the folder path, and differs per data folder. It must stay as it is, so that old and new Holm see each other.
- **Platform:** both; the package check is Windows only.
- **Acceptance:**
  - Given Holm runs, when it is started again, then no second notch appears and the first is woken, every time.
  - Given Holm 2.10.1 runs on a data folder, when the new Holm starts on the same folder, then only one runs; and the reverse.
  - Given the Store copy runs, when the portable one starts, then the portable one ends (and says why, SET-007).
- **Status:** `keep` (the silent exit is decided in SET-007)
- **Source:** `analysis/platform-windows.md WIN-002`; P2T T-022; P2C C272, C337; `InstanceWakeTests` (both)

### WIN-003 The notch as an overlay window
- **Behaviour:** The app asks for a transparent, borderless window above all others that is not in the taskbar or Alt+Tab and never takes the focus when shown or clicked. Windows: extended window styles "tool window" and "no activate" plus the topmost position (Win32). Set when the window opens and **again after every hide and show**.
- **Edge cases:** Before typing the focus rule is lifted for a moment (WIN-006). A restarted Explorer is not treated specially (WIN-005).
- **Platform:** Windows mechanism; Linux: LNX chapter.
- **Acceptance:**
  - Given a text editor has the focus, when a notch button is clicked, then the editor keeps the focus.
  - Given Alt+Tab or the taskbar, then the notch is not listed; also after a fullscreen app has hidden and shown it again.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-003`

### WIN-004 Clicks beside the notch go through
- **Behaviour:** The app gives the rectangle around the notch's shape; everything outside belongs to the window below. Windows: a window region (Win32), which also cuts what is painted.
- **Edge cases:**
  - The rectangle leaves room for the overshoot of the spring: width × 1.12, height × 1.15 + 2, times the notch size and the screen's scaling, rounded outwards. The width includes both shoulders (up to 10 px each), so a few pixels beside the visible notch still belong to Holm. While the notch moves, the room for the running motion is kept.
  - It is in device pixels, so it is set again when the screen or its scaling changes; otherwise the notch is cut off or shifted.
  - An empty request changes nothing. If Windows refuses the new area, the old one stays.
- **Platform:** Windows; Linux uses the X shape extension.
- **Acceptance:**
  - Given a closed notch, when the user clicks 50 px beside it, then the window below gets the click.
  - Given the notch moves from a 100 % to a 150 % screen, then it is not cut off and clicks still fit.
  - Given the notch opens with bounce, then no edge is cut off during the overshoot.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-004`

### WIN-005 Staying above other topmost windows
- **Behaviour:** The app asks: "If something covers the notch, bring it back on top." The app checks on each change of the front window (event) and every 1.5 s (poll, together with WIN-011, which needs it). Windows: a walk through the windows above the notch, then the topmost position again, only if one really covers it.
- **Edge cases:**
  - Nothing is raised if nothing covers it, because raising forces a redraw.
  - Not while a Holm menu is open (it would flicker) or the notch is hidden.
  - Ignored: invisible, non-overlapping, cloaked and Holm's own windows. At most 1000 windows are looked at. If the notch's own position cannot be read, it counts as covered.
  - 2.10.1 has no step of its own for a restarted Explorer or for waking from sleep: only the 1.5 s check and the notice of changed screens (WIN-010) bring the notch back (from the code, needs a run).
- **Platform:** Windows.
- **Acceptance:**
  - Given another topmost window opens over the notch, when 1.5 s pass, then the notch is on top again.
  - Given nothing covers it for 10 minutes, then its position is never set again.
  - Given a menu of Holm is open, then it does not flicker.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-005`; P2C C173, C258; P2T T-002

### WIN-006 Typing in the notch
- **Behaviour:** For a text field the app asks for the keyboard; when typing ends (Escape, focus lost) it gives it back. Windows: the "no activate" style is removed and the window brought to the front, then the style returns.
- **Edge cases:** Windows allows this only right after a click on Holm. From a timer it is refused, so Holm never takes the keyboard without a user action.
- **Platform:** both.
- **Acceptance:** Given the notch is open over an editor, when the notes field is clicked and text typed, then it lands in Holm; after Escape the next click on the notch does not take the focus.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-006`

### WIN-007 Exact timing while something moves
- **Behaviour:** While an animation runs, the app asks for a precise system timer, and gives it back when the motion ends and when the window closes. Windows: 1 ms timer resolution (winmm).
- **Edge cases:** Every request must be given back; a forgotten one costs battery. It covers every animation of the notch, not only its shape, and the wobble of the Holm window (Jelly). If Windows refuses, the motion runs without it.
- **Platform:** Windows.
- **Acceptance:**
  - Given the notch is at rest, then Holm holds no raised timer resolution.
  - Given a 60 Hz screen, when the notch opens, then the motion is smooth without skipped frames.
- **Status:** `unnecessary?` (a renderer that is paced by the screen's own refresh does not need it)
- **Source:** `analysis/platform-windows.md WIN-007`; P2T T-033

### WIN-008 Giving memory back at rest
- **Behaviour:** The app asks Windows to take back memory that is not in use: 6 s after start, after the notch closes, after music stops and after the first update check, and 5 s after the Holm window closes. Windows: emptying the working set.
- **Edge cases:** Skipped while the pointer is on the notch or the Holm window is open. It only moves memory out of the working set; the private memory stays the same.
- **Platform:** both.
- **Acceptance:** Given the Holm window was closed, when 5 s pass, then the working set drops.
- **Status:** `unnecessary?` (a remedy for the old runtime's memory; measure the new app first)
- **Source:** `analysis/platform-windows.md WIN-008`; P2T T-009, T-010; same behaviour as UPD-015

### WIN-009 Rounded and blurred Holm window
- **Behaviour:** For the "Prism" design the app asks for a window with round corners, because the blur behind it would show square ones (Win32 rounded region). Glass designs ask for acrylic or blur; where Windows refuses, plain transparency.
- **Edge cases:** No rounding while maximized. After a change of scaling the rounding is set only once the window has its new size.
- **Platform:** Windows.
- **Acceptance:** Given the Prism design, when the window is dragged to a screen with other scaling, then all four corners stay round; maximized, then they are square.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-009`

### WIN-010 Screens and scaling
- **Behaviour:** The app asks for the list of screens with name, position, size and scaling, and to be told when it changes (event). The notch sits at the very top edge of the chosen screen (setting `Monitor`, default null = main screen).
- **Edge cases:** The saved value is the display's name, or `X,Y` of its position if it has none, compared ignoring case (OVL-005). If that display is missing: main screen, then the first one. The notch uses the full screen, not the area beside the taskbar. Every change of screens or scaling sets position, size and click area again (WIN-004). Holm must be aware of each screen's own scaling.
- **Platform:** both.
- **Acceptance:** Given the chosen screen is unplugged, then the notch appears on the main one, sharp and in the right size. Given the scaling is changed from 100 to 150 %, then the notch follows without a restart.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-010`

### WIN-011 What is in front
- **Behaviour:** The app asks for its screen: is a fullscreen app in front, which program is it, is it maximized? Asked on each change of the front window (event) and every 1.5 s (poll). Windows: the front window (Win32), the shell's "user notification state", and a foreground event hook.
- **Edge cases:**
  - Fullscreen only if all three hold: the shell says busy, fullscreen or presentation; the program is not the Explorer; its window covers the whole screen. The last one is needed because the shell goes on saying "fullscreen" after Alt+Tab out of a game.
  - The shell states that count are 2 (busy), 3 (fullscreen 3D) and 4 (presentation). A front window on another screen counts as nothing.
  - An unreadable program has an empty name. **Proposal:** a process id that Windows uses again never gives the old name.
  - The foreground event alone is not enough: a program that turns fullscreen while already in front (F11 in a browser) is found by the poll (inferred from how the event works, to be tested). The shell's own message about fullscreen programs does not replace the poll: in a measurement it was missing for one of 12 changes (`architecture.md` 3.5).
  - Changes to one of Holm's own windows are left out of the event and noticed only by the poll. The poll also runs while the notch is hidden. If the shell gives no state, it counts as not fullscreen.
- **Platform:** both.
- **Acceptance:**
  - Given a fullscreen game on screen 2 and the notch on screen 1, then the notch stays.
  - Given the user tabs out of the game, then the notch is back at once.
  - Given a browser in front turns fullscreen with F11, then the notch is gone within about 1.5 s.
- **Old behaviour:** the name was remembered for the last process id, so a reused id could give the former program's name.
- **Status:** `keep, fix` (never the wrong program name)
- **Source:** `analysis/platform-windows.md WIN-011`; P2C C258; P2T T-002

### WIN-012 A click elsewhere
- **Behaviour:** While something is open that a click outside should close, the app asks to be told of the next press of a mouse button on a window that is not Holm's. Nothing runs while nothing is open.
- **Edge cases:**
  - The press that opened the notch does not count. Menus and other windows of Holm are its own.
  - Both the left and the right button count, also when swapped; the middle one does not.
  - If the pointer's position cannot be read, nothing closes. No window below the pointer counts as elsewhere.
  - "Open" also means a pop-up line, the volume view and a task card that goes by itself; not a pinned large clock.
- **Platform:** both. Windows today: button state and the window below the pointer (Win32), poll every 35 ms.
- **Acceptance:**
  - Given an open notch, when the desktop is clicked, then it closes at once. Given a click in Holm's own menu, then it stays open.
  - **Proposal:** given a very short click (under 35 ms), then the notch closes too.
  - Given everything is closed, then no timer runs for this.
- **Old behaviour:** a click shorter than 35 ms could be missed.
- **Status:** `keep, fix` (short clicks)
- **Source:** `analysis/platform-windows.md WIN-012`; P2T T-039

### WIN-013 Global shortcut
- **Behaviour:** The app asks for one key combination that works in every program (default Ctrl+H, settings `HotKey` true, `HotKeyCombo`). Windows: a registered hot key (event); holding it counts once.
- **Edge cases:**
  - Another program already has it: the answer is "taken" and Holm runs on. In 2.10.1 the user is told only with `HideNotch` on ("{0} is taken by another app" / "The notch stays visible · choose another shortcut in Settings", 8 s) or after choosing a new one ("The shortcut stays {0}", 6 s); otherwise it is only logged. Telling the user always is decided in OVL-038.
  - With `HideNotch` on the shortcut is active even if `HotKey` is off.
  - Changing it frees the old one first. It is given back while the shortcut dialog is open, so that the keys can be typed.
  - Allowed keys: A to Z, 0 to 9, F1 to F12, Space, with Ctrl, Alt or Win unless it is an F key. Unusable text means Ctrl+H.
- **Platform:** both.
- **Acceptance:**
  - Given another app holds Ctrl+H, when Holm starts, then the answer is "taken" and the notch still opens with the mouse (the message: OVL-038).
  - Given the setting "alt+ctrl+n", then Ctrl+Alt+N works and is shown that way.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-013`; `HotKeyComboTests` (all)

### WIN-014 Caps Lock went on or off
- **Behaviour:** With `CapsLock` (default true) the app is told when Caps Lock changes. Windows: a low-level keyboard hook (event). **Every key press of the whole PC passes through it.** It compares the key code with Caps Lock and passes the key on at once; nothing else is read, stored or logged.
- **Edge cases:**
  - The new state is read 60 ms after the press, because Windows switches it after the hook ran. Holding the key counts once; other keys meanwhile do not end the press.
  - **Proposal: a hook never waits for Holm's user interface.** It runs on its own thread, answers from values already at hand, and hands the work on. One hook can serve this feature and WIN-015.
  - If Windows refuses the hook, the other features go on and the reason is in the log.
  - No hook exists while both features are off.
- **Platform:** both.
- **Acceptance:**
  - Given Caps Lock is off, when the key is held for 2 s, then one "on" is reported.
  - Given Holm's user interface is blocked for 2 s, when the user types in another program, then no key is delayed.
  - Given `CapsLock` and `NotchOnlyPopups` are off, then no keyboard hook is installed.
- **Old behaviour:** the hook ran on the thread of the user interface, so a busy Holm delayed typing in every program. A refused hook was not noticed.
- **Status:** `keep, fix` (keys are never delayed)
- **Source:** `analysis/platform-windows.md WIN-014` and *Threads*; P2T section 7 (keyboard hook); `CapsLockTests` (all)

### WIN-015 Taking over volume and media keys
- **Behaviour:** With `NotchOnlyPopups` (default false) Holm takes the seven volume and media keys before Windows does, so that Windows shows no pop-up of its own. Volume moves to the next even percent (41 % becomes 42 % or 40 %). Windows: low-level keyboard hook that swallows these keys (event).
- **Edge cases:**
  - Keys: mute, quieter, louder, next, previous, stop (pauses), play/pause. Holding a key repeats.
  - Not taken: every key while the notch is hidden for a fullscreen app; the media keys while no player exists. Those presses reach Windows as usual.
  - **Proposal:** pressing and releasing a key are treated alike, even if the situation changes in between.
  - 2.10.1 also takes the keys while the notch is hidden by choice, and the volume keys without an output device, where they then do nothing. Handing them back is decided in MED-015.
  - A volume key unmutes first. Holm's own change gives no volume event (WIN-016), so the pop-up is shown directly.
  - **Proposal:** the hook rules of WIN-014 apply: "take it or not" is decided from values already at hand.
- **Platform:** both. Linux with X11 since 2.10.1, where an unwanted key cannot be handed back (DLT-007).
- **Acceptance:**
  - Given the switch is on and the volume is 38 %, when "louder" is pressed, then it is 40 % and only Holm's pop-up shows.
  - Given no player, then play/pause reaches Windows.
  - Given play/pause is held and the player quits before the release, then Windows gets neither the press nor the release.
  - Given Holm's user interface is blocked for 2 s, then keys in other programs are not delayed.
- **Old behaviour:** a second hook beside WIN-014, also on the thread of the user interface, with the same delay. It decided anew for press and release, so one of the two could reach Windows alone.
- **Status:** `decide` (when Holm gives keys back: MED-015; fixed in any case: keys are never delayed, press and release stay together)
- **Source:** `analysis/platform-windows.md WIN-015` and *Threads*; DLT-007; `CrossPlatformMediaKeysTests.A_volume_key_moves_two_percent`

### WIN-016 Volume, mute and the default output
- **Behaviour:** The app asks for level and mute of the default output, sets them, and is told when another program changes them or another output becomes the default. Windows: Core Audio callbacks (event).
- **Edge cases:** Holm's own changes are marked and not reported back. Setting a level above 0 unmutes. The level is the one Windows keeps for the whole device, not worked out from its channels. The volume is that of the default device for *multimedia* (Windows keeps separate defaults for multimedia, console and communications). No output device: "none", not 0 %. After a change of the default, everything refers to the new one.
- **Platform:** both.
- **Acceptance:**
  - Given another program changes the volume, then the pop-up shows; given Holm's own slider is dragged, then no pop-up answers.
  - Given headphones become the default, then the slider follows them.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-016`

### WIN-017 Listing and choosing the output
- **Behaviour:** The app asks for all active outputs with name and kind (headphones, headset, HDMI, speakers), sorted by name, and can make one the default for everything: music, system sounds and calls. The list is official Core Audio; **making one the default uses an undocumented Windows interface**.
- **Edge cases:**
  - **Proposal:** if Windows refuses or the interface is gone: the old output stays for all three defaults (what was already changed is set back), the user is told, and is offered Windows' own sound settings.
  - A device without a name is "Unknown device". With one output there is no button.
- **Platform:** both.
- **Acceptance:**
  - Given speakers and a headset, when the headset is picked, then music and calls both use it.
  - Given Windows refuses, then the old output stays ticked and a message says so.
- **Old behaviour:** a refusal was silent. The three defaults (system sounds, then music, then calls) are set one after another, so a refusal at a later one left the earlier ones changed.
- **Status:** `keep, fix` (a refusal is shown)
- **Source:** `analysis/platform-windows.md WIN-017`; silent refusal: old code `Holm.App/NotchWindow.Output.cs:85-93`

### WIN-018 Loudness of what is playing
- **Behaviour:** With `ReactiveEqualizer` (default true) and while music shows, the app asks how loud the sound is right now. Windows: loopback recording of the default output (WASAPI), read every 10 ms on its own thread. No microphone is opened, so Windows shows no recording sign.
- **Edge cases:** It follows a change of the default output within about 1.5 s. After an error it tries again after 0.5 s, 1 s, 1.5 s and so on up to 5 s; until then the app shows bouncing bars. It listens to the default device for *console*, the volume (WIN-016) belongs to *multimedia*; normally both are the same device (using one for both is decided in MED-008). Formats read are 32-bit float and 16-bit integer; another one counts as an error. It ends when the music pauses or the bars are not shown.
- **Platform:** both.
- **Acceptance:** Given music plays, when it is paused, then the bars fall and the recording ends. Given no recording can be opened, then the bars bounce instead of freezing.
- **Status:** `keep, fix` (one device for bars and volume, MED-008)
- **Source:** `analysis/platform-windows.md WIN-018`; P2T T-032

### WIN-019 Volume per app
- **Behaviour:** While the mixer page is open, the app asks for one row per program with sound: name, icon, level, muted, playing; it can set level and mute. Windows: audio sessions of the default output (event).
- **Edge cases:**
  - One program with several sessions is one row: the loudest level, muted only if all are. Programs without a known file stay apart.
  - Left out: system sounds, ended sessions, Holm itself. At most 6 rows, playing first, then by name.
  - A missing or technical session name falls back to the description in the program file, then to the file's name. Without an icon a general symbol shows. Holm's own changes of a level are not reported back.
  - In 2.10.1 the page says "No app is playing sound right now." also without an output device or after a failure, and does not follow a change of the output while it is open. An honest text and following the output are decided in MED-016.
  - Windows reports new sessions only after they were listed once, and only to a multithreaded COM apartment, so this work is off the user-interface thread.
- **Platform:** both.
- **Acceptance:** Given a browser with three sessions, then there is one row and its slider moves all three. Given the mixer closes, then nothing listens any more.
- **Status:** `keep, fix` (true message, follows the output, MED-016)
- **Source:** `analysis/platform-windows.md WIN-019`; P2T T-038; `AppVolumeTests` (all)

### WIN-020 What is playing, and controlling it
- **Behaviour:** The app asks for the title, artist, cover, position and possible actions of the current player, is told of changes, and can play, pause, skip, seek, shuffle and repeat. Windows: the system media controls (WinRT, event).
- **Edge cases:**
  - Several players: the current one if it plays, else the first that plays, else the current, else the first.
  - In 2.10.1 nothing shows if the player chosen this way has no title, even if another one plays (decided in MED-002). A missing artist is filled with the album artist. A speed of 0 or less counts as 1.
  - Position and seeking are relative to the start the player reports.
  - A cover is read up to 8 MiB and 10 s. A player that refuses a command changes nothing. If Windows does not say what a player can do, play/pause is offered.
  - In 2.10.1, if Windows' media controls cannot be reached at the start, no player shows until Holm is restarted; only the log says so. **Proposal:** Holm tries again.
- **Platform:** both.
- **Acceptance:** Given a paused video in the browser and Spotify playing, then Spotify shows. Given a cover of 20 MB, then no cover shows and nothing hangs.
- **Status:** `keep, fix` (a player without a title no longer hides another, MED-002; second try at the start)
- **Source:** `analysis/platform-windows.md WIN-020`; P2C C338

### WIN-021 Battery, charger and sleep
- **Behaviour:** The app asks for percent, charging and "on mains", is told of every single percent and every plug or unplug, and when the PC goes to sleep or wakes. Windows: power setting notifications and suspend/resume notices (event).
- **Edge cases:** The ordinary power message does not come for each percent, so the two special ones are needed. If one is refused, Holm runs on and reads the value when the notch opens. No battery: "none".
- **Platform:** both.
- **Acceptance:** Given 21 %, when it falls to 20 %, then the app is told without polling. Given a desktop PC, then no battery shows. Given the PC wakes, then the app is told.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-021`

### WIN-022 Bluetooth batteries
- **Behaviour:** The app asks for the Bluetooth devices with a battery value: name, icon, percent, connected. Windows: device properties it already knows (SetupAPI, call); no radio traffic. Read at start and each time the notch opens; reading also after Bluetooth events is decided in MED-019 and MED-021.
- **Edge cases:**
  - Opening never waits: the last known values show, the reading runs in the background, never twice at once. An unchanged result redraws nothing; a failed one is only logged.
  - Whether a device is connected comes from an **undocumented property**. Fallback: unknown counts as connected here, but not in the menu of WIN-023.
  - Several entries of one device are merged by address. The PC itself is left out. The endings " Hands-Free AG", " Hands-Free", " Avrcp Transport" and " Stereo" are cut from names that come from a part of the device. Without a name: "Bluetooth device".
  - Icon by device class first: audio is headphones; an input device is mouse, keyboard (also keyboard and pointer in one) or controller; phone. Then by words in the name, first hit wins: keyboard (`keyboard`, `tastatur`, `keys`, `clavier`, `teclado`), mouse (`mouse`, `maus`, `mx ` at the start, `trackball`, `trackpad`), headphones (`buds`, `pods`, `head`, `kopfh`, `ear`, `anc`, `crusher`, `wh-`, `wf-`, `bose`, `beats`, `jbl`, `sony`, `sennheiser`, `jabra`), controller (`controller`, `xbox`, `dualsense`, `gamepad`), pen (`pen`, `stift`), else "other".
- **Platform:** both.
- **Acceptance:**
  - Given headphones at 70 %, when the notch opens, then 70 % shows without connecting anything.
  - Given "MX Keys" without a class, then a keyboard shows; "MX Master 3" shows a mouse.
  - Given a reading that takes 3 s, when the notch is opened twice, then it opens at once both times and one reading runs.
- **Status:** `keep, fix` (values stay current, MED-019, NTF-024)
- **Source:** `analysis/platform-windows.md WIN-022`; P2C-010, P2C-015 (C068, C172, C193)

### WIN-023 Bluetooth on or off, connect and disconnect
- **Behaviour:** The app asks whether Bluetooth is on, switches it, lists the paired devices, and connects or disconnects one. Windows: WinRT radio control for the switch; for a device, the reconnect and disconnect request to its audio driver (Core Audio and kernel streaming, call).
- **Edge cases:**
  - **Only sound devices** can be connected this way. Others are listed with "Connected" or "Connects by itself when it's on and nearby". If Windows does not say whether a device is connected, the menu shows it as not connected.
  - Windows must answer "allowed" when Holm asks for access to the radio; otherwise the switch cannot be used.
  - "Done" means the driver accepted for at least one sound part of the device; the connection follows later.
  - Hands-free parts of a headset carry no address and are recognised by the device they belong to.
  - No Bluetooth: the button is hidden. A radio once found is remembered, so the button stays if the adapter is pulled out later. Refused by Windows: "Can't turn Bluetooth on", "Can't turn Bluetooth off", "Can't connect …" or "Can't disconnect …" (seen in the open notch: MED-018).
- **Platform:** both.
- **Acceptance:** Given a paired headset that is switched on, when picked, then it connects. Given a mouse, then its row cannot be clicked. Given a PC without Bluetooth, then there is no button.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-023`

### WIN-024 Start with Windows
- **Behaviour:** The app asks whether Holm starts at sign-in and changes it. Windows: value `Holm` with the quoted program path in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (call).
- **Edge cases:** It is on only if the value names the program that is running, so a moved program shows "off". Windows' own switch under "Startup apps" is not read by 2.10.1: if Holm is off there, its switch still shows "on". **Proposal:** Holm reads it and shows "off". In a self-test nothing can be changed. The entry must keep its form: an old entry works on after the update. The Microsoft Store version, which is built from its own branch, uses its own startup task instead.
- **Platform:** both.
- **Acceptance:** Given the switch is turned on, then the value holds the quoted path; turned off, then it is gone. Given an entry written by 2.10.1, when the program is replaced in place, then the switch shows "on".
- **Status:** `decide` (Windows' own switch; showing a failure is decided in SET-008)
- **Source:** `analysis/platform-windows.md WIN-024`; same behaviour as SET-008, UPD-011

### WIN-025 The clipboard changed, and who changed it
- **Behaviour:** The app is told of each clipboard change, with the names of the formats and the program that owns it. Windows: clipboard listener (event).
- **Edge cases:**
  - Listening runs while any of `ClipboardHistory`, `ClearPasswords`, `Beam`, `Screenshots`, `Totp` is on (all default true). Switching the history off alone does not end it.
  - The format names are judged **before** any content is read. Marked by a password manager (`ExcludeClipboardContentFromMonitorProcessing`, `x-kde-passwordManagerHint`): private. `Clipboard Viewer Ignore`, or `CanIncludeInClipboardHistory` present and 0 or unreadable: not kept.
  - The source may still hold the clipboard, so reading waits: history and passwords 120 ms, Beam 150 ms, 2FA keys 180 ms, screenshots 1.5 s (in case the file is saved too, TLB-009).
  - Pictures owned by `SnippingTool`, `ScreenClippingHost` or `ScreenSketch` count as screenshots.
- **Platform:** both.
- **Acceptance:** Given a password copied from a password manager that marks it, then it never enters the history. Given all five switches are off, then Holm does not listen.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-025`; P2F seam 5; P2T T-043; `ClipboardFormatsTests` (all)

### WIN-026 A picture of the screen
- **Behaviour:** The app asks for a rectangle of the screen as pixels, for example for the colour picker. Windows: one screen copy (GDI, call), including transparent windows.
- **Edge cases:** A failure gives "no picture". It never blocks the notch. Everything borrowed from Windows is given back, however often it is used.
- **Platform:** both.
- **Acceptance:** Given a pure red pixel, when picked, then the code is that of pure red. Given 1000 pictures in a row, then Holm holds no more Windows handles than before.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-026`; P2C C350

### WIN-027 Frames for screen sharing
- **Behaviour:** The app asks for a screen area again and again, scaled down, with the mouse pointer drawn in. Windows: scaled screen copy (GDI); the app asks every 42 ms, longest side 1280.
- **Edge cases:** On the lock screen and the administrator prompt there is no picture, but the sharing goes on. **Proposal:** meanwhile the viewers get the sign of life every 3 s, so that they stay connected; 2.10.1 sent none (decided with CAL-005). The pointer is at least 12 px when the picture is scaled down. While no viewer can take a picture, none is made. If transparent windows cannot be included, it copies without them. The screen handle belongs to one thread, so it is taken for each frame on the thread that copies.
- **Platform:** both.
- **Acceptance:** Given a running share, when the PC is locked and unlocked, then the share continues without a restart.
- **Status:** `keep, fix` (viewers lost during the lock screen, CAL-005)
- **Source:** `analysis/platform-windows.md WIN-027`; P2T T-046

### WIN-028 Holm's own windows stay out of the picture (privacy)
- **Behaviour:** Before sharing, the app asks Windows to leave Holm's windows out of every recording; viewers see what is behind them. Windows: display affinity "exclude from capture" (from Windows 10 version 2004).
- **Edge cases:** The windows are the notch, the sharing badge and the Holm window. If Windows refuses for one of them, all are painted black in every frame, the notch with a rim of 8 px. Their positions are read every 100 ms, so a window being moved can show at its edge. Whether all other Holm windows are left out too is decided with CAL-004.
- **Platform:** Windows; on Linux only the black paint exists.
- **Acceptance:** Given a share with an open chat in Holm, then the viewer never sees the chat. Given Windows refuses, then a black area shows there.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-028`

### WIN-029 Text in a screenshot
- **Behaviour:** The app asks for the text in a picture file (`ScreenshotText`, default true). Windows: its own text recognition in the user's languages, on this PC (WinRT, call).
- **Edge cases:** Needs a Windows language with text recognition; without one the button is not offered, though the settings switch "Copy text from screenshots" stays. If there are such languages but none is the user's: "Windows can't read text: add a language with OCR". Pictures that are too big are scaled down first; the rotation of photos is respected. No text is its own answer, not an error.
- **Platform:** both; Linux needs `tesseract`.
- **Acceptance:** Given no such language, then "Copy text" is not offered. Given a picture larger than the recogniser's limit, then text still comes back. Given the network is off, then it works the same.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-029`; `analysis/second-pass-strings.md` (texts of the screenshot card)

### WIN-030 Internet lost and back
- **Behaviour:** With `Connectivity` (default true) the app is told when the PC loses or regains the internet. Windows: Network List Manager (COM, event). Online means internet over IPv4 or IPv6.
- **Edge cases:** A network without internet (hotel login page, router without a line) is offline. The flags that count as online are 0x40 (IPv4 internet) and 0x400 (IPv6 internet). Only real changes are told. If Windows cannot say, the answer is "unknown" and nothing is announced.
- **Platform:** both.
- **Acceptance:** Given a router loses its line while Wi-Fi stays, then the app is told "offline". Given the same state is reported twice, then it is told once.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-030`; `OutageTests.Internet_means_the_internet_flags`

### WIN-031 The current network link
- **Behaviour:** For the network page the app asks: Wi-Fi or cable, network name, signal bars, link speed, adapter. Windows: WinRT network information (call).
- **Edge cases:** Windows can refuse the Wi-Fi name when location access is off. Then the page says "Name hidden by Windows (location is off)" and shows the rest.
- **Platform:** both.
- **Acceptance:** Given location access is off, then speed and bars still show, with that text instead of the name.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-031`

### WIN-032 USB stick plugged in, removed, ejected
- **Behaviour:** With `UsbDrives` (default true) the app is told when a stick arrives (name, size, free space) or goes, and can eject it. Windows: device change messages (event) and the safe-removal request (configuration manager, call).
- **Edge cases:**
  - The messages reach only a real, hidden top-level window; a message-only window gets none.
  - Only drives Windows calls *removable*; external hard disks usually are not. Discs, network drives and drives that are not ready (an empty card reader) do not show. A and B are left out of the drives already there at the start. Without a label: "USB drive".
  - **Before ejecting, Holm checks again that the drive is removable.** Ejecting an internal disk would detach its controller.
  - Three tries, 500 ms apart. Answers: "It's still in use – close what's open on it", "Not a removable drive", "Can't find the drive", "Can't find the device", "It didn't let go".
- **Platform:** both.
- **Acceptance:** Given a file on the stick is open, when Eject is pressed, then the first message shows and the stick stays. Given an internal disk's letter, then nothing is ejected.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-032`; P2S T309

### WIN-033 Who uses the microphone
- **Behaviour:** The app is told which programs record from any microphone, and since when. Windows: recording sessions of all input devices (Core Audio, event, settled for 150 ms). Holm opens no recording itself.
- **Edge cases:** A muted recording counts too. "Since" is when Holm first saw the recording, so one that began earlier counts from Holm's start. A program whose file cannot be read is not listed. Fallback if this source fails: the registry record (WIN-035). `Privacy` (default true) only decides what is shown; the watching always runs, because calls are recognised from it.
- **Platform:** both.
- **Acceptance:** Given a call app opens the microphone, then its name appears, and goes when it stops. Given it is muted in the app but still records, then it stays listed.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-033`; P2C C126; P2T T-029

### WIN-034 Who uses the camera
- **Behaviour:** The app is told which programs use a camera, without opening one. Windows: the sensor activity monitor of Media Foundation (event).
- **Edge cases:** From which Windows version this monitor exists is not known from the old code. Fallback if it is missing or fails: the registry record (WIN-035). That record is also used beside it, because old virtual cameras appear only there. A program that cannot be read is called "Camera".
- **Platform:** both.
- **Acceptance:** Given two programs share a camera, then both are named. Given the monitor cannot start, then a program using the camera is still named.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-034`; P2C C127

### WIN-035 Camera and microphone from Windows' own record (fallback)
- **Behaviour:** Reads the record Windows keeps for its privacy page: `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore`, for microphone and webcam. Each program is a subkey: a package name, or `NonPackaged\` and the path with `#` for `\`. In use means `LastUsedTimeStart` above 0 and `LastUsedTimeStop` 0. Windows tells Holm of changes (event, settled for 300 ms).
- **Edge cases:**
  - A crashed program leaves its record open. So every 5 s, **only while something is in use** (also when WIN-033 or WIN-034 found it), Holm checks that this very program has been running since before the recording began. Records of Store apps expire after 12 h.
  - A new recording of the same program is a new start time, so a new call counts from 0:00.
  - The name shown is the known product name, else the file's description if it has at most 30 characters, else the file's name; for packages the package name in words.
- **Platform:** Windows.
- **Acceptance:** Given a program crashes while recording, then its notice goes within about 5 s. Given nothing records, then no timer runs.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-035`; P2C-023 (C123); P2T T-029; P2S T324

### WIN-036 Muting the microphone
- **Behaviour:** The app asks to mute or unmute the microphone for every program. Windows: the default recording device **and** the default one for calls are both muted (Core Audio, call), so that a call cannot hear the user either way.
- **Edge cases:** The shown state is that of the default recording device. No microphone: "none".
- **Platform:** both.
- **Acceptance:** Given different default microphones for calls and recording, when muted in Holm, then both are silent; unmuted, then both are on.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-036`

### WIN-037 Reading notifications
- **Behaviour:** With `Messages` (default true) or `AllNotifications` (default false) the app asks for the notifications in Windows' notification centre: app, text, time. Windows: the notification listener (WinRT). **The user must allow notification access**; Holm asks for it at the start and when one of the two is switched on.
- **Edge cases:**
  - Windows sends change events only to installed packages. The portable Holm learns of a new notification through WIN-038 and then asks the listener.
  - Access can be withdrawn at any time. **Proposal:** at the latest when the notch is next opened, the texts disappear, the counts stay, and the hint "Allow notification access…" with the way to Windows' settings returns.
  - If access was refused, Holm looks again, without asking, each time the notch opens, but only with `Messages` on. With `AllNotifications` alone, access granted later counts only after a restart or after switching it off and on.
  - Where Windows offers no listener: "Windows doesn't share notification text here – app badge counts only".
  - Notifications outlive a restart of Holm, so read marks are kept.
- **Platform:** both.
- **Acceptance:**
  - Given access is refused, then badge counts still work and the hint shows.
  - Given access is withdrawn while Holm runs and no new notification comes, when the notch opens, then the texts are gone and the hint shows.
- **Old behaviour:** the withdrawal was noticed only when the stored notifications next changed; until then old texts stayed.
- **Status:** `keep, fix` (withdrawn access is respected when the notch opens)
- **Source:** `analysis/platform-windows.md WIN-037`; P2C-009, P2C-018; P2T N-030; P2S T323; old code `Holm.Platform.Windows/WindowsNotificationsPlatform.cs` (reading skips the access check while the fingerprint of the notifications is unchanged)

### WIN-038 App badge counts, and noticing new notifications
- **Behaviour:** The app asks for the numbers on other apps' taskbar icons, and to be told when notifications change. The old app uses **no documented way** for either in the portable version. It reads a copy of Windows' own notification database `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`, without a permission. Every 2 s (poll) it compares a small fingerprint (about 0.2 ms by the old code's comment); a folder watcher makes it faster (700 ms after the last write). Both run only with `Messages` or `AllNotifications` on, also if access is refused. Only after a change is the database copied and read.
- **Edge cases:**
  - The fingerprint is size and time of the database and of its `-wal` file, plus the first 48 bytes of its `-shm` file. Those bytes are needed: Windows keeps that file in memory, so its time never moves, and the folder watcher can miss a write.
  - Windows' file is never opened as a database, only copied, together with its `-wal` file. The copy lies in a private temporary folder and is deleted at once, also after an error.
  - Only badges are decoded. The content of notifications is only fingerprinted, never read from there.
  - The latest badge per app wins. A new badge with the same number is noticed as new. What counts as unread after the user looked at the app is decided in NTF-006. A badge without a number is no count.
  - If the file is missing, locked or has another structure after a Windows update: no counts, and everything else works on. **Proposal:** a pause before the next try, also if the fingerprint cannot be read.
- **Platform:** Windows.
- **Acceptance:**
  - Given WhatsApp's badge goes from 2 to 3, then Holm shows 3 within about 3 s.
  - Given no change for 10 minutes, then the database is never copied.
  - Given a database with an unknown structure, then no count shows, nothing fails, and the copying is not repeated every 2 s.
- **Old behaviour:** if the fingerprint could not be read (file missing or locked), Holm tried a full read every 2 s. An unknown structure was tried again only after the next change.
- **Status:** `decide` (keep this fragile source or not)
- **Source:** `analysis/platform-windows.md WIN-038`; P2T T-011 and section 7; P2C C040, C044; repeated reads: old code `Holm.Platform.Windows/WindowsNotificationsPlatform.cs` (check of the fingerprint)

### WIN-039 App logos for notifications
- **Behaviour:** The app asks for the logo of an app that sent a notification. Windows: the app's own logo at 64 px (WinRT, call), kept in memory.
- **Edge cases:** At most 1 MiB and 5 s. 128 logos are kept; an app without a logo is not asked again each time (the last 256 apps are remembered).
- **Platform:** both.
- **Acceptance:** Given an app without a logo sends 10 notifications, then it is asked once.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-039`

### WIN-040 Keeping a secret for this user only, and the user's name
- **Behaviour:** The app gives bytes and a purpose and gets bytes that only this Windows user on this PC can open again, with the same purpose. Windows: DPAPI for the current user, with the purpose as additional entropy, without any question to the user (call). The app also asks for the user's display name, else the sign-in name, cut to 40 characters.
- **Edge cases:**
  - **These three purposes must stay byte for byte**, in ASCII without an end mark, or saved data becomes unreadable: `WinNotch friends key` (friends identity; the former product name is intended), `Holm account` (account sign-in and data key), `Holm TotpStore v1` (authenticator entries).
  - Another Windows user, another PC or another purpose: it does not open, which is an answer, not a crash. What happens then: SET-014, CRY-004.
- **Platform:** Windows; Linux has its own form (LNX chapter).
- **Acceptance:**
  - For each of the three purposes: given data sealed by Holm 2.10.1, when the new app opens it as the same Windows user, then the bytes are equal; **and the reverse**.
  - Given one changed byte or another purpose, then it does not open.
  - Given a one-byte secret, then it opens too.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-040` and its *Compatibility contract*; same data as SET-013, CRY-002; test vectors 30 and 47 in `analysis/crypto.md`

### WIN-041 Following the dictation app Handy
- **Behaviour:** With `Dictation` (default false) the app is told when Handy listens, also if Handy was installed only after Holm started (TLB-015), and moves Handy's own bar off the screen so that the notch shows instead. Windows: window events (event); a check every 1 s only while dictating, because an end was once missed.
- **Edge cases:** Handy's bar is recognised by process `handy`, window class `Tauri Window` and title `Recording`; a new Handy version can break that, and then Holm simply shows nothing. The bar is moved, never hidden or closed. A hanging Handy never blocks Holm. Position events are asked for from Handy's process only; otherwise every mouse move would wake Holm. If Handy's bar is switched off in Handy, there is nothing to follow, and Holm says "Turn Handy's overlay on" / "Handy › Settings" (5 s). Switching `Dictation` on starts Handy hidden if it is installed. While it is on, Windows reports every window that is shown or hidden on the PC.
- **Platform:** Windows; on Linux Holm goes by Handy using the microphone, and its bar stays visible (TLB-013).
- **Acceptance:** Given Handy runs, when dictation starts, then the notch shows it and Handy's bar is on no screen. Given `Dictation` is off, then Holm watches no windows for this.
- **Status:** `decide` (depends on another product's window title; default: keep, off by default)
- **Source:** `analysis/platform-windows.md WIN-041`; P2T S-066, T-052

### WIN-042 Finding, starting and installing Handy (security)
- **Behaviour:** The app asks whether Handy is installed, starts it in the background, or opens its release page after the user's click (TLB-015, question 21). Windows: the uninstall record in the registry, else `%LOCALAPPDATA%\Handy\handy.exe`.
- **Edge cases:**
  - Only the installed path is started; links are refused.
  - **Only if the owner brings the download back (answer 21a):** the installer comes only from Handy's latest release on GitHub over HTTPS; at most 5 redirects, each only to `github.com`, `api.github.com` or `githubusercontent.com` and its subdomains; at most 200 MiB and 15 min. It is deleted afterwards. Without a SHA-256 checksum in the release no download is requested; with a wrong one nothing runs.
  - With 21a: a file whose signature Windows finds faulty is not started.
  - The Microsoft Store version, which is built from its own branch, opens Handy's page instead; the 2.10.1 this catalogue describes has no such case.
- **Platform:** Windows; the same request on Linux is LNX-031.
- **Acceptance:** Given Handy is not installed, when the user asks for it, then its release page opens and Holm downloads nothing. Only with 21a: given a release without a checksum, then nothing is downloaded. Given one changed byte, then the installer does not run. Given a redirect to any host outside GitHub's, then it stops.
- **Status:** `decide` (decided by the planner: the page instead of the installer)
- **Source:** `analysis/platform-windows.md WIN-042`; P2C C290; P2T N-031; `WindowsSecurityTests` (the five about Handy and signatures); `ClientPlatformSecurityTests.HandyBridge_blocks_untrusted_redirects_on_release_and_download`

### WIN-043 Approximate location
- **Behaviour:** With `Weather` and `WeatherAutoLocation` (both default true) and no place saved, the app asks once per start for a rough position for the weather. Windows: its location service (WinRT, call), asked for 10 km accuracy, up to 24 h old; the result is rounded to 0.1°.
- **Edge cases:** Holm never asks for location permission; it takes what Windows gives without one. What current Windows 11 does then is not known from the code. Refused, off or no answer within 10 s (12 s in all): no position, and the user can choose a place.
- **Platform:** both since 2.10.1.
- **Acceptance:** Given location is off in Windows, then the weather still works with a chosen place. Given a position, then only the rounded one is stored or sent.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-043`; DLT-010 (Linux)

### WIN-044 Sounds
- **Behaviour:** The app asks to play the alarm or one of Holm's own sounds without waiting for it. Windows: `Alarm01.wav` from Windows' media folder, else the system's exclamation sound; for Holm's own sounds the system's "asterisk" sound is the fallback (winmm, call).
- **Edge cases:** One sound at a time; a new one replaces the last.
- **Platform:** both.
- **Acceptance:** Given two messages in quick succession, then the second sound replaces the first and Holm keeps running. Given `Alarm01.wav` is missing, then a system sound plays.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-044`

### WIN-045 Microphone and speaker for calls
- **Behaviour:** The app asks for the microphone and speaker of a call as one-channel sound in its own rate. Windows: the default *communications* devices, marked as a call so that Windows removes echo and noise (WASAPI, own thread, read every 10 ms, only during a call). **Windows' privacy settings must allow the microphone for desktop apps.**
- **Edge cases:** A device that disappears: the call goes on with the new default, tried again after 0.3 to 3 s (microphone) or at most once a second (speaker). If the user makes another device the default during the call, the call changes over to it at once (within a second, without ending). Only if the new one does not open, it stays on the old one and says so (CAL-022). A device that offers no echo or noise removal is used without it. Problems are told apart by Windows' error: blocked 0x80070005, missing 0x80070490, in use 0x8889000A, else failed. Sound beyond the 500 ms speaker buffer is dropped, so the delay does not grow.
- **Platform:** both.
- **Acceptance:** Given microphone access is off in Windows, then the call says "blocked", not "missing". Given the headset is unplugged during a call, then the sound goes on through the new default. Given a running call, when the user chooses another microphone or speaker in Windows, then the call uses it within a second and goes on.
- **Old behaviour:** A new default device was taken only when the old one failed.
- **Status:** `decide` (decided by the planner: follow the new default device at once)
- **Source:** `analysis/platform-windows.md WIN-045`

### WIN-046 Camera for calls
- **Behaviour:** The app asks for camera pictures up to a given size. Windows: media capture (WinRT, event); the front camera first, the largest format within the size, nearest to 30 pictures a second; if none fits, the smallest with 15 or more. Only the newest picture is kept. **Windows' privacy settings must allow the camera for desktop apps.**
- **Edge cases:** If another program has the camera, Holm tries to share it, else says "in use" (0xC00D3704, 0xC00DABE4). Blocked by Windows is told apart from missing.
- **Platform:** both.
- **Acceptance:** Given another program uses the camera, then the call still gets a picture where Windows allows sharing, else it says "in use". Given the call ends, then the camera is released.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-046`

### WIN-047 Opening links, files, folders and apps (security)
- **Behaviour:** The app asks Windows to open a link or file, to show a file in its folder, or to bring an app to the front by its app id. Windows: the shell and Explorer (call). Only safe targets are opened; the list is SET-024.
- **Edge cases:**
  - Refused: `http`, `file`, network paths, other schemes, control characters, and links in the file system. "Show in folder" also refuses quotes, relative paths and paths that begin with `-`; for a whole drive it opens the drive.
  - An app id may hold only letters, digits and `._!-`, begins with a letter or digit, has no `..`, and is at most 200 characters.
  - Explorer is started from the Windows folder, never by searching.
  - The opened window may come to the front.
- **Platform:** both.
- **Acceptance:** Given a link `ms-msdt:…` from a friend, then nothing starts. Given the app id `app" /c calc`, then it is refused. Given a file name with spaces, then "Show in folder" marks that file.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-047`; `ClientPlatformSecurityTests`: `Windows_app_id_validation_blocks_argument_injection`, `TryNormalizeRevealPath_rejects_quotes_controls_unc_and_trims_trailing_separator`, `IsSafeOpenTarget_allows_only_safe_schemes_and_rejects_dangerous_uris`, `Windows_shell_and_dictation_enforce_uri_appid_and_install_path_guards`; `WindowsSecurityTests.Explorer_is_resolved_from_the_windows_directory`

### WIN-048 Known folders
- **Behaviour:** The app asks where Downloads and Screenshots are, which drive is the system drive, and for Windows' storage page. Windows: the shell's known folders (call), so moved folders are found.
- **Edge cases:** Downloads falls back to the folder in the user profile. No screenshots folder: nothing is watched. If it is missing at the start, nothing is watched until a restart or until the switch is turned off and on. Every PNG created or renamed directly in the screenshots folder counts as a screenshot, not in its subfolders.
- **Platform:** both.
- **Acceptance:** Given the Screenshots folder was moved to another drive, then a new screenshot is still noticed.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md WIN-048`

### WIN-049 Left-over helpers
- **Behaviour:** The old Windows part contains functions nobody uses: another list of screens, another way to watch the battery, clipboard counters, the path of a program, a second memory trim, the id of the default output, "is Handy dictating". They have no effect.
- **Edge cases:** Two unused helpers do belong to a promise: efficiency mode (WIN-054) and the forced end after quitting (P2C-002, updates chapter).
- **Platform:** Windows.
- **Acceptance:** Given the new app, then none of these exists.
- **Status:** `unnecessary?` (dead code)
- **Source:** `analysis/platform-windows.md WIN-049`; P2F *Dead code* (default output id)

### WIN-050 Opening a value another program sealed (security)
- **Behaviour:** Since 2.10.0 the app also asks Windows to open a key that **Cursor** sealed for the same user, to read Cursor's sign-in for the AI page. Windows: DPAPI for the current user **without** a purpose (call). Windows asks nobody.
- **Edge cases:** Holm's own secrets always have a purpose; only this foreign value has none. The opened key is wiped after use, never stored or logged. A value that does not open gives "Couldn't open Cursor's stored sign-in".
- **Platform:** Windows.
- **Acceptance:** Given a key sealed without a purpose, when opened, then the bytes are equal. Given AI usage is off, or the user has not chosen *Allow* on this computer (AI-001), then no foreign value is opened.
- **Status:** `decide` (goes with AI-018)
- **Source:** DLT-002 (row WIN); AI-018

### WIN-051 Reading a small database of another program
- **Behaviour:** The app asks for rows from an SQLite file. Windows: the SQLite that comes with Windows (call). Used for the copy of the notification database (WIN-038) and for one value of Cursor (AI-018).
- **Edge cases:** Another program's own file is opened read only; a missing file is never created; links are refused; one value is at most 64 KiB; a busy file is given up after 500 ms. Text from outside is never put into a query.
- **Platform:** both; on Linux the system's SQLite may be missing.
- **Acceptance:** Given a key that contains SQL, then exactly the row with that key comes back and the table is unchanged. Given a missing file, then none appears. Given a database that its owner has open, then no new file is beside it after reading.
- **Status:** `keep`
- **Source:** DLT-003 and the delta's *Unknowns*; `CursorAndCopilotLimitsTests.SqliteValueReadsOneKeyReadOnly`

### WIN-052 System requirements, rights and trusted system files
- **Behaviour:** Holm runs on Windows 10 version 2004 (build 19041) or newer and Windows 11, 64-bit (x64), as an ordinary user. It never asks for administrator rights. System libraries are loaded only from Windows' system folder.
- **Edge cases:** A file named like a Windows library beside `Holm.exe`, for example in Downloads, is not loaded. The permissions a user can give, and what they are for: notification access (message texts), microphone and camera (Holm's own calls), location (weather, Wi-Fi name). Without any of them Holm still runs.
- **Platform:** Windows.
- **Acceptance:** Given a standard user, when Holm starts and is used, then no administrator prompt appears. Given a false system library beside the program, then it is not loaded.
- **Status:** `keep`
- **Source:** `analysis/platform-windows.md` (*Minimum system*, *Permissions the user gives*); DLT-013 (requirements); `WindowsSecurityTests.Windows_backend_defaults_dll_search_to_system32`

### WIN-053 Holm is not signed
- **Behaviour:** A constraint for every build. Holm's program carries no publisher signature. Windows SmartScreen may warn at the first start, and **Smart App Control (Windows 11) may block a freshly built program completely**. This holds for local builds, test builds from CI and releases. The download page says so.
- **Edge cases:**
  - Starting a fresh build on a PC with Smart App Control can fail for this reason alone. Tests run in CI; a blocked start is not a defect of Holm.
  - An update whose new program is blocked goes back to the old one (UPD-008). For the step from the old to the new Holm this can mean that such users stay on the old version. How a blocked start looks exactly has not been tried.
  - Holm never tells users to switch the protection off.
  - The Microsoft Store signs its own package.
- **Platform:** Windows.
- **Acceptance:**
  - Given an unsigned release, then its page names the possible warning and block.
  - Given the owner chooses signing, then `Holm.exe`, also inside the ZIP, carries a valid signature with a time stamp before anything is published, and the release stops if not.
  - Given a PC with Smart App Control and an old Holm, when the updated program is blocked, then the old Holm runs again with its data.
- **Status:** `decide` (sign or not)
- **Source:** release notes of 2.9.2 (`publish/release-2.9.2-release-notes.md`); `analysis/updates.md` (section C, points 8 to 10, and *Unknowns*); DLT-013 (unsigned)

### WIN-054 Efficiency mode
- **Behaviour:** Promised in 1.12.5: once the notch is up, Holm tells Windows that its work is not urgent, so that Windows may use slow, economical processor cores. In 2.10.1 this never happens.
- **Edge cases:** Whether it slows animations, calls, streams or the keyboard hook (WIN-014) must be checked first; if so, it is off during those.
- **Platform:** Windows 11.
- **Acceptance:** Given the owner wants it, when Holm rests with the notch closed, then Windows shows it in efficiency mode; when the notch opens, then the motion is as smooth as without it.
- **Old behaviour:** the code is there, nothing calls it.
- **Status:** `restore?` (promised by the changelog, not active in 2.10.1)
- **Source:** P2C C205 and its table of contradictions; `analysis/platform-windows.md WIN-049`

### WIN-055 Taking over from the former name WinNotch
- **Behaviour:** Meant for the rename in 1.5.1: the sign-in entry `WinNotch` becomes `Holm`, and the settings of the old folder are copied.
- **Edge cases:** If the old entry is still there, Windows starts the old program as well.
- **Platform:** Windows for the sign-in entry.
- **Acceptance:** Given the owner wants it and only a `WinNotch` entry exists, when Holm starts for the first time, then only `Holm` is left.
- **Old behaviour:** nothing has called this since 1.13.0.
- **Status:** `unnecessary?` (only for people coming straight from a version before 1.5.1; same question as SET-006)
- **Source:** `analysis/platform-windows.md WIN-024`; SET-006, UPD-013; P2C *Removed or lost, but code is still there*

## Capability, Windows mechanism, event or poll, idle cost

"Idle" as in `analysis/second-pass-settings.md`, section 7: the notch is closed, nothing plays, no call, the Holm window is closed. The wake-ups are added up from the intervals, **not measured**.

| Capability | Windows mechanism | Event or poll | Supported on Windows | Idle cost |
| --- | --- | --- | --- | --- |
| One copy, waking it (WIN-002) | lock file, named event | event | yes | one waiting thread |
| Overlay window (WIN-003) | window styles, topmost | call | yes | none |
| Clicks go through (WIN-004) | window region | call | yes | none |
| Stay on top (WIN-005) | window order | event + poll 1.5 s | yes | **with WIN-011: 40 wake-ups a minute** |
| Typing (WIN-006) | window style, foreground | call | yes | none |
| Exact timing (WIN-007) | winmm 1 ms | only during motion | yes | none |
| Give memory back (WIN-008) | empty working set | once, 5 or 6 s later | yes | none after that |
| Rounded, blurred window (WIN-009) | window region, acrylic | call | yes; blur can be refused | none |
| Screens (WIN-010) | display list and its changes | event | yes | none |
| What is in front (WIN-011) | front window, shell state, event hook | event + poll 1.5 s | yes | **40 wake-ups a minute, always** |
| Click elsewhere (WIN-012) | button state | poll 35 ms while the notch, a pop-up line or a closing card is open | yes | none |
| Shortcut (WIN-013) | registered hot key | event | yes, unless taken | none |
| Caps Lock (WIN-014) | low-level keyboard hook | event | yes | no timer, but every key press on the PC |
| Volume and media keys (WIN-015) | low-level keyboard hook | event | yes | as WIN-014; off by default |
| Volume, default output (WIN-016) | Core Audio callbacks | event | yes | none |
| List outputs (WIN-017) | Core Audio | call | yes | none |
| Choose the output (WIN-017) | **undocumented** policy interface | call | yes; may be refused | none |
| Loudness (WIN-018) | WASAPI loopback | poll 10 ms while music shows | yes | none |
| Volume per app (WIN-019) | audio sessions | event, page open | yes | none |
| Player (WIN-020) | WinRT media controls | event | yes | none |
| Battery, sleep (WIN-021) | power notifications | event | yes; "none" without a battery | none |
| Bluetooth batteries (WIN-022) | device properties; "connected" **undocumented** | call at start and opening | yes | none |
| Bluetooth switch, connect (WIN-023) | WinRT radio; audio driver request | call | switch: yes; connect: sound devices only | none |
| Start with Windows (WIN-024) | registry Run key | call | yes | none |
| Clipboard (WIN-025) | clipboard listener | event | yes | none |
| Screen picture (WIN-026) | GDI copy | call | yes | none |
| Frames for sharing (WIN-027) | GDI scaled copy | every 42 ms while sharing | yes | none |
| Keep Holm out of pictures (WIN-028) | display affinity | call | yes, from version 2004 | none |
| Text in a picture (WIN-029) | WinRT text recognition | call | only with a suitable language | none |
| Internet (WIN-030) | Network List Manager | event | yes | none |
| Network link (WIN-031) | WinRT network information | call | yes; name can need location access | none |
| USB sticks (WIN-032) | device messages, configuration manager | event | yes; removable drives only | none |
| Microphone in use (WIN-033) | audio sessions | event | yes | none |
| Camera in use (WIN-034) | Media Foundation monitor | event | yes, else WIN-035 | none |
| Privacy record (WIN-035) | registry change notice | event + poll 5 s while in use | yes | none |
| Mute the microphone (WIN-036) | Core Audio | call | yes | none |
| Notification texts (WIN-037) | WinRT listener | event for packages; portable through WIN-038 | with the user's permission | see WIN-038 |
| Badge counts, new notifications (WIN-038) | copy of an **undocumented** database | poll 2 s + folder watcher | yes | **30 wake-ups a minute**, about 0.2 ms each |
| App logos (WIN-039) | WinRT app information | call | yes | none |
| Secrets, user name (WIN-040) | DPAPI; account name | call | yes | none |
| Follow Handy (WIN-041) | window events | event + poll 1 s while dictating | yes | off by default; when on, every window shown or hidden on the PC |
| Find Handy, open its page (WIN-042) | registry; HTTPS and signature check only with answer 21a | call | yes | none |
| Location (WIN-043) | WinRT location | call, once | yes | none |
| Sounds (WIN-044) | winmm | call | yes | none |
| Call sound (WIN-045) | WASAPI | poll 10 ms during a call | yes, with permission | none |
| Call camera (WIN-046) | WinRT media capture | event during a call | yes, with permission | none |
| Open and show (WIN-047) | shell, Explorer | call | yes | none |
| Known folders (WIN-048) | shell | call | yes | none |
| Foreign sealed value (WIN-050) | DPAPI without a purpose | call from the AI pass | yes | part of the AI pass |
| Small database (WIN-051) | Windows' SQLite | call | yes | part of WIN-038 and the AI pass |
| Efficiency mode (WIN-054) | process power throttling | once | not active today | none |

**What matters for the idle budget:** a fresh Holm on Windows wakes about 74 times a minute; 70 of them are the front window check (40) and the notification check (30). Everything else in this area waits for events. Slowing or replacing these two polls is the largest saving here. The working ring of the AI page costs more than all of them, but belongs to AI-011.

**Undocumented or fragile Windows parts, and what happens without them:**

| Part | Used for | Without it |
| --- | --- | --- |
| Policy interface for the default output | WIN-017 | message, Windows' sound settings |
| "Connected" property of Bluetooth devices | WIN-022, WIN-023 | battery list: counts as connected; menu: as not connected |
| Camera monitor (its minimum version is unknown) | WIN-034 | registry record (WIN-035) |
| Notification database | WIN-038, and the portable app's notice for WIN-037 | no counts from badges; message texts only if the listener is asked regularly |
| Handy's window title | WIN-041 | the notch does not show dictation |

## Cross-area behaviour

- One lock, one wake-up, "Settings open in the running copy": WIN-002 with SET-007, OVL-041, OVL-042. Start at sign-in: WIN-024 with SET-008, UPD-011.
- Shape, click area, fullscreen and browser rules use WIN-003 to WIN-012: OVL-001 to OVL-016. The same 1.5 s check marks the front app's messages as read: NTF-005.
- The AI circle beside the notch (AI-014) is gone; if it came back, WIN-004 would need several click areas.
- Volume keys without a Windows pop-up: WIN-015 with MED-015, OVL-025. Output and Bluetooth menus: WIN-017, WIN-022, WIN-023 with MED-017 to MED-021.
- One clipboard notice serves history, password wipe, codes, screenshots and 2FA keys; their order is in the tools-a chapter: WIN-025 with TLA-016, TLA-018, TLB-009, TLB-019, FRD-004.
- Microphone and camera in use drive the dots, the "is using" note, the recognised call and the music pause: WIN-033 to WIN-036 with NTF-014 to NTF-016, CAL-026, CAL-027.
- Player, equalizer and mixer: WIN-020, WIN-018, WIN-019 with MED-002, MED-008, MED-016. Sounds: WIN-044 with TLA-033, MED-026.
- Screen pictures: WIN-026 with TLA-023, TLB-011, TLB-012; frames and hiding Holm's windows: WIN-027, WIN-028 with CAL-004, CAL-005; text in a screenshot: WIN-029 with TLB-010.
- Network and USB notices: WIN-030 with NTF-018, WIN-031 with NTF-025, WIN-032 with NTF-020, NTF-021.
- Handy: WIN-041, WIN-042 with TLB-013 to TLB-015. Location: WIN-043 with TLB-004.
- Sound, camera and device problems in calls: WIN-045, WIN-046 with CAL-020 to CAL-022.
- Sleep and wake (WIN-021) start the checks for reminders, disk and weather and silence the network note for 45 s: TLA-026, NTF-018, NTF-022, TLB-005.
- Badge counts (WIN-038) feed NTF-006. If the owner drops them, NTF-006 has no source on Windows, and WIN-037 needs another way to notice new notifications.
- The three purposes of WIN-040 protect the data of SET-013, CRY-002, CRY-032, ACC-008 and TLB-021.
- Received files get Windows' mark "from the internet" (stream `:Zone.Identifier`): BEA-014.
- The forced end 10 s after quitting (P2C-002) needs "end this process at once" from Windows; the feature is in the updates chapter.
- A blocked start after an update: WIN-053 with UPD-007, UPD-008.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| WIN-007 | Holm asks Windows for a more precise clock during animations, which costs a little battery. Keep it? | keep / drop if animations are smooth without it | drop, after a measurement |
| WIN-008 | Old Holm handed memory back to Windows when resting, mainly to help its old runtime. Keep it? | keep / drop if the new app is small anyway | measure first, then drop |
| WIN-011 | In rare cases Holm could take the program in front for the one before it, and so treat it as a browser. Fix it? | fix / leave | fix |
| WIN-012 | Very short clicks beside the notch could be missed. Fix it? | fix / leave | fix |
| WIN-014 | A busy Holm could delay typing in all programs, because of the Caps Lock hint. Fix it? | fix / drop the hint / leave | fix; the hint stays on by default |
| WIN-015 | Give the keys back while the notch is hidden by choice, and the volume keys without an output device: decided with MED-015. | see MED-015 | as there |
| WIN-015 | The same delay with "Volume and media only in the notch". Fix it? | fix / leave | fix |
| WIN-015 | If a player quits or a fullscreen app opens while such a key is held, Windows could get only the press or only the release. Keep both together? | fix / leave | fix |
| WIN-017 | If the system refuses to switch the output device, should Holm keep the old one for everything, say so, and on Windows offer the sound settings? | say so / stay silent | say so |
| WIN-018 | Decided with MED-008: should the equalizer listen to the device whose volume Holm shows? | see MED-008 | as MED-008 |
| WIN-019 | Decided with MED-016: an honest text when the sound system cannot be reached, and following a change of the output? | see MED-016 | as MED-016 |
| WIN-020 | Decided with MED-002: show another player when the chosen one has no title? | see MED-002 | as MED-002 |
| WIN-020 | If Windows' media controls do not answer when Holm starts, no player shows until Holm is restarted. Try again by itself? | try again / leave | try again |
| WIN-022 | Decided with MED-019 (chips) and NTF-024 (lines): read Bluetooth batteries also when a device connects or its level changes? | see MED-019, NTF-024 | as there |
| WIN-024 | Windows has its own switch for Holm under "Startup apps". If Holm is off there, its own switch still shows "on" although it does not start. Read Windows' switch too? | read it and show "off" / leave | read it |
| WIN-027 | Decided with CAL-005: should viewers of a stream stay connected while the computer is locked? | see CAL-005 | as CAL-005 |
| WIN-037 | If the user takes notification access away, when should the texts disappear from Holm? | when the notch is next opened / only with the next notification, as before / at once (needs one more regular check while idle) | when the notch is next opened |
| WIN-038 | The numbers on app icons (WhatsApp and others) come from an internal Windows file that Microsoft may change at any time. Holm looks at it every 2 seconds, also to notice new messages. What should the new Holm do? (What counts as new after a look at the app: NTF-006.) | keep this source / use only the official way (needs the user's permission, gives no icon numbers, and the portable app must still ask regularly) / drop the numbers | keep it, with a clean "no numbers" if it breaks |
| WIN-041 | Should Holm still show when the dictation app Handy listens, and move its bar away? On Windows it breaks if Handy changes its window; on Linux Holm goes by Handy using the microphone. (Also decides TLB-013.) | keep / drop | keep, off by default |
| WIN-042 | May Holm download and start Handy's installer itself? | keep the download / only open Handy's web page | only open the web page (same question as TLB-015) |
| WIN-045 | You choose another microphone or speaker in Windows during a call. Today the call stays on the old one as long as that works. Change over at once? | change over at once / stay, as today | change over at once |
| WIN-049 | Old helper functions that nothing uses: leave them out? | leave out / keep | leave out |
| WIN-050 | May Holm open Cursor's stored sign-in key without asking? | as decided in AI-018 | as AI-018 |
| WIN-053 | Holm is not signed. Windows warns, and Smart App Control can block it completely, also right after an update. Get a certificate for signing? | sign all releases (cost, proof of identity) / sign test builds too / stay unsigned and say so / send such users to the Store version | sign the releases before the first Rust release; until then say it clearly |
| WIN-054 | 1.12.5 promised that a resting Holm runs in Windows' efficiency mode. It does not. Bring it back? | bring back / drop | decide after the idle measurement |
| WIN-055 | Should people who come straight from a version before 1.5.1 ("WinNotch") be taken over? | yes / no | as SET-006 |

## Not carried over

- The unused helpers of WIN-049, and an unused general hand-over to the user interface.
- Several click areas for one window: nothing used them on Windows since the AI circle went (AI-014).
- A separate answer "sign-in entry can be changed": the app never asked it; the self-test rule is in WIN-024.
- The second reader for SQLite files: one is enough (WIN-051).
- The switch that turns drawing on the graphics card on (`HOLM_GPU`) is not a platform capability: UPD-016, OVL-045.
