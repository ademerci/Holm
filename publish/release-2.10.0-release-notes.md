Holm 2.10.0 — Skomer starts a new series, named after the small island off Pembrokeshire next to Skokholm. It brings Cursor usage and GitHub Copilot quotas to the AI page.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.10.0-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.10.0-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Added

- **Cursor usage in the AI page and rings.** Holm reads Cursor's included usage (Auto and Composer, API models) and the reset date, the numbers Cursor's dashboard shows, with the sign-in Cursor keeps on this PC. Newer Cursor versions encrypt that sign-in; Holm opens it for the same user only (Windows DPAPI, Linux's basic safe storage). It is only sent to Cursor, at most every five minutes, and an expired one is never sent. Cursor gets its own mark and can take a ring in the closed notch after Claude and Codex.
- **GitHub Copilot quotas.** Premium requests (or chat and code completions on the free plan) and their monthly reset appear under GitHub Copilot when a Copilot editor plugin is signed in on this PC.

Thanks to [@Longbeforetimehadaname](https://github.com/Longbeforetimehadaname) for this release.
