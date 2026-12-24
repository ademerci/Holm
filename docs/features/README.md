# Feature catalogue: how the area chapters are written

`docs/features.md` is the index of every feature. The full text of each feature is in one
chapter per area, `docs/features/<area>.md`. The chapters are the **authoritative list of what
the Rust Holm must do**. They are written for people and agents who never see the old C# code.

A chapter is made from the Phase 1 material in `docs/analysis/` (raw, not for goldfish, and
private: kept only on the planner's machine, never pushed, see `docs/status.md`):

- the area file (`docs/analysis/<area>.md`), including its `## Verification` and
  `## Second verification` sections where present (corrections there win over older text);
- `delta-2.10.1.md`: what 2.10.0 and 2.10.1 changed (the rewrite targets 2.10.1; the table
  "Which area file this changes" names the area);
- the five second-pass files (`second-pass-changelog.md` P2C, `-strings.md` P2S,
  `-settings.md` P2T, `-tests.md` P2X, `-coverage.md` P2F): blocks and sentences that name this
  area's prefix or one of its feature IDs (`MISSING`, `PARTLY <ID>`, `CONTRADICTS <ID>`, seams,
  dead code, lost behaviours).

## Rules

- Describe **what** the user or another device observes, never how the old code is built. No C#
  class, method or file names in Behaviour, Edge cases or Acceptance. (Setting names as stored in
  `settings.json`, wire field names, file names, URLs and constants are part of the behaviour and
  stay.)
- Keep every existing feature ID. New features from the delta and the second pass get the next
  free number in the area's prefix; their origin goes into *Source*. One behaviour found by
  several second-pass agents becomes one feature, with all origins listed.
- Fold `PARTLY` additions into the feature they complete (as edge cases or acceptance criteria).
  Before adding one, check the area file as it is now: a verifier may already have added it.
- Where a second-pass file contradicts the area file, read both and the cited evidence
  (`path:line` in the old repo, the main checkout `..\Holm` beside this folder, read only; 2.10.1 via
  `MSYS_NO_PATHCONV=1 git -C "<old repo>" show origin/main:<path>`) and write what the code does.
- Nothing is dropped. What looks unnecessary, dead, or broken is marked in *Status* and listed
  under *Owner decisions*; the owner decides.
- A text marked *proposal* and every default in an *Owner decisions* table is what gets built, until the owner
  says otherwise. Rows that begin with "Decided by the planner" had no default, or defaults that disagreed; their reasons are in
  `docs/open-decisions.md`.
- A chapter specifies the new app. Old behaviour is named as far as a builder or the owner needs
  it: for compatibility, or because the user will notice a change. How a released version can be
  made to fail by someone else is not written in these files; the requirement for the new app is.
- Old defects: write the feature as it should work (the acceptance criteria state the intended
  behaviour), and state the old behaviour in one line under *Old behaviour*. The planner's default,
  to be confirmed by the owner: defects that lose data, fail silently or mislead the user are
  fixed; anything another Holm, the relay or a file on disk can observe stays compatible.
- Do not copy the *Compatibility contract*, *Persisted data*, *Limits* or *Network endpoints*
  sections. They become specification documents in Phase 2. Refer to them in *Source*; put a
  limit or constant into a feature only where the user observes it.
- Rules of `docs/analysis/README.md` apply (old repo read only, nothing built or run, no real
  user data, no secrets, do not commit). Write only your one chapter file.

## Chapter format

```markdown
# <Area name> (<PREFIX>)

One paragraph: what this area is for, seen by the user. Then one line: `Features: <n>
(<k> from the delta or the second pass). Owner decisions: <m>.`

## Features

### <PREFIX>-001 <short name>
- **Behaviour:** …
- **Edge cases:** …
- **Platform:** Windows / Linux / both; what differs; what is hidden where unsupported.
- **Acceptance:** "Given … when … then …" (one or more, observable and testable).
- **Old behaviour:** only if the old app differs from the above (defect or gap); else leave out.
- **Status:** one of
  `keep` |
  `keep, fix` (an old defect is corrected; say which) |
  `restore?` (promised by the changelog or present before the Avalonia move, missing in 2.10.1) |
  `unnecessary?` (dead, unreachable, duplicated, experimental; say why) |
  `decide` (a product or security question for the owner).
- **Source:** `analysis/<file>.md <ID>` and any of `DLT-…`, `P2C-…`, `P2S-…`, `P2T-…`, `P2X-…`,
  `P2F-…`; old tests that pin it (`TestClass.Method`).

## Cross-area behaviour
Seams where this area meets another (one line each: what happens, which other feature ID).

## Owner decisions
| ID | Question | Options | Planner's default |
(one row per feature whose Status is not `keep`; plain questions a non-programmer can answer)

## Not carried over
Dead code and removed behaviour of the old app that this chapter deliberately has no feature
for, with the reason (one line each). The owner can ask for any of it back.
```

## What you return to the caller

At most 10 lines: number of features (how many new), number of owner decisions, which second-pass
and delta IDs you folded in or turned into features (list the IDs), contradictions you settled
and how, and anything you could not place.
