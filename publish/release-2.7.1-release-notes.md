Holm 2.7.1 — Crevichon makes every tool bar icon clickable again next to the clock and the weather.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.7.1-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.7.1-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Fixed

- **Every tool bar icon takes its click again.** The small clock above the player and the weather reached over the outer icons of the tool bar, so a click on Notes or Beam could land on them. The icons now sit between the clock and the weather, still in the middle, and get a little smaller when there isn't room.
