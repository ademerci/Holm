# Crates: edges, outside crates and the rule for modules

Conflicts for the planner (each is also named under *Not in this document*):

1. `docs/architecture.md` 2.1 says `holm-crypto` is "the only crate that calls cryptography", and 8.4 makes `aws-lc-rs`
   the one library for it. TLS in `holm-net` goes through `rustls`, which calls `aws-lc-rs` itself. This document allows
   `aws-lc-rs` in the tree of `holm-net` only below `rustls`, and forbids a direct dependency (rule O3). The planner decides
   whether that reading is meant.
2. Architecture 2.1 lists `holm-social` as "must never depend on: `crypto` calls by itself". Settled: a crate without a
   direct edge to `holm-crypto` may use what a direct dependency re-exports or wraps: `holm-social` and `holm-net` through
   `holm-wire`; `holm-core` and `holm-tools` through `holm-data` (the `Identity` type, `totp`). `holm-data` has no edge to
   `holm-platform`; the program `holm` hands it the system seal as a function. The edge check forbids the direct edge.
3. Architecture 2.4 says the forbidden list holds for "`holm-core` or anything below it". "Below" also contains
   `holm-platform`, but both backends depend on `holm-platform` and must use `windows`, `x11rb` and `zbus`. This document
   reads "below" as "the crates `holm-core` depends on", which is the only reading that can pass (table F1).

## Purpose

This document is the one list of which own crate may use which other own crate and which outside crate, with the version of
every outside crate. A developer adds a dependency here first, and CI refuses a build whose crates do anything this list does
not allow. The user has a smaller, safer program on both systems, because no part reaches a library it has no business with.

## Features

This document owns no feature. It serves the rules of `docs/architecture.md` chapter 2, rule R8 ("no own cryptography") of
the onboarding brief, and the build rows of architecture 10.3.

## State

- **The edge table** (section *Steps*, table E1) and the outside crate tables (O1, F1) in this file are the only state.
  They live in the repository and change only in a commit that changes `Cargo.toml` files in the same way.
- **`Cargo.lock`** is committed. It holds the exact versions in use; the versions in table O1 are the lowest allowed and
  the ones that were read on crates.io on 2026-12-22 (architecture 2.5).
- **`deny.toml`** at the root holds the licence list (L1) and the exceptions named here, nothing else.
- The compiler version is pinned in `rust-toolchain.toml`: 1.100.1.
- Nothing is kept while the app runs; this document has no run-time state.

## Inputs and outputs

The checker is `xtask edges`, a developer command (architecture 2.1: not part of the app, nothing depends on it).

| In | Out |
| --- | --- |
| `cargo metadata --format-version 1` for the whole workspace, once per target: `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` | exit code 0, or 1 with one line per finding |
| The tables E1, O1, F1 and M1 of this file, read from the markdown text | the same |
| The `use` and `mod` lines of the area folders of `holm-tools`, `holm-social`, `holm-core` | the same |
| `deny.toml`, read by `cargo-deny` 0.22.3 | its own report |

A finding line has the form `<crate>: <kind>: <text>`, for example `holm-core: extra edge: holm-net (normal)`. The kinds
are `extra edge`, `missing edge`, `outside crate not allowed`, `forbidden in tree`, `module circle`, `area uses area`,
`table unreadable`.

## Steps

### Table E1: edges between own crates

Kinds: N normal, B build, D development. A cell lists the own crates the row's crate names in its `Cargo.toml` for that kind,
without the prefix `holm-`. "—" means none. Every edge not in this table is an error; every edge in it that is missing is an
error as well, so the table and the code never drift apart.

| Crate | N | B | D |
| --- | --- | --- | --- |
| `holm-base` | — | — | — |
| `holm-crypto` | base | — | — |
| `holm-media` | base | — | — |
| `holm-view` | base | — | — |
| `holm-platform` | base | — | — |
| `holm-wire` | base, crypto | — | — |
| `holm-data` | base, crypto | — | — |
| `holm-update` | base, crypto | — | — |
| `holm-platform-windows` | base, platform | — | — |
| `holm-platform-linux` | base, platform | — | — |
| `holm-ui` | base, view | — | — |
| `holm-net` | base, wire | — | — |
| `holm-tools` | base, data | — | — |
| `holm-account` | base, crypto, data | — | — |
| `holm-social` | base, wire, data | — | — |
| `holm-core` | base, data, wire, tools, social, account, view, platform, update | — | — |
| `holm` | base, crypto, media, view, platform, wire, data, update, net, tools, social, account, core, platform-windows, platform-linux, ui | — | — |
| `xtask` | — | — | — |

Rules that hold beside the table:

1. **Levels.** `base` 0; `crypto`, `media`, `view`, `platform` 1; `wire`, `data`, `update`, both backends, `ui` 2; `net`,
   `tools`, `account`, `social` 3; `core` 4; `holm` 5. Every edge of every kind goes from a higher level to a lower one. A
   new crate gets a level in the same commit.
2. **Development edges** are empty on purpose: Cargo allows a circle through them. A test that needs data of another crate
   uses a file under the crate's `tests/data/` folder, never the other crate. Fake platforms come from `holm-platform`
   (`ScriptedPlatform`, `EmptyPlatform`), which is already a normal edge where it is needed.
3. **Platform edges.** `holm` names `holm-platform-windows` only under `[target.'cfg(windows)'.dependencies]` and
   `holm-platform-linux` only under `[target.'cfg(target_os = "linux")'.dependencies]`. The checker reads the edges once
   per target, so on each target exactly one backend edge exists; table E1 lists both, and the checker accepts the backend
   of the other system as missing on each target.
4. **`xtask`** depends on no own crate. It is not a member of the release build.

### Table O1: outside crates, who may name them directly, version

Only the crates listed in a row may name the outside crate in their own `Cargo.toml`. An outside crate that is in no row is
refused. Versions are the lowest allowed, with the date seen on crates.io (architecture 2.5 and 5.4); `Cargo.lock` may be
higher in the same compatible range. A change of the major part (or of the minor part below 1.0) is a change of this table.

| Outside crate | Version | Seen | May be named by | Features (others off) |
| --- | --- | --- | --- | --- |
| `thiserror` | 2.0.21 | 2026-09-23 | every own crate | default |
| `zeroize` | 1.9.2 | 2026-11-17 | `crypto`, `data`, `account` | `derive` |
| `aws-lc-rs` | 1.20.0 | 2026-12-12 | `crypto` | `prebuilt-nasm` on Windows; no `fips`, no `bindgen` |
| `serde` | 1.0.230 | 2026-12-08 | `wire`, `data`, `account`, `update`, `tools`, `view` | `derive` |
| `serde_json` | 1.0.157 | 2026-12-07 | `wire`, `data`, `account`, `update`, `tools`, `view` | `std` only; no `arbitrary_precision`, no `preserve_order` (the exact output is our own formatter, architecture 7.3) |
| `unicode-normalization` | 0.1.26 | 2026-10-16 | `base`, `crypto` | default |
| `unicode-segmentation` | 1.14.0 | 2026-12-08 | `base` | default |
| `unicode-general-category` | 1.1.0 | 2025-09-16 | `base` | default |
| `gif` | 0.14.2 | 2026-04-09 | `media` | none |
| `zune-jpeg` | 0.5.17 | 2026-12-16 | `media` | none |
| `jpeg-encoder` | 0.7.1 | 2026-07-27 | `media` | none |
| `png` | 0.18.1 | 2026-02-14 | `media` | none |
| `qrcode` | 0.15.0 | 2026-11-19 | `media` | none (no `image`) |
| `rqrr` | 0.11.0 | 2026-09-02 | `media` | none (no `img`) |
| `zip` | 9.10.0 | 2026-12-18 | `update`, `net` | `deflate` only; no `aes-crypto`, `bzip2`, `zstd`, `lzma`, `xz`, `time` |
| `rustls` | 0.23.49 | 2026-12-11 | `net` | `aws_lc_rs`, `std`, `tls12`; no `ring` |
| `rustls-platform-verifier` | 0.7.1 | 2026-09-24 | `net` | default |
| `ureq` | 3.6.0 | 2026-12-05 | `net` | `rustls-no-provider`, `json`; no `native-tls`, no default TLS provider |
| `tungstenite` | 0.30.0 | 2026-07-11 | `net` | none (TLS is our own stream) |
| `kurbo` | 0.13.2 | 2026-12-17 | `view`, `ui` | `std` |
| `windows` | 0.101.0 | 2026-11-30 | `platform-windows`, `holm` (Windows target only) | the API modules the backend lists; no others |
| `x11rb` | 0.14.0 | 2026-07-16 | `platform-linux` | `shape`, `xfixes`, `xkb`, `shm`, `randr`, `composite`; no `dl-libxcb`, no `allow-unsafe-code` beyond what `shm` needs |
| `zbus` | 5.19.0 | 2026-08-09 | `platform-linux` | default executor of `zbus`; no `tokio` |
| `rustix` | 1.1.7 | 2026-12-22 | `platform-linux`, `net` (Linux target only) | `fs`, `event`, `net`, `process` |
| `libloading` | 0.9.1 | 2026-11-13 | `platform-windows`, `platform-linux` | default |
| `raw-window-handle` | 0.6 | not read | `platform`, `ui`, `holm` | default |
| `winit` | 0.30.13 | 2026-03-02 | `ui`, `holm` | `x11` and `rwh_06` on Linux; no `wayland` |
| `parley` | 0.14.0 | 2026-12-02 | `ui` | default |
| `taffy` | 0.17.0 | 2026-12-16 | `ui` | default |
| `accesskit` | 0.25.2 | 2026-10-25 | `ui` | default |
| `accesskit_winit` | 0.34.3 | 2026-12-06 | `ui` | no `tokio`; the `async-io` executor on Linux |
| `vello_cpu` | 0.5.0 | 2026-12-07 | `ui` | `png`; candidate 1 only |
| `tiny-skia` | 0.12.0 | 2026-02-02 | `ui` | fallback of candidate 1 only |
| `skia-safe` | 0.159.0 | 2026-12-13 | `ui` | candidate 2 only, built from source with the static C runtime |
| `winresource` | 0.1.34 | 2026-10-12 | `holm` as a build dependency, Windows only | default |
| `proptest` | 1.12.0 | 2026-10-10 | every own crate, as a development dependency only | default |
| `cargo_metadata` | not read | not read | `xtask` | default |

The toolkit rows (`vello_cpu`, `tiny-skia`, `skia-safe`) are open until the prototype decides (architecture 5.5). After the
decision the losing rows are deleted in the same commit that removes the crate. Two rows marked "not read" have no version
yet; the first commit that adds them writes the version and the date it was read.

### Table F1: forbidden in the whole tree

The checker walks the resolved tree of each listed own crate, normal and build edges, on both targets.

| Outside crate | Must not be reachable from |
| --- | --- |
| `windows`, `windows-sys`, `x11rb`, `zbus`, `winit`, `accesskit_winit`, `ureq`, `rustls`, `tungstenite`, `parley`, `vello_cpu`, `tiny-skia`, `skia-safe`, `taffy` | `holm-core` and every own crate in its tree (`base`, `data`, `wire`, `crypto`, `tools`, `social`, `account`, `view`, `platform`) |
| the same list | `holm-media`, `holm-update` |
| `tokio`, `async-std`, `smol` | every own crate except `holm-platform-linux` (through `zbus` only) and `holm-ui` (through the toolkit only); architecture 3.6 |
| `ring`, `openssl`, `openssl-sys`, `native-tls` | every own crate. One library for cryptography (architecture 8.4) |
| `p256`, `aes-gcm`, `hkdf`, `hmac`, `pbkdf2`, `sha1`, `sha2`, `aes`, `cbc`, `ed25519-dalek` | every own crate, until architecture 8.4 switches to its alternative; then only `holm-crypto`, and `aws-lc-rs` leaves it |
| `libpulse-binding`, `libpulse-sys`, `rusqlite`, `libsqlite3-sys`, `softbuffer` | every own crate. Missing system libraries must hide a feature, not stop the program (architecture 6.3, 5.4) |
| `aws-lc-rs` directly | every own crate except `holm-crypto`. Indirectly only below `rustls` in `holm-net` and `holm` (conflict 1) |

Exception known in advance: `fontique` (through `parley`) asks for `windows` 0.62.2 (architecture 2.4). It may appear in the
tree of `holm-ui` and `holm` only. Two versions of `windows` are allowed in `deny.toml` for this one crate, and for no
other, until `fontique` follows.

### Table L1: licences

The repository is under Apache 2.0, and the release packages carry one program with everything linked in. `cargo-deny`
allows: `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`,
`Unicode-3.0`, `MPL-2.0` (file-level, no change to our files), `OpenSSL` and `CC0-1.0`. Every other licence, GPL, LGPL and
AGPL included, fails the build. A crate with no licence field fails.

`cargo-deny` also fails on any advisory of the RustSec database for a crate in `Cargo.lock`, on a yanked version, and on two
versions of one crate except the exception above.

### Table M1: the rule for modules

Modules inside one crate can form circles; the compiler allows it (architecture 2.4). For `holm-tools`, `holm-social` and
`holm-core` the rule is:

1. Each **area** is one folder directly under `src/`, with one public file `mod.rs`. Other files of the folder are private
   (`mod`, not `pub mod`). Another folder reaches the area only through names that `mod.rs` makes public.
2. A **shared** folder is named in the table below. Every area may use it; it uses no area.
3. Which area may use which:

| Crate | Areas | Shared folders | An area may use |
| --- | --- | --- | --- |
| `holm-tools` | one per tool: calculator, notes, reminders, timers, clipboard, weather, lyrics, messengers, downloads, ai_usage, achievements | `common` | shared folders only, never another tool (architecture 2.2) |
| `holm-social` | friends, chat, beam, send_later, streams, calls | `common`, `inbox`, `pacing` | shared folders and `friends`; no other area. `friends` uses shared folders only |
| `holm-core` | one per area of the top messages (architecture 2.6) | `common`, `facts`, `scheduler` | shared folders only. Rules between areas are the fact table in `facts` |

4. The checker reads every `use crate::<name>`, `use super::…` that leaves the folder, and `crate::<name>::` path in the
   text of each folder, builds the graph of folders and refuses a use the table does not allow, and any circle among shared
   folders. It is a text check (about 100 lines, architecture 2.4); a `use` built by a macro escapes it, so macros that
   name paths of another area are not allowed.
5. A new area is a new row entry here in the same commit.

### How the check runs

1. Run `cargo metadata` for the Windows target. Read the own crates (workspace members) and their direct dependencies with
   their kinds and targets.
2. Read tables E1, O1, F1 and M1 from this file. A table that cannot be read (missing, wrong column count) is a finding
   `table unreadable` and ends the check with 1: an unreadable table never counts as "no rules".
3. Compare own-crate edges with E1 in both directions.
4. Compare the direct outside dependencies of each own crate with O1, including the features that are switched on.
5. Walk the resolved tree for F1.
6. Read the area folders for M1.
7. Repeat steps 1 and 3 to 5 for the Linux target.
8. Print every finding, sorted by crate; exit 1 if there is one, else 0. The check never stops at the first finding.

## When something goes wrong

| Step | What can fail | What the developer sees | What happens |
| --- | --- | --- | --- |
| 1, 7 | `cargo metadata` fails (no network for the index, broken `Cargo.toml`) | its message, then `xtask edges: metadata failed` | exit 1; CI shows the job red; nothing is assumed |
| 2 | this file changed its table form | `table unreadable: E1` | exit 1 |
| 3 | an edge was added in code only | `holm-core: extra edge: holm-net (normal)` | exit 1 until this file or the code changes |
| 3 | an edge in E1 is no longer used | `holm-tools: missing edge: holm-data (normal)` | exit 1; the table is corrected in the same commit |
| 4 | a new outside crate or feature | `holm-view: outside crate not allowed: image` | exit 1 |
| 5 | an update of an outside crate pulls a forbidden one | `holm-core: forbidden in tree: windows (via …)` with the path | exit 1; the update is not taken, or the planner changes F1 |
| 6 | a circle between areas | `holm-social: area uses area: chat -> beam` | exit 1 |
| deny | a licence, an advisory, two versions | `cargo-deny` report | exit 1; an advisory that does not touch our use may get an entry in `deny.toml` with the reason and a date one release ahead, and the planner names it in the release notes |

Nothing here runs in the user's program; the user never sees these messages.

## Limits

| What | Limit | Reason |
| --- | --- | --- |
| Own crates | 16 libraries, 1 program, `xtask` | architecture 2.1 |
| Levels | 0 to 5 | rule 1 above |
| Development edges between own crates | 0 | Cargo allows a circle through them (architecture 2.4) |
| Versions of one outside crate | 1, except `windows` for `fontique` | architecture 2.4 |
| Compiler | 1.100.1, pinned | architecture 2.5; `parley` needs at least 1.96 |
| Time of the check | under 30 s in CI, besides `cargo metadata` | it runs on every push on both systems (architecture 10.3) |
| Size of the module checker | about 100 lines | architecture 2.4 |

## Windows and Linux

- Both targets are checked on both systems: the Windows job reads the Linux metadata too and the other way round, because
  `cargo metadata --filter-platform` needs no compiler for the other system.
- **Windows only:** `windows`, `winresource`, `aws-lc-rs` with `prebuilt-nasm`; the release build uses the static C runtime
  (`+crt-static`), because the old updater accepts no program that needs `vcruntime140.dll` (architecture 5.4). A crate
  whose build script cannot honour the static C runtime cannot be added.
- **Linux only:** `x11rb`, `zbus`, `rustix`; `winit` with X11 only, because the overlay runs under XWayland (architecture
  6.3). libpulse and SQLite are loaded at run time with `libloading`, never linked, so a missing library hides a feature.
  The release build links against glibc 2.31 at most (architecture 10.3).
- A crate that is needed on one system only is named under a `cfg` target section, never switched off at run time.
- Nothing is hidden for the user by this document; hiding is the work of the capabilities (architecture 6.2).

## Tests

| Test | Proves | Runs |
| --- | --- | --- |
| `xtask edges` on the real workspace | E1, O1, F1, M1 hold | CI, both systems, every push (architecture 10.3) |
| Unit tests of `xtask` with small fake metadata files: one extra edge, one missing edge, one development edge, one forbidden crate three levels deep, one feature not allowed, one area circle, one unreadable table | each finding kind is found and named, and every check runs to the end | CI, both systems |
| A test that reads E1 and checks that every edge goes one level down | rule 1 | CI |
| `cargo deny check` | L1, advisories, duplicate versions | CI, Linux (architecture 10.1) |
| Release build of both targets | static C runtime on Windows, glibc 2.31 on Linux, both backends only on their system | CI, release job |

No part needs a real device or desktop.

## Not in this document

- **Neighbours:** `docs/architecture.md` chapter 2 (why these borders), `ci.md` (the jobs that run the check), `crypto.md`
  (which functions of `aws-lc-rs` are used), `prototype.md` (which toolkit row stays), `platform-windows.md` and
  `platform-linux.md` (which system calls and which `windows` API modules).
- **Conflicts 1 and 3** at the top wait for the planner; conflict 2 is settled there.
- `holm-core` uses `holm-update` because the core holds `Offer`, `CheckVerdict`, `InstallError`, `VerifiedPackage` and `Plan`,
  whose only constructors are in `holm-update` (architecture 8.5). `update` is level 2 and `core` level 4, so the graph stays acyclic.
- Groups are a private folder of the `chat` area, not an area of their own.
- **Guesses**, each to be confirmed:
  - The feature names in O1 (for example `rustls-no-provider` of `ureq`, the `x11rb` extension names, `rustix` modules) were
    not read from the crates' current documentation; the first build corrects them here.
  - `raw-window-handle` and `cargo_metadata` have no version read.
  - `rustix` for `holm-net` on Linux is assumed for the `poll` loop of architecture 3.6; `std` has no `poll`. On Windows the
    same loop needs a `WSAPoll` call, which would put `windows-sys` into `holm-net` and is not allowed by O1 yet.
  - `holm-net` naming `zip` is assumed for folders in Beam (architecture 2.5 "folders in Beam"); it may belong in `holm-social`.
  - The area names of M1 for `holm-social` and `holm-core`, and the right of social areas to use `friends`, are taken from
    architecture 2.2 and 2.6, not from a finished design.
  - The licence list L1 was not checked against the actual tree.
- **Left open on purpose:** whether a second set of crypto crates enters for suite 2 (architecture 8.6, owner's decision).
