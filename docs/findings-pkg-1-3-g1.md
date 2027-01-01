# Findings of package 1.3a (Linux backend, group 1 of 4)

Branch `feature/rust-pkg-1-3-g1`, built on `feature/rust-pkg-1-3` (see `findings-pkg-1-3.md`). `platform-linux.md` has no
sections named A, B, C. Read as: A = *S. Start*, B = *T. Threads*, C = the capability sections W, K, P, M, D, F, N, C in
order; part 1 of 4 = **W** and **K**.

## Built (module `x11`, Linux only; kind-X tests run under `xvfb-run` in `gates.yml`)

| Step | What | Test |
| --- | --- | --- |
| S.1 | `check_display(display)`: X connection opened and closed, `libX11.so.6` loaded | `x11::lnx_001_check_display` |
| S.2 | one `QueryExtension` per extension, XInput 2 and XKB versions, compositor owner, `_NET_ACTIVE_WINDOW` support; feeds `caps::capabilities` | `capabilities_follow_the_server` |
| T | system events thread via `Threads::spawn(SystemEvents)`, `poll` on X fd and a wake-up socket pair, request queue in the backend value, restart takes grabs again, no timer | all X tests |
| W.1 | `adopt_window`/`forget_window`, `Create` answered when the handle arrives, dock type, `WM_HINTS` input false, user time 0, Picker state, event selection, round trip, `WindowLost`, `WindowBounds` | `lnx_003_kinds_set_before_map`, `lnx_003_unknown_window_answers_error` |
| W.2 | four `_NET_WM_STATE` add messages on `Show` and `ReassertKinds` | (needs a window manager: M) |
| W.3 | input shape, empty rect refused, old shape kept | `lnx_004_input_shape_read_back` |
| W.4 | take and give the keyboard, `KeyboardGranted`, `KeyboardGone` rules, `pointer_x` | `lnx_005_focus_back_to_earlier_window` |
| K.1, K.2 (part) | combo to modifiers and keysym, keycode in the active XKB group then group 1, 4 lock-state grabs each checked, all released on refusal, auto-repeat dropped | `pure::keys::*`, `lnx_008_registered_then_taken_by_another_client` |
| K.3 | Escape grab; media keys each on its own, `MediaKeysHeld(n)`, `MediaKey(key, repeat)` | `lnx_033_media_keys_one_held_elsewhere` |
| K.5 | XInput 2 raw presses on root, buttons 1 and 3 only | `lnx_010_click_watch_on_and_off` (selection only) |

## Built in round 4

| Step | What | Test |
| --- | --- | --- |
| W.1 | `WindowState` of a `Normal` window from `_NET_WM_STATE` (`_HIDDEN`, both `_MAXIMIZED_`) | (needs a window manager: M) |
| W.3 | refusal answers `HitAreaSet(id, false)`; success `true` | `lnx_004_input_shape_read_back` |
| W.4 | no `FocusIn` within 500 ms answers `KeyboardGranted(id, false)`; the poll sleeps only while one waits | `lnx_005_no_focus_within_500_ms_answers_false` |
| W.5 | `Want(Front)`: root `PropertyNotify`, watch moved to the active window, `_NET_WM_STATE`/geometry/notch move recompute, Holm window keeps the last value, desktop/dock/none is "nothing", `/proc/<pid>/comm` 64 bytes, sent only on change | `lnx_007_front_window_and_screens`, `pure::screen::tests::lnx_007_front_rules` |
| W.7 | RandR 1.5 monitors (name = id), primary, `Xft.dpi` scale, `refresh_mhz` from the mode, `_NET_WORKAREA` of the current desktop cut to the monitor; fallback one `default` screen; `ScreensChanged` at the first `Want(Front, true)`, on RandR screen/CRTC change and `RESOURCE_MANAGER`/`_NET_WORKAREA` changes | `lnx_007_front_window_and_screens`, `pure::screen::tests` |
| K.2 | re-grab on `MappingNotify` (also XKB `MapNotify` key symbols and `NewKeyboardNotify`: an XKB client gets no core `MappingNotify` for a new keymap) and on a group change (XKB `StateNotify` group part only); `HotKeyLost` when the new place is taken; Escape and media keys taken again (`MediaKeysHeld` again) | `lnx_008_presses_repeat_layout_change_and_lost` (`setxkbmap dvorak`) |
| K.1, K.3 presses | hot key (also with Caps Lock on), Escape | same test (`xdotool`) |
| K.4 | `Want(CapsLock)`: indicator `Caps Lock` read at switch-on without sending; only its bit changes send | `lnx_009_one_notice_none_for_num_lock` |
| K.5 | `PointerPressed { button, x, y, in_holm }`: `QueryPointer` from the root down, or inside the notch's hit rectangle; middle and wheel dropped; nothing when off | `lnx_010_left_and_right_count_middle_and_wheel_do_not` |
| K.6 | `Want(Clipboard)`: XFixes set-owner on `CLIPBOARD`, `seq` in the backend value (goes on after a thread restart), `owner` none | `lnx_011_one_notice_per_owner_change_and_off` |
| types | `holm-platform`: `HitAreaSet(WindowId, bool)`, `KeyboardGranted(WindowId, bool)`, `PointerPressed { button, x, y, in_holm }`, `Button`, `Screen`, `ScreensChanged(Vec<Screen>)` | compile |

`gates.yml` installs `xdotool` and `x11-xkb-utils` (`setxkbmap`) on Linux, as the *Tests* table of `platform-linux.md`
names them. Key tests share one lock (one Xvfb keyboard).

## Built in round 5

| Step | What | Test |
| --- | --- | --- |
| K.7 | `ReadClipboardFormats` (`TARGETS` names, `can_include` none; no owner: empty list; refused or silent: `Unreadable`), `ReadClipboard` (hint: `Nothing` for `TextOrPicture`, read for `PasteText`; `Picture` never on Linux; `UTF8_STRING`, `text/plain;charset=utf-8`, `STRING` as Latin-1, then `image/png` checked on its header and decoded by `decode_png`); `INCR` in; 2 s a step, 10 s all: `Busy`; text 1 MiB, picture 32 MiB | `clipboard_foreign_text_latin1_silent_owner_and_no_owner`, `clipboard_write_private_mark_read_by_second_client`, `clipboard_picture_file_and_limits` |
| K.8 | `WriteClipboard` (text or PNG file; server time from a `PropertyNotify` on the hidden window; `GetSelectionOwner` check, 3 tries 30 ms apart; `Ok(seq)`), answers `TARGETS`, `TIMESTAMP`, `MULTIPLE`, text or `image/png`, `x-kde-passwordManagerHint` = `secret` with `Private`; `INCR` out in 64 KiB pieces; `SelectionClear` drops the content and raises `seq`; the own write's XFixes notice carries its `seq` without raising it; `ClearClipboard` only while `seq` is unchanged | `clipboard_incr_both_ways`, `clipboard_clear_only_if_unchanged`, `clipboard_own_write_notice_carries_its_seq` |
| W.8 | `LinuxPlatform::present(window, buffer, area, changed)` -> `Presented { Done, NotYet, Failed }` on the main thread: one `memfd` segment per window (`rustix` `memfd_create`/`mmap`, MIT-SHM 1.2 `ShmAttachFd`), new segment on a new size, whole box after a new size or buffer rectangle (the last buffer's area cleared), else only the changed rectangles; without MIT-SHM `PutImage` cut to the largest request; waits for the round trip sent after the last put; `NotYet` while the last `ConfigureNotify` differs from the last `Place`; a notch `Show` is kept and the window mapped inside the first `Done`; `Destroy` frees the segment | `presenter_with_mit_shm`, `presenter_without_mit_shm` |
| start | `LinuxPlatform::set_decode_png(f)`: the `decode_png` of `start` (`crates.md` rule 5) | picture test |

Dependency: `rustix` 1.1.7 on `holm-platform-linux` (linux) with the O1 features (`fs, event, net, process, mm, time`), as
`crates.md` lists it; it was already in `Cargo.lock` through `winit`.

## Built in round 6

| Step | What | Test |
| --- | --- | --- |
| W.9 | at the first `Want(Front, true)` a watch thread (`portal::reduced_motion`): `Settings.ReadOne` of `org.freedesktop.appearance`/`reduced-motion` and `org.gnome.desktop.interface`/`enable-animations` (through the portal), subscribed to `SettingChanged` before reading; `ReducedMotion(true)` when reduced at start, then each change of the answer; without the portal or both keys nothing is sent | `portal::tests::w9_reduced_motion_from_the_portal_and_its_change`, `w9_no_portal_sends_nothing`, `motion_rule` (private `dbus-daemon`, fake portal) |
| K.9 | `XdndAware` 5 and `XdndProxy` to itself on the hidden window; `XdndProxy` (and `XdndAware`) on the notch at adopt; first position reads `XdndSelection` as `text/uri-list` (`file://` without host, decoded, absolute, no NUL) and sends `DragEntered` once; each position `DragOver` (root point through `TranslateCoordinates`) and `XdndStatus` accept + copy; leave `DragLeft`; drop `DropOffered` then `XdndFinished` | `x11::tests::k9_drop_in_through_the_proxy` |
| K.10 | `StartDrag(paths)`: owns `XdndSelection` (`TARGETS`, `text/uri-list`), `QueryPointer` every 16 ms, deepest `XdndAware` window (or its proxy), enter/position (copy)/leave; button up with an accepting target: `XdndDrop`, `XdndFinished` awaited 5 s; Escape grabbed for the drag only (unless already held), a press cancels: leave, `DropDone { false, false }`, no `EscapePressed` | `x11::tests::k10_drag_out_dropped_and_cancelled_by_escape` |
| K.11 | `Shell::pick_files`, `pick_program`, `pick_design_file`, `pick_code_file`: `FileChooser.OpenFile` with `handle_token`, `multiple`, `filters`, `current_folder` (program), `parent_window` `x11:<hex>` of the notch; `Response` on the request path; only `file://` without host; cancel, error or no portal: no path. `FileChooser` capability `Available` with a session bus (S.3 cheap check) | `portal::tests::k11_file_dialog_answer_cancel_and_no_portal` |
| types | `holm-platform`: `DropOffered { paths, point, from_holm }` (it was missing; `point` as `platform-windows.md` names it) | compile |
| pure | `files::uri_paths`, `files::path_uri` | `pure::files::tests::uri_list_both_ways` |

## Not built (gaps)

1. LNX-006 is "not built" by design (R9, `platform-linux.md` *Features* row LNX-006: "designed only if a measurement asks
   for it"); nothing to do unless a measurement asks. Planner: confirm.
2. W.9: a lost session bus ends the reduced-motion watch (no retry by part E of B.4); it starts again next run. The
   GNOME key is read through the portal's `Settings` (no `gsettings` helper). Only a change of the answer is sent, so
   `ReducedMotion(false)` is sent when a setting turns reduced motion off again.
3. K.11: the trait effects carry no title or filter name, so the English titles and filter names of the doc are used;
   the program's `holm_view::t` text needs the effect to carry them (planner: add `title`, `filter_name` or keep English).
   The `OpenFile` call has no 5 s limit (B.5); the answer waits for the user. Each dialog runs on its own thread.
4. K.10: Holm's own windows are never a drop target of a drag out (`tools.md` I4: the notch ignores its own drag), so
   `from_holm` of a drop in is true only if another Holm window owns `XdndSelection`. The `text/uri-list` of a drag out
   over 64 KiB (about 500 paths) is refused (no `INCR` out for it). Paths that are not UTF-8 are left out. `DropDone`
   carries `taken` = `accepted` (Linux: all paths or none). The drag blocks the system events thread's queue (events
   still run) until the button is up.
5. `Presented` is a type of `holm-platform-linux`, not of `holm-platform`: `overlay-window.md` puts `present` on the
   window handle, which `holm-platform` does not have yet. Planner: move it when the Windows presenter comes.
6. W.8: an X error of a `ShmPutImage`/`PutImage` is not seen by the present that sent it (it is not checked, to keep the
   frame free of round trips); only a failed send or allocation answers `Failed`. `Expose` needs the program (`winit`).
7. `INCR` both ways is tested with Holm reading its own content (its writer and reader); a foreign `INCR` writer is not
   scripted. The foreign-owner tests use a second client in the test.
8. `ScreensChanged` after `Resumed`: `Resumed` comes from the logind half (another group); it must call the screens
   again. Auto-repeat of a real held key is not pressed in a test (`xdotool` sends no repeats); `pure::keys::is_repeat` pins the rule.
9. LNX-007 "other screen" and "0 wake-ups over 10 minutes" need two screens and `perf`/`strace`: only the pure rule
   and the poll without timeout are tested. Under XWayland a scaled screen is not tested (as the doc says).
10. Effects `SetHitRect` and `TakeKeyboard` carry no `OpId` in `holm-platform`, so `HitAreaSet`/`KeyboardGranted` carry
   the `WindowId`; `overlay-window.md` writes `(OpId, ok)`. Planner: keep `WindowId` or add `OpId` to both effects.
11. `Topics::want` accepts every other topic with `Ok(None)` (A.4) until the groups that own them build them. The other
   `Shell` effects (open, show in folder, sounds, Handy) are group 3's and answer `Unsupported` until built.
12. W.2 and the `WindowState` of W.1 need a window manager (group M tests); not run under plain Xvfb.
