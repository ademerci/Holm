# Findings of package 2.7 (account sync)

Builder: Claude. Crate: `holm-account`. Branch `feature/rust-pkg-2-7`.

## Built

- `wire`: every request and answer of `formats-account.md` 4 (Q1 to Q22 tested), path check, preconditions,
  error codes and texts, size limits of section 6 (W6, T26).
- `section`: the five sections of 5 with raw texts (P1, H1, G1, G2, A1, F1, I1, I1F, J-*, W1 to W8, T1, T2, V1,
  N1, G-ok, G-no, G-jpg, M1 tested); picture check 5.6; profile hash; identity fingerprint.
- `file`: `account.json` of 7 (AJ1 to AJ5 tested); unknown top-level members kept.
- `merge`: the pure merge M0 to M4 and I2 (`decide`), table-driven tests T11, T13, T14, T15, T16, T25, T28 parts,
  T20, and a property test of two computers syncing through the fake with sealing (T10 convergence, nothing
  rewritten when nothing changed, T26 sizes).
- `fake`: the account fake of `ci.md` (documents, preconditions, rules of 6, hand-written error answers).

## Gaps (for the planner)

1. **Server check not reachable.** `crates.md` puts `check_server` (`formats-identity.md` 6.4) in `holm-base`, but it
   lives in `holm-net` (`dialler/addr.rs`), which `holm-account` may not use. The section readers take the check as a
   parameter; tests use a stand-in. Move `check_server` to `holm-base` (another package's crate, so not done here).
2. **The area's state tables are not built.** S1 to S8, P, A, B, O, D, U, J and the timers belong to area `Account`
   in `holm-core` (`crates/holm-core/src/account`), which is not this package's crate, and its events and effects are
   still proposals (conflict 1). T1 to T9, T12, T17, T18, T21 to T24, T27 need that area, the account job of the
   program crate and the disk thread. Needs its own package.
3. **Reference data.** T4, T5, T19 (2.10.1 fixtures byte-identical), and "one following 2.10.1's rules" in the
   property test need the *reference data* job of `ci.md`; the second computer here follows the new rules.
4. **`Account::FriendsMerged.tell`** (friends to send "added you" after *Keep*, I4) is not computed by `merge`: it
   needs the fetch before I2 and the friends area; left to the area.
5. **Duplicate entries whose members are taken from a later entry** are rewritten (5.4 says merged duplicates take
   each member's raw text from its entry; done), but whether duplicates alone cause a write was read as "no" only when
   no other difference exists; a merged duplicate is always rewritten when the section is written.
6. `holm-data` is a declared edge but not used yet (cargo warns "unused dependency"); the merge uses its own input
   types because `holm-data` has no friends or profile types (conflict 4).
