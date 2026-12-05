Holm 2.9.0 — Chausey brings the best fixes and features from Elifoxcoder's fork into Holm, with a new security pass on top.

Released by Djordje Mojsilovic ([@DjordjeMojsilovic](https://github.com/DjordjeMojsilovic)). This release was created with the support of Avtoris Studio and Ayaan Khan. Many of its fixes and features were ported from [Elifoxcoder's fork](https://github.com/Elifoxcoder/Holm).

## Download

| File | How to run |
| --- | --- |
| **Holm-2.9.0-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.9.0-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Added

- **Group chats.** End-to-end encrypted group chats for up to 16 friends, with GIFs, reactions, safety numbers, adding friends and leaving. They run over the same encrypted friend inboxes, no extra server.
- **Edit sent messages.** Correct a text message in a chat or group: an editing bar appears above the message box (Esc cancels) and the bubble shows *Edited*.
- **Your chats on all your PCs.** Messages, GIFs, reactions and edits you send also appear on your other PCs signed in to the same Holm account.
- **2FA codes in the notch.** A new authenticator tool shows the current and next code, scans a QR code from the screen, imports Google Authenticator, Aegis and 2FAS backups and spots setup keys you copy. Secrets are stored encrypted on this PC only.
- **Synced lyrics.** Optional time-synced lyrics from lrclib.net in the open music player, with click to jump. Off by default, *Settings › General*.
- **Hide the notch and pick your own shortcut.** Hide the notch completely and fade it in with a keyboard shortcut of your choice on Windows and Linux, instead of the fixed Ctrl+H. If the shortcut is taken, the notch stays visible.
- **City suggestions in the weather search**, picked with the arrow keys, Enter or a click.
- **Mute Teams and Spotify pop-outs** when every notification shows in the notch (Spotify is muted by default), and an option to hide messenger badges in the closed notch.
- **Choose the open notch width** from 460 to 820 px under *Customize › Expanded width*.
- **Optional password for Settings** on shared PCs (PBKDF2-SHA256, off by default, never synced).
- **Error codes for Beam and streams.** A failed transfer or stream shows a short code (HM-R01 to HM-X00) for 10 seconds; an empty `diag.on` file in the data folder keeps diagnostic logging on.

### Changed

- **Screen streams run at up to 24 FPS** and reconnect by themselves up to 5 times after a dropped connection.
- **The Settings window can be resized and maximized,** and remembers where you were: Back button, Alt+Left or the mouse back button.
- **Starting Holm a second time wakes the running Holm** and opens Settings, on Windows and Linux.

### Fixed

- **Album covers show up reliably.** When a player such as Spotify sends the title before the artwork, Holm now asks again; on Windows it rewinds the cover stream, retries once and gives up on a stalled stream after 10 seconds instead of blocking.
- **The stream viewer's Full screen and Stop watching buttons are visible again,** and a stream invitation shows its progress with a Cancel button.
- **Beam finds devices faster** after a restart or network change, removes stale duplicates at once, and falls back to the encrypted friend relay when Wi-Fi blocks direct connections between devices.
- **Your own PCs stay in the Beam bar** instead of disappearing after 10 idle minutes, and transfers between them are accepted automatically.
- **File offers wait 45 seconds** and no longer fail when a friend's PC clock is off.
- **The open notch no longer closes** when you dismiss a notification, clipboard item or reminder under the pointer.
- **Send Later survives a restart on Linux,** and Windows screen capture no longer leaks its display handle.

### Security

- **Holm only talks to Holm.** Holm and its relay refuse HolyNotch servers, the HolyNotch bridge and fork invite codes.
- **Fixes from the 2026-11-25 security audit:** a silent LAN connection can no longer block nearby transfers; names lose hidden text-direction marks; beamed text always saves as .txt and more launcher file types are never opened; server answers are size-limited; replay protection keeps 20,000 time-stamped notes; phone uploads are pinned to the approved file and a hard 10-minute session.
- **Chats are encrypted on disk** (AES-256-GCM, existing history is migrated) and each chat shows a 60-digit safety number to compare with your friend.
- **Linux keys and private files** are checked on the open file and written atomically; profile pictures and app logos are decoded with size limits; the Handy installer is checked for its signature and removed after use.
- **The relay** gets rate limits, a cap on new inboxes and locked-down admin pages; CI checks its inputs and pins package hashes, and Windows security tests now run in CI.