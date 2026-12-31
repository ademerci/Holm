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

## Not done

- Everything behind D-Bus: `Music` (M.1, M.2), `Notifications` group (N.*), `Sleep` (D.2 logind), Bluetooth (D.3),
  `Location` (D.6 GeoClue). `zbus` is not in the crate yet and the Linux CI job has no private bus with fake services, so
  their capabilities stay `Missing("not built yet")` and the calls `Unsupported` (A.4). The S.3 checks are ready for when
  they are built.
- Everything behind `libpulse` (`AppVolume` group, P.*): the protocol is not built; capability stays not built.
- `Dictation`: `handy` is found, but `Want(Dictation)` needs the sound client; capability stays not built.
- `Online`: `ReadLink` (D.5) and the NetworkManager signal and the netlink socket (D.4) are not built, so `Online` stays
  not built even though the doc says "always"; `adapters()` and the fallback rule are built.
- `Adapters` sent as an event: needs the system events thread (netlink, 1 s settle), not built.

## Gaps for the planner

1. **Split.** See *Which part is group 2*: the task names a section the Linux document does not have.
2. **`adapters()` place.** The doc calls it a plain function, but `holm-platform`'s `Plain` trait has no `adapters`. It is an
   inherent `LinuxPlatform::adapters()` here; `holm-platform` should add it to `Plain` (another package's crate).
3. **Handy's file name.** F.6 names "Handy" as a helper but not its executable name; `handy` is used.
4. **`ReadPower` thread.** The doc lists `ReadPower` as a job; it runs on the calling thread here (`Ok(None)`), as the
   autostart of group 0 does, because the platform has no job runner yet.
