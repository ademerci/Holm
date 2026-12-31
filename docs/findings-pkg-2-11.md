# Findings of package 2.11 (notifications, logic only)

Gaps found while building area `notify` of `holm-core` and the modules `messengers`, `vpn`, `downloads` of `holm-tools`
from `docs/design/notifications.md`. What is marked *stub* is in the code so that the area builds and is tested; the
planner may confirm or change it.

1. **Neighbour messages not built yet (conflict 1 of the document).** `facts::Fact` has only `SettingsChanged`, and
   `storage.md`, `notch-cards.md`, `overlay-window.md`, `hub.md`, `update.md` and `streams-and-calls.md` are not merged.
   *Stub:* every input of those neighbours is a variant of `notify::Event` (`Settings(Settings, Origin)`,
   `Holm3Loaded`, `Holm3Failed`, `FrontWindow`, `NotchOpened`, `CardShown`, `CardAnswered`, `PageShown`, `PageLeft`,
   `CallApp`, `MicIsHandy`, `Update`), and every fact out is a variant of `notify::Effect` (`Popout`, `Card`,
   `CardDone`, `CloseNotch`, `Sources`, `MessagesMenu`, `MicUse`, `NeedsClick`, `SaveReadMarks`, `SaveDiskWarned`,
   `SetMessages`, `SetMuted`, `SaveAnswer`). When the facts exist they move there unchanged in content.
2. **Start.** `Started` carries no settings yet. *Stub:* the first `Settings` event counts as the start (topics,
   folder watch, disk check in 10 s, rule (b) of N7). `ReadToasts` and `DiskWarned` are taken from the first `Settings`
   only, because they are never synced.
3. **System value and decimal sign.** The core's `System` value and `locale()` are not in `holm-platform` yet
   (findings 1.1, point 7). *Stub:* `Event::Os { linux, decimal }`.
4. **Payload types.** `holm-platform` keeps `Adapter.addresses` as text and has no `LinkInfo` (findings 1.1, point 5).
   The area uses `holm_tools::vpn::Adapter` with `IpAddr` and its own `LinkInfo`; the program converts.
5. **SET-024 (risky files)** belongs to `storage.md` S11, not built. *Stub:* `notify::dl::dangerous` (programs,
   scripts, installers, disk images, Office macros, links, no extension, `MZ`/ELF/`#!` heads). Replace it with the
   storage rule when that package lands.
6. **Not in this package.** The speed worker (`holm-net` module `speed`) and its local-server test of NTF-026; the
   `nmcli` recordings of NTF-025 (Linux backend); NTF-023 and NTF-024 (`media.md` B4 to B6); the music and instrument
   layouts of NTF-003 (UI; the view model gives the number before the logos).
7. **Lengths not written.** The sensor line (P2), the VPN lines (S3) and "Can't open" use 3 s (OVL-022's default);
   the document gives no length for the first two.
8. **Texts not in `open-decisions.md`** (conflicts 2 and 5 of the document): "An app is using the microphone" and
   "An app" are built as the document drafts them.
9. **Tests live in `crates/holm-core/tests/notify.rs`.** The M1 rule 5 check of `xtask edges` forbids an area to use
   the crate root (`Core`, `Event`), so the scripted end-to-end tests are an integration test; the pure text rules
   are unit tests in `status.rs` and in `holm-tools`.
