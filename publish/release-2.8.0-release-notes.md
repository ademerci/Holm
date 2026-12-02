Holm 2.8.0 — Casquets puts a Settings gear in the tool bar, moves the color picker into the Holm window and fixes crashes, lost chat messages and stuck cards.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.8.0-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.8.0-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Added

- **A gear in the tool bar opens Settings.** It is on by default; hide or move it like the other tools under *Settings › Start page*.

### Changed

- **The color picker moved to the Holm window.** It left the notch's tool bar and sits beside Wi-Fi under *Tools*: *Pick a color* hides the window, lets you pick, copies the hex code and shows it with its colour.

### Fixed

- **Holm no longer quits when a received file can't be opened.** *Open* or *Show* on a file that was moved or removed by antivirus software ended Holm; now nothing happens.
- **Chat messages aren't lost or misplaced by a wrong clock.** A message from a friend whose clock runs slow could vanish on arrival once a chat held 300 messages, and one from a fast clock sorted your reply above it. Messages sent in the same second keep their order.
- **Unreadable settings are kept.** If `settings.json` or the achievements can't be read, Holm keeps the file as `settings.json.corrupt` before it starts with defaults, instead of overwriting your friends, notes and reminders.
- **Signing out during a sync can't damage the account.** The sync stops writing as soon as you sign out, and an unexpected error no longer leaves *Syncing…* on for good.
- **The notch starts its services once.** After leaving a fullscreen app Holm no longer started them all over again.
- **Sending a folder to your phone without Wi-Fi no longer leaves *Packing…* stuck** over the notch.
- **Folders with very old files can be sent.** One file dated before 1980 made the whole folder fail with *Couldn't pack the folder*.
- **Closing the Holm window stops its pages.** *Active now*, chats and the network page kept running in the background, once more for every time the window was opened.
- **Pasting text with an extremely long combined character no longer freezes Holm** in a chat.
- **Smaller fixes:** the phone link closes its port after 30 minutes, *Receive with copied code* waits while another transfer runs, a Bluetooth device listed twice (Linux) and an audio device that refuses access no longer end Holm.
