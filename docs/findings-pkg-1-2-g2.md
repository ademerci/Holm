# Findings of package 1.2b, group 2 (Windows backend, C.9 to C.16)

Part 2 of 4 of `platform-windows.md` *C. Per capability*: the 30 items split 8, 8, 7, 7 in order, so this group owns
C.9 to C.16. C.9, C.11, C.12 (without pictures) and C.16 (without `Eject`) were already built on `feature/rust-pkg-1-2`
(`findings-pkg-1-2.md`). Nothing below was guessed into code; where a rule was missing the code takes the narrower
reading and says so.

## Built here

- **C.10 Bluetooth listing.** `ReadBluetooth` on a job over `BTHENUM`, `BTHLE`, `BTHLEDEVICE` with the property keys of
  C.10 (`win/bt.rs`), merged by `pure::bluetooth`; never twice at once (T22 real part). `Want(Bluetooth)` sends
  `BluetoothChanged` on `DBT_DEVNODES_CHANGED`, settled 1 s.
- **C.13 Screen pictures.** `GrabScreen` (`BitBlt` with `CAPTUREBLT`, once more without) and `grab_frame` (`StretchBlt`
  in `HALFTONE`, longest side 1280, pointer at least 12 px) in `win/grab.rs`; handles released in reverse order on every
  path. T26: red pixel and 1000 grabs with unchanged GDI and user object counts. Capability `ScreenPicture`.
- **C.15 Network, part.** `Online` and `Adapters` once at every start of `Connectivity`; the `NotifyIpInterfaceChange`
  watch for the whole run, settled 1 s, sending `NetworkChanged` when the adapter list changed (and `Adapters` and a new
  `Online` while the topic is wanted); `adapters()` with prefix lengths; default route by lowest metric; loopback left
  out (`pure::net::adapters`, tested on both systems). Capability `Online`.
- **C.16 `Eject`.** Check again for `DRIVE_REMOVABLE`, `IOCTL_STORAGE_GET_DEVICE_NUMBER`, the disk interface list,
  `CM_Get_Parent`, `CM_Request_Device_EjectW` three times 500 ms apart; the five answers of WIN-032 (`pure::eject`, tested
  on both systems; T32 real part: the system disk is never ejected). Capability `DiskEject`.

## Gaps

1. **No `Link` event.** `ReadLink` answers `Link(op, Option<LinkInfo>)` (C.15), but `PlatformEvent` of 1.1 has neither
   `Link` nor `LinkInfo`. `read_link` stays `Unsupported` although `Online` is `Available`. Owner: 1.1.
2. **`INetworkListManagerEvents` not registered.** The connection point needs a COM object (`windows-core` `implement`);
   for now `Online` is read again after each IP interface notice, so a change of internet reachability without an
   interface change is missed until the next one. Next builder of C.15.
3. **WinRT parts not built** (needs the `Windows` WinRT features and an apartment): Bluetooth radio (`Radio`,
   `SetRadio`, `StateChanged`, `DeviceWatcher`), OCR (C.14, `ReadText` stays `Unsupported` though its rule is "always
   carried out"), clipboard pictures (findings-pkg-1-2 9), `LinkInfo` Wi-Fi name and bars. `BluetoothRadio`,
   `TextRecognition` stay `Missing("not built yet")`; `Radio` is never sent, because `Radio(None)` would claim there is
   no radio.
4. **Bluetooth sound filters and connect (C.10).** They need Core Audio topology and `IKsControl` (C.6). Until then
   `can_connect` is false, `ConnectDevice` answers `Unsupported` and `BluetoothBatteries` stays `Missing`, and
   `BluetoothChanged` is not raised by `OnDeviceStateChanged`.
5. **Capture exclusion (C.13).** `ExcludeFromCapture(WindowId, on)` needs the window of a `WindowId`, which the overlay
   (C.2, group 1) keeps. `CaptureExclusion` stays `Missing`.
6. **`grab_frame` returns `Option<Picture>`.** C.13 names `Result<Picture, GrabError>` with the screen's box; the trait of
   1.1 has `Option<Picture>`, so `NoScreen` and `Unavailable` are both `None`. Owner: 1.1.
7. **Pointer hot spot and route metric** (`shortcut:` in code): the pointer is drawn at its position without the hot
   spot; the default route compares the route metric without the interface metric.
8. **T26 on a locked desktop.** On a locked or disconnected session the grab returns the lock screen, so the red pixel
   part only holds on an unlocked desktop (the CI runner). Both it and `t12_clipboard` fail on a developer machine whose
   desktop is locked.
9. **`cargo deny` fails: two `windows-link`.** Not caused by this group's code, but by the merge of
   `feature/rust-app` into the Windows backend: `windows` 0.101 (O1, `holm-platform-windows`) needs `windows-link`
   0.101, while `socket2` 0.6 and `rustls-platform-verifier` 0.7 (through `holm-net`) need `windows-sys` 0.61 and so
   `windows-link` 0.2.1. No version of `windows-sys` that `socket2` accepts uses `windows-link` 0.101. `deny.toml` and
   table D1 are unchanged (a D1 row needs the planner's word). Fix for the planner: a D1 row
   `windows-link | socket2, rustls-platform-verifier` (and the `skip` entry), or a `windows` version in O1 that uses
   `windows-link` 0.2. The same failure comes to `feature/rust-app` when any Windows backend branch is merged.
