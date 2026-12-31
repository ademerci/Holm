# Findings of package 1.1 (platform traits and `No*` fallbacks)

Gaps in `platform-windows.md`, `platform-linux.md` and architecture 6 found while building `holm-platform`.
What is marked *proposal* below is in the code so that the crate builds; the planner may confirm or change it.

1. **Trait shape.** Architecture 6.1 sketches `Platform` with accessors (`fn media(&self) -> &dyn MediaControl`). The
   crate makes every topic trait a supertrait of `Platform` instead (same traits, one value). Methods are called through
   their trait (`MediaControl::read_cover(p, ..)`), because `activate` (window and app) and `open` exist in two traits.
   The plain function `open` of `Secrets` is named `open_sealed` for the same reason (trait `Plain`).
2. **`WindowId`, `ScreenId`, `Rect`, `HotKeyCombo`** belong in `holm-base` (`crates.md`), which has none of them yet,
   and `holm-view` shares them. They are in `holm-platform` for now and move to `holm-base` with the package that
   first needs them in `holm-view`. `WindowId` lists only the windows `overlay-window.md` names ("and windows of other
   documents" are not named). `Rect` fields (`x`, `y`, `width`, `height`, device pixels) are a *proposal*.
3. **Which capability a `Want(topic)` needs** is not written. *Proposal* in `Topic::cap`: `Power`, `Bluetooth` and
   `Dictation` need none (A.4: can appear during the run); `Front` needs `Screens`, `Privacy` `CameraMonitor`,
   `Screenshots` `ScreenPicture`, `Drives` `Sticks`, `Connectivity` `Online`, `Media` `Music`; the rest the capability
   of the same name. Likewise the capability of each method is a *proposal* (the table in `traits.rs`).
4. **`EventSender`** is named but not defined. *Proposal*: `Arc<dyn Fn(PlatformEvent) + Send + Sync>`.
5. **Payloads not fixed** and so left out of `PlatformEvent` or simplified: `ScreensChanged` (the `Screen` type),
   `Link(OpId, Option<LinkInfo>)` (`LinkInfo` field types), `DropOffered { point }`, `CoverRef` of `PlayerSnapshot`,
   `Adapter.addresses` (kept as text), the camera frames and sound blocks of calls, `Notifications`' `NotifyAccess`.
   Linux sends `Badge(app_id, count)` and Windows `Badges(Vec<..>)`: both kept, the docs may want one.
6. **Effects whose argument types live elsewhere** and are left out or cut: `OpenCallDevices`' `queues`
   (`streams-and-calls.md`), the argument lists of `Show`, `Hide`, `Place`, `SetHitRect`, `TakeKeyboard` (taken as
   one `WindowId`, plus a `Rect` where a place is named), `SetMinSize`; the calls `present` and `attach`.
7. **Plain functions not in the crate yet**, because their answer types are owned by other packages: `lookup(url)`
   (`ProxyAnswer`, `dialler.md`), `info(pid)` and `run(..)` of `Processes`, `foreign_rows`, `locale()`,
   `offset_at(wall)`, `mono_now()`. The backend packages 1.2 and 1.3 add them with those types.
8. **`EmptyPlatform` and A.4.** T1 lists `EmptyPlatform` beside the scripted backend "with the exceptions of A.4".
   `EmptyPlatform` refuses every call, exceptions included, because it has nothing that would ever answer them; the
   scripted backend carries the A.4 calls out (`read_outputs`, `read_power`, `read_bluetooth`, `read_text`,
   `find_handy`, `start_handy`) and accepts `high_res_timer` and `trim_memory` (rule R9).
9. **`Limited`** counts as working for a call (only `Missing` gives `Unsupported`); the docs say so only by example.
