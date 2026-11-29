Holm 2.4.2 — Brecqhou brings the notch back after you tab out of a game and uses about 8 MB less memory.

## Download

| File | For whom |
| --- | --- |
| **Holm-2.4.2-win-x64.zip** | Unzip and run `Holm.exe`. Holm's updater uses this file too. |
| **Holm.exe** | Run the self-contained app directly. No .NET installation needed. |
| **Holm-2.4.2-linux-x64.tar.gz** | Unpack and run `./Holm`. No .NET installation needed. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland).

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block an unsigned app.

### Fixed

- **The notch comes back after you tab out of a game.** Windows keeps reporting a fullscreen app while a game runs in the background, so Holm stayed hidden over every other window. It now hides only while the window in front covers the screen.

### Changed

- **Holm uses about 8 MB less memory.** It keeps a smaller garbage-collector budget, so idle Holm holds less memory.
