# The Linux backend (LNX)

This is what makes Holm work on Linux: how the notch stays on top and lets clicks through, and where volume, music, battery, Bluetooth, notifications, sensors, screenshots, calls and the rest come from. The user sees the same Holm as on Windows; a feature here is one thing the app needs from the system. What is shown, with which texts and times, belongs to the area named in each block.

Features: 35 (3 from the delta or the second pass). Owner decisions: 31.

Words used below:

- **X11**: a real X session. **XWayland**: the X server that a Wayland desktop runs for X programs. Holm has no Wayland window of its own: under Wayland it is always an X program inside XWayland.
- **X11 windows only**: under Wayland, Holm sees or reacts to other X programs but not to native Wayland windows.
- **(derived)**: follows from the mechanism, was never tried. No automatic test ever ran on a real desktop: the old CI used a bare X server without window manager or compositor. Such statements need a check on GNOME, KDE and a wlroots desktop before they are promised to users.
- ***(proposal)***: the sentence before it differs from 2.10.1. What 2.10.1 does stands under *Old behaviour*, the question under *Owner decisions*; it is built unless the owner says otherwise (`docs/open-decisions.md`), and so are the acceptance criteria that test it.
- **Event / poll**: whether the system tells Holm, or Holm asks again and again.

What each session type means for the user:

| | X11 | XWayland under GNOME | XWayland under KDE | XWayland under wlroots (Sway, Hyprland …) |
| --- | --- | --- | --- | --- |
| Notch window, D-Bus, sound, `/proc`, `/sys`, camera, files, helper programs (all features not named below) | full | works | works | works |
| Clicks beside the notch (LNX-004), keyboard for typing (LNX-005) | full | meant to work, never tried | same | same |
| Stays above, on every workspace, not in the taskbar | full, with an EWMH window manager | up to the compositor (derived) | up to the compositor (derived) | up to the compositor (derived) |
| Fullscreen, front app (LNX-007), click elsewhere (LNX-010) | full | X11 windows only (derived) | X11 windows only (derived) | X11 windows only (derived) |
| Shortcut (LNX-008), media keys (LNX-033) | full, unless the desktop holds the key | only while an X11 window has the keyboard | same | same |
| Clipboard notice (LNX-011) | full | through XWayland's mirror | same | same |
| Caps Lock notice (LNX-009) | full | not known | not known | not known |
| One picture of the screen (LNX-027) | full | by the desktop portal (derived) | by the portal or `spectacle` (derived) | by `grim` (derived) |
| Screen sharing (LNX-029) | full | X11 windows only | X11 windows only | X11 windows only |

## Features

### LNX-001 Choosing the backend and offering only what works
- **Behaviour:** On Linux the app uses the Linux services for everything in this chapter. Each capability says whether it is available on this computer, and the app hides switches and buttons for what is not (SET-011) *(proposal)*.
- **Edge cases:**
  - Availability is decided at run time, because it depends on installed libraries and the session. A missing library, bus or program never stops the start. On any system other than Windows and Linux every capability is "not available".
  - Rule for every helper program Holm starts (LNX-021, 022, 027, 028, 031): it is started directly with a list of arguments, never through a shell. A value from outside (link, file or stick name, device or interface name, app id) is checked first and is always exactly one argument: it does not start with `-`, or it stands after `--` or directly after the option it belongs to. Titles, message texts and Wi-Fi names never reach a command line.
  - Programs are looked for only in absolute folders of `PATH`, never in Holm's own or the current folder.
  - Without an X server Holm does not start; it says why *(proposal)*.
- **Platform:** Linux.
- **Acceptance:**
  - Given Linux with none of the optional parts of the dependency list, when Holm starts, then the notch shows and nothing crashes.
  - Given no PulseAudio library, when the notch opens, then no volume row is offered, and the mixer behaves as decided with MED-016 *(proposal)*.
  - Given 2.10.1's switches "Volume and media only in the notch" and "Set up weather using approximate location", then both are offered on Linux too (LNX-033, LNX-034).
  - Given a stick, a screenshot file and a notification whose names contain `; touch /tmp/x`, `$(touch /tmp/x)`, a blank or a leading `-`, when the stick is ejected, the file is read and the message is opened, then `/tmp/x` does not exist and no part of a name acts as an option.
  - Given a file `gio` in the folder Holm is started from, or `.` in `PATH`, when a stick is ejected, then that file is not run.
- **Old behaviour:** Holm offered the mixer, calls and location on every computer, and the media keys on every one with an X display, even if they could not work there.
- **Status:** `keep, fix` (availability is told truthfully)
- **Source:** `analysis/platform-linux.md LNX-001`; DLT-007, DLT-010 (media keys and location are no longer missing); P2T E-015, E-023 and section 6; P2C C220

### LNX-002 D-Bus connections survive a bus restart
- **Behaviour:** Holm uses the session bus (music, notifications, badges, file manager, portal) and the system bus (battery, sleep, Bluetooth, network, location). Changes arrive as signals; nothing is polled. A connection is opened when first needed. If it is lost, Holm connects again, subscribes to all signals again and reads the current state once *(proposal)*.
- **Edge cases:** A missing bus or a refused call means "no value", never an error window. Reading the notifications of other apps needs a private connection, because a monitoring connection can do nothing else (LNX-023).
- **Platform:** Linux, every session type.
- **Acceptance:**
  - Given no system bus, when Holm starts, then it runs without battery events, Bluetooth and NetworkManager data.
  - Given the session bus was restarted while Holm runs, when a player changes its track afterwards, then the notch shows it without restarting Holm.
- **Old behaviour:** After a lost connection calls worked again, but signals were not subscribed again: live updates stayed silent until Holm was restarted.
- **Status:** `keep, fix` (signals after a reconnect)
- **Source:** `analysis/platform-linux.md LNX-002`; old code `Holm.Platform.Linux/Bus.cs`

### LNX-003 Notch window: on top, on every workspace, out of the taskbar
- **Behaviour:** The notch is an undecorated, transparent X11 window of type `_NET_WM_WINDOW_TYPE_DOCK`, set before it is first shown. After every show Holm asks the window manager (`_NET_WM_STATE` messages to the root window) for `_ABOVE`, `_STICKY`, `_SKIP_TASKBAR` and `_SKIP_PAGER`. Showing it never takes the keyboard.
- **Edge cases:** The states are sent again after each hide and show, because window managers drop them. No space is reserved (`_NET_WM_STRUT` is not set): the notch covers other windows. Transparency needs a compositing window manager; without one the area around the notch is opaque. The X server changes sizes a moment later than asked; a frame must fit the size the window really has.
- **Platform:** Linux. X11: full. Under Wayland the compositor decides what an XWayland dock window may do; the app has no special case for any desktop.
- **Acceptance:**
  - Given X11 with an EWMH window manager, when Holm starts, then the notch is above normal windows, on every workspace, and in neither taskbar nor pager.
  - Given the notch was hidden and shown again, then the same holds.
  - Given an editor has the keyboard, when the notch appears, then the editor keeps it.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-003`; OVL-001

### LNX-004 Clicks beside the notch go through
- **Behaviour:** The window is larger than the notch. Only a rectangle around the visible notch takes the mouse (X Shape extension, input shape): width (notch + both shoulders) × 1.12, height × 1.15 + 2, in device pixels. It follows every change of size.
- **Edge cases:** An empty region is ignored and the old one stays. Without `libXext` the whole window takes the mouse.
- **Platform:** Linux part of OVL-003; X11, and XWayland (whether each compositor honours it is not tested).
- **Acceptance:** Given the notch is closed, when the user clicks next to it but inside the window's bounds, then the window below gets the click.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-004`

### LNX-005 Taking and giving back the keyboard
- **Behaviour:** When a text field in the notch needs typing, Holm remembers the focused window (`XGetInputFocus`), asks for activation with `_NET_ACTIVE_WINDOW` as a pager would (source 2, so focus protection does not refuse it) and sets the focus. When typing ends, the remembered window gets the keyboard back.
- **Edge cases:** Focus is given back only if the notch still has it, so a user who already clicked elsewhere is not pulled back.
- **Platform:** Linux part of TLA-002. X11: full. Under Wayland the earlier window can only be remembered if it is an X11 window (derived).
- **Acceptance:**
  - Given an editor has the keyboard, when a note is opened in the notch, typed and closed, then the editor has the keyboard again.
  - Given the user clicked a third window meanwhile, then that window keeps it.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-005`

### LNX-006 Giving memory back
- **Behaviour:** 6 s after the notch came to rest and 5 s after the Holm window closed, free heap memory is returned to the system (`malloc_trim(0)`).
- **Edge cases:** Exists only with glibc; elsewhere nothing happens.
- **Platform:** Linux part of UPD-015.
- **Acceptance:** Given the Holm window was opened and closed, when 5 s have passed, then the process's memory is back within the idle budget.
- **Status:** `unnecessary?` (made for the old runtime's memory use; measure the Rust app first, the budget is what counts)
- **Source:** `analysis/platform-linux.md LNX-006`; P2T T-009, T-010

### LNX-007 Which window is in front
- **Behaviour:** The app asks for the front window's state on the notch's screen: fullscreen, maximized, and program name. Source: `_NET_ACTIVE_WINDOW` on the root window, then that window's `_NET_WM_STATE`, geometry and `_NET_WM_PID`; the name is `/proc/<pid>/comm`. The X server announces changes of these properties, so Holm reacts at once and does nothing in between *(proposal)*.
- **Edge cases:**
  - A window whose centre is not on the notch's screen counts as nothing.
  - A window that covers the whole screen is fullscreen even without the state. One with at least 98 % of the width and 85 % of the height is maximized.
  - `comm` is cut at 15 characters, so names such as `chromium-browse` are translated to the known browser names (TLB-028).
  - The process number of a sandboxed app may belong to another namespace; then the name is wrong or empty (derived).
  - Moving a window to another screen or resizing it must also be noticed, not only a change of the front window.
- **Platform:** Linux part of OVL-010, OVL-011 and NTF-005. X11: full. Wayland: X11 windows only, so the notch does not hide for a native fullscreen app (derived); see the question at LNX-029.
- **Acceptance:**
  - Given X11, when a video goes fullscreen on the notch's screen, then the notch is hidden within 1.5 s; given the video is on another screen, then it stays.
  - Given Holm is idle and no window changes, then this check wakes the computer 0 times a minute.
- **Old behaviour:** Asked every 1.5 s for ever, 40 wake-ups a minute; no event was used on Linux.
- **Status:** `keep, fix` (events instead of polling)
- **Source:** `analysis/platform-linux.md LNX-007`; P2T T-002 and section 7

### LNX-008 Global shortcut
- **Behaviour:** The combination in `HotKeyCombo` (default `Ctrl+H`, switch `HotKey`, default `true`) is grabbed on the X root window (`XGrabKey`), once per state of Caps Lock and Num Lock (four grabs). The app is told when it is pressed.
- **Edge cases:**
  - If another program holds the combination in any lock state, all grabs are released and the app learns "taken" (OVL-038). A refused grab affects only that key; the media keys (LNX-033) stay as they are.
  - Changing the combination frees the old one first; if the new one is taken, Holm has no shortcut until another is chosen. An invalid one becomes the default. Scroll Lock and other lock keys are not covered.
  - After a change of keyboard layout the grab follows the new position of the letter *(proposal)*.
  - X modifiers: Shift 1, Ctrl 4, Alt 8, Super 64. Keys: lower-case letter codes, space 0x20, F1 = 0xFFBE upwards.
- **Platform:** X11: full. Under Wayland only while an X11 window has the keyboard.
- **Acceptance:**
  - Given Num Lock and Caps Lock are on, when Ctrl+H is pressed in an X11 app, then the notch toggles.
  - Given another program holds the combination, then the app is told so and no grab stays behind.
  - Given the layout is switched from QWERTY to Dvorak, when Ctrl and the new H key are pressed, then the notch toggles.
- **Old behaviour:** The key position was looked up once, so a later layout change was not followed.
- **Status:** `decide` (use the desktop's shortcut portal under Wayland?); also a fix: layout change
- **Source:** `analysis/platform-linux.md LNX-008`; DLT-009; P2T T-027; `HotKeyComboTests.Windows_and_X11_get_their_own_codes`

### LNX-009 Caps Lock notice
- **Behaviour:** With `CapsLock` (default `true`) the X keyboard extension reports a change of the indicators; the app is told only when Caps Lock itself changed. Event, no polling.
- **Edge cases:** Num Lock and Scroll Lock cause nothing. Switched off, no notice comes.
- **Platform:** Linux part of NTF-017. X11: full. Under XWayland it depends on whether the compositor passes the indicator on (not known).
- **Acceptance:** Given the setting is on, when Caps Lock is pressed, then exactly one notice "on" comes; when Num Lock is pressed, then none.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-009`; P2T T-027

### LNX-010 A click elsewhere closes the notch
- **Behaviour:** While something is open that a click elsewhere should close, Holm listens to mouse button presses anywhere (XInput 2 raw events on the root window). The click still reaches the app it was meant for. Turning the wheel is not a click *(proposal)*.
- **Edge cases:** Clicks on Holm's own windows are reported too; the app sorts them out (OVL-016). In X11 wheel steps are button presses 4 to 7 and must be left out. Without `libXi` or XInput 2 the notch closes only when the pointer leaves.
- **Platform:** X11: full. Wayland: clicks on native windows are not reported (derived); leaving the notch still closes it.
- **Acceptance:**
  - Given the notch is held open, when the user clicks another X11 window, then it closes and the click works there.
  - Given the notch is held open, when the user scrolls in another window, then it stays open.
  - Given nothing is open, then Holm listens to no mouse events.
- **Old behaviour:** Scrolling counted as a click elsewhere and closed the notch. After the first use Holm kept receiving every mouse press until it quit and only ignored it, so each click woke it.
- **Status:** `keep, fix` (scrolling)
- **Source:** `analysis/platform-linux.md LNX-010`; P2T T-027

### LNX-011 Clipboard changed
- **Behaviour:** The X server tells Holm when the owner of `CLIPBOARD` changes (XFixes). Only this notice comes from here; the app then reads the content after its own short delays. It listens while any of `ClipboardHistory`, `ClearPasswords`, `Beam`, `Screenshots`, `Totp` is on (all default `true`): switching only the history off does not stop it.
- **Edge cases:** Content that offers the format `x-kde-passwordManagerHint` is private, whatever the format's value (TLA-017). Linux does not say which program copied, so a snip that is only on the clipboard is not recognised as a screenshot (TLB-009 is Windows only). Without `libXfixes` there is no clipboard history. Switching off and on again leaves exactly one listener.
- **Platform:** X11: full. Under Wayland through XWayland's mirror of the clipboard.
- **Acceptance:**
  - Given the history is on, when text is copied in another app, then exactly one notice comes.
  - Given a password manager sets the KDE hint, then the text is neither read nor kept.
  - Given all five switches are off, then Holm does not listen.
- **Old behaviour:** After switching all off and on again, the next copy was announced twice (from reading). The app's short delay hid it, so the user sees no difference.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-011`; P2F seam 5; P2T T-027; `ClipboardFormatsTests`

### LNX-012 Volume, mute and default output
- **Behaviour:** Volume and mute of the default output come from the sound server through `libpulse.so.0` (PulseAudio, or PipeWire with `pipewire-pulse`), by its change events. The level is that of the loudest channel, 0 to 100 % *(proposal)*. Setting the level keeps the balance: all channels change by the same factor, so none passes 100 % *(proposal)*. If all are at 0, they are set alike. If another output becomes the default, the app is told that, and its level is read quietly.
- **Edge cases:**
  - Over 100 % shows as 100 %; "louder" never makes it quieter then *(proposal)*.
  - Holm's own change is not reported back as a change by someone else.
  - If the sound server goes away, Holm keeps trying with growing pauses, at first 2 s and never more than 30 s, until it is back *(proposal)*.
- **Platform:** Linux part of MED-013 and MED-014, every session type. Without `libpulse` there is no volume: 2.10.1 still shows the mute button and a pale slider (MED-014); hiding them is decided in LNX-001.
- **Acceptance:**
  - Given another program changes the volume, then one change with the new level comes; given Holm's slider does, then none.
  - Given left 80 % and right 40 %, when Holm sets half the level, then left is 40 % and right 20 %; when it then sets 100 %, then left is 100 % and right 50 %.
  - Given the output switches, then the app hears "other output" and no volume pop-out shows.
  - Given the sound server is down for 5 minutes, when it is back, then within 35 s the volume works again without restarting Holm.
- **Old behaviour:** The level was the average of the channels, and setting it gave every channel the same value, so the balance was lost. After 6 failed connections in a row (pauses of 2, 4, … 12 s) Holm gave up for good; a server that was only not running yet was waited for by the sound library (derived). Any change from above 100 %, also "louder", set at most 100 %. Holm's slider left a muted output muted (MED-014).
- **Status:** `keep, fix` (loudest channel, balance, reconnect, "louder" above 100 %)
- **Source:** `analysis/platform-linux.md LNX-012`; P2T T-028

### LNX-013 Loudness for the equalizer
- **Behaviour:** While the closed notch shows music with moving bars (`Animations` and `ReactiveEqualizer`, both default `true`), Holm records the monitor of the default output through the sound server: mono, 8000 Hz, one loudness value per 10 ms. The recording is used for loudness only, never stored or sent.
- **Edge cases:** Opened again when the default output changes. Without a working recording the bars move by themselves (MED-008). Other programs see a stream called "Loudness for the equalizer".
- **Platform:** Linux, every session type; needs `libpulse`.
- **Acceptance:** Given nothing plays, then Holm holds no recording stream. Given loud and quiet passages, then the bars follow. Given Holm's own recording runs, then no microphone dot shows (LNX-026).
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-013`

### LNX-014 Output devices
- **Behaviour:** The sound server lists its outputs with their description. The symbol follows the device's form factor (headphone; headset, handset, hands-free; tv, display), else the active port's name (HDMI, DisplayPort, headphone), else speakers. Choosing one makes it the default output.
- **Edge cases:** The list is asked for in the background; a slow sound server never delays opening the notch *(proposal)*. Moving sound that already plays is up to the server.
- **Platform:** Linux part of MED-017; needs `libpulse`, else the list is empty.
- **Acceptance:** Given a headset and speakers, when the user picks the headset, then it becomes the default output and the list marks it. Given a sound server that answers after 3 s, when the notch opens, then it opens without a pause.
- **Old behaviour:** Asking for the list held up the notch until the sound server had answered (MED-017).
- **Status:** `keep, fix` (the list never blocks the notch)
- **Source:** `analysis/platform-linux.md LNX-014`; P2C-015

### LNX-015 Volume per app
- **Behaviour:** While the mixer page is open, the sound server's playback streams are listed and followed by events. Streams of one program (`application.process.binary`, any case) are one row: the loudest level, muted if all are, playing if any is; at most 6 rows. Setting a row sets all its streams. The level of a stream is the average of its channels, and setting it gives every channel the same value (question about the balance below).
- **Edge cases:** Left out: event sounds (`media.role = event`), Holm itself, streams without a process number (some sandboxed or remote apps). Icons go by the icon name the stream gives, else the program's name: PNG from the hicolor theme (sizes 48, 64, 32, 128, 256, 96, 24) in `~/.local/share/icons`, `/usr/share/icons`, `/usr/local/share/icons`, `/var/lib/flatpak/exports/share/icons`, then `/var/lib/snapd/desktop/icons`, then `/usr/share/pixmaps`; names with `/`, `\`, NUL or `..` are refused; no SVG (question at LNX-025). If the sound server restarts while the page is open, the list comes back *(proposal)*.
- **Platform:** Linux part of MED-016; without `libpulse` its page says that it is not possible (MED-016).
- **Acceptance:**
  - Given two Firefox streams, then one row; when it is set to 30 %, then both are at 30 %.
  - Given the page is closed, then Holm holds no connection for it.
  - Given an icon called `../x`, then no icon and no file outside the theme is read.
- **Old behaviour:** Always offered; without `libpulse` or the sound server the page said "No app is playing sound right now." No reconnect while open.
- **Status:** `keep, fix` (no false text when impossible, reconnect)
- **Source:** `analysis/platform-linux.md LNX-015`; `LinuxAppVolumeTests.Streams_of_one_program_are_one_app_and_event_sounds_are_left_out`, `.Icons_come_from_the_hicolor_theme_at_a_fitting_size`

### LNX-016 Music players
- **Behaviour:** Players are found and controlled through MPRIS on the session bus: names starting with `org.mpris.MediaPlayer2.`, object `/org/mpris/MediaPlayer2`. Holm follows appearing and vanishing names, `PropertiesChanged` and `Seeked`; nothing is polled. Commands: play/pause, play, pause, next, previous, set position, shuffle, repeat (none, track, list).
- **Edge cases:**
  - Which player shows: playing beats paused with a track beats the rest; on a tie the one already shown stays, else the first by name.
  - Artists may be a list (joined with ", ", empty ones left out) or plain text. Length and position are microseconds in any number type; text is no number. A time bar exists only with a length above 0. A rate of 0 or below counts as 1.
  - Seeking needs a track id that starts with `/`. What the player does not say it can do (seek, next, previous, play or pause) is not offered; only a missing "can control" means yes. Shuffle and repeat are offered only if the player reports their state. A stopped player without a title is skipped. In 2.10.1 a playing one without a title still beats a paused one with a title and shows with an empty title; passing it over is decided in MED-002. Without a display name the last part of the bus name is used, capitalised.
- **Platform:** Linux part of MED-002, MED-003, MED-010 and MED-011, every session type; needs the session bus and a player with MPRIS.
- **Acceptance:** Given A is paused and B plays, then B shows. Given both play and A shows, then A stays. Given a player quits, then it disappears at once.
- **Status:** `keep, fix` (a player without a title no longer hides another, MED-002)
- **Source:** `analysis/platform-linux.md LNX-016`; `LinuxPlatformTests.A_player_without_a_name_is_called_after_its_bus_name`, `.Lengths_are_read_whatever_number_type_the_player_sends`, `.Artists_are_joined_and_a_plain_string_is_taken_as_it_is`

### LNX-017 Cover art
- **Behaviour:** The cover is read from the address the player gives (`mpris:artUrl`): a local `file://`, a `data:` address with base64, or `https://`. The last one is kept.
- **Edge cases:** At most 8 MiB, 6 s. `https` only to public addresses, without user info and without following redirects; plain `http` is refused. Files must be regular, so a player cannot make Holm hang on a pipe or read something through a link. A failed load is tried again after 3 s at the earliest. An `https` cover tells that server the user's address and what plays; there is no switch for it.
- **Platform:** Linux part of MED-005.
- **Acceptance:** Given `https://127.0.0.1/cover.jpg`, `https://169.254.169.254/x`, an address with user info, a named pipe or a 12 MiB data address, then no cover, no request to that address and no hang. Given `file:///tmp/my%20cover.png`, then that picture shows.
- **Status:** `decide` (from which web addresses, MED-031)
- **Source:** `analysis/platform-linux.md LNX-017`; `SecurityRemediationTests.LinuxMedia_LoadCoverAsync_rejects_unsafe_remote_urls`, `.LinuxMedia_LoadCoverAsync_rejects_oversized_data_uri`; `LinuxPlatformTests.A_cover_is_read_from_a_file_or_a_data_url`, `.A_cover_that_cannot_be_read_is_no_cover`, `.Linux_cover_files_must_be_regular_and_not_symlinks_or_FIFOs`, `.A_failed_cover_load_can_recover_after_a_short_cooldown`

### LNX-018 Battery, mains and sleep
- **Behaviour:** The battery is read from `/sys/class/power_supply`. UPower's change signal (system bus) says when to read again. Going to sleep and waking come from logind (`PrepareForSleep`).
- **Edge cases:**
  - Several batteries: their average, half rounded up (100 and 41 give 71). Batteries of a mouse or headset (`scope` = `Device`) never count.
  - "On mains" means a mains entry (Mains, USB, USB_C, USB_PD, Wireless) is online; without such an entry, that no battery is discharging.
  - "Charging" means a battery's status is exactly `Charging`; `Full` and `Not charging` are not.
  - No battery: the folder is missing or empty, or holds no computer battery with a readable level, as on a desktop with only a mains entry.
  - Without UPower the level is read every minute and whenever the notch opens. Holm does not hold up going to sleep, so work at that moment may not finish.
- **Platform:** Linux part of NTF-023 and MED-019, every session type.
- **Acceptance:**
  - Given a laptop with a wireless mouse, then the level is the laptop's.
  - Given the charger is pulled out, then "on battery" comes at once with UPower and within a minute without.
  - Given mains online and status `Full`, then on mains and not charging.
  - Given only a mains entry, then no battery is shown.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-018`; P2X (sentence for LNX-018); P2T T-001; `LinuxPlatformTests.No_power_supplies_means_no_battery`, `.A_desktop_with_only_mains_has_no_battery`, `.A_laptop_on_battery`, `.A_laptop_charging`, `.Plugged_in_and_full_is_on_mains_but_not_charging`, `.Without_a_mains_entry_the_battery_says_whether_it_is_plugged_in`, `.A_mouse_battery_is_not_the_computers`, `.Two_batteries_show_their_average`

### LNX-019 Bluetooth devices
- **Behaviour:** BlueZ (`org.bluez` on the system bus) gives the paired devices with name, kind, connected, battery level, and whether the radio is on. Holm can connect, disconnect and switch the radio. It never starts a scan. Changes arrive as BlueZ signals, so a new connection or level shows without opening the notch again *(proposal)*.
- **Edge cases:**
  - The battery chips show only devices that report a level; the Bluetooth menu shows all paired ones.
  - Kind by BlueZ's icon name: `audio-headset`, `audio-headphones`, `audio-card`, `audio-speakers` → headphones; `input-mouse` → mouse; `input-keyboard` → keyboard; `input-gaming` → controller; `input-tablet` → pen; `phone`; `computer`; anything else → Bluetooth.
  - A device known to two adapters is listed by each; that must not break the list. With several adapters the first one's radio counts.
  - If BlueZ refuses a change of the radio, the app is told it failed *(proposal)*. There is no link to the system's Bluetooth settings on Linux. No adapter: no radio switch.
- **Platform:** Linux part of MED-018, MED-019 and NTF-024, every session type. Without BlueZ the lists are empty.
- **Acceptance:**
  - Given headphones that report 70 %, then their chip shows 70 %; when they report 60 %, then it changes while the notch is open.
  - Given BlueZ refuses to switch the radio on, then the switch goes back to off.
- **Old behaviour:** Read only at start and when the notch opened. A refused radio change was reported as done.
- **Status:** `keep, fix` (events, honest result)
- **Source:** `analysis/platform-linux.md LNX-019`; P2C-010, P2C-015, P2C C310; P2X (sentence for LNX-019); `LinuxPlatformTests.A_bluetooth_device_gets_the_icon_of_its_kind`

### LNX-020 Start at sign-in
- **Behaviour:** The switch writes or deletes `${XDG_CONFIG_HOME:-~/.config}/autostart/holm.desktop`. It is on when that file starts this very program.
- **Edge cases:** Quotes, backslash, backtick, `$` and `%` in the path are escaped; a path with a line break is refused. A link in that place is neither followed, changed nor deleted; if the `autostart` folder itself is a link, turning on is refused too. The file is written in one step and only the user can read it. If Holm was moved, the switch shows off. The file name stays, so an entry of the old Holm is replaced and not doubled. Its comment reads "The notch at the top of the screen".
- **Platform:** Linux part of SET-008 and UPD-012; every desktop that follows the XDG autostart rule. A bare window manager may ignore it.
- **Acceptance:**
  - Given the switch is turned on, then the file exists with the current path; turned off (also twice), then it is gone.
  - Given the path `/opt/100% safe/Holm`, then the entry holds `"/opt/100%% safe/Holm"`.
  - Given the folder cannot be written, then the switch goes back and the user is told.
- **Old behaviour:** A failed change was silent.
- **Status:** `keep, fix` (failure is shown, as in SET-008)
- **Source:** `analysis/platform-linux.md LNX-020` and its contract; P2S T327; P2T E-012; `AutostartTests` (all); `ClientPlatformSecurityTests.LinuxAutostartPlatform_escapes_percent_codes_and_rejects_newlines`

### LNX-021 Online state and network link
- **Behaviour:** Online means NetworkManager reports full connectivity (`Connectivity` = 4, system bus), followed by its change signal. For the network page: the interface of the default route; for Wi-Fi the name, signal (0 to 5 bars) and rate from the program `nmcli`; for cable the speed from `/sys/class/net/<name>/speed`.
- **Edge cases:**
  - A login page, a local network without internet, or a state NetworkManager does not know counts as offline.
  - Without NetworkManager Holm only knows whether any interface is up.
  - `nmcli` is asked with `-t -f ACTIVE,SSID,SIGNAL,RATE device wifi list ifname <name>`; the only value from outside is the interface name, as one argument (LNX-001). It gets 3 s in all and is then ended; the page shows the rest without Wi-Fi details *(proposal)*. Its answer is read the same way in every system language, and `:` and `\` in a network name are shown as they are *(proposal)*.
  - A computer with only IPv6 has a link too *(proposal)*. No DHCP server is known on Linux.
- **Platform:** Linux part of NTF-018 and NTF-025, every session type. Setting `Connectivity` (default `true`).
- **Acceptance:**
  - Given the cable is pulled, then exactly one "offline" comes.
  - Given a Wi-Fi called `a:b`, then the name is `a:b`.
  - Given an `nmcli` that never answers, when the network page opens, then the other rows show within 3 s and no process stays behind.
- **Old behaviour:** Reading `nmcli` had no time limit: a hanging one blocked the page. Without `nmcli` a Wi-Fi link was not known at all, so the rows "Connection" and "Link speed" were missing too. IPv6-only computers had no link. A `\` in a network name was shown doubled, and the answer was read for the English word "yes" (both derived; whether `nmcli` translates it here is not known).
- **Status:** `keep, fix` (time limit, IPv6, reading the answer)
- **Source:** `analysis/platform-linux.md LNX-021`; NTF-025

### LNX-022 USB sticks
- **Behaviour:** The desktop mounts a stick as a folder in `/run/media/<user>` or `/media/<user>`. Holm notices new and removed folders there (inotify), also if that parent folder is created only later *(proposal)*. It then waits up to 5 s until the drive is mounted, and gives name, size and free space. Eject runs `gio mount -e -- <folder>`, and if that is missing or fails `udisksctl unmount -b <device>` and `udisksctl power-off -b <device>`.
- **Edge cases:**
  - Each tool gets 20 s. The folder's name comes from the stick, so it is untrusted: only an absolute path without control characters is passed on, after `--`. The device is the one the system's mount list names; only devices below `/dev/` without `..` or blanks are passed on. Names with blanks are shown correctly, other escaped characters too *(proposal)*.
  - Texts: "Invalid drive path", "It's no longer mounted", "An app still uses it", "It didn't let go", "<tool> timed out", "<tool> isn't installed", "Couldn't start <tool>", the first line the tool printed, or "The drive was unmounted. Power off failed. …". "An app still uses it" must be recognised in every system language *(proposal)*.
  - Without a desktop that mounts sticks (udisks2), nothing is noticed.
- **Platform:** Linux part of NTF-020 and NTF-021, every session type. Setting `UsbDrives` (default `true`).
- **Acceptance:**
  - Given `/run/media/<user>` does not exist when Holm starts, when the first stick is plugged in, then its card shows within 5 s of mounting.
  - Given a file on the stick is open, when it is ejected, then "An app still uses it", also on a German system.
  - Given a tool that prints nothing and never ends, then "<tool> timed out" and no process stays behind.
  - Given a mount source of `--help`, `tmpfs` or `/dev/../etc/passwd`, then `udisksctl` is not started. Given a relative path or one with a line break, then "Invalid drive path" and nothing is started.
- **Old behaviour:** Only folders that existed when Holm started were watched, so after a fresh boot no stick was ever announced. "Busy" was recognised by the English word only. In drive names only blanks were decoded, so a name with a tab or backslash was not found.
- **Status:** `keep, fix` (first stick, other languages, unusual names)
- **Source:** `analysis/platform-linux.md LNX-022`; P2C C257; P2S T326; `RemovableDriveTests` (all); `ClientPlatformSecurityTests.LinuxRemovableDrivesPlatform_requires_dev_prefix_for_block_devices`

### LNX-023 Reading other apps' notifications
- **Behaviour:** Holm listens on the session bus to the calls with which apps show a notification (`org.freedesktop.DBus.Monitoring.BecomeMonitor`, only for `org.freedesktop.Notifications.Notify`) and takes app name, icon, title, text and the `desktop-entry` hint. The newest 60 are kept in memory only.
- **Edge cases:**
  - Text is cut at 4096 characters, app names at 256; markup is removed. The same app with the same lines replaces the older one. A short line (at most 60 characters) with a messenger's web address is moved to the end, where NTF-001 looks for it.
  - Text inside a message can never pass as another notification or another field.
  - Not seen: notifications sent before Holm started, through the desktop portal or through GTK's own interface; that a notification was closed or replaced; pictures in the hints.
  - If the bus refuses, the hint "Session D-Bus monitoring is unavailable – app badge counts only" shows and the badges still work. If the connection breaks later, Holm connects again *(proposal)*.
  - The app is known by its desktop entry if that is a safe app id (rule in LNX-031), else by the name it gives. A name that is empty, longer than 256, starts with `-`, or holds `..`, `/`, `\`, `=` or a control character is not used; the notification is then left out.
  - When reading is switched off, the list, the badge numbers and the logos are forgotten.
- **Platform:** Linux part of NTF-002, NTF-008 and NTF-009, every session type. No consent question and no settings page.
- **Acceptance:**
  - Given Telegram sends a notification, then app, title, text and desktop entry are the ones it sent.
  - Given a message whose text looks like a D-Bus call to `Notify`, then it is one notification with exactly that text.
  - Given the bus refuses monitoring, then the hint shows and badge counts still work.
  - Given the session bus restarts, then later notifications arrive again.
- **Old behaviour:** After a break the list stayed silent until the restart.
- **Status:** `keep, fix` (reconnect, as in NTF-008)
- **Source:** `analysis/platform-linux.md LNX-023`; P2S T325; P2X contradiction (settled: the app reads the messages directly). Port the intent of `LinuxNotificationsTests.A_notify_call_gives_its_app_text_and_desktop_entry` and `.Embedded_monitor_text_is_plain_notification_content` to the real message, not the tests

### LNX-024 Unread counts from app badges
- **Behaviour:** Apps that show a number on their launcher icon announce it on the session bus (signal `Update` of `com.canonical.Unity.LauncherEntry`). Holm takes the app id and the number.
- **Edge cases:** 0 to 9999; "not visible" counts as 0; if the app does not say whether it is visible, a number above 0 is; at most 256 apps; unsafe app ids are ignored. A number set before Holm started appears only with its next change.
- **Platform:** Linux part of NTF-006; works with every desktop and session type, but only for apps that send this signal.
- **Acceptance:** Given `discord` announces 3, visible, then Discord's badge is 3; not visible, then 0. Given an id with `../`, then it is ignored.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-024`; `ClientPlatformSecurityTests.Linux_notification_badge_parser_validates_desktop_entry`

### LNX-025 Logos of notifying apps
- **Behaviour:** In this order: the picture file the notification names, a named icon, the `Icon=` line of the app's desktop file in `/usr/share/applications`, `/var/lib/flatpak/exports/share/applications` or `~/.local/share/applications`. Named icons are searched as in LNX-015.
- **Edge cases:** PNG only, checked by content, at most 1 MiB; desktop files at most 64 KiB; 128 logos kept. File addresses with a host, query or fragment are refused, and names cannot leave the icon folders. Apps with only an SVG icon, and Snap apps without their own picture, have no logo. Links are refused for pictures and desktop files alike, with one exception (decided by the planner): Flatpak's exported files are links, and a link found in one of the folders above is followed if the file it finally leads to lies below `/usr/share`, `/var/lib/flatpak` or `~/.local/share`. The way to that file and the file itself are checked together, so that a link cannot be changed in between. Still to be tried on a real Flatpak system.
- **Platform:** Linux part of NTF-009, every session type.
- **Acceptance:** Given an app with a hicolor PNG, then its logo shows. Given `file://evil.host/x.png` or an icon name `../../outside`, then none, and nothing outside is read. Given a Flatpak app with a PNG icon, then its logo shows. Given a desktop file or icon that is a link to a file in `/etc` or in the user's documents, then it is not read.
- **Old behaviour:** Every link was refused, so a Flatpak app had a logo only if the notification named a real picture file (derived).
- **Status:** `decide` (decided by the planner: Flatpak's links yes, SVG icons and Snap's folder later)
- **Source:** `analysis/platform-linux.md LNX-025`; `LinuxNotificationsTests.Desktop_entries_cannot_escape_the_application_folders`, `.Icon_reads_are_bounded_and_require_a_png`, `.File_uris_with_host_query_or_fragment_are_rejected`, `.An_icon_name_cannot_traverse_out_of_the_icon_theme`; `SecurityRemediationTests.LinuxNotifications_IsSafeDesktopEntry_blocks_path_traversal`

### LNX-026 Microphone and camera in use
- **Behaviour:** Holm knows which programs use them. It watches for as long as it runs: `Privacy` (default `true`) only decides whether dots and notices show, because calls of other apps and Handy need the same knowledge.
  - Microphone: the sound server's recording streams, by its events. Holm can also read and set the default microphone's mute.
  - Camera: the kernel tells when `/dev/video*` is opened, closed, added or removed (inotify). After 250 ms Holm looks in `/proc/*/fd` which process holds it.
- **Edge cases:**
  - Left out: recordings of what plays (monitors), paused streams, Holm itself, volume meters (pavucontrol, "Peak detect").
  - Only the same user's processes can be seen. A camera used through PipeWire is held by PipeWire's service, not the app. PipeWire must not be named as the app *(proposal)* (NTF-015).
  - Program names are brought to one spelling (`google-chrome-stable` is Chrome).
  - If the sound server restarts, watching goes on *(proposal)*. Switching `Privacy` off and on stops nothing.
- **Platform:** Linux part of NTF-014 to NTF-016, every session type. Without `libpulse`: camera only.
- **Acceptance:**
  - Given an app records, then it is listed until it stops. Given pavucontrol is open, then nothing is listed.
  - Given no camera is opened, then the camera watch wakes the computer 0 times a minute, whether `Privacy` is on or off.
  - Given the sound server restarts, when an app records afterwards, then it is listed.
- **Old behaviour:** The camera watch woke every second for ever, 60 wake-ups a minute and the largest idle cost on Linux, also with `Privacy` off. The microphone part did not reconnect. A camera used through PipeWire was reported as PipeWire (derived).
- **Status:** `keep, fix` (no wake-ups at rest, reconnect)
- **Source:** `analysis/platform-linux.md LNX-026`; P2T T-026 and section 7

### LNX-027 One picture of the screen
- **Behaviour:** For the colour picker and the QR reader. On X11: from the X server. Under Wayland (`WAYLAND_DISPLAY` set, or `XDG_SESSION_TYPE` = `wayland`) the first that works:
  1. `grim -g "<x>,<y> <width>x<height>" -t png -` (3 s), read from its output,
  2. the desktop portal `org.freedesktop.portal.Screenshot`, asked without its own dialog (`interactive` = false); its file is deleted after reading,
  3. `spectacle -b -n -f -o <file>` (4 s),
  4. `gnome-screenshot -f <file>` (4 s),
  5. the X server, which sees X11 windows only.
- **Edge cases:**
  - If the desktop first asks the user for consent, Holm waits up to 60 s for the answer *(proposal)*. If the user says no, Holm stops there and tries no other way *(proposal)*.
  - If only way 5 is left under Wayland, Holm uses the picture and tells the user that it may lack windows and which tool helps.
  - A picture of all screens is cropped to the wanted area; a sharper picture of a single scaled screen is kept as it is. The area must also be right on scaled screens with `grim`, which counts in logical units *(proposal)*. What lies outside the screen is black.
  - At most 32 MiB, 16384 pixels a side, 64 million pixels; broken data gives no picture. The portal's answer must be a plain local file. The arguments are only Holm's own numbers and, for ways 3 and 4, a new private file of Holm's (SET-020), deleted afterwards; nothing comes from outside. A tool that hangs is ended with everything it started.
- **Platform:** Linux part of TLB-011 and TLA-023.
- **Acceptance:**
  - Given X11, then the pixels equal the screen.
  - Given a 200×100 picture of two screens, when the right half is wanted, then exactly that half comes back.
  - Given a consent question answered after 10 s, then the picture is used. Given it is refused, then no other tool is started and no picture is used.
  - Given a portal answer `file://host/x.png`, `https://…`, a link, a pipe or a file over 32 MiB, then it is not read.
  - Given a `grim` that never ends, then after 3 s the next way is tried and no process stays behind.
  - Given Wayland without any of the tools, then Holm says so and does not crash.
- **Old behaviour:** The portal had 4 s, too short for a consent question. After a refusal or without an answer the next way was tried. The X11 fallback was silent: its picture was used, however incomplete, and only if that failed too did the picker or the QR scan show an error. Areas on scaled screens with `grim` look wrong (derived).
- **Status:** `keep, fix` (consent time and refusal, notice, area on scaled screens)
- **Source:** `analysis/platform-linux.md LNX-027`; P2T E-011, E-016; `LinuxScreenTests` (all); `ClientPlatformSecurityTests.LinuxScreenPlatform_validates_portal_uris_ocr_paths_and_fully_qualified_PATH`

### LNX-028 Text from a screenshot
- **Behaviour:** With `ScreenshotText` (default `true`) the program `tesseract` reads the text of the picture on this computer (`tesseract <file> stdout`, 15 s, then it is ended). Lines are trimmed, empty ones dropped. The feature is offered only if `tesseract` is installed.
- **Edge cases:** The file name comes from outside: only the absolute path of a regular file that is no link, without control characters and at most 4096 characters long, is passed on. Picture at most 32 MiB, text at most 1 MiB. Holm names no language, as in 2.10.1, so tesseract reads with its default, normally English, and umlauts are often wrong. Installing tesseract takes effect after a restart of Holm.
- **Platform:** Linux part of TLB-010, every session type.
- **Acceptance:** Given tesseract is missing, then the card has no "Copy text" button, and the switch in the settings stays with the help text "Requires Tesseract." (which shows on Linux in any case). Given `--psm=6`, `-l`, a relative path, a folder or a link, then `tesseract` is not started.
- **Status:** `decide` (which languages)
- **Source:** `analysis/platform-linux.md LNX-028`; P2C C218; `ClientPlatformSecurityTests.LinuxScreenPlatform_validates_portal_uris_ocr_paths_and_fully_qualified_PATH`

### LNX-029 Pictures for screen sharing
- **Behaviour:** While the user shares the screen, each picture is read from the X server, scaled down (never up) and gets the mouse pointer drawn in. Holm's own windows are painted black, because Linux cannot leave windows out of a picture.
- **Edge cases:** The area is limited to the screen; what lies outside is black. A pointer picture above 256×256, without size or without pixels is left out.
- **Platform:** Linux part of CAL-004 and CAL-005. X11: full. Under Wayland (GNOME, KDE, wlroots alike) only X11 windows are visible, the rest is missing or black.
- **Acceptance:**
  - Given X11, then the friend sees screen and pointer, with Holm's windows black.
  - Given the area (−10, 20, 200, 100) on a 1920×1080 screen, then (0, 20, 190, 100) is read.
  - Given Wayland, when the user starts to share, then Holm says before sharing that only some windows will be visible (CAL-005).
- **Old behaviour:** Under Wayland the friend saw a mostly black picture and the user was not told.
- **Status:** `decide` (with CAL-005: stay with XWayland and say so, or add native capture)
- **Source:** `analysis/platform-linux.md LNX-029`; P2X (sentence for LNX-029); `LinuxScreenGrabberTests` (all)

### LNX-030 Microphone, speakers and camera for calls
- **Behaviour:** Sound goes through the sound server (`libpulse`) as a phone stream; the server is asked for echo cancellation. The camera is read directly from `/dev/video0` to `63` (V4L2): the first usable one, YUYV before MJPEG, about 15 pictures a second.
- **Edge cases:**
  - Size: the largest that fits the call; if none fits, the camera's smallest; if it lists none, the call's own size is asked for; sizes of 0 or less are ignored. Pictures wider than 4096 are refused. Padded picture rows are read by the driver's row length, never less than width × 2.
  - Errors are told apart: blocked, missing, in use, failed (CAL-022). Without `libpulse` microphone and speakers are "missing". A camera that is reachable only through the portal (sandbox) is "missing".
  - An unplugged camera ends the picture, not the call. Whether echo is cancelled is up to the sound server.
  - Kernel call numbers, needed only if the new app talks to V4L2 itself: QUERYCAP 0x80685600, ENUM_FMT 0xC0405602, S_FMT 0xC0D05605, REQBUFS 0xC0145608, QUERYBUF 0xC0585609, QBUF 0xC058560F, DQBUF 0xC0585611, STREAMON 0x40045612, STREAMOFF 0x40045613, S_PARM 0xC0CC5616, ENUM_FRAMESIZES 0xC02C564A (64-bit).
- **Platform:** Linux part of CAL-020 to CAL-022, every session type. The user needs read and write rights on `/dev/video*`.
- **Acceptance:**
  - Given another app holds the camera, then the call goes on without an own picture and says it is in use.
  - Given a camera with 640×480 and 320×240 and a call size of 400×300, then 320×240 is used.
  - Given a camera whose rows are padded, then the picture is not slanted.
- **Status:** keep
- **Source:** `analysis/platform-linux.md LNX-030`; P2X (three sentences and the number table for LNX-030); `V4l2CameraTests` (all)

### LNX-031 Opening things, sounds, and finding Handy
- **Behaviour:**
  - Links, files, folders: `xdg-open <target>`. An app: `gtk-launch -- <app id>` (3 s; success is its exit code 0). "Show in folder": the file manager over D-Bus (`org.freedesktop.FileManager1`), else the parent folder; the file goes there as an address, not on a command line. Storage: the first of `baobab`, `filelight`, `qdirstat`, else the home folder.
  - Folders: downloads and pictures from `user-dirs.dirs`, else `~/Downloads` and the pictures folder; screenshots in `Screenshots` below the pictures.
  - Alarm: the first of `alarm-clock-elapsed`, `complete`, `bell` from the freedesktop sound theme with `paplay` or `pw-play`, else three generated 880 Hz beeps. Received-file sound: `paplay`, `pw-play` or `aplay`.
  - Handy (dictation): `HOLM_HANDY_PATH`, `handy` in `PATH`, or `Handy*.AppImage` in `~/Applications` and `~/.local/bin`; started hidden.
- **Edge cases:**
  - The target comes from outside. Opened are only: `https` links up to 2048 characters without blanks; `whatsapp:`, `discord:`, `tg:`, `slack:` with at most 200 plain characters; an existing absolute path that is no link. Nothing that starts with `-` or holds control characters. App ids: letters, digits, `.`, `_`, `@`, `-`, at most 128, not starting with a symbol, without `..`.
  - If nothing can open the target, the user is told *(proposal)*. No sound player: silent. The players get only a file of the sound theme or a private file of Holm's; `aplay` is not used for the theme's Ogg files.
  - Without a `Screenshots` folder 2.10.1 takes every new PNG in the pictures folder for a screenshot; TLB-008 changes that. Without a pictures folder nothing is watched.
  - Handy is started only with `--start-hidden`, only if none is running, and only from the place found again at that moment. `HOLM_HANDY_PATH` must be absolute; an AppImage that is a link is passed over. Handy is never searched in Downloads, so a downloaded file cannot be started by accident. Holm cannot install Handy on Linux and opens its download page. Handy does not say when it listens; Holm concludes it from Handy using the microphone.
- **Platform:** Linux part of BEA-015, TLA-030, TLA-033, MED-026, TLB-013 to TLB-015, NTF-013 and AI-015; every session type.
- **Acceptance:**
  - Given `file:///etc/passwd`, `http://x`, `smb://x`, `javascript:x`, `--help` or a link to a file, then nothing is started. Given the app id `--gtk-module=/tmp/evil.so`, then nothing is started.
  - Given `XDG_DOWNLOAD_DIR="$HOME/Files/"`, then downloads are in `~/Files`; a relative entry is ignored.
  - Given no freedesktop sounds, then the alarm is three beeps.
  - Given `xdg-open` is missing, when a link is clicked, then Holm says that it could not open it.
- **Old behaviour:** A missing `xdg-open` was ignored without a message.
- **Status:** `keep, fix` (message when nothing opens)
- **Source:** `analysis/platform-linux.md LNX-031`; P2T E-011, E-012, E-014; `ClientPlatformSecurityTests.Linux_app_id_validation_blocks_options_and_traversal`, `.Linux_shell_OpenApp_and_Open_refuse_malicious_inputs_before_launching`; `LinuxShellTests.Downloads_folder_comes_from_user_dirs`; `LinuxPlatformTests.Linux_handy_scan_never_includes_downloads`; `LinuxSoundTests.The_fallback_beeps_are_a_playable_wav`

### LNX-032 Protecting the user's keys
- **Behaviour:** A random 32-byte key in `secret.key` in Holm's data folder seals the friend identity and the account's secrets for this user on this computer (AES-256-GCM). The format must stay exactly as it is, or all keys are lost: byte 0 the version `0x01`, then 12 bytes nonce, 16 bytes tag, the ciphertext; the purpose is bound in as a label, `WinNotch friends key` or `Holm account` (the old name in the first one must stay); stored as Base64. The suggested user name is the full name from `/etc/passwd`, else the login name.
- **Edge cases:**
  - The key file must be a regular file of this user, 32 bytes, with no rights for others, opened without following links. Otherwise it is refused and never replaced. Rights that are only too wide are repaired to 0600 at the next start, with all files of the data folder (SET-001, CRY-003); a link, a foreign owner or a wrong length stays refused.
  - A data folder that others can open is made private (0700) before the key is used.
  - Two processes that create it at once end with one key. Opening something sealed never creates a key.
  - If `secret.key` is missing while sealed data exists, no new key is made by itself *(proposal)* (SET-013).
  - No keyring is used, so whoever can read the user's files can open the data. Data sealed on Windows cannot be opened here, nor the reverse. Users from a network directory have no full name.
- **Platform:** Linux; Windows uses its own protection (WIN-040).
- **Acceptance:**
  - Given `secret.key` and data sealed by Holm 2.10.1 with either label, when the new Holm opens it, then the content is equal.
  - Given data sealed by the new Holm, when 2.10.1 opens it with the same `secret.key`, then the content is equal.
  - Given another label, one changed bit, fewer than 29 bytes or another version byte, then opening fails and nothing is overwritten.
  - Given a new user, when the first secret is stored, then `secret.key` has 32 bytes and rights 0600 in a folder with 0700.
  - Given a running Holm and a `secret.key` changed to 0644, when a secret is opened or stored, then it is refused and the file is unchanged; after a restart it is 0600 and opens.
  - Given a `secret.key` that is a link or has 31 bytes, also after a restart, then it is refused and unchanged.
  - Given sealed data and no `secret.key`, when Holm starts, then no new key file appears and the user is told.
- **Old behaviour:** With a missing `secret.key`, the next sealing silently made a new one.
- **Status:** `keep, fix` (no new key while sealed data exists; format unchanged)
- **Source:** `analysis/platform-linux.md LNX-032` and its contract; CRY-003, SET-013; `ClientPlatformSecurityTests.UnixIdentityPlatform_roundtrips_secret_and_rejects_tampered_ciphertext`; `SecurityStorageTests.A_wider_identity_folder_is_made_private_through_its_handle`, `.The_identity_key_is_created_private_and_opens_again`

### LNX-033 Volume and media keys only in the notch
- **Behaviour:** With `NotchOnlyPopups` (default `false`) Holm grabs seven keys on the X root window: mute, volume down, volume up, next, previous, stop, play/pause. It does the action itself (volume to the next even percent, stop pauses; MED-015) and only the notch's pop-out shows. Switched off, every key is given back.
- **Edge cases:**
  - Each key stands alone: one that the desktop or another program already holds stays with it, the others work in Holm. The settings page says how many of the seven keys Holm got (MED-015).
  - Each key is grabbed for all states of Caps Lock and Num Lock, or not at all. Holding a key repeats it. Keys the keyboard does not have are skipped.
  - X11 cannot pass a grabbed key on. Windows can: there, keys go to the system in fullscreen, and media keys when no player is known.
  - The setting is synced with the account, so switching it on at a Windows computer switches it on here.
- **Platform:** Linux part of MED-015. X11: full. Under Wayland only while an X11 window has the keyboard, so mostly without effect. GNOME and KDE usually hold these keys themselves (not tested which).
- **Acceptance:**
  - Given X11 and nobody else holds the key, when volume-up is pressed at 40 %, then the volume is 42 % and only the notch shows it.
  - Given another program holds play/pause, then that key works there and the others in Holm.
  - Given the switch is turned off, then another program can grab all seven keys.
  - Given none of the keys could be taken, then the settings say so.
- **Old behaviour:** Taken also in fullscreen (the volume changes without a pop-out) and without a player (media keys do nothing), while the notch is hidden by choice (nothing shows), and without an output device (the volume keys do nothing). The user was not told about keys that could not be taken; Holm tried again only at the next start or switch.
- **Status:** `decide` (with MED-015)
- **Source:** DLT-007, DLT-008; P2C C368; P2T T-027, E-015; `LinuxMediaKeysTests.Every_media_key_has_one_distinct_keysym`

### LNX-034 Approximate location for the weather
- **Behaviour:** With `Weather` and `WeatherAutoLocation` (both default `true`) and no saved place, Holm asks GeoClue2 (`org.freedesktop.GeoClue2`, system bus) once at start for a position of city accuracy, under the name `holm`. It is rounded to 0.1° (about 10 km) at once; only the rounded one is kept, as "Approximate location".
- **Edge cases:** The desktop may ask the user first. No GeoClue, a refusal, an impossible position or no answer in 12 s: no location, and the notch offers to choose a city. A failure is tried again at the next start, or when the switch is turned off and on. A city the user picks meanwhile wins. The request is always ended.
- **Platform:** Linux part of TLB-004, every session type. Whether GeoClue accepts Holm without an installed desktop file is not known.
- **Acceptance:**
  - Given GeoClue reports 47.37689 / 8.54169, then 47.4 / 8.5 is stored, and the exact position is neither stored nor logged nor sent.
  - Given no GeoClue, then the notch offers to choose a city and nothing else fails.
  - Given a latitude of 91 or "not a number", then no location.
- **Status:** keep
- **Source:** DLT-010; P2C C369; `LinuxLocationTests` (all)

### LNX-035 First start on a fresh account
- **Behaviour:** If the user's configuration folder (`$XDG_CONFIG_HOME`, else `~/.config`) does not exist, Holm creates it together with its own folder `Holm` and starts normally.
- **Edge cases:** Never a relative path or another place by accident. If the folder cannot be created, Holm says why instead of quitting silently *(proposal)* (SET-001).
- **Platform:** Linux.
- **Acceptance:** Given a home folder without `.config`, when Holm starts, then `~/.config/Holm` exists with rights 0700 and the notch shows. Given a home folder that cannot be written, then a readable message appears.
- **Old behaviour:** Until 2.9.2 Holm quit without a message; 2.10.1 creates the folder, but is still silent if that fails.
- **Status:** `keep, fix` (message when the folder cannot be made)
- **Source:** DLT-011; P2C C370

## Capabilities at a glance

"Idle cost" is for a closed notch at rest with nothing playing, in wake-ups a minute from Holm's own timers in 2.10.1, and what the new app should have. The old sum was about 104 a minute on a fresh install (counted from the intervals, not measured); two entries make up 100 of them.

| Capability | Linux mechanism | Event or poll | Supported (condition) | Idle cost: old → new |
| --- | --- | --- | --- | --- |
| Stay on top, all workspaces (003) | X11 `_NET_WM_STATE` messages, dock type | on each show | EWMH window manager | 0 → 0 |
| Clicks through (004) | X Shape input region | on size change | `libXext` | 0 → 0 |
| Keyboard for typing (005) | `_NET_ACTIVE_WINDOW`, X input focus | on demand | X11, XWayland | 0 → 0 |
| Memory back (006) | `malloc_trim` | once after rest | glibc | once → none if not needed |
| Front window (007) | root and window properties, `/proc/<pid>/comm` | **poll 1.5 s** → event | X11 windows only under Wayland | **40 → 0** |
| Shortcut (008) | `XGrabKey` | event | X11; key not held by others | 0 → 0 |
| Caps Lock (009) | X keyboard extension | event | X11; XWayland not known | 0 → 0 |
| Click elsewhere (010) | XInput 2 raw presses | event, only while open | `libXi`; X11 windows only under Wayland | 0 → 0 |
| Clipboard notice (011) | XFixes selection notice | event | `libXfixes` | 0 → 0 |
| Program that copied | none | – | no | – |
| Volume, mute, default output (012) | libpulse | event | `libpulse` and a sound server | 0 → 0 |
| Loudness (013) | libpulse monitor recording, 10 ms | event, only while bars move | `libpulse` | 0 → 0 |
| Output devices (014) | libpulse sink list | on demand | `libpulse` | 0 → 0 |
| Mixer (015) | libpulse playback streams | event, only while open | `libpulse` | 0 → 0 |
| Music (016) | MPRIS on the session bus | event | player with MPRIS | 0 → 0 |
| Cover (017) | `file:`, `data:`, `https:` | on track change | – | 0 → 0 |
| Battery (018) | `/sys/class/power_supply`, UPower | event, plus the minute tick | a battery | shares the clock's 1 → same |
| Sleep and wake (018) | logind `PrepareForSleep` | event | logind | 0 → 0 |
| Bluetooth (019) | BlueZ | read on opening → event | BlueZ and an adapter | 0 → 0 |
| Start at sign-in (020) | `autostart/holm.desktop` | on demand | XDG autostart | 0 → 0 |
| Online state (021) | NetworkManager `Connectivity` | event | NetworkManager, else "an interface is up" | 0 → 0 |
| Network link (021) | route table, `/sys/class/net`, `nmcli` | on demand | default route | 0 → 0 |
| USB sticks (022) | inotify, `/proc/self/mounts`, `gio`, `udisksctl` | event, then 250 ms for at most 5 s | a desktop that mounts sticks | 0 → 0 |
| Notifications (023) | D-Bus monitor | event | bus allows monitoring | 0 → 0 |
| Badges (024) | `com.canonical.Unity.LauncherEntry` | event | apps that send it | 0 → 0 |
| App logos (025) | desktop files, hicolor PNG | on demand | PNG icon | 0 → 0 |
| Microphone in use, mute (026) | libpulse recording streams | event | `libpulse` | 0 → 0 |
| Camera in use (026) | inotify on `/dev/video*`, `/proc/*/fd` | event, but **wakes every 1 s** → event | same user's processes | **60 → 0** |
| One screen picture (027) | X server, or `grim` → portal → `spectacle` → `gnome-screenshot` → X server | on demand | see LNX-027 | 0 → 0 |
| Text in a picture (028) | `tesseract` | on demand | `tesseract` in `PATH` | 0 → 0 |
| Screen sharing (029) | X server, per picture | only while sharing | X11; Wayland: X11 windows only | 0 → 0 |
| Hide windows from a picture | none, painted black | – | no | – |
| Call sound and camera (030) | libpulse, V4L2 | only in a call | `libpulse`; rights on `/dev/video*` | 0 → 0 |
| Open, show, sounds (031) | `xdg-open`, `gtk-launch`, FileManager1, sound players | on demand | the tool | 0 → 0 |
| Dictation (031) | search and start Handy | on demand | Handy installed; cannot report listening | 0 → 0 |
| Sealing secrets (032) | `secret.key`, AES-256-GCM | on demand | always | 0 → 0 |
| Volume and media keys (033) | `XGrabKey`, 7 keys | event | X11; keys not held by the desktop | 0 → 0 |
| Location (034) | GeoClue2 | once at start, asks every 0.5 s for at most 12 s → by signal | GeoClue | 0 → 0 |

### Also needed from the system

The old window toolkit delivered these, so the analysis has no Linux feature for them. The new app must bring its own answer for each; what the user sees is in the features named.

| Capability | Used by | Linux facility | Idle cost |
| --- | --- | --- | --- |
| Read and write the clipboard: text, pictures, files, and the list of formats before reading (private content) | TLA-016 to TLA-019, BEA-017, TLB-017 | X11 selection `CLIPBOARD` | none |
| Drop files on the notch, drag files out of the shelf | BEA-002, TLA-028, TLA-031 | X11 drag and drop (XDND); with native Wayland programs through XWayland (not tested) | none |
| Choose files or a program | BEA-003, AI-015 | the desktop's file chooser; which one is a technical choice | none |
| List of screens, their place, scale and changes | OVL-004, OVL-005 | X11 RandR; scaled screens under XWayland not tested | event |

## Runtime dependencies

"Idle cost" says what the library or tool costs Holm at rest.

| Library or tool | Feature | Without it | Idle cost |
| --- | --- | --- | --- |
| X server or XWayland, `libX11` | everything | Holm does not start; it says why (proposal, LNX-001) | event connection only |
| Compositing window manager with EWMH | LNX-003 | opaque area around the notch; may be covered | none |
| `libXext` | LNX-004 | the whole window takes the mouse | none |
| `libXfixes` | LNX-011, pointer in LNX-029 | no clipboard history, no pointer | event |
| `libXi` | LNX-010 | closes only when the pointer leaves | none while closed |
| `libpulse.so.0` with PulseAudio or `pipewire-pulse` | LNX-012 to 015, 026, 030 | no volume, mixer, microphone dot or call sound; bars move by themselves | event |
| Session bus | LNX-016, 023, 024, 027 (portal), 031 | no music, notifications, badges; folders open by `xdg-open` | event |
| Session bus that allows monitoring | LNX-023 | badge counts only, with a hint | event |
| UPower | LNX-018 | battery read each minute | event |
| logind | LNX-018 | sleep and wake not noticed | event |
| BlueZ | LNX-019 | no Bluetooth | event |
| NetworkManager | LNX-021 | only "an interface is up" | event |
| `nmcli` | LNX-021 | no Wi-Fi name, signal, rate (2.10.1: no link details at all) | none |
| GeoClue2 | LNX-034 | user chooses a city | none after start |
| `gio`, `udisksctl` | LNX-022 | eject says the tool isn't installed | none |
| udisks2 with a desktop that mounts | LNX-022 | sticks are not noticed | none |
| `grim`, `xdg-desktop-portal`, `spectacle`, `gnome-screenshot` | LNX-027 under Wayland | next in the list, at last X11 windows only | none |
| `tesseract` and language data | LNX-028 | feature says to install it | none |
| `xdg-open` | LNX-031 | links and files do not open, Holm says so | none |
| `gtk-launch` | LNX-031 | apps do not open from a message | none |
| `paplay`, `pw-play`, `aplay` | LNX-031 | silent | none |
| freedesktop sound theme | LNX-031 | generated beeps | none |
| `/dev/video*` with read and write rights | LNX-026, LNX-030 | camera "blocked" or "missing" | event |
| `baobab`, `filelight`, `qdirstat` | LNX-031 | storage button opens the home folder | none |
| Handy | LNX-031 | download page | none |
| `libsqlite3.so.0` | AI-018 (Cursor's sign-in) | AI page says "Not signed in to Cursor" | none |
| `agy` | AI-008 | Antigravity limits not shown | none here; see AI-008 |

Needed by the old runtime and its window toolkit only, to be replaced by whatever the new app needs: `libICE`, `libSM`, `libXrandr`, `libfontconfig`, `libicu`. The release is one x64 archive without a desktop file or icon (UPD-017).

**Performance note (not behaviour):** the old app opened up to 7 X11 connections besides its window's (one more for the media keys since 2.10.1), up to 5 sound-server connections and 3 bus connections, and used one error handler for all X errors of the process, so a refused key grab and a screen picture could disturb each other. One X connection with one event loop and errors per request does the same with less.

## Cross-area behaviour

- Front window: hides the notch (OVL-011), makes it slim over browsers (OVL-010) and marks messages as read (NTF-005). All three change together if LNX-007 changes.
- Click elsewhere: what closes is decided by OVL-016.
- Shortcut taken: the notch then stays visible (OVL-038, OVL-040).
- Clipboard notice: feeds history, password wiping, friend and share codes and two-factor keys, in that order of delay (TLA-016, TLA-018, FRD-004, TLB-019).
- Volume from media keys (LNX-033) must appear in the notch although Holm's own changes are otherwise not announced (MED-013, MED-015).
- Microphone in use: privacy dots (NTF-014), calls of other apps (CAL-026) and Handy's listening state (TLB-013) all use LNX-026; if it is wrong, all three are.
- Wake from sleep: checks reminders, disk and weather and keeps the network notice quiet for 45 s (TLA-026, NTF-022, TLB-005, NTF-018).
- Badge counts and notifications together make the unread number (NTF-006, NTF-007).
- Screen sharing: Holm's own windows are painted black here instead of left out (CAL-004).
- `secret.key`: CRY-003 (crypto), SET-013 and SET-014 (what happens when it cannot be used).
- Synced settings: `NotchOnlyPopups` and `WeatherAutoLocation` chosen on Windows take effect on Linux since 2.10.1 (ACC-012).
- One running Holm and opening Settings by a second start use a lock file and a socket in the data folder (SET-007, OVL-041, OVL-042).
- Linux behaviour described elsewhere: VPN by interface name (NTF-019), no self-update (UPD-010), screenshot and download folders (TLB-008, NTF-012), own AI app by desktop file (AI-015), private temp folders (SET-020).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| LNX-001 | Hide what cannot work on this Linux computer, for example the volume slider without a sound library? (The mixer: decided with MED-016.) | yes / no | yes |
| LNX-001 | If there is no X server (a pure Wayland or text session), show or print why Holm cannot start? | yes / no | yes |
| LNX-002 | Get live updates back by itself after the system's message bus restarts? | yes / no | yes |
| LNX-006 | May the "give memory back" step be left out if the new app stays within its memory budget? | leave out if measured fine / keep | leave out if measured fine |
| LNX-007 | React to fullscreen and front apps at once instead of checking every 1.5 s? Also decides OVL-011. Saves about 40 of 104 wake-ups a minute. | yes / no | yes |
| LNX-008 | Under Wayland the shortcut works only while an older-style (X11) window has the keyboard. Use the desktop's own shortcut service, where it exists and the user agrees? | say so in the settings / also use the desktop's service | say so now; the desktop's service later. In any case the shortcut follows a change of keyboard layout |
| LNX-010 | Should scrolling in another window stop closing the notch? | yes / no | yes, only clicks close it |
| LNX-012 | Keep the left/right balance when Holm changes the volume (the number shown is then the louder side, not the average), never make it quieter on "louder" above 100 %, and never give up on the sound server (a new try at least every 30 s)? Also decides MED-013. | yes / no | yes |
| LNX-014 | Open the notch at once and fill in the list of outputs when the sound server has answered? | yes / no | yes (goes with MED-017) |
| LNX-015 | Bring the mixer's list back by itself when the sound server restarts while the page is open? (No sound library at all: decided with MED-016.) | yes / no | yes |
| LNX-015 | Keep the left/right balance also when one app's volume is changed? Today both sides become equal. | yes / as today | yes (like LNX-012) |
| LNX-016 | Decided with MED-002: show another player when the chosen one has no title? | see MED-002 | as MED-002 |
| LNX-017 | Decided with MED-031: from which web addresses may Holm load covers? | see MED-031 | as MED-031 |
| LNX-019 | Show Bluetooth changes at once, and say when switching the radio failed? | yes / no | yes (goes with NTF-024) |
| LNX-020 | Say so when "Start at sign-in" could not be changed? | yes / no | yes (same as SET-008) |
| LNX-021 | Give the Wi-Fi query a limit of 3 s, support networks with only IPv6, and read its answer correctly for every name and language? | yes / no | yes (goes with NTF-025) |
| LNX-022 | Notice the first USB stick after a fresh boot, recognise "still in use" in every language, and handle drive names with unusual characters? | yes / no | yes (goes with NTF-020) |
| LNX-023 | Reconnect to the notifications after a break? | yes / no | yes (goes with NTF-008) |
| LNX-025 | Many Linux apps have only an SVG icon and show no logo. Support SVG and Snap apps? Costs an extra component. | as today / also SVG and Snap | as today; add later if testers miss it |
| LNX-025 | Flatpak apps show no logo today, because their icon files are links and Holm refuses links. Follow links that stay inside the system's and Flatpak's own folders? | as today / follow those | follow those, after a check on a real Flatpak system |
| LNX-026 | Stop the camera watch from waking the computer every second, and keep the microphone dot working after a sound-server restart? Saves 60 of 104 wake-ups a minute. | yes / no | yes |
| LNX-027 | Wait up to 60 s (today 4 s) for the desktop's permission question, and cut out the right area on scaled screens, or show an error if that is not possible? Also decides TLB-011 and TLA-023. | yes / no | yes |
| LNX-027 | Under Wayland, if no way gives a complete picture and only the old one is left, in which windows may be missing: what should the colour picker and the QR scan do? Also decides TLB-011 and TLA-023. | (a) use the picture and say that windows may be missing / (b) say that it failed, no picture / (c) use it silently, as today | Decided by the planner: (a). The picture is still used as in 2.10.1, with one sentence added |
| LNX-027 | If the user refuses the desktop's question about the screen picture, stop instead of trying other tools? | stop / try the next tool, as today | stop |
| LNX-028 | In which languages should text in pictures be read? Today normally only English, so umlauts are often wrong. Also decides TLB-010. | (a) English, as today / (b) Holm's language plus English, if installed / (c) all installed (slower) | Decided by the planner: (a), as in 2.10.1 and without new code; (b) is a small later step |
| LNX-029 | Most Linux desktops now use Wayland, where a friend sees only some windows of a shared screen. What should Holm do? Decided with CAL-005. | see CAL-005 | Decided by the planner: (b), see CAL-005 |
| LNX-031 | Say so when no program can open a link or file? | yes / no | yes |
| LNX-032 | If the key file is missing but protected data exists, stop and tell the user instead of making a new key? The format stays the same. | yes / no | yes (same as SET-013) |
| LNX-033 | "Volume and media only in the notch" on Linux: when Holm lets go of the keys, and what it says about keys it did not get: decided with MED-015. | see MED-015 | as there |
| LNX-035 | Show a message when the data folder cannot be created? | yes / no | yes (goes with SET-001) |

## Not carried over

- Reader for the text output of the program `dbus-monitor` and its three tests (`A_notify_call_gives_its_app_text_and_desktop_entry`, `The_call_is_complete_at_its_timeout_not_before`, `Embedded_monitor_text_is_plain_notification_content`): the app has long read the messages directly. Its rule is in LNX-023.
- Several mouse regions for one window: possible in the old code, never used (LNX-004).
- "Keep on top", "rounded window region" and "smooth animation timing" as separate requests: they do nothing on Linux.
- "Tell me when the front window changes" as an empty request on Linux: replaced by LNX-007.
- Fixed positions inside the sound library's and X11's data structures, and the test `Keycode_is_read_from_byte_84_of_the_key_event`: details of hand-made bindings.
- The rule "media keys and location are missing on Linux" of 2.9.2: out of date since 2.10.1 (LNX-033, LNX-034).
