# Findings of package 1.3, group 4 (Linux backend, N and C)

Branch `feature/rust-pkg-1-3-g4`, from `feature/rust-pkg-1-3` (see `docs/findings-pkg-1-3.md`) with `feature/rust-app`
merged in.

`platform-linux.md` has no section "C. Per capability" (that heading is in `platform-windows.md`). Read here as: the step
sections S, B, W, K, P, M, D, F, N, C in order of appearance, split in four consecutive parts; part 4 is **N
(notifications, LNX-023 to LNX-025) and C (camera, screen and text, LNX-026 to LNX-030)**, plus the LNX-032 sealing vectors.

## Done

| Step | Rule | Test | Kind |
| --- | --- | --- | --- |
| N.2 (LNX-023) | a `Notify` body as `SystemToast`: lengths 256 / 4096 / 4096 / 4096, `desktop-entry` hint or app name, lines = title then body lines | `pure::files::lnx_023_notify_fields` | R |
| N.5 (LNX-025) | logo order (notification picture, icon name, desktop file `Icon=`), hicolor order, `O_NOFOLLOW \| O_NONBLOCK`, regular by `fstat`, PNG signature and 1 MiB, desktop files 64 KiB, links only by `openat2` + `RESOLVE_NO_MAGICLINKS` with the `/proc/self/fd` path below the allowed roots; no `openat2` follows no link | `sense::lnx_025_hicolor_png_and_desktop_file`, `lnx_025_bad_file_address_and_notification_picture` (pipe included), `lnx_025_flatpak_link_inside_and_link_to_etc` | X on Linux |
| C.1 (LNX-026), scan half | `/proc/<pid>/fd` scan of the same user's processes for `/dev/video<n>`, own process left out, `pipewire`/`wireplumber` with empty name and key, `since` kept from the first sighting | `sense::lnx_026_camera_holder_found_and_named` (a child holding a fake device in a temp folder) | X on Linux |
| C.1 (LNX-026), watch half | `inotify` on the device folder (`IN_CREATE`, `IN_DELETE`) and each `video<n>` (`IN_OPEN`, `IN_CLOSE_*`), one scan 250 ms after the last event, the list sent once at start and then only when it changed, no timer while idle, stopped by a pipe | `sense::lnx_026_watch_sends_on_open_and_close` (temp folder, a camera made after the start, a child opening and closing it) | X on Linux |
| C.2 (LNX-027), X11 way | `GetImage` of the whole screen by its RandR id, blue first, alpha 255, `rect` in device pixels, `scale` by `picture_scale`; `x11_only` true under Wayland (the chain's last way); an unknown screen answers `None` | `x11::tests::lnx_027_029_grab_screen_and_frame` (red window on Xvfb) | X on Linux |
| C.4 (LNX-029) | `grab_frame`: `GetImage`, box average down to `stream_size` (1920 x 1080 to 1280 x 720), XFixes pointer at `max(scale, 12/32)`, skipped if broken, empty or above 256 x 256 | the same test; `x11::grab::tests::{shrink_averages_and_keeps_size, pointer_drawn_clipped_and_refused}` | X / R |
| C.3 (LNX-028) | file rule with `lstat` (absolute, regular, no link, no control character, 4096), `tesseract <file> stdout`, 15 s, 1 MiB, lines trimmed | `sense::lnx_028_no_tesseract_and_bad_paths` (fake `tesseract` scripts: good, failing, hanging, too long, missing) | X on Linux |
| F.7 (LNX-032) | a `secret.key` file holding L1 (0600 in a 0700 folder) opens the old S1 and T1 vectors and a new seal; a wider folder is set back to 0700 | `holm-data` `linux_key::lnx_032_key_file_opens_old_and_new`; refusals (31 bytes, 0644, link, missing) were already in `refused_keys_stay_unchanged`, S2/A3 in `s2_a2_a3_account_values_open` | R/X on Linux |
| C.1 (LNX-026), wiring | `want(Privacy, true)` starts the watcher on its own thread and sends each list as `Camera`; `false` drops its stop pipe; `CameraMonitor` `Available` when `/dev` exists | `system::tests::lnx_026_privacy_topic_sends_camera_list` (only the first, empty list on CI) | X on Linux |
| B (LNX-002) | the state table of one bus connection, every cell; retry pauses 0, 2, 4, 8, 16, 32, 60 s, from the front after 10 minutes open | `pure::bus::tests::{lnx_002_state_table_every_cell, lnx_002_retry_pauses}` | R |
| N.1 / N.4 (LNX-023, LNX-024) | `Notifications` wanted starts a `zbus` worker: a private connection calls `BecomeMonitor` with the `Notify` rule (`NotificationTexts` `Available`, refused: `Limited`, lost: `Missing`, then the B pauses), each typed `(susssasa{sv}i)` body is one `Notification`; another signature or a refused app id is dropped; `app_icon` kept per app (newest 128); `LauncherEntry.Update` on a plain connection is `Badge`; unwanted clears icons, logos, badges. `AskNotificationAccess` answers true, `RefreshNotifications` nothing | `bus::tests::lnx_023_024_private_bus_monitor_and_badges` (own `dbus-daemon`, a Notify call, two bad ones, two badge signals, then the bus killed) | X on Linux |
| N.5 (LNX-025), job | `AppLogo` on a job: the kept logo, else `LogoPlaces::find` with the kept `app_icon`, decoded by the `decode_png` that `holm` hands in (`LinuxPlatform::png`); 128 logos kept, oldest dropped, a new icon field drops that app's logo | the file rules by the LNX-025 tests above; the cache itself by review | R |
| C.2 (LNX-027), Wayland | `grim -g` (area ÷ scale, 3 s), the portal (`interactive` false, 60 s, code 1 stops with refused, `file://` without host, read like a logo up to 32 MiB, deleted), `spectacle` (4 s), `gnome-screenshot` (4 s) into a new name in the private temp folder (0700, owned), the crop rule (keep / cut / next), PNG header limits before `decode_png`; then the X server with `x11_only` | `shot::tests::lnx_027_wayland_chain_by_helpers` (fake helpers), `shot::tests::lnx_027_portal_way_keep_refuse_and_links` (fake portal on an own `dbus-daemon`), `pure::capture::tests::lnx_027_cut_keeps_pixels_and_blacks_outside` | X on Linux |
| C.5 (LNX-030) | `/dev/video0` to `63` read-write non-blocking, the first with capture and streaming and YUYV (else MJPEG); size by `camera_size`; `S_PARM` 15/s; 4 `mmap` buffers; newest frame at most every 66 ms to the handed-in sink (YUYV by `yuyv_to_bgra` with `bytesperline`, MJPEG by the handed-in `decode_jpeg`); errors in use / blocked / failed / missing; an unplugged camera sends `CallDevice(op, Camera, Missing)` | `cam::tests::lnx_030_struct_sizes_match_the_ioctl_numbers`, `cam::tests::lnx_030_no_camera_blocked_and_not_a_camera`; no streaming test (no device on CI, M) | X / M |

The test had to go into `holm-data`: `crates.md` rule 2 forbids development edges, so `holm-platform-linux` cannot use
`holm-data` in its tests.

## Not done

- **Threads**: the D-Bus worker, the logo and shot jobs and the call camera run on plain threads (each marked `shortcut:`)
  until `WorkerId` names them and `Threads` offers the backend a job pool. `zbus::block_on` runs `zbus` on that thread;
  `zbus` may still start its helper thread for work left outside `block_on` (not checked).
- **One session connection per topic**: the state table is built and drives the `Notifications` worker; other topics
  of the session bus (music, portal file dialogs) belong to other groups and do not share this connection yet.
- **N.1 refusal** (`Limited`) is not tested: a session `dbus-daemon` allows monitoring to its own user.
- **C.4 wanted area**: still gap 3.
- **C.5 microphone and speakers** belong to group 3 (P); `open_call_devices` answers `Failed` for them here. The frames
  go to `LinuxPlatform::camera_sink` until the `queues` argument of `streams-and-calls.md` exists (findings 6).
- **Hand-ins not yet wired by `holm`**: `png`, `jpeg`, `camera_sink` are fields that `holm` sets; without them logos
  and the Wayland ways answer none and the X server is used, MJPEG cameras give no frames.
- **NotInstalled handling in the core**: the Tools package's (round 5).
- **MIT-SHM** is still not used (`shortcut:` in `x11/grab.rs`).

## Gaps for the planner

1. **C.3 `NotInstalled`** (round 4: done). `holm_platform::TextFailure::NotInstalled` added; both `read_text` answer it
   when `tesseract` cannot be started (`lnx_028_*` tests). The core's handling of the new variant is not checked here.
2. **Part split.** The task's "C. Per capability" does not exist in `platform-linux.md`; the split above is a reading.
3. **C.4 area for the design owner.** `platform-linux.md` C.4 speaks of a wanted area intersected with the screen
   ((-10, 20, 200, 100) on 1920 x 1080 reads (0, 20, 190, 100)), but `Plain::grab_frame(&self, screen: &ScreenId)` in
   `holm-platform` has no area, and `platform-windows.md` C.13 and `streams-and-calls.md` name none. Either the trait gets
   an `area: Option<Rect>` (then both backends and the capturer change) or the sentence leaves C.4. Until decided, Linux
   grabs the whole screen and `capture::clamp` stays tested but unused.
4. **Built in round 6:** N.1, N.4, B, N.5 job and cache, C.2 Wayland chain, C.5 (see *Done*).
5. **`zbus` 6 instead of O1's 5.19** (needs the planner's word): `cargo deny` refuses zbus 5 because its `zvariant`,
   `zvariant_derive` and `zbus_names` are unmaintained (RUSTSEC-2026-0370 to 0372, no safe upgrade). O1's row now
   reads 6.12.0. zbus 6 asks for `windows-sys` 0.101, so 0.61 (through `socket2`, `errno`,
   `rustls-platform-verifier`) becomes the second version: `deny.toml` skips `windows-sys@0.61.2` under the existing
   D1 row `windows-sys`, whose *Pulled in by* still names only `winit`.
6. **Hand-ins on `LinuxPlatform`**: `png` (`decode_png`), `jpeg` (`decode_jpeg`) and `camera_sink` are public fields
   that `holm` sets after `start`; the design names no hand-in API for the backend.
