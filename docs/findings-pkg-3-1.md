# Findings of package 3.1 (overlay window)

Built from `overlay-window.md` and `platform-windows.md` C.2:

- **Part 1 `Placement`** (`crates/holm-view/src/placement.rs`): screen choice and stored key (conflict 4), usable width,
  scale fit, window box, place along the edge, fraction of a position, hit rectangle, screen menu labels. Tests in
  `placement_tests.rs`: the *Tests* rows OVL-003 (click 120 px left at scaling 1, 1.5, 2 and notch scale 1, 1.5), OVL-004
  (400 px display, `NotchPosition` NaN, -1, 2), OVL-005 (unplug and replug, same names), OVL-006 (fraction of the right
  end stored and placed again), *Notch still at a screen edge*, menu labels, clamped settings scales.
- **`Rect`, `Screen`, `ScreenId` moved to `holm-base`** (`screen.rs`) as `crates.md` asks, so `holm-view` can use them;
  `holm-platform` re-exports them, no path changed. `Rect` got `union`, `intersect`, `contains`, `is_empty`.
- **Windows backend C.2** (`crates/holm-platform-windows/src/win/overlay.rs`): `attach(WindowId, WindowKind, handle,
  owner)`, the styles per kind, `Show` kept until the first present, `Hide`, `ReassertKinds` and the `TaskbarCreated`
  message, `Place` (moves at once when the size stays, a new size comes with the next present), `SetHitRect` with
  `SetWindowRgn` and `HitAreaSet`, `TakeKeyboard` / `GiveKeyboard` / `WM_KILLFOCUS`, `WM_MOUSEACTIVATE`, `Raise`,
  `Destroy`, `WindowLost` on an unasked `WM_NCDESTROY`, `WindowBounds` and `WindowState` of the other windows, and the
  presenter `present(buffer, offset, changed)` with one `UpdateLayeredWindowIndirect` from a DIB section of the box.
  Capabilities `Overlay`, `ClickThrough`, `Raise` are now `Available` on Windows.
- **The presenter's pixel half** (`crates/holm-platform-windows/src/pure/present.rs`, tested on both systems): changed
  rectangles copied, the last buffer cleared where the new one is not, the whole buffer taken after a box or buffer
  change, alpha 0 raised to 1 inside the hit rectangle and taken back where the rectangle left (conflict 2). Test row
  *Picture after a box or buffer change* for Windows; the Linux presenter (package 1.3) already has it
  (`presenter_with_mit_shm`, `presenter_without_mit_shm`).
- **Real Windows test** `c2_overlay_window_present_and_region` (`win/tests.rs`): styles, kept `Show`, region set and a
  refused empty one keeping the old region, present and rim pixels, a wrong buffer failing, move and resize rules,
  `Destroy` without `WindowLost`, `WindowLost` from outside, `WindowBounds` of the Holm window.

## Self-test pictures

Drawn headless with vello_cpu 0.5.0 by `crates/holm-ui/tests/placement_pictures.rs` (set `HOLM_UI_PICTURES` to a folder):
the whole window box of `Placement`, the notch outline of `motion.md` M1 at `notch_x` and the fitted scale, the hit
rectangle faint red (only in the picture; the real rim is alpha 1). In `findings-pkg-3-1/`:
`place-closed-1080p.png` (box 560 x 37, centred), `place-closed-edge-4k-x2.png` (scaling 2 at fraction 1: the box at the
right edge), `place-open-edge-1080p.png` (card 520 x 190 at the right edge: the hit rectangle is cut to the box),
`place-open-400px.png` (the card fitted into a 400 px display).

## Gaps for the planner

1. **Part 2 `Shell` is not built.** The state of the document (window life, frame box, drag, keyboard, click watch,
   shortcut, capture, the six state tables and their per-cell tests) lives in the core area `Overlay` of `holm-core`.
   Package 3.1 owns `holm` and the platform crates; `holm-core`'s area `Overlay` is also where package 3.2 left `Motion`
   for package 3.5 (`findings-pkg-3-2.md` gap 1). Every *Tests* row marked "core" waits for that package. Part 3
   (`HotKeyCombo` reader and recorder, OVL-038, OVL-039) is not built either.
2. **The program `holm` is still empty** ("until wave 4"). Not built: making the windows with `winit` and handing the
   handle to `attach` (Windows) or `adopt_window` (Linux), sending `WindowCreated`, the present loop (three `Failed` in
   a row give `PresentFailed`; `NotYet` retried at the resize event and every 10 ms up to 50 times), the order rule
   (window effects before the batch's view updates) and `pointer_x()` for `desktop_x`. The row *OVL-003 area before the
   move* (program with the scripted platform) waits for it. `winit` is not in `Cargo.lock` yet; adding it brings the
   `x11rb`, `rustix`, `windows-sys` duplicates that `crates.md` lists.
3. **`SetWindowSubclass` needs the common controls 6 manifest.** Linked by name it fails to load without one
   (`STATUS_ENTRYPOINT_NOT_FOUND` in the test program). The backend swaps `GWLP_WNDPROC` and calls the old procedure
   instead; same messages, same effect. `platform-windows.md` C.2 names `SetWindowSubclass`: either the text changes, or
   the program and the test binaries get a manifest.
4. **The window region also clips the picture on Windows.** `SetWindowRgn` cuts drawing as well as hits. The buffer
   (`frame * scale`, with `frame = w + 2 * (10 + |lean|)`) is wider than the hit rectangle (`(w + 20) * 1.12 * scale`)
   whenever the lean is over about `0.06 * w + 1.2` px: during a jelly drag of the closed notch (w 150, lean up to 18)
   up to 8 px of each side would be cut on Windows only. Planner: widen the hit rectangle by the lean, or set the
   region to the buffer's union with the hit rectangle and keep alpha 1 only inside the hit rectangle.
5. **Capture exclusion (C.13, `ExcludeFromCapture`)** is still not built on Windows (`CaptureExclusion` stays
   `Missing("not built yet")`); the window table it needs is there now (`wins`). Step 12 says Windows counts as
   "not reported yet" before the first share; the capability name and its value before the test are for the planner.
6. **`SetCorners`, `SetBackdrop`** (`hub.md`, `look.md`) are not built on Windows; they answer `Unsupported`.
7. **Tests that need a real desktop** and were not run: raised within 1.5 s under another topmost window, a desktop
   shell restart by hand, a click 120 px left asked of the system, whether alpha 1 shows on a light design (conflict 2).
8. **Doc question.** Part 1 step 7 cuts the hit rectangle to the box; `SetWindowRgn` and the X input shape need it in
   box coordinates, which is what `Placement.hit` holds. A drag needs step 5's clamp on its own (`clamp_cx`), since
   step 7 of part 2 computes `cx` before running part 1.
