# Reviewing a chapter of the feature catalogue

For an independent reviewer (a fresh agent that did not write the chapter). The seven chapters
with a compatibility contract were reviewed on 2026-12-22 and each had 15 to 45 % of the checked
statements missing or inexact, so expect findings.

Read first: `docs/features/README.md` (rules and format) and `docs/analysis/README.md` (hard
rules: the old repo, the main checkout `..\Holm` beside this folder, is read only; no real user
data; no secrets; never contact a live service; do not commit). You may read code and run
text-only scripts; do not build or run Holm. Scratch files go into a subfolder of the scratchpad
named after your chapter and nowhere else: on 2026-12-22 one reviewer ran another's `edit.py`.

## What to check

1. **Nothing lost.** For every feature block of `docs/analysis/<area>.md` (and its `## Verification`
   sections, which win over older text): are its behaviour, its edge cases, its numbers and its
   platform differences in the chapter? Byte-exact layouts are deliberately left out; everything a
   user, another Holm, the system or a file on disk can observe is not.
2. **Right.** Where chapter and analysis differ, or a statement is marked "derived", "inferred" or
   "from reading", or looks doubtful, read the code (2.9.2 in the working tree of `..\Holm`; the
   target 2.10.1 via `MSYS_NO_PATHCONV=1 git -C ../Holm show origin/main:<path>`; what changed
   between them: `git -C ../Holm diff 859b8d8 origin/main --stat -- <paths>`). Write what 2.10.1 does.
3. **Looks and feels like 2.10.1.** The owner's rule (2026-12-22): the app is rebuilt from scratch,
   but for the user nothing changes except that it is better; UI, look and feel stay. So every
   statement in Behaviour, Edge cases or Acceptance that makes the new app look, read or behave
   differently from 2.10.1 for the user must (a) say so in *Old behaviour*, (b) have a Status other
   than `keep`, and (c) have an *Owner decisions* row. Texts, sizes, colours, timings, order of
   elements and gestures of 2.10.1 are stated where the analysis has them, not paraphrased away.
4. **Testable.** Every Acceptance criterion can be checked by a test or by looking; none restates
   the behaviour without a condition and an outcome.
5. **Consistent.** Cross-references name features that exist and say what the other chapter says
   (read the named feature). No C# class, method or file names in Behaviour, Edge cases or
   Acceptance.

## What you may change

Fix the chapter in place: small edits inside existing features; keep all IDs, headings and the
format. You may ADD rows to *Owner decisions* and raise a Status from `keep` to `keep, fix`,
`restore?` or `decide` where point 3 requires it. Do not remove or reword existing decision rows
and do not lower a Status; recommend such changes in your return instead. Do not edit other
chapters: list what they need. Afterwards `python tools/check_features.py` must report no HARD
line for your chapter.

## What you return (at most 12 lines)

How many statements you checked and how many were reflected / missing / wrong; what you changed
(feature IDs); decision rows you added (IDs and the question in a few words); changes other
chapters need (file, feature ID, what); Status or decision changes you recommend; what only a run
can settle.
