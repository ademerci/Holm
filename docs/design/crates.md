# Crates: edges, outside crates and the rule for modules

Conflicts for the planner (each is also named under *Not in this document*):

1. `docs/architecture.md` 2.1 says `holm-crypto` is "the only crate that calls cryptography", and 8.4 makes `aws-lc-rs`
   the one library for it. TLS in `holm-net` goes through `rustls`, which calls `aws-lc-rs` itself. This document allows
   `aws-lc-rs` in the tree of `holm-net` only below `rustls`, and forbids a direct dependency (table O1). The planner decides
   whether that reading is meant.
2. Architecture 2.1 lists `holm-social` as "must never depend on: `crypto` calls by itself". Settled: a crate without a
   direct edge to `holm-crypto` may use what a direct dependency re-exports or wraps: `holm-social` and `holm-net` through
   `holm-wire`; `holm-core` and `holm-tools` through `holm-data` (the `Identity` type, `totp`). `holm-data` has no edge to
   `holm-platform`; the program `holm` hands it the system seal as a function. The edge check forbids the direct edge.
3. Architecture 2.4 says the forbidden list holds for "`holm-core` or anything below it". "Below" also contains
   the two backends, which must use `windows`, `x11rb` and `zbus`, and `holm-net` and `holm-ui`, which carry TLS and the
   toolkit. This document reads "below" as every crate of a lower level except these four (table F1).
4. Architecture 2.4 names one crate that may be in the tree twice (`windows`, for `fontique`). The versions of table O1 and
   the toolkit's own dependencies make more than that certain or likely (table D1). This document lists every second version
   by name; a crate that is not listed still fails. The planner decides whether that list is accepted.
5. Architecture 2.1 and 2.3 list no edge from `holm-core` to `holm-update`. Table E1 has it (reason under *Not in this
   document*), and the checker reads E1.

## Purpose

This document is the one list of which own crate may use which other own crate and which outside crate, with the version of
every outside crate. A developer adds a dependency here first, and CI refuses a build whose crates do anything this list does
not allow. The user has a smaller, safer program on both systems, because no part reaches a library it has no business with.

## Features

This document owns no feature. It serves the rules of `docs/architecture.md` chapter 2, the rule "no own cryptography, only
established, maintained crates" (tables O1 and F1), and the build rows of architecture 10.3.

## State

- **The edge table** (section *Steps*, table E1) and the outside crate tables (O1, F1, D1, L1) in this file are the only state.
  They live in the repository and change only in a commit that changes `Cargo.toml` files in the same way.
- **`Cargo.lock`** is committed. It holds the exact versions in use; the versions in table O1 are the lowest allowed; they
  are the last stable releases seen on crates.io on 2026-12-22 (architecture 2.5).
- **`deny.toml`** at the root holds the licence list (L1) as `allow`, the second versions (D1) as `skip`, the two targets,
  the settings that make a second version, a yanked version and an unmaintained crate fail, and the dated advisory
  exceptions of *When something goes wrong*. It skips and ignores nothing else. A `skip` entry names the crate of a D1 row
  and the exact second version that `Cargo.lock` holds; a D1 row whose second version is not there has no entry.
- **The workspace** (members in the root `Cargo.toml`) is the 16 libraries, `holm` and `xtask`. The other Cargo projects of
  the repository (`fuzz/` with the fuzz targets and `libfuzzer-sys`, `prototype/`, the empty program in
  `tools/fakes/versions/` with its resource tool) are each a workspace of their own, listed under `exclude`. Nothing of them
  is shipped, and neither `xtask edges` nor `deny.toml` reads them.
- **The release profile.** The workspace's `Cargo.toml` sets `[profile.release]` with `lto = "fat"`, `codegen-units = 1`,
  `strip = "symbols"`, `panic = "unwind"` (architecture, `panic = "unwind"`). Test builds and release builds both use it
  (`ci.md` B2). The first three are proposals; the measurement of `ci.md` M decides.
- The compiler version is pinned in `rust-toolchain.toml`: 1.100.1.
- Nothing is kept while the app runs; this document has no run-time state.

## Inputs and outputs

The checker is `xtask edges`, a developer command (architecture 2.1: not part of the app, nothing depends on it).

| In | Out |
| --- | --- |
| `cargo metadata --format-version 1 --locked --offline --filter-platform <target>` for the whole workspace, once per target: `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu`. The check never changes `Cargo.lock` and loads nothing: `cargo fetch --locked` runs before it | exit code 0, or 1 with one line per finding |
| The tables E1, O1, F1 and M1 of this file, read from the markdown text (*How the tables are read*) | the same |
| The source files of the area folders and shared names of `holm-tools`, `holm-social`, `holm-core` (M1 rule 5), and the names directly under their `src/` | the same |
| `deny.toml`, read by `cargo-deny` 0.22.3 | its own report |

A finding line has the form `<crate>: <kind>: <text>`, for example `holm-core: extra edge: holm-net (normal)`. The kinds
are `extra edge`, `missing edge`, `unknown crate` (a workspace member without a row in E1), `missing crate` (a row of E1
without a member), `outside crate not allowed`, `forbidden in tree`, `module circle`, `area uses area`, `unknown folder`,
`table unreadable`. The two findings that belong to no crate are written without the first part: `table unreadable: <table>` here, and the line
`xtask edges: metadata failed` of *When something goes wrong*. A dependency with a wrong version, default switch, feature set or target section is
`outside crate not allowed`, and the text says which, for example `holm-net: outside crate not allowed: ureq (feature gzip)`.

## Steps

### How the tables are read

The checker finds each table by its heading (`### Table E1` and so on) and its columns by their header names. Columns named
`Notes` and all text outside tables are for people and are not read; where a heading has two tables, only the first is
read. A cell of any other column holds only the words
defined here; anything else is `table unreadable`. Backticks are ignored. A list is separated by commas and `—` is the
empty list. The `Crate` column of E1 and M1 holds the full name of the crate (`holm-tools`); in every other cell own crates
are written without `holm-` (`holm` and `xtask` as they are).

| Table | Cell words |
| --- | --- |
| E1 | `Crate`: one own crate, full name. `Level`: a number or `—` (no level, only `xtask`). `N`, `B`, `D`: list of own crates |
| O1 | `Outside crate`: one crate name. `Version`: a version number or `not read`. `Seen`: a date or `not read`. `Named by`: list of own crates, or `*` (every own crate but `xtask`), each optionally followed by one bracket: `(windows)`, `(linux)`, `(build windows)`, `(dev)`; without a bracket: a normal dependency on both targets. `Default`: `on` or `off`. `Features`: list of feature names, or `any` |
| D1 | `Crate`: one crate name. `Pulled in by`: list of crates |
| L1 | `Allowed`: list of licence names |
| F1 | `Outside crates`: list. `Not reachable from`: list of own crates, or `*`. `Except`: list of own crates. `Allowed below`: list of crates, own or outside |
| M1 | `Crate`: one own crate, full name. `Areas`: list of folders directly under `src/`. `Shared`: list of folders or single files there. `Extra uses`: list of `from>to`, `*>to` |

A crate may have two rows in O1 when its features differ by who names it. `Default` and `Features` are compared with what
the own crate's `Cargo.toml` declares (`uses_default_features`, `features` in `cargo metadata`), not with the features
Cargo unifies for the build. The declared set must equal the row's set; `any` accepts every set. The declared version
requirement (`req`) must be `^` followed by the row's `Version`; a row with `not read` accepts every requirement.

`cargo metadata` does not drop a declared dependency of the other target, so the checker reads each dependency's `target`
member itself. Holm's manifests use only `cfg(windows)` and `cfg(target_os = "linux")`; any other text there is a finding
(`extra edge` for an own crate, `outside crate not allowed` for another).
A bracket `(windows)` or `(linux)` in O1 means the dependency stands under that section, also in a backend crate; no
bracket means it stands under none. A backend edge or a bracketed crate declared elsewhere is `extra edge` or
`outside crate not allowed`.

### Table E1: edges between own crates

Kinds: N normal, B build, D development. A cell lists the own crates the row's crate names in its `Cargo.toml` for that kind,
without the prefix `holm-`. "—" means none. Every edge not in this table is an error; every edge in it that is missing is an
error as well, so the table and the manifests never drift apart. "Missing" means not declared in `Cargo.toml`; whether the
code uses it is not read. The first build step therefore creates all 18 crates with all edges of this table.

| Crate | Level | N | B | D |
| --- | --- | --- | --- | --- |
| `holm-base` | 0 | — | — | — |
| `holm-crypto` | 1 | base | — | — |
| `holm-media` | 1 | base | — | — |
| `holm-view` | 1 | base | — | — |
| `holm-platform` | 1 | base | — | — |
| `holm-wire` | 2 | base, crypto | — | — |
| `holm-data` | 2 | base, crypto | — | — |
| `holm-update` | 2 | base, crypto | — | — |
| `holm-platform-windows` | 2 | base, platform | — | — |
| `holm-platform-linux` | 2 | base, platform | — | — |
| `holm-ui` | 2 | base, view | — | — |
| `holm-net` | 3 | base, wire | — | — |
| `holm-tools` | 3 | base, data | — | — |
| `holm-account` | 3 | base, crypto, data | — | — |
| `holm-social` | 3 | base, wire, data | — | — |
| `holm-core` | 4 | base, data, wire, tools, social, account, view, platform, update | — | — |
| `holm` | 5 | base, crypto, media, view, platform, wire, data, update, net, tools, social, account, core, platform-windows, platform-linux, ui | — | — |
| `xtask` | — | — | — | — |

Rules that hold beside the table:

1. **Levels.** Every edge of every kind goes from a higher level (column `Level`) to a lower one. A new crate gets a level
   in the same commit.
2. **Development edges** are empty on purpose: Cargo allows a circle through them. A test that needs data of another crate
   uses a file under the crate's `tests/data/` folder, never the other crate. Fake platforms come from `holm-platform`
   (`ScriptedPlatform`, `EmptyPlatform`), which is already a normal edge where it is needed.
3. **Platform edges.** `holm` names `holm-platform-windows` only under `[target.'cfg(windows)'.dependencies]` and
   `holm-platform-linux` only under `[target.'cfg(target_os = "linux")'.dependencies]`. Every other own edge stands under no
   target section; under one it is `extra edge`. The checker reads the edges once
   per target, so on each target exactly one backend edge exists; table E1 lists both, and the checker accepts the backend
   of the other system as missing on each target.
4. **`xtask`** depends on no own crate. It is not a member of the release build.
5. **Functions handed in.** Where a crate needs what only a crate without an edge can do, the program `holm` hands it a
   function or a trait object of types from `holm-base` or from the crate itself. This adds no edge. The cases (a new one
   gets a row here):

   | Crate that needs it | What is handed in | Made by |
   | --- | --- | --- |
   | `holm-data` | the system seal | a backend |
   | `holm-data` | the replacing rename with write-through (`storage.md` S5 step 6); on Linux and in tests `std::fs::rename` | `holm` with `windows` |
   | `holm-data` | local time of a given moment, for log lines | a backend |
   | `holm-net` | grab one screen picture; encode a picture as JPEG (two functions, the pixels are compared between them); decode a received JPEG (`streams-and-calls.md`) | a backend and `holm-media` |
   | `holm-net` | the list of network adapters with addresses and masks (`transfer.md` H.1, nearby broadcast) | a backend |
   | `holm-net` | the system proxy answer for an address (`dialler.md`) | a backend |
   | the camera thread of a backend | scale a camera frame and encode it as JPEG (`streams-and-calls.md`) | `holm-media` |
   | `holm-platform-linux` | decode a PNG; decode a JPEG | `holm` with `holm-media` |
   | a backend and `holm-net` | the wake-up counter (`holm-base`) | `holm` |
   | a backend | `Threads` (trait of `holm-platform`): `spawn(WorkerId, stack size, body)` and `took(OpId)` | `holm` |
   | `holm-net` | the same `spawn` as a plain function, for the threads `holm-net` starts itself (`events-and-effects.md` E.1) | `holm` |
   | `holm-platform-linux` (`start` and `Instance`) and `holm-platform-windows` (the `Badges` copy) | `private_folder(purpose) -> Option<PathBuf>` (`formats-files.md` 10.4, `storage.md` S8) | `holm` with `holm-data` |
   | `holm-data`, `holm-net`, `holm-tools` | each function under *Plain functions* of `platform-windows.md`, for example `known_folder`, `locale`, `mono_now`, `pointer_x`, `info` and `run` of processes, and the same from the Linux backend | a backend |

   The jobs that open a foreign seal or read another program's SQLite file (Cursor, `ai-usage.md`) are in `holm`, which
   names the backend and calls it directly; nothing is handed in for them.

   `holm-core` has an edge to `holm-platform` and takes the local offset from its traits. No crate for time zones is added.
6. **HTTP for the program.** The jobs that run in `holm` (account, update, AI usage) name no HTTP crate. `holm-net` offers
   one function for them: one request through the dialler (service, method, address, headers, body, limits, `cancel`),
   HTTPS, or plain where `dialler.md` says so, answered with status, headers and the body, in memory or written into a
   writer the caller gives. `holm` gets no `ureq` row.
7. **The Packer** of `transfer.md` (the job that lists, packs and checks files for Beam) is code of `holm-net`, so `zip`
   is named there and `holm-social` touches no file.
8. **Lyrics.** The lyrics job in `holm` builds the URL and parses with `holm-tools` and sends the request with the dialler of
   `holm-net` (rule 6).
9. **Feature `update-test`** (test builds only): `holm/update-test` turns on `holm-update/update-test`, whose key constants
   hold test keys. `holm` does not compile with it and `HOLM_BUILD=release`.

### Table O1: outside crates, who may name them directly, version

Only the crates listed in a row may name the outside crate in their own `Cargo.toml`. An outside crate that is in no row is
refused. Versions are the lowest allowed; `Seen` is the release date of that version on crates.io (architecture 2.5 and 5.4); `Cargo.lock` may be
higher in the same compatible range. A change of the major part (or of the minor part below 1.0) is a change of this table.

| Outside crate | Version | Seen | Named by | Default | Features | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `thiserror` | 2.0.21 | 2026-09-23 | * | on | — |  |
| `zeroize` | 1.9.2 | 2026-11-17 | base, crypto, data, account | on | — | `base`: re-exported as `holm_base::Zeroizing`; Holm's crates name no `derive` (only `zip` 9 turns it on, through the `syn` 2.0.119 of D1): types implement `Zeroize`/`ZeroizeOnDrop` by hand, calling `zeroize` on each field (no wiping code of its own) |
| `aws-lc-rs` | 1.20.0 | 2026-12-12 | crypto | off | alloc, aws-lc-sys, prebuilt-nasm | `prebuilt-nasm` matters on Windows only; default off because its `ring-io` and `ring-sig-verify` pull a second `untrusted` (0.7) |
| `serde` | 1.0.230 | 2026-12-08 | wire, data, account, update, tools, view, net, platform-linux (linux) | on | derive | `net`: relay frame; `platform-linux`: D-Bus types |
| `serde` | 1.0.230 | 2026-12-08 | base | on | — | the visitor that keeps every member and its raw text, `formats-basics.md` |
| `serde_json` | 1.0.157 | 2026-12-07 | wire, data, account, update, tools, view, net, holm (dev) | on | — | the exact output is our own formatter, architecture 7.3 |
| `serde_json` | 1.0.157 | 2026-12-07 | base | on | raw_value | splits a document into members with their raw text, `formats-basics.md` |
| `unicode-normalization` | 0.1.26 | 2026-10-16 | base, crypto | on | — |  |
| `unicode-segmentation` | 1.14.0 | 2026-12-08 | base, tools | on | — | `tools`: cutting texts between visible characters |
| `unicode-general-category` | 1.1.0 | 2025-09-16 | base | on | — |  |
| `icu_collator` | not read | not read | tools | on | — | built-in data; sorts the codes list (`tools-outside.md` A4); its size is checked against the footprint budget |
| `gif` | 0.14.2 | 2026-04-09 | media | off | — |  |
| `zune-jpeg` | 0.5.17 | 2026-12-16 | media | off | — |  |
| `jpeg-encoder` | 0.7.1 | 2026-07-27 | media | off | — | licence `(MIT OR Apache-2.0) AND IJG`; the one crate under `IJG` (L1) |
| `png` | 0.18.1 | 2026-02-14 | media, xtask | off | — | `xtask`: picture comparison (`ci.md`) |
| `image-webp` | not read | not read | media | off | — | covers and the Focumon picture (first frame) |
| `zune-bmp` | not read | not read | media | off | — | covers (`media.md`) |
| `qrcode` | 0.15.0 | 2026-11-19 | media | off | — |  |
| `rqrr` | 0.11.0 | 2026-09-02 | media | off | — |  |
| `socket2` | not read | not read | net | on | all | TCP keep-alive on the transit and nearby connections (`dialler.md`); `all` only for `SO_REUSEPORT` on UDP 47811 on Linux (`formats-transfer.md` 2.1; planner, 2027-01-02), no other call of the feature |
| `zip` | 9.10.1 | 2027-01-02 | update, net, xtask | off | deflate | 9.x: 8.6.0 has open advisories (RUSTSEC-2026-0367, -0368, -0369, -0429, -0545 to -0548; `cargo deny` refuses 8.6.0, planner 2027-01-02). From 9.10 `zeroize` comes with `derive`; its `syn` is the 2.0.119 of D1, so no third version. `aes-crypto` stays off. `holm-net`: the Packer writes the ZIPs. `xtask`: package check. `holm-update` counts and names the entries by walking the central directory itself (`formats-update.md` 4); `zip` only unpacks there |
| `rustls` | 0.23.49 | 2026-12-11 | net | off | aws_lc_rs, std, tls12 | never `ring` |
| `rustls-platform-verifier` | 0.7.1 | 2026-09-24 | net | on | — |  |
| `ureq` | 3.6.0 | 2026-12-05 | net | off | rustls-no-provider, json | no default TLS provider |
| `tungstenite` | 0.30.0 | 2026-07-11 | net | off | handshake | TLS is our own stream |
| `kurbo` | 0.13.2 | 2026-12-17 | view, ui | on | — |  |
| `windows` | 0.101.0 | 2026-11-30 | platform-windows (windows), holm (windows) | off | any | the API modules that the code calls |
| `windows` | 0.101.0 | 2026-11-30 | net (windows) | off | Win32_Networking_WinSock | `WSAPoll` for the relay loop (architecture 3.6) |
| `windows-core` | not read | not read | platform-windows (windows) | on | — | the COM callbacks (`IMMNotificationClient` and others) are written with its `implement` macro |
| `x11rb` | 0.14.0 | 2026-07-16 | platform-linux (linux) | off | shape, xfixes, xkb, shm, randr, composite, xinput | `xinput`: click watch (LNX-010) |
| `zbus` | 6.12.0 | 2027-01-01 | platform-linux (linux) | on | — | its own executor, no `tokio`; 6, not 5: zbus 5's `zvariant`, `zvariant_derive` and `zbus_names` are unmaintained (RUSTSEC-2026-0370 to 0372) |
| `zruntime` | 0.3.1 | not read | platform-linux (linux) | off | runtime | the executor `zbus` 6 runs on; a topic's messages are forwarded by a task on it, because only one thread at a time can drive it in `block_on` (builder 1.3b) |
| `rustix` | 1.1.7 | 2026-12-22 | platform-linux (linux) | on | fs, event, net, process, mm, time | `mm`: shared memory pictures; `time`: `timerfd` |
| `rustix` | 1.1.7 | 2026-12-22 | net (linux) | on | event, net | `poll` for the relay loop |
| `libc` | 0.2 | not read | platform-linux (linux) | on | — | `localtime_r`, `tzset`, `getpwuid_r`, `gethostname`, `getifaddrs`, `sigaction`, `newlocale`, `nl_langinfo_l`, `freelocale` |
| `libloading` | 0.9.1 | 2026-11-13 | platform-windows (windows), platform-linux (linux) | on | — |  |
| `raw-window-handle` | 0.6 | not read | platform, ui, holm, platform-windows (windows), platform-linux (linux) | on | — |  |
| `winit` | 0.30.13 | 2026-03-02 | ui, holm | off | x11, rwh_06 | no Wayland |
| `parley` | 0.14.0 | 2026-12-02 | ui | on | — | `fontique` is used through it |
| `fontique` | 0.14.0 | not read | ui (linux) | on | fontconfig-dlopen | named only to turn on `fontconfig-dlopen`, the same version `parley` uses: fontconfig is opened at run time, so a missing library hides system fonts instead of stopping the program, and the build needs no `fontconfig.pc` (planner, 2027-01-02) |
| `taffy` | 0.17.0 | 2026-12-16 | ui | on | — |  |
| `accesskit` | 0.25.2 | 2026-10-25 | ui | on | — |  |
| `accesskit_winit` | 0.34.3 | 2026-12-06 | ui | off | rwh_06 | default off: its defaults turn on `winit/wayland` (O1: no Wayland) and `accesskit_unix`, which pulls `zbus` 5 with the unmaintained `zvariant`, `zvariant_derive`, `zbus_names` (RUSTSEC-2026-0370 to 0372). The Linux reader adapter waits until `accesskit_unix` moves to `zbus` 6 (planner, 2027-01-02) |
| `vello_cpu` | 0.5.0 | 2026-12-07 | ui | on | png | chosen painter (prototype part D) |
| `tiny-skia` | 0.12.0 | 2026-02-02 | ui | on | — | fallback of the painter |
| `winresource` | 0.1.34 | 2026-10-12 | holm (build windows) | on | — |  |
| `proptest` | 1.12.0 | 2026-10-10 | * (dev) | on | — |  |
| `cargo_metadata` | not read | not read | xtask | on | — |  |
| `toml` | not read | not read | xtask | on | — | `assets.toml` of the licence files (`ci.md`) |

`xtask package` writes the Linux `tar.gz` with the system's `tar` (`tar -czf <out> -C <folder> .`, after it has set the file
modes of `formats-update.md` 2.8 on the folder) in the Linux job; no crate for tar or gzip is added.

The documents of `formats-neighbours.md` (designs, Focumon, AI tools, exports) are read with Holm's own small JSON reader
(its section 2.2: last duplicate wins, optional comments and commas at the end, depth limit, numbers beyond the float range),
which lives in `holm-base`; `serde_json` cannot do this with the listed features. The checks of a Focumon status, of a shown
name and of the picture address (its sections 3.3 to 3.6) are in `holm-wire`. The topic and note checks and the reader of
relay lines, messages and refusal bodies (`formats-relay.md` 2) are in `holm-wire` too; `net::relay` calls them on every
frame it receives. So are the request headers and the `X-Holm-Client` version text (`formats-relay.md` 2.4); the program
passes the app version in. The three code finders of the clipboard order (invite code, `formats-identity.md` 7.1; long
friend code, 6.3; Beam code, `formats-channel.md` 4.3) are pure functions of `holm-wire`; `tools.md` C1 step 5 calls them
from the core. The address normalisation and percent-decoding of `formats-neighbours.md` 2.3 and 5.4 are in
`holm-base` too: `holm-wire` (Focumon picture, GIF links) and `holm-data` (`totp`, the `otpauth` path) both need them and
neither may call the other. The GIF link check and walk are in `holm-wire` (`chat.md`), the design parser in `holm-view`
(`look.md`).

`holm-base` also holds the picture size and quality functions of `formats-streams.md` 6.1 and 6.2, so that `holm-media` and
`holm-net` can both call them, and the types `Rect`, `Screen`, `ScreenId` and `WindowId`, which `holm-view` and
`holm-platform` share. `ScreenId` holds a text given by the backend: the device name on Windows, the output name on Linux.

`holm-base` also holds `HotKeyCombo { ctrl, alt, shift, win, key }` (the key is one of A to Z, 0 to 9, F1 to F12, Space),
which `holm-view` reads, writes as text and records, and `holm-platform` (effect `RegisterHotKey`) and both backends
register, since a backend has no edge to `holm-view`.

`MessengerKey` (the list of messengers) is declared in `holm-base`, because `holm-view` (`MessageLook`, `NotifyView`) and
`holm-tools` (`messengers`) both use it and neither may use the other. The cleaning and cutting of the profile's name and
status is a pure function in `holm-base`, used by `Friends` and by the Profile drafts in `holm-ui` (`view-models.md` D1).

`holm-base` also holds `WorkerId` and the wake-up counter (`events-and-effects.md`), the server check of
`formats-identity.md` 6.4 (`check_server`, a parser without outside crates, so that `holm-account`, `holm-social`,
`holm-wire` and `holm-net` call the same one) and the clipboard mark classes (`tools.md` C1 step 3).

For CRY-034, the crates that do cryptography or guard secrets, with their purpose: `aws-lc-rs` every primitive (`crypto.md`);
`rustls` TLS to servers; `rustls-platform-verifier` checking server certificates against the system's store; `zeroize`
wiping keys from memory.

**Wiped buffers outside those crates.** `holm-base` re-exports `zeroize::Zeroizing`. A password or a secret copy that a
crate without a `zeroize` row holds or passes on (the password fields in `holm-ui`, the intents in `holm-view`, the lock
job in `holm-core`, a secret a backend returns to `holm`) is a `holm_base::Zeroizing<String>` or
`holm_base::Zeroizing<Vec<u8>>`. No other crate gets a `zeroize` row for this, and Holm writes no wiping code of its own.

The `windows` row with `any` lists no API modules: each module is a Cargo feature, added in the commit that adds the call
that needs it (the calls are named in `platform-windows.md`).

A test reads JSON vectors under `tests/data/` with the reader of `holm-base`; no crate needs a `(dev)` entry for `serde_json` for that.
`holm (dev)` is for the `interop` test module of `ci.md`, which reads and writes JSON lines.

The toolkit rows (`vello_cpu`, `tiny-skia`, `skia-safe`) are open until the prototype decides (architecture 5.5). After the
decision the losing rows are deleted in the same commit that removes the crate. Rows marked "not read" have no version
yet; the first commit that adds them writes the version and the date it was read. A further test helper crate gets its row
with `(dev)` in the commit that first needs it.

### Table F1: forbidden in the whole tree

The checker walks the resolved tree of each listed own crate, normal and build edges, on both targets. A path that goes
through a crate of `Allowed below` is not followed for that row. In `Not reachable from`, `*` is every own crate, `xtask`
included.

| Outside crates | Not reachable from | Except | Allowed below | Notes |
| --- | --- | --- | --- | --- |
| `windows`, `windows-sys`, `windows-core`, `x11rb`, `zbus`, `winit`, `accesskit_winit`, `ureq`, `rustls`, `tungstenite`, `parley`, `vello_cpu`, `tiny-skia`, `skia-safe`, `taffy` | core, base, data, wire, crypto, tools, social, account, view, platform, update, media | — | — | the core tree |
| `tokio`, `async-std`, `smol` | * | platform-linux, ui, holm | — | architecture 3.6; those three are exempt, O1 refuses a direct dependency, so it comes only through `zbus` or the toolkit |
| `ring`, `openssl`, `openssl-sys`, `native-tls` | * | — | — | one library for cryptography (architecture 8.4) |
| `p256`, `aes-gcm`, `hkdf`, `hmac`, `pbkdf2`, `sha2`, `aes`, `cbc`, `ed25519-dalek` | * | — | — | until architecture 8.4 switches to its alternative; then only `holm-crypto`, and `aws-lc-rs` leaves it |
| `sha1` | * | — | tungstenite | the WebSocket handshake needs it; it protects nothing. Same later rule as the row above |
| `libpulse-binding`, `libpulse-sys`, `rusqlite`, `libsqlite3-sys`, `softbuffer` | * | — | — | a missing system library must hide a feature, not stop the program (architecture 6.3, 5.4) |
| `aws-lc-rs`, `aws-lc-sys` | * | crypto | crypto, rustls, rustls-webpki | a direct dependency is already refused by O1 (conflict 1); `rustls-webpki` reaches it through its `aws-lc-rs` feature (planner, 2026-12-31) |

### Table D1: crates that may be in the tree in two versions

Each row is a second version that an outside crate forces. `deny.toml` skips exactly these; a row is added only with the
planner's word, and goes when the crate named in `Pulled in by` follows. Holm's own crates name each outside crate in one
version only (O1). `fontique` (through `parley`) asks for `windows` 0.62.2 (architecture 2.4). That version is reached only
through `fontique` and `accesskit_windows` (through `accesskit_winit` 0.34.3, which asks for the same 0.62; planner,
2027-01-02): in the walk of step 5, a `windows` version outside the compatible range of O1's, reached from an own
crate by a path without `fontique` or `accesskit_windows`, is `forbidden in tree`. The other rows are expected from the toolkit and were not built (see *Guesses*).

| Crate | Pulled in by | Notes |
| --- | --- | --- |
| `windows` | fontique, accesskit_windows |  |
| `windows-core` | fontique, accesskit_windows | part of the `windows` family |
| `windows-result` | fontique, accesskit_windows | part of the `windows` family |
| `windows-strings` | fontique, accesskit_windows | part of the `windows` family |
| `windows-collections` | fontique | part of the `windows` family (0.3.2) |
| `windows-future` | fontique | part of the `windows` family (0.3.2) |
| `windows-numerics` | fontique | part of the `windows` family (0.3.1) |
| `windows-sys` | winit, socket2, rustls-platform-verifier, zbus | 0.61 through `socket2` and `rustls-platform-verifier`, 0.101 through `zbus` 6 (its Windows half, never built for Holm's Windows program; `cargo deny` checks every target) |
| `windows-link` | windows-sys | `windows-sys` 0.61 (through `socket2` and `rustls-platform-verifier`) asks for 0.2; O1's `windows` 0.101 asks for 0.100. Kept over moving O1 to `windows` 0.62, which would undo the backends' API (planner, 2027-01-01); goes when `windows-sys` moves to the `windows-link` of O1's `windows` |
| `x11rb` | winit | winit 0.30 asks for an older `x11rb` than O1 |
| `x11rb-protocol` | winit | with `x11rb` |
| `rustix` | winit | the same for `rustix` |
| `linux-raw-sys` | winit | with `rustix` |
| `libloading` | winit, fontique | 0.8.9 through `dlib` (`xkbcommon-dl`, fontconfig); O1 names 0.9 |
| `syn` | fontique, winit, zip | 2.0.119 for `windows-implement`, `windows-interface` (the `windows` 0.62 family), `thiserror-impl` 1 and `zeroize_derive` (through `zip` 9); the rest of the tree is on 3 |
| `thiserror` | winit | 1.0.69 through `calloop` (x11 backend); O1 names 2 |
| `thiserror-impl` | winit | with `thiserror` |

### Table L1: licences

The repository is under Apache 2.0, and the release packages carry one program with everything linked in. `cargo-deny`
allows the licences of this table. Every other licence, GPL, LGPL and AGPL included, fails the build. A crate with no
licence field fails.

| Allowed | Notes |
| --- | --- |
| `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `MPL-2.0`, `OpenSSL`, `CC0-1.0`, `IJG` | `MPL-2.0` is file-level; no change to our files. `IJG` only for `jpeg-encoder` (planner, 2027-01-02): permissive, it asks that the documentation say the program uses work of the Independent JPEG Group, so its text goes into the release licence files (`assets.toml`) |

`cargo-deny` also fails on any advisory of the RustSec database for a crate in `Cargo.lock`, unmaintained ones included, on a
yanked version, and on two versions of one crate that is not in table D1. Development dependencies count: `deny.toml`
does not exclude them.

### Table M1: the rule for modules

Modules inside one crate can form circles; the compiler allows it (architecture 2.4). For `holm-tools`, `holm-social` and
`holm-core` the rule is:

1. Each **area** is one folder (never a single file) directly under `src/`, with one public file `mod.rs`. Other files of the folder are private
   (`mod`, not `pub mod`). Another folder reaches the area only through names that `mod.rs` makes public.
2. A **shared** folder or single file is named in column `Shared`. Every area may use it; it uses no area.
3. Which area may use which. An area uses itself, the shared names of its crate and what `Extra uses` lists, nothing else.

| Crate | Areas | Shared | Extra uses |
| --- | --- | --- | --- |
| `holm-tools` | calculator, notes, reminders, timers, clipboard, weather, lyrics, messengers, downloads, ai_usage, achievements, screenshots, authenticator, focumon, dictation, search, quiet, vpn, picker, shelf, clock | common | — |
| `holm-social` | friends, chat, beam, calls | common, inbox, pacing | *>friends |
| `holm-core` | system, overlay, look, media, notify, tools, outside, ai, hub, data, relay, friends, chat, beam, calls, account, update | common, facts, scheduler | — |

   One tool never uses another (architecture 2.2). Send later is part of `beam` (`transfer.md`). `door` (`friends.md`) is a
   function of `inbox`: what it needs of the friends area (friends' keys, blocked keys, own device ids) is passed in as
   values of types from `holm-data`, `holm-wire` or `inbox`; the gate's numbers and counters are in `pacing`. Streams and
   calls are one area, `calls` (`streams-and-calls.md`). The areas of `holm-core` are those of `events-and-effects.md`, in lower case. The silence table is a
   private file of `overlay`; the winter generator is a private file of `look`. The pure functions of the picker window
   (magnifier place, pixel read, arrow moves) are in `holm-view`.
4. **Root files** are the files directly under `src/` that no column names: `lib.rs`, the top message types, `TimerKey`,
   the dispatch over the fact table, the clipboard order and the cleaning of intent texts. They may use anything in the
   crate. An area names nothing in them: it returns its own types and `lib.rs` wraps them. So `facts` holds only the `Fact`
   type and the table of which area hears which fact (by an area id of its own), and `scheduler` is generic over the key.
   Each area's events and effects, disk and job ones included, are enums in the area's own folder; a payload type that
   several areas need comes from a lower crate or a shared folder. The program's `route.rs` turns them into worker requests.
5. The checker removes comments and string literals from each file of an area or shared name, test modules included, and
   reads every `crate::<name>` path, every name in a grouped `use crate::{…}` (nested braces included) and every `super::`
   path that leaves the folder. A path leaves when it has more `super` parts than its place is deep: `mod.rs` or a shared
   single file is 0, another file of the folder 1, a file one folder further down 1 for that folder's `mod.rs` and 2 for
   its other files (the depth of its module path below the area), each inline `mod … {` adds 1 (so `use super::*` in a test module stays
   inside). The name after the last `super` is then read like `crate::<name>`. Other ways to reach the crate root
   (`use crate as …`, `self as` in a group, `extern crate self`) are findings. A `<name>` that is not allowed, a root name
   included, and any area used by a shared name, is `area uses area`. A folder under `src/` that no column names is
   `unknown folder`, and so is an area written as a single file (`src/<area>.rs`). That the other files of an area are
   private (`mod`, not `pub mod`) is not checked here; review holds it. A circle among shared names, or one made by `Extra uses`, is `module circle`. It is a text check (about 100 lines, architecture 2.4); a `use` built by a macro escapes it, so macros that
   name paths of another area are not allowed.
6. A new area is a new entry here in the same commit.

### How the check runs

1. Run `cargo metadata` for the Windows target. Read the own crates (workspace members) and their direct dependencies with
   their kinds and targets.
2. Read tables E1, O1, F1 and M1 (D1 and L1 are read by a test, *Tests*) from this file. A table that cannot be read (missing, wrong columns, a cell word not defined) is a finding
   `table unreadable` and ends the check with 1: an unreadable table never counts as "no rules".
3. Compare own-crate edges with E1 in both directions.
4. Compare the direct outside dependencies of each own crate with O1, with `Version`, `Default`, `Features` and the
   target section (*How the tables are read*). A dependency in a row but not yet used by the crate is no finding.
5. Walk the resolved tree for F1 and for the `windows` rule above table D1.
6. Read the area folders for M1.
7. Repeat steps 1 and 3 to 5 for the Linux target.
8. Print every finding once, sorted by crate, with ` (windows)` or ` (linux)` added if only one target has it; exit 1 if there is one, else 0. The check never stops at the first finding.

## When something goes wrong

| Step | What can fail | What the developer sees | What happens |
| --- | --- | --- | --- |
| 1, 7 | `cargo metadata` fails (a crate not fetched, `Cargo.lock` out of date, broken `Cargo.toml`) | its message, then `xtask edges: metadata failed` | exit 1; CI shows the job red; nothing is assumed |
| 2 | this file changed its table form | `table unreadable: E1` | exit 1 |
| 3 | an edge was added in code only | `holm-core: extra edge: holm-net (normal)` | exit 1 until this file or the code changes |
| 3 | an edge in E1 is no longer declared | `holm-tools: missing edge: holm-data (normal)` | exit 1; the table is corrected in the same commit |
| 4 | a new outside crate or feature | `holm-view: outside crate not allowed: image` | exit 1 |
| 5 | an update of an outside crate pulls a forbidden one | `holm-core: forbidden in tree: windows (via …)` with the path | exit 1; the update is not taken, or the planner changes F1 |
| 6 | a circle between areas | `holm-social: area uses area: chat -> beam` | exit 1 |
| deny | a licence, an advisory, two versions | `cargo-deny` report | exit 1; an advisory that does not touch our use may get an entry in `deny.toml` with `reason = "<why>; until <YYYY-MM-DD>"`, the date one release ahead, and the planner names it in the release notes; after that date the `deny.toml` test (*Tests*) fails |

Nothing here runs in the user's program; the user never sees these messages.

## Limits

| What | Limit | Reason |
| --- | --- | --- |
| Own crates | 16 libraries, 1 program, `xtask` | architecture 2.1 |
| Levels | 0 to 5 | rule 1 above |
| Development edges between own crates | 0 | Cargo allows a circle through them (architecture 2.4) |
| Versions of one outside crate in the workspace's tree, development dependencies included | 1, except the rows of D1 | architecture 2.4, conflict 4 |
| Compiler | 1.100.1, pinned | architecture 2.5; `parley` needs at least 1.96 |
| Time of the check | under 30 s in CI, besides `cargo metadata` | it runs on every push on both systems (architecture 10.3) |
| Size of the module checker | about 100 lines | architecture 2.4 |

## Windows and Linux

- Both targets are checked on both systems: the Windows job reads the Linux metadata too and the other way round, because
  `cargo metadata --filter-platform` needs no compiler for the other system.
- **Windows only:** `windows`, `winresource`, `aws-lc-rs` with `prebuilt-nasm`; the release build uses the static C runtime
  (`+crt-static`, set in `.cargo/config.toml` at the root under `[target.x86_64-pc-windows-msvc]`, so developer and CI
  builds are alike; no job sets `RUSTFLAGS`, which would replace it), because the old updater accepts no program that needs `vcruntime140.dll` (architecture 5.4). A crate
  whose build script cannot honour the static C runtime cannot be added. `holm.exe` is also linked with the argument
  `/DEPENDENTLOADFLAG:0x800` (`platform-windows.md`, WIN-052), which the build script of `holm` passes with
  `cargo:rustc-link-arg-bins`.
- **Linux only:** `x11rb`, `zbus`, `rustix`; `winit` with X11 only, because the overlay runs under XWayland (architecture
  6.3). libpulse and SQLite are loaded at run time with `libloading`, never linked, so a missing library hides a feature.
  The release build links against glibc 2.31 at most (architecture 10.3).
- A crate that is needed on one system only is named under a `cfg` target section, never switched off at run time.
- Nothing is hidden for the user by this document; hiding is the work of the capabilities (architecture 6.2).

## Tests

| Test | Proves | Runs |
| --- | --- | --- |
| `xtask edges` on the real workspace | E1, O1, F1, M1 hold | CI, both systems, every push (architecture 10.3) |
| Unit tests of `xtask` with small fake metadata files: one extra edge, one missing edge, one development edge, one forbidden crate three levels deep, one feature not allowed, one member without a row, one row without a member, a second `windows` version reached without `fontique`, one area that uses another, one unknown folder, one unreadable table | each finding kind is found and named, and every check runs to the end | CI, both systems |
| A test that reads E1 and checks that every edge goes from a higher level to a lower one (by any number of levels) | rule 1 | CI |
| A test that reads this file: all six tables parse | *How the tables are read* | CI |
| A test in `xtask` that reads L1, D1 and `deny.toml` as text: the `allow` names are exactly L1, every `skip` entry names a D1 crate with an exact version, and every advisory exception has a `reason` with a date that is not past | the two lists do not drift, and no exception stays for ever | CI, both systems |
| `cargo deny check` | L1, advisories, duplicate versions | CI, Linux (architecture 10.1) |
| Release build of both targets | static C runtime on Windows, glibc 2.31 on Linux, both backends only on their system | CI, release job |

No part needs a real device or desktop.

## Not in this document

- **Neighbours:** `docs/architecture.md` chapter 2 (why these borders), `ci.md` (the jobs that run the check), `crypto.md`
  (which functions of `aws-lc-rs` are used), `prototype.md` (which toolkit row stays), `platform-windows.md` and
  `platform-linux.md` (which system calls and which `windows` API modules).
- **Conflicts 1, 3, 4 and 5** at the top wait for the planner; conflict 2 is settled there.
- `holm-core` uses `holm-update` because the core holds `Offer`, `CheckVerdict`, `InstallError`, `VerifiedPackage` and `Plan`,
  whose only constructors are in `holm-update` (architecture 8.5). `update` is level 2 and `core` level 4, so the graph stays acyclic.
- Groups are a private folder of the `chat` area, not an area of their own.
- **Guesses**, each to be confirmed:
  - The feature names in O1 (for example `rustls-no-provider` of `ureq`, the `x11rb` extension names, `rustix` modules) were
    not read from the crates' current documentation; the first build corrects them here.
  - `raw-window-handle`, `cargo_metadata`, `libc`, `windows-core`, `socket2`, `image-webp` and `zune-bmp` have no version read.
  - That `socket2` is still maintained was not checked.
  - Whether `accesskit_winit` pulls its own `windows` version on Windows was not checked. If it does, the `windows` rule
    above table D1 fails until the planner names that path there.
  - `zune-bmp` is the choice for BMP covers (one small decoder, the family of `zune-jpeg`); that it is maintained and reads
    every BMP that 2.10.1 shows was not checked.
  - Which crates of the real tree pull `sha1`, `sha2`, `windows-sys` or a second version of one crate is not known; the
    rows of D1 are expectations. The first build shows it, and a row changes only with the planner's word.
  - Settled 2026-12-31 (package 0.6): `rustls-platform-verifier` uses `rustls-webpki` directly on Linux, which reaches
    `aws-lc-rs`; F1 allows it below `rustls-webpki`. `ring` stays forbidden everywhere. The checker follows only edges
    that cargo builds (an optional dependency whose feature is off is not an edge); `ring` listed by `cargo metadata` for
    `rustls-webpki` with its `ring` feature off is not in the tree. If `ring` is ever built, F1 fails.
  - The licence list L1 was not checked against the actual tree; a certificate-list crate under a licence not in L1 would
    fail the build and is then the planner's decision.
- **Left open on purpose:** whether a second set of crypto crates enters for suite 2 (architecture 8.6, owner's decision).
