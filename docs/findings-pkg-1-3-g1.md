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

## Not built (gaps)

1. W.5 front window, W.7 screens, W.8 presenter (MIT-SHM), W.9 reduced motion; K.2 re-grab on `MappingNotify`/group
   change (`HotKeyLost`); K.4 Caps Lock; K.6 to K.8 clipboard; K.9, K.10 XDND; K.11 file dialogs (needs `zbus`).
2. `Show` maps at once (W.8 maps inside the first present; comes with the presenter).
3. Press tests (hot key, Escape, click, repeat) need XTEST or `xdotool`; `x11rb`'s `xtest` feature is not in O1 and
   `xdotool` is not installed by `gates.yml`. Planner: allow one of them.
4. Type gaps in `holm-platform`: `Create` has no raw window handle (handled by `adopt_window`); `HitAreaSet`,
   `KeyboardGranted` carry no `bool`, so a refusal sends only a `Log` and the 500 ms "no focus" answer is not sent;
   `PointerPressed` has no button, place or `in_holm`; no `ScreensChanged`/screen type exists.
5. `Topics::want` still answers `Unsupported` (A.4 says always accepted); left to the group that builds the topics.
