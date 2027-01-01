# Findings of package 1.2 (Windows backends)

Gaps found while building `holm-platform-windows` from `platform-windows.md`, for the planner. Nothing here was guessed into
code; where a rule was missing the code takes the narrower reading and says so.

1. **S11 has no home yet.** `storage.md` S11 says the danger check of files and links is one function in `holm-base`, but
   `holm-base` has none yet (package 0.5 owns `storage.md`). The backend needs it before every `Open` (C.23), so
   `pure/shell.rs` carries rules 1, 2, 4 and 5 and the link rules, marked `shortcut:`. When 0.5 adds the function to
   `holm-base`, the backend calls it and the copy goes.
2. **`seal` answers `SealError`, not `SealFailed`.** C.19 says `seal` returns `Result<_, SealFailed>` and `open` returns
   `Result<_, NotMine>`; the trait of package 1.1 has one `SealError { NoSystemSeal, NotMine }` for both. The backend
   answers a failed seal as `NotMine`. A `SealFailed` variant (or a separate type) is for the owner of `holm-platform`.
3. **T40 needs blobs sealed by 2.10.1.** The test asks that a blob sealed by 2.10.1 opens to equal bytes for each of the
   three purposes. No such fixture exists in `docs/`, and making one needs the old program. The round trip, the changed
   byte, another purpose, a one-byte secret and `open_foreign` are tested; the 2.10.1 half waits for a recorded fixture
   (made from test data, never a user's).
4. **`HitAreaSet`, `KeyboardGranted` carry no `OpId` or `ok`.** The *Events out* table names `HitAreaSet(op, false)` and
   `KeyboardGranted(op, ok)`; `PlatformEvent` of 1.1 has `HitAreaSet(WindowId)` and `KeyboardGranted(WindowId)`. Left for
   the overlay package (3.1), which builds those calls.
5. **`AutostartDone` error.** `AutostartDone(OpId, Result<bool>)` has no error type in the doc; the trait uses `Result<bool, ()>`.
   A `Run` key that cannot be written answers `Err(())` (C.11 and SET-008 say only what the user sees).
6. **Capabilities of parts not built.** `capabilities()` must name every capability; a name not checked counts as
   `Available`. For trait groups this package has not built yet (list below) that would show switches whose calls answer
   `Unsupported`. They are reported `Missing("not built yet")` until built, so A.4's rule "a missing capability answers
   `Unsupported`" holds. Each later builder moves its names to `BUILT` in `win/mod.rs`.

7. **No `session_done()` call.** C.9 says the `WM_ENDSESSION` handler sends `SessionEnding` and keeps running queued
   effects until the program calls `session_done()`, at most 4 s. `Platform` of 1.1 has no such method, so the handler
   sends `SessionEnding` and returns at once. Needs the method in `holm-platform` (owner: 1.1).
8. **`ClipboardFormats` carries `can_include` as a bool.** C.12 says "the raw bytes of `CanIncludeInClipboardHistory`";
   the event of 1.1 has `bool`. The backend sends false when the format is there and is 0, short or unreadable, true
   else (`pure/clip.rs`).
9. **Clipboard pictures.** `ReadClipboard(Picture)` and the picture half of `TextOrPicture` need WinRT `BitmapDecoder`
   (C.12); not built: they answer `Nothing`, and `WriteClipboard(PictureFile)` answers `Busy`. Marked `shortcut:`.

## Done

- Pure half, tested on both systems: capabilities table (WIN-001), power values and broadcasts (WIN-021, T21), Bluetooth
  addresses, name endings, icon words, class of device, merge and one reading at a time (WIN-022, T22), online flags
  (WIN-030, T30), shortcut keys, volume step and the keyboard hook's decision (WIN-013 to WIN-015, T16), front window and
  fullscreen rule, cover walk, names by process id and creation time (WIN-005, WIN-011, T11), screens (WIN-010, T10), mixer
  rows (WIN-019), privacy records, names and merge (WIN-033 to WIN-035, T33 pure part), badge values, arrival time and the
  fingerprint watch (WIN-038, T38 pure part), logo cache (WIN-039, T39), S11 open checks, show-in-folder and app ids
  (WIN-047, T47 pure part), user name cut and position rounding (WIN-040, WIN-043), proxy bypass table (T50 pure part),
  autostart value rules (WIN-024).
- Windows half, tested on Windows: `start` with one `Capability` event per name (T1), `ReadPower` and `Want(Power)`
  (current value), `Autostart`/`AutostartRead` (T24), `Open`, `ShowInFolder`, `OpenTarget`, `OpenSettings`, `OpenStorage`
  behind the checks (T47), `Play`, `StopSound`, `set_chime` (T44), `FreeSpace`, `ReadSystemDisk`, `CheckPaths`, `seal`,
  `open_sealed`, `open_foreign`, `user_name`, `computer_name` (T40 part), `known_folder` (WIN-048 part), `pointer_x`,
  `HighResTimer` and `TrimMemory` as accepted no-ops (rule R9).
- Second builder: the job pool of at most 4 threads, 10 s idle end, `cancel` of queued and running jobs (`pool.rs`,
  tested on both systems). The system events thread with window *H* (B.1, `win/sys.rs`): suspend, resume, unlock, clock
  change and session end for the whole run (C.9, without `session_done`, finding 7), instant power notices while `Power`
  is wanted, the hot key (C.5, T5), the clipboard listener with owner and text reads, writes, marks, formats and clear
  (C.12, T12, pictures: finding 9), USB drive arrival, removal and the list at start (C.16), `restart(SystemEvents)`
  registering again from what was asked. Capabilities `HotKey`, `Clipboard`, `ProgramThatCopied`, `Sleep`, `Sticks`
  moved to `BUILT`.

## Not done (next builders of 1.2)

On the system events thread: registry and folder watches (C.17, C.18, C.26), network events and `Adapters` (C.15),
`Eject` (C.16), the `MsgWaitForMultipleObjectsEx` wait handles (it runs a plain message loop for now). The input hook thread (B.3, C.4). Overlay `attach`, styles, presenter and hit region (C.2), screens and
front window calls (C.3). Core Audio volume, outputs, mixer, microphone mute (C.6), loopback (C.7), media sessions (C.8),
Bluetooth calls (C.10), screen grabs and capture exclusion (C.13), OCR (C.14), notifications listener and badge copy (C.18),
Handy (C.20), location (C.21), call devices (C.22), `Activate` (C.23), the database reader (C.24), drag and drop (C.27),
proxy calls, locale and clock (C.28), processes (C.29), file dialogs (C.30), one running copy (C.1), clipboard pictures
(finding 9). No job looks at its `Cancel` flag yet: none of the built jobs has steps.
