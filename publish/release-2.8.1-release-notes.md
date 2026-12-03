Holm 2.8.1 — Casquets keeps the laptop battery up to date on every percent.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.8.1-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.8.1-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Fixed

- **The laptop battery follows every percent.** On Windows the battery chip only changed when you plugged in or unplugged, so it could lag several percent behind and the low-battery notice at 20, 10 and 5 % could be missed. Holm now hears about each percent, reads the battery fresh when the notch opens and checks it once a minute in case a change was missed (also on Linux without UPower).
