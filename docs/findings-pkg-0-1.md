# Findings of package 0.1 (workspace, edge check, CI skeleton)

Gaps and readings of `crates.md` and `ci.md` that the builder did not guess beyond what is written here.
Each waits for the planner.

1. **Folder layout of the workspace.** Neither document says where the crates live. Built: `crates/<name>/` for
   the 16 libraries and `holm`, `xtask/` at the root. Moving them later changes only the root `Cargo.toml`.
2. **Finding kind for other ways to the crate root.** M1 rule 5 says `use crate as …`, `self as` in a group and
   `extern crate self` "are findings" but names no kind. Built: `area uses area`, with the text
   `<area> -> crate root (<what>)`. A `*` directly after `crate::` or a leaving `super::` is treated the same.
3. **Text of the finding lines beyond the examples.** Only `extra edge: holm-net (normal)` and
   `outside crate not allowed: ureq (feature gzip)` are given. Built: the kind of a development edge is written
   `development`; an edge in the wrong target section adds the section (`(normal, no target section)`); a wrong
   outside dependency names the first difference: `kind …`, `target …`, `version <req>`, `default on|off`,
   `feature <name>` or `feature missing <names>`; `missing crate` and `unknown crate` carry a short fixed text.
4. **F1 findings per own crate.** The walk is done from every own crate the row names, so one forbidden crate
   deep in the tree gives one line per own crate above it (each with its own shortest path).
5. **The `windows` rule above D1** is checked from every workspace member (`xtask` included) with `fontique`
   never followed. "Compatible range" is read as Cargo's: same major part, or same minor part below 1.0, and not
   lower than O1's version.
6. **`cargo_metadata` row of O1** had no version. Written into `crates.md`? Not done: the builder does not edit the
   design document. The version used is 0.23.1 (crates.io, 2025-11-12); the planner writes it and the date into O1.
7. **Network cut on Windows (`netcut.ps1`).** `ci.md` N2 names "the programs of the runner agent" without a path.
   Built: the paths of the running `Runner.Listener` and `Runner.Worker` processes, read at the start of the step.
8. **Gate jobs that cannot run yet.** Table J says such a job "is red and says so". This package adds `check`,
   `deny`, `build` and `test builds` only, and no red placeholder for *selftest*, *compare*, *package*, *measure*,
   *interop* and *update-test*: a red job on every push would hide every other result until wave 4. The planner
   decides whether placeholders are wanted.
9. **Cargo's `unused_dependencies` warnings.** The empty crates declare every E1 edge (the table requires it), so
   cargo 1.100 warns about unused dependencies on each build. They are not compiler lints and do not fail
   `clippy -D warnings`; they go away as the packages fill the crates.
10. **Linux build container.** B2 pins `ubuntu:20.04` by digest; the digest used is the one Docker Hub showed on
    2026-12-31 (`sha256:8feb4d8c…`). The compiler comes from `rust-toolchain.toml` through rustup inside the
    container.
