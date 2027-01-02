# Findings of package 1.3b, group 2 of 4 (Linux backend)

Branch `feature/rust-pkg-1-3-g2`, cut from `feature/rust-pkg-1-3` (pure half done, `docs/findings-pkg-1-3.md`).

## Which part is group 2

`platform-linux.md` has no section "C. Per capability" (that is `platform-windows.md`). The Linux list of capabilities is
the table in *Windows and Linux*: 32 rows. Split into four parts in order, group 2 is rows 9 to 16: `AppVolume` (with
`Loudness`, `Outputs`, `ChooseOutput`, `MicMute`, `Calls`, `CallSound`), `Music` (with `Notifications`,
`NotificationTexts`, `BadgeCounts`, `ShowInFolder`), `Battery`, `Sleep`, `BluetoothBatteries`/`BluetoothRadio`, `Online`,
`Location`, `Dictation`. The planner should confirm this reading for groups 1, 3 and 4.

## Done (kind X on the Linux runner, module `devices` and `system`)

| Step | What | Test |
| --- | --- | --- |
| D.1 (LNX-018) | `Power::read_power` reads `/sys/class/power_supply` and sends `Power`; capability `Battery` from the same folder | `system::lnx_018_read_power_from_folder_and_capability`, `lnx_018_real_sys_folder_answers` |
| S.3 | cheap start checks: library loads (`dlopen`/`dlclose`), session bus, system bus socket, BlueZ adapter (`hci*`), Handy by the helper rule | `devices::library_check_loads_and_refuses`, `bus_checks`, `bluetooth_needs_bus_and_hci`, `handy_by_path_rule` |
| D.4 (LNX-021, part) | `adapters()`: `getifaddrs`, up and running, no loopback, `address/prefix`, `tunnel`, default route by the UDP source address for `192.0.2.1` / `2001:db8::1`; online without NetworkManager | `devices::real_adapters_skip_loopback`, `prefix_counts_mask_bits` |

## Done in round 4 (kind X on the Linux runner, module `bus`, tests in `bus_tests`)

Each test starts its own `dbus-daemon` with a written config and scripted `zbus` services; without `dbus-daemon` a test
is skipped, except with `CI` set, where that fails.

| Step | What | Test |
| --- | --- | --- |
| B.1, B.4, B.5 | one connection per wanted topic, 5 s per call (30 s for BlueZ `Connect`), match rules added again and state read again after a reconnect, pauses 0, 2, 4, 8, 16, 32, 60 s, front again after 10 minutes | `lnx_002_session_bus_restart_new_track_arrives`, `restart_pauses_of_part_e` |
| M.1, M.2 (LNX-016) | `Want(Media)`: `ListNames`, `GetAll` of both interfaces, `NameOwnerChanged`, `PropertiesChanged`, `Seeked`; burst merged (120 ms, 1 s); vanished name read at once; commands, `SetPosition` only with a `/` track id, `Shuffle`/`LoopStatus` set, `Raise` only with `CanRaise` | `lnx_016_fake_player_track_commands_and_quit` |
| M.3 (LNX-017) | `ReadCover`: `file://` read with `O_NOFOLLOW \| O_NONBLOCK`, regular, 8 MiB, 6 s spare thread; `data:`; `https` left to the core | `lnx_017_cover_from_file_and_refusals` (pipe, 12 MiB, link, `%20`, https) |
| D.2 | logind for the whole run (`start_system_events`): `PrepareForSleep`, `LockedHint` of the own session (`GetSession`, else `GetSessionByPID`), `PrepareForShutdown` | `sleep_lock_and_shutdown_from_logind` |
| D.3 (LNX-019) | `Want(Bluetooth)`: `GetManagedObjects`, signals, `BluetoothChanged`, `Radio` at start and on change; `ReadBluetooth` (none when BlueZ fails), `SetRadio` (refusal answers false), `Connect` | `lnx_019_level_change_and_refused_radio` |
| D.4 (LNX-021) | `Want(Connectivity)`: NetworkManager `Connectivity` (4 online, all else offline, never `Unknown`, sent only on change) and `Adapters` at start; without NetworkManager the adapter rule | `lnx_021_online_follows_network_manager_and_fallback` |
| D.6 (LNX-034) | `AskPosition`: GeoClue2 client, `DesktopId` holm, accuracy 4, `Start`, 12 s for `LocationUpdated`, checked and rounded, `Stop` in every case; refused, silent, 91, NaN, no GeoClue | `lnx_034_rounding_no_geoclue_91_nan_refused_and_silent` |
| N.1, N.2 (LNX-023) | private monitoring connection, `BecomeMonitor` with the one `Notify` rule; typed body `(susssasa{sv}i)`, limits, app id rule; refusal sends `NotificationTexts` `Limited`; `AskNotificationAccess` yes, `RefreshNotifications` ignored | `lnx_023_fields_and_embedded_text`, `lnx_023_monitoring_refused_is_limited` |
| N.4 (LNX-024) | `LauncherEntry.Update` badges: visible, hidden, clamp, `../` refused | `lnx_024_badges_visible_hidden_and_bad_uri` |
| S.3 | capability rows `Music`, `Notifications`, `BadgeCounts`, `NotificationTexts`, `Sleep`, `Bluetooth*`, `Location`, `Online` from the cheap checks | `capabilities_follow_the_buses` |

`zbus` is 6.12.0, not the 5.19.0 of `crates.md` O1: `cargo deny` refuses every 5.x (RUSTSEC-2026-0370 to 0372, unmaintained
`zvariant` 5 with no safe upgrade, and 0724, 0740, 0752). O1 and the D1 row `windows-sys` are updated, `deny.toml` skips
`windows-sys@0.61.2` (0.101 comes with `zbus` 6's Windows half). **The planner should confirm both.**

## Done in round 5 (kind X on the Linux runner, modules `sound` and `devices`, tests in `sound_tests`)

Each sound test starts its own `pulseaudio` (`-n`, null sinks `speakers` and `phones`, null source `mic`, a private
socket) and uses `pacat` copies named `player` and `handy` as fake programs; without `pulseaudio` a test is skipped,
except with `CI` set. The Linux CI job now installs `pulseaudio` and `pulseaudio-utils`.

| Step | What | Test |
| --- | --- | --- |
| P.1, P.2 | `libpulse.so.0` by `libloading`, 44 functions declared by hand; one context on one threaded main loop, loaded at the first use and kept | all below; `one_shots_without_server_end_at_once` |
| P.3 (LNX-012) | the sound state table (`Unloaded`, `Connecting`, `Ready`, `Backoff`, the close mark), subscription of sink, source, sink input, source output and server, pauses 2, 4, 8, 16, then 30 s as `libpulse` timers, state read again and streams opened again after a reconnect; one-shots count as a use (connect, do, disconnect), end after 5 s or at once while waiting to retry; rows `Missing("no sound server")` after a failed try, back to `Available` | `lnx_012_volume_own_change_output_switch_and_server_restart`, `one_shots_connect_do_disconnect`, `one_shots_without_server_end_at_once` |
| P.4 | `Volume` with `Read` first and after a device change, own changes silent (1 %), `Outside` else; `SetVolume` keeps the balance and unmutes above 0; `SetMute` | same |
| P.5 (LNX-013) | `Loudness for the equalizer` on `<default sink>.monitor`, mono 8000 Hz `s16le`, fragment 80 samples, root mean square per fragment; moved on a default sink change; `LoudnessLost`; no stream when not wanted | `lnx_013_loudness_stream_only_while_wanted` |
| P.6 (LNX-014) | `ReadOutputs` without blocking, symbols by form factor and port, `ChooseOutput` with `OutputChosen` | `lnx_012_…` (headphones chosen) |
| P.7 (LNX-015) | mixer rows, burst read 150 ms after the last event, `SetAppVolume`, `SetAppMute`, `AppVolumes(None)` without server or library; page closed: no connection | `lnx_015_mixer_two_streams_one_row_and_closed_page` |
| P.8 (LNX-026, sound half) | `Recording` with `since`, once at start also if empty; `MicMuted`; `MuteMic` with `MicMuteDone` | `lnx_026_recording_programs_mic_mute_and_handy` |
| P.9 (LNX-030, sound half) | microphone and speaker streams, 16000 Hz mono, `media.role` `phone`, `filter.want` `echo-cancel`, `CallDevice` per device, error mapping `Blocked`/`Missing`/`InUse`/`Failed` | `lnx_030_call_streams_with_phone_role`, `pure::sound::loudness_rms_and_pauses_and_call_failures` |
| F.6 `Dictation` | `Want(Dictation)`: `HandyListening(true/false)` from the microphone list; capability from Handy by S.4 | `lnx_026_…` |
| D.4 netlink | a route socket (link, address, route groups) for the whole run from `start_system_events`; `getifaddrs` 1 s after the last message; `NetworkChanged` on a changed list, and with `Connectivity` wanted `Adapters` and, without NetworkManager, the adapter rule (the 1 s poll is gone) | `devices::lnx_021_net_watch_reads_after_a_second_and_sends_only_changes`, `netlink_socket_opens`, `bus_tests::lnx_021_online_follows_network_manager_and_fallback` |

## Not done

- **Call queues (P.9):** `OpenCallDevices` has no `queues` argument yet (findings 6 of package 1.1), so microphone blocks
  are read and dropped and the speaker stream is fed nothing (`shortcut:` in `sound.rs`).
- **Camera of a call (C.5):** not part of group 2; `OpenCallDevices` answers `Camera` with `Missing` (`shortcut:`).
- **Mixer icons (P.7 via N.5):** `AppRow.icon` is none until the logo lookup of N.5 exists.
- **Clocks (D.2 second half):** `timerfd` for a set clock and `inotify` on `/etc/localtime` (`ClockChanged`);
  `SIGTERM`/`SIGHUP`.
- **Logos (N.5), `ShowInFolder`:** not built.
- **UPower `PropertiesChanged`** (D.1): not subscribed; `ReadPower` each minute covers it, as the doc allows.
- `ReadLink` (D.5) answers `Unsupported`.

## Gaps for the planner

1. **Split.** See *Which part is group 2*: the task names a section the Linux document does not have.
2. **`adapters()` place.** Settled: `Plain` now has `adapters`; `LinuxPlatform` implements it there.
3. **Handy's file name.** F.6 names "Handy" as a helper but not its executable name; `handy` is used.
4. **`ReadPower` thread.** The doc lists `ReadPower` as a job; it runs on the calling thread here (`Ok(None)`), as the
   autostart of group 0 does, because the platform has no job runner yet. D-Bus effects (`MediaCommand`, `ReadCover`,
   `RaisePlayer`, `ReadBluetooth`, `SetRadio`, `ConnectDevice`, `AskPosition`) run on a plain thread each, not
   `Threads::spawn`, for the same reason.
5. **One connection per topic.** B.1 says one session and one system connection shared by all topics. Here each wanted
   topic has its own connection and thread (zbus 6 has no blocking API and no public timer, so a topic thread reads its
   messages through a channel). Behaviour towards the bus is the same (rules per connection, closed with the last
   topic); the planner should accept it or ask for a shared connection.
6. **`NotifyAccess`.** `holm-platform` has no `NotifyAccess` event; the backend sends
   `Capability(NotificationTexts, …)` with the same three values. A lost monitor sends `Missing("no session bus")`.
7. **Bluetooth kind words.** `BtDevice.kind` is "the symbol word of MED-019 or other"; the features table says "anything
   else → Bluetooth". `other` is used; the words are `headphones`, `mouse`, `keyboard`, `controller`, `pen`, `phone`,
   `computer`.
8. **`start_system_events`.** Settled after the merge with group 1: `LinuxPlatform::start` calls it, so logind is on
   the system bus for the whole run.
9. **Netlink thread.** T puts netlink in the system events thread's `poll`. That thread is the X thread here and does not
   exist without X, so netlink has its own plain thread (`devices::NetWatch`), sleeping in `poll` with a stop pipe.
   The planner should accept it or ask to move it.
10. **Own change with two quick changes (P.4).** Only the last expected value is kept, so a read of an earlier own change
    that arrives after a newer own change is reported as `Outside`. The doc names one expected value; the test waits
    between own changes.
11. **Who runs sound effects.** Every sound effect returns `Ok(None)` (done on the `libpulse` thread, T); a row that is
    `Missing` answers `Err(Unsupported)`, also `Missing("no sound server")` after a failed try, as T says for `Missing`.
    `ReadOutputs` (needs none) always runs and answers an empty list without library or server.

## Merge with group 1 (feature/rust-app, 2027-01-02)

- Both groups wrote `src/bus.rs`. Group 1's stays `bus` (notifications, portal, screen pictures); group 2's is now `dbus`
  (media, Bluetooth, connectivity, logind, location), its tests `dbus_tests`.
- `Notifications` topic, `Notifications` trait and the `Notifications` / `NotificationTexts` capabilities: group 1's worker is
  used. Group 2's `dbus::Monitor` and `dbus::BadgeWatch` are kept and tested but no longer started. Gap for the planner: keep
  one of the two and delete the other.
- `Privacy` starts both the camera watch (group 1, C.1) and the microphone watch (sound client).
- `OpenCallDevices`: the camera goes to group 1's camera session; microphone and speakers go to the sound client, which does
  not yet use the call's `CallQueues` (gap, package 2.6).
