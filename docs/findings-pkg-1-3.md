# Findings of package 1.3 (Linux backends)

Branch `feature/rust-pkg-1-3`. Built so far: the pure half of `platform-linux.md` (module `pure` of
`holm-platform-linux`), with the kind-R tests of its *Tests* table. It compiles and runs on Windows and Linux.

## Done (kind R)

| Step | Rule | Test |
| --- | --- | --- |
| S.2, S.3, *Windows and Linux* | capability table from the start checks | `caps::none_of_the_optional_parts`, `switches_offered`, `monitoring_refused_is_limited` |
| S.4 | `PATH` walker: absolute entries only, regular executable | `sys::path_walker_skips_relative_and_dot` |
| P.4 | volume math, `SetVolume(1.0)` above 100 %, unmute, own change within 1 % | `sound::volume_math_keeps_balance`, `full_volume_above_100_changes_nothing`, `own_change_within_one_percent` |
| P.6 | form factor table | `sound::form_factor_table` |
| P.7 | mixer rows: grouping, order, at most 6 | `sound::two_streams_one_row_and_order` |
| P.8 | recording key and name | `sound::recorder_names` |
| M.1, M.3 | player values; cover address, `%20`, 12 MiB `data:` | `media::*` |
| D.1 | battery, four cases on `/sys` fixture folders | `sys::four_battery_cases` |
| D.4, D.5 | online value; `nmcli` fields with `a\:b`, bars, interface name | `net::*` |
| D.6 | position check and rounding, 91 and NaN | `sys::location_rounding` |
| F.2, F.3 | mount field decoding, stick mounts, device rule, eject texts in the C locale | `files::mount_list_and_escapes`, `eject_texts_and_rules` |
| F.5, F.7 | `user-dirs.dirs`; user and computer name | `sys::user_dirs_and_names` |
| N.2, N.4, N.5 | app ids, badges (clamp, visible, 256 apps), icon names and files, hicolor order | `files::*` |
| C.2, C.3, C.4, C.5 | two-screen crop, PNG header limits, clamp, stream size, camera size, YUYV with padded rows | `capture::*` |

## Done (system half, kind X on Linux)

Module `system` (Linux only, `libc` under the Linux target section as `crates.md` allows):

| Step | Rule | Test |
| --- | --- | --- |
| F.1 (LNX-020) | `LinuxPlatform` with `Autostart`: folder opened `O_DIRECTORY \| O_NOFOLLOW` (made 0700), helper `holm.desktop.<12 hex>.tmp` new with 0600, write, `fsync`, `renameat`; link in place of file or folder refuses; off with no file is success; on-check reads with `O_NOFOLLOW` | `system::lnx_020_on_off_twice_and_percent_path`, `lnx_020_links_and_unwritable_folder_refuse`, `bad_program_path_writes_nothing` |
| 11.3 D1 | `Exec` line, file text, on check, file place (pure, both systems) | `autostart::d1_exec_lines`, `entry_text_and_on_check`, `file_place` |
| F.7 (LNX-032, backend part) | `user_name` (`getpwuid_r`), `computer_name` (`gethostname`), `seal`/`open` answer `NoSystemSeal`, `known_folder` | `system::lnx_032_names_and_no_system_seal` |
| A.4 | every not-built capability is `Missing("not built yet")` and its calls answer `Unsupported` | `system::missing_capability_answers_unsupported` |

## Not done

- Every part that talks to the system: the `LinuxPlatform` value with its traits, threads and the contract test against
  `ScriptedPlatform`; X11 (`x11rb`), D-Bus (`zbus`), `libpulse`, `inotify`, netlink, V4L2, the autostart file, file
  dialogs, clipboard and drag. The crates of `crates.md` (`x11rb`, `zbus`, `rustix`, `libc`, `libloading`, `serde`) are
  not added yet.
- All kind-X tests: they need Xvfb, a private bus and scripted services in the Linux CI job, which the gates workflow does
  not offer yet. Kind-M tests are per release.
- LNX-017 pipe and LNX-025 link tests: they need the `O_NOFOLLOW | O_NONBLOCK` reader (`rustix`), not built yet.
- LNX-032 vectors (S1, S2, T1, A3 of `formats-files.md` 12, 0600/0700, links, 31 bytes): sealing with `secret.key` lives in
  `holm-data`, and `holm-crypto` and `holm-data` are still empty (no AES-GCM), so they cannot be built in this package. The
  backend part (no system seal, names) is done.
- Autostart runs on the calling thread (`Ok(None)`), not on a job; a refusal carries no reason text yet because
  `AutostartDone` holds `Result<bool, ()>` (gap 5).
- The contract test against `ScriptedPlatform`: `every_call` in `holm-platform` is `cfg(test)` and crate-private, so another
  crate cannot call it (gap 6).

## Gaps for the planner

1. **F.4 open check.** It names the one check of `storage.md` S11 "in `holm-base`"; `holm-base` has no such function
   yet. Only the Linux extra rule (`ms-settings:` refused) is built here.
2. **F.11 proxy.** The parsing of `kioslaverc` and `gsettings` answers is "in the pure half", but the list rules are
   `dialler.md` step 2, whose result type (`ProxyAnswer`) is not in `holm-platform` yet. Not built.
3. **Capability reasons.** The table gives no reason text for several `Missing` values (`Clipboard`, `CapsLock`,
   `FrontWindow`, `Sticks`, `DiskEject`, `TextRecognition`, `FileChooser`, `Raise`, `Secrets`, `ProgramThatCopied`,
   `CaptureExclusion`). The texts used are placeholders; the core must not show them.
4. **D.1 mains without a mains entry.** "Without such an entry, no battery `Discharging`" is read as: on mains unless a
   computer battery says `Discharging`.
5. **Autostart reason.** F.1 says a refusal carries the reason for SET-008's text, but `PlatformEvent::AutostartDone` is
   `Result<bool, ()>`. The planner should name the reason type.
6. **Contract test.** Architecture 6.4 point 4 wants one test running the same calls against each backend and
   `ScriptedPlatform`; `holm-platform` should export `every_call` (for example behind a `contract` feature) so backends can
   use it.
