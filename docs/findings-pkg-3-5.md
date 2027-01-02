# Findings of package 3.5 (notch cards: which view wins, slots, sizes, closing rule)

Builder, wave 3. Source: `docs/design/notch-cards.md` only (with the names it points to in `features/overlay.md` OVL-010
for the browser list). Builds on 3.1 (area `overlay`, shell) and 3.2 (`holm-view::motion`) from `feature/rust-app`.
Painter: `vello_cpu` 0.5.0.

## Built, with the tests of the document

| Part | Module | Tests |
| --- | --- | --- |
| `Pick` (steps 1, 2): ranks R1 to R14, size table, slim idle, slim over browsers, rings and Verity, scale, hover growth; view types (`PeekLook`, `MessageLook`, `CardLook`, `CardButton`, `PopoutKind`, `CardKind`, `SectionId`, `ToolId`, `Page`, `NotchView`, `MenuView`) | `holm-view::cards` | `table_over_all_fourteen_ranks`, `timer_inside_media_and_call_over_music`, `download_over_media_only_four_seconds`, `sizes` (OVL-008), `slim_idle_and_dot` (OVL-009), `slim_over_browsers` (OVL-010), `additions` (OVL-028), `scale_and_hover` (OVL-036), `queue_kinds` |
| `Silence` (step 15): the silence table as an exhaustive `match`, quiet hours reader, `app:`/`who:` exceptions, recent people | `holm-core::overlay::silence` (private file) | `every_kind_in_every_column` (NTF-028: every `PopoutKind` and `CardKind` x 8 combinations, fullscreen and hidden-by-choice both), `vips` (NTF-010), `who_matching` (Lena/Helena, any script), `quiet_hours` (NTF-011: 22:00 silent, 07:00 shows, "late" ignored), `recent_people` |
| `Cards` (steps 3 to 16, notch and card state tables): pop-out slot, volume, card slot, queue with drain at the end of a turn, held achievements, opening (hover, click, shortcut, `OpenNotch`), closing triggers and the one closing rule W1 to W12, fullscreen, hidden by choice and `ShortcutTaken`, share and picking, phone view, sections, tool bar, large clock and pin, menu entries of this area, derived facts (`NotchCanShow`, `TaskCardBusy`, `ClosableOpen`, `NotchVisibility`, `ShareView`, `NotchSpot`, `ClosedMediaShown`, `AiPageShown`), `ShapeTarget` with `animate`/`hover` | `holm-core::overlay::cards` (private file), wired in `overlay/mod.rs` (`Event::Cards`, `TimerKey::Cards`, `Effect::Cards`, `settle`) | `cards_tests.rs`: OVL-007 `message_then_call`, OVL-023 `message_then_badge`, OVL-009 `mic_ends_slim`, OVL-010 `browser_slim`, `browser_names`, OVL-011 `fullscreen_then_home`, OVL-012 `hover`, OVL-013 `click_opens`, OVL-014 `leave_closes`, OVL-015 `stays_closed_after_chats`, `close_notch_on_closed_keeps_point`, OVL-022 `peek_while_open_dropped`, OVL-025 `volume`, OVL-046 `volume_inline`, `choosing_place`, OVL-024 `card_auto_hide_and_pointer`, `buttons`, `replace_rules`, `card_closes_open_notch`, 4.1/4.2/4.7 `queue_and_update_in_place`, `busy_table_rows`, OVL-026 `share_drag`, `picking`, OVL-027 `phone_blocks_shortcut`, OVL-031 `sections`, OVL-032 `tool_bar`, OVL-035 `pinned_clock`, OVL-037 `menu_holds`, OVL-040 `hidden_by_choice`, OVL-024/OVL-040 `cards_come_back`, OVL-050 `held_achievements`, `every_way_closes_the_same` (all 12 ways: home, `Closed`, `PageShown(Home)`), NTF-010 `muted_message_and_usb`, `shortcut_peek_waits`, `update_offer`, `started` |

Self-test pictures (vello_cpu, headless, scaling 2): `docs/findings-pkg-3-5/pick-*.png` — idle, slim idle, idle with two
rings (246 px), badge, media, message, task with three buttons (490 px), share at 400 px, expanded, idle with hover growth.
Each is the `motion.md` outline at the size `Pick` gives; the test checks the drawn width half way down and nothing
below. Written by `HOLM_UI_PICTURES=<dir> cargo test -p holm-ui --test cards_pictures`.

Both systems: everything is in `holm-view` and `holm-core`, no platform code.

## Gaps for the planner

1. **Facts to other areas are effects for now.** The document's facts out (`NotchCanShow`, `CardShown`, `PopoutRefused`,
   `Closed`, `PageShown`, `OpenWindow`, ...) leave the core as `overlay::Effect::Cards(CardsOut)`; the fact table
   (`facts/mod.rs`) has no variants or hearers for them, and the areas that should hear them (`friends`, `notify`, `tools`,
   `beam`, `hub`, ...) take their own local events (`friends::Event::NotchCanShow`, `notify` cards with its own
   `CardKind`). Likewise the `Popout`/`Card`/`CardDone`/`SourceChanged` facts of other areas reach `Cards` only through
   `Event::Cards(CardsIn)`. Routing both ways through `Fact` needs a wiring package that touches every hearing area.
   The shell parts (`Visibility`, `ClosableOpen`, `Closed` → `NotchClosed`, `ShareView` → `ShareStarted`/`ShareEnded`)
   are routed inside the area.
2. **`MessengerKey` is in `holm-tools`, not `holm-base`** as *Types* and `crates.md` say. `holm-view` cannot name it, so
   `Logo::Mark` and `Sender.app` carry the key's name as text.
3. **`OverlayFact::FrontWindow` has no `maximized`.** The shell's fact carries `fullscreen, program, on_notch_display`;
   OVL-010 needs `maximized`. The wiring passes `false`, so the slim bar over browsers never turns on in the running core
   (the `Cards` logic and its tests have it). `Screens`/`overlay-window.md` should add the field.
4. **Local time for quiet hours.** `decide` needs the local minute of the day; the core has no local offset yet
   (`crates.md` says it comes from `holm-platform`'s traits). The wiring uses UTC (marked `shortcut:` in `overlay/mod.rs`).
5. **Media peeks.** `MediaFact::Peek` (call pause, sleep timer, battery, device) is heard by `overlay` but its texts belong
   to `media.md`; they are not turned into `Popout` requests here. The shortcut peek of `overlay-window.md` is.
6. **Sound flag of a waiting request.** 15.5 says sounds follow the verdict; a queued `Wait` request keeps `Wait`. This
   build sends `sound: true` for every verdict except `ShowNoSound`. Please confirm.
7. **Peek length.** *Limits* says "3 s (4 to 8 s given)"; read as: no `length` gives 3 s, a given one is brought into
   4 to 8 s. Card lines keep their own length (reminder 10 s).
8. **Message card replacing a message card.** "A newer `Message` card replaces the one shown": the old one gets
   `CardTimedOut` as in 4.2. Please confirm.
9. **Today card vs tool bar.** 11.3: a click on a today card opens its page and "a click on an open page does not return
   home"; `Notch::ToolButton` does not tell the two apart, so a today click on the open page returns home like the bar.
10. **Menu view.** `MenuView.sleep`, `.messages`, weather and *AI button* entries come from other areas' facts
    (`SleepMenu`, `MessagesMenu`, `ScreenMenu`) that do not reach this area yet; `screens` stays empty.
11. **`maximized` of Linux (98 % x 85 %) and the 15-character cut** are `platform-linux.md`'s; the name list matches
    `chromium-browse` and strips a trailing `.exe` (an assumption for Windows program names).
