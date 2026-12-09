Holm 2.10.0 — Lihou brings video calls with friends, Dev and Admin badges for Holm's developers, natural German texts and steadier synced lyrics. Lihou is a small tidal island off Guernsey.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.10.0-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.10.0-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Added

- **Video calls with friends.** The video button in a friend's chat calls them. Picture and sound travel end-to-end encrypted over the relay, a dropped call reconnects up to three times, and busy, declined and missed calls are shown to the caller. On Windows and Linux.
- **Dev and Admin badges.** Holm's developers carry a small badge and a coloured ring on their profile, on friends' cards and in chats. It is tied to their friend key, so a name or status can't fake it.

### Changed

- **Holm is now licensed under Apache 2.0.**

### Fixed

- **German texts read naturally** ([#32](https://github.com/ademerci/Holm/issues/32)). About 150 machine-translated strings now use "du", short button labels and Holm's own words: *Notch* and *Ablage* instead of "Kerbe" and "Regal", *Nicht senden* instead of "Senden Sie nicht".
- **Synced lyrics no longer go missing on a busy PC.** Cleaning up a title like "Song - Remastered 2020" could time out under load, and the lyrics search then found nothing.
