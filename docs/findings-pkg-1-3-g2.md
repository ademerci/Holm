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

## Not done

- **`libpulse` (P.1 to P.9):** `Volume`, `AppVolume`, `Loudness`, `Outputs`, `ChooseOutput`, `MicMute`, `Recording`,
  `Calls`, `CallSound` stay `Missing("not built yet")`. The hand-declared library (about 40 functions), the threaded
  main loop, its state table and the CI sound server (`pipewire-pulse` or `pulseaudio` in the Linux job) are a package of
  their own. `libloading` is not added yet for that reason.
- **`Dictation`:** needs the sound client; stays not built.
- **Netlink and `Adapters` as an event, `NetworkChanged`:** the system events thread is not built. Without NetworkManager
  `Online` is read once a second by the adapter rule (a `shortcut:` in `bus.rs`); with it the signal is used.
  `ReadLink` (D.5) answers `Unsupported`.
- **Clocks (D.2 second half):** `timerfd` for a set clock and `inotify` on `/etc/localtime` (`ClockChanged`) need the same
  system events thread; `SIGTERM`/`SIGHUP` too.
- **Logos (N.5), `ShowInFolder`:** not built.
- **UPower `PropertiesChanged`** (D.1): not subscribed; `ReadPower` each minute covers it, as the doc allows.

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
8. **`start_system_events`.** The platform has no start call (`start` of architecture 6.1 is not in `holm-platform`);
   the program must call `LinuxPlatform::start_system_events` right after making the platform.
