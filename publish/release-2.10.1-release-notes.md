Holm 2.10.1 — Skomer closes gaps in the Linux version. On Windows nothing changes.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.10.1-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.10.1-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Added

- **Linux: volume and media keys can show only in the notch.** *Replaces the system volume and media pop-ups* now works on X11 too. A key your desktop already holds (GNOME, KDE) stays with the desktop, and turning the switch off gives every key back.
- **Linux: the weather finds your approximate location by itself.** Holm asks the desktop's location service (GeoClue) once, at city accuracy, and rounds the position to about 10 km. Without that service, or if you say no, you pick a place as before.

### Fixed

- **Linux: Holm starts on a fresh account.** When `~/.config` didn't exist yet, Holm quit without a message.
