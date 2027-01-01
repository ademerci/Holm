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

The test had to go into `holm-data`: `crates.md` rule 2 forbids development edges, so `holm-platform-linux` cannot use
`holm-data` in its tests.

## Not done

- **N.1 monitor and N.4 badge signal** need a D-Bus client (`zbus`), not added to this crate yet (gap of
  `findings-pkg-1-3.md`). The pure parts (toast, badges, app id rule) are built; the wiring to `NotifyAccess`,
  `Notification`, `Badge` events and the LNX-023 private-bus test are not.
- **N.5 `Logo` event**: `LogoPlaces::find` gives PNG bytes; the PNG decoder is handed in by `holm` (`crates.md` rule 5),
  so the `AppLogo` job and its 128-entry cache are not wired.
- **C.1 wiring** (round 5: done). `want(Privacy, true)` starts `sense::watch_camera` on its own thread (a plain thread,
  marked `shortcut:`, until a `WorkerId` names it) and sends each list as `Camera`; `want(Privacy, false)` drops its
  stop pipe. `CameraMonitor` is `Available` when `/dev` exists. Test: `system::tests::lnx_026_privacy_topic_sends_camera_list`.
  No `v4l2loopback` test (M). The microphone half of `Privacy` (P.8) belongs to group 3.
- **C.2 Wayland chain** (`grim`, portal, `spectacle`, `gnome-screenshot`): their pictures are PNG, and `decode_png` is
  handed in by `holm` (`crates.md` rule 5); the portal also needs `zbus`. Under Wayland only the last way (X server,
  `x11_only`) runs. MIT-SHM is not used yet (plain `GetImage`, marked `shortcut:` in `x11/grab.rs`).
- **C.4 wanted area**: the trait's `grab_frame(screen)` carries no area, so the clamp of C.4 (pure `capture::clamp`) is
  not reachable; the whole screen is grabbed. Sent to the design owner as gap 3 (not changed here: `holm-platform` is
  shared by both backends and the capturer).
- **C.5 V4L2 camera**: needs `rustix` (`ioctl`, `mm`) as a direct dependency and a device for any test beyond "none";
  not built. Pure rules (camera size, YUYV) are built.
- **NotInstalled handling in the core**: checked (round 5): no crate outside the two backends reads `TextFailed` yet, so
  `tools-outside.md`'s sentence for `NotInstalled` is the Tools package's to build, not this one's.

## Gaps for the planner

1. **C.3 `NotInstalled`** (round 4: done). `holm_platform::TextFailure::NotInstalled` added; both `read_text` answer it
   when `tesseract` cannot be started (`lnx_028_*` tests). The core's handling of the new variant is not checked here.
2. **Part split.** The task's "C. Per capability" does not exist in `platform-linux.md`; the split above is a reading.
3. **C.4 area for the design owner.** `platform-linux.md` C.4 speaks of a wanted area intersected with the screen
   ((-10, 20, 200, 100) on 1920 x 1080 reads (0, 20, 190, 100)), but `Plain::grab_frame(&self, screen: &ScreenId)` in
   `holm-platform` has no area, and `platform-windows.md` C.13 and `streams-and-calls.md` name none. Either the trait gets
   an `area: Option<Rect>` (then both backends and the capturer change) or the sentence leaves C.4. Until decided, Linux
   grabs the whole screen and `capture::clamp` stays tested but unused.
4. **Still to build (builder work, not fixes):** N.1 monitor, N.4 badges and the B state table need `zbus` (allowed by
   `crates.md` O1) and a private-bus test; N.5 `AppLogo` and C.2's Wayland ways need `decode_png` handed in by `holm`
   (rule 5), for which no hand-in exists yet on `LinuxPlatform`; C.5 needs `rustix` (`ioctl`, `mm`).
