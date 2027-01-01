# Findings of package 2.8 (own updater)

Built: the Judge of `update.md` in `crates/holm-update` (the one crate of this package in `waves.md`):

- `judge` and `redirect_target`: `formats-update.md` 4 *Check* steps 1 to 11 plus the signature asset of A.6, the redirect
  rule of 2.3, rows of T2.
- `sig`: the signature line and message of E.7, verified through `holm_crypto::verify_release`; the two keys are a parameter;
  `update-test` feature with test public keys; a release build (`HOLM_BUILD=release`) fails to compile while a key is all
  zero or with `update-test`.
- `DownloadCheck`, `package::unpack_program`, `pe`, `verify_program`, `check_staged`: C.2, C.4 and C.7 (length, digest,
  central-directory walk, archive rules, CRC, our own PE and version-resource reader, block `040904B0` only).
- `plan`: `Id`, S3 paths, `Plan::new` / `Plan::read` / `to_json` (S5, 16 KiB).
- `helper`: the phases of D as pure functions (T4, T6).
- `cleanup`: the names and rules of H and T7, `error.txt` reading.
- `version`: tag pattern, build version, `VS_FIXEDFILEINFO` numbers, the label of G.

Tests (`crates/holm-update/src/tests.rs`, both systems, no network, test keys only): U1 (T1 to T14, 5.2, R1 to R18,
signature asset missing / doubled / misnamed, running version), U2 (Z1 built byte for byte to its SHA-256, Z2 to Z27,
D1 to D4, P1 to P9, H1 to H11), U3, U11 (staged and helper parts), U14, U15 (names and T7 rules), U17, and the ignored
`release_signature` of `ci.md` R5.

## Gaps for the planner

1. **`zip` cannot be used by `holm-update`.** `crates.md` O1 lets `holm-update` name `zip` 9.10.0 (deflate) for unpacking,
   but `zip` depends on `windows-sys` on Windows unconditionally, and the *core tree* row forbids `windows-sys` in
   `holm-update`'s tree (`xtask edges`: "forbidden in tree: windows-sys (via holm-update -> zip -> windows-sys)", also for
   `holm-core`). Neither check was weakened: `holm-update` has its own small Deflate reader and CRC-32
   (`src/inflate.rs`, tested with zlib-made streams). The planner may prefer a table change (e.g. `miniz_oxide` for
   `update`), or keep this; the `zip` row's "update" can then go.
2. **Not built in this package because the crates are not 2.8's** (`waves.md` names only `holm-update`):
   - the *Update state* area in `holm-core` (S2, A.1 to A.8, B, C.1, C.5, C.9, C.10, T1, T5) and its tests U4 to U7,
     U9, U12; the `UpdateView` (`view-models.md`);
   - the *Update job* and the Windows *helper* actions in the program crate `holm` (C.3 to C.9, D, H), their tests U8,
     U10, U16, W1 to W4, and the `update-test` hooks of the program;
   - autostart (F, U13): `platform-windows.md` / `platform-linux.md` F.1;
   - the release side (E, U29 to U31, 5.4 packages): `ci.md`, package 4.2.
   Whoever builds these calls the Judge built here; the planner should name a package (or extend 2.8) for the core area
   and the job.
3. **Test keys.** `update.md` U3 says the vectors are made "by the vector job of `crypto.md`". No such job exists yet; the
   two signature lines in the tests were made once with OpenSSL 3 (E.7's commands) from two throwaway test keys whose
   private halves are not in the repository. Only the public halves are committed (`src/test_keys.rs`).
4. **Built-in release keys are all zero** (S4: the owner makes them). Until then a release build fails to compile, as S4
   asks; a dev build has zero keys and refuses every signature, so it never installs.
5. **U2 "the seven packages of 5.4"** need the empty program of `tools/fakes/versions/` built by CI; the verifier's
   judgement of the same faults is tested on in-memory programs (`ProductName` `holm`, no `FileVersion`, console
   subsystem, `a.dll`, `LICENSE-MIT`, other version). I1 (program folder is a junction) is the job's check (C.6) and
   is not built.
6. **Doc question, D.1 / S5.** "every path of the exact form of S3 with the plan's `Id`, `T` and `B` in the folder of
   `P`": `Plan::read` also requires `Program` to be absolute and valid UTF-8 (the JSON text). A program path that is not
   valid Unicode on Linux/Windows cannot be written into `plan.json` with the default encoder; the doc does not say what
   the `Stage` job does then (here: `Plan::new` refuses, which is T3 row 8).
7. **Doc question, T6 `Report`.** Row 5 after a failed compare (D.11) starts nothing; T4 row 5 "What happens: D.11"
   does not say whether a box is still shown. Here it is (rows 3 to 6 always show one).
