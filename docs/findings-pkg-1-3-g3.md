# Findings of package 1.3c, group 3 of 4 (Linux backend)

Branch `feature/rust-pkg-1-3-g3`, cut from `feature/rust-pkg-1-3` (pure half done, `docs/findings-pkg-1-3.md`).

## Which part is group 3

As in `findings-pkg-1-3-g2.md`: `platform-linux.md` has no section "C. Per capability", so the list is the 32 rows of the
table in *Windows and Linux*. Group 3 is rows 17 to 24: `Sticks`, `DiskEject`, `CameraMonitor`/`Camera`, `ScreenPicture`,
`TextRecognition`, `ScreenShare`, `CaptureExclusion`, `FileChooser`.

## Done (kind X on the Linux runner, module `drives`)

| Step | What | Test |
| --- | --- | --- |
| S.4 | helper runner: `PATH` walker, argument list, no shell, own process group, standard input closed, at the deadline (or past the output limit) `SIGKILL` to the whole group and waited for | through the tests below; the hanging tool's grandchild is checked gone |
| F.3 (LNX-022) | `Drives::eject`: path rule, `gio mount -e --`, else device rule on the mount source and `udisksctl unmount -b` / `power-off -b`, all with `LC_ALL=C`; reason texts of F.3 | `drives::lnx_022_gio_ejects`, `lnx_022_busy_in_german_and_power_off`, `lnx_022_hanging_tool_and_bad_sources` |
| C.3 (LNX-028) | `Capture::read_text`: file rule with `lstat`, `tesseract <file> stdout`, 15 s, 1 MiB, lines trimmed | `drives::lnx_028_tesseract_lines_and_refusals` |
| S.3 | `DiskEject` (`gio` or `udisksctl` found), `TextRecognition` (`tesseract` found), `CaptureExclusion` (never) | `drives::group_3_capabilities_from_path` |

On Windows the module is not compiled; the pure rules it uses keep their kind-R tests there.

## Not done

- `Sticks` (F.2): the `inotify` watcher that moves down as folders appear, the 250 ms / 5 s mount lookup and the
  `DriveArrived`/`DriveGone` events need the system events thread and the `Topics` wiring, not built. Capability stays
  `Missing("not built yet")`.
- `CameraMonitor` (C.1) and `Camera` (C.5, V4L2 through `rustix`): not built (`rustix` not added; `v4l2loopback` is not on
  the CI runner).
- `ScreenPicture` (C.2) and `ScreenShare` (C.4): need `x11rb` `GetImage` and, under Wayland, the portal over `zbus`; the
  Linux CI job has no Xvfb yet. Not built.
- `FileChooser`: the portal needs `zbus` and a private bus. Not built.

## Gaps for the planner

1. **Split.** Same reading as group 2; please confirm.
2. **Thread.** `Eject` and `ReadText` run on the calling thread (`Ok(None)`), up to 40 s for eject; the platform has no job
   runner yet (same as groups 0 and 2).
3. **`Ejected` reason type.** `PlatformEvent::Ejected` holds `Result<(), &'static str>`, but F.3 wants the tool's first
   non-empty error line as the reason. The fixed texts are passed; a tool's own line becomes "It didn't let go" (after
   "Power off failed." too). `holm-platform` should carry a `String`.
4. **`TextFailure::NotInstalled`.** C.3 answers `TextFailed(NotInstalled)` when `tesseract` can no longer be started, but
   `TextFailure` has only `NoLanguage` and `Unreadable`; `Unreadable` is sent.
5. **Capability reasons.** `DiskEject`, `TextRecognition` and `CaptureExclusion` use the placeholder texts of the pure
   table (gap 3 of `findings-pkg-1-3.md`).
