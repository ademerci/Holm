# Findings of package 0.3 (messages, effects, scheduler)

Gaps in `docs/design/events-and-effects.md` and its neighbours found while building `holm-base` (`msg`) and
`holm-core` (top types, operations, scheduler, dispatch). Nothing below was guessed into code.

1. `Log::Error(area, code, cause)`: `code` is an `ErrorCode` of `storage.md` S9, built by package 0.5. Until then
   `Log::Error` carries `area` and `cause` only; the code field is added with 0.5.
2. `Capability(name, …)`: `name` is an enum of `holm-platform` (package 1.1). The variant is left out until that enum exists.
3. `Started { … }`: its fields belong to `first-start.md`, `storage.md`, `look.md`, `update.md`, `friends.md`. The variant
   has no fields yet; each owning package adds its field.
4. `Net(NetSettings)`: `NetSettings` is a type of the dialler (package 0.6). Not in `SystemEffect` yet.
5. `Platform::HighResTimer(bool)`: the `Platform` effects belong to the platform traits (package 1.1); not added.
6. `Event::Ui(Intent)` and `ViewUpdate`: `Intent` lives in `holm-view` (package 0.7). `Event` has no `Ui` variant yet;
   `take_views` comes with it.
7. `Core::new` takes `Locale`, `System` and `notch_keyboard` (*State*); the first comes with `holm-platform` (1.1), the
   last with `holm-view` (0.7). `Core::new()` takes no argument until then.
8. The test "A late event that owns a temporary file" needs an area event with a `discard` effect. No area has one yet;
   the dispatch calls `discard()` for every dropped event, and the test is to be written by the first area that owns one.
9. The doc does not say which `Due` tolerance the `System(Restart(worker))` pause uses. The rule of C.9 for "a once-only
   background step" (a tenth of the delay) is used; the planner may confirm.
10. Part F, step 2 adds `Log::Diag("core", "late-answers", n)` "before `Flush`". With `LockLost` there is no `Flush`; the
    line is still added, just before `Exit`. The planner may confirm.
11. Tests of the program and the workers (parts B and E: a fresh `Seed` per event of a batch, an effect for a dead worker,
    session pair panics, `Unsupported`, `StopListening` in `accept`, backend thread panic, disk worker death after
    `Ending`, socket shutdown, wake-up measurement, fine waits) need the program `holm`, the backends and `holm-net`.
    They belong to the packages that build those, not to 0.3.
