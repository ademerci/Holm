# Onboarding: Holm in Rust, Phase 2

For the person who takes over Phase 2 (design), and for the AI agent that helps. Written on 2026-12-27.
"The owner" is the person who runs this rewrite and gave you this link. "The planner" is the role you take over.

**In three sentences:** Holm, a notch overlay for Windows and Linux, is being rebuilt from scratch in Rust; users must
notice nothing except that it is better. Phase 1 is done: everything the old app does is written down, decided and checked,
and the architecture is drafted. Your job is to write the 41 design documents, so exact that a developer who has
never seen the old app can build from them. None is written yet, and there is no Rust code on this branch.

## 1. Get access

The repository is public, so reading needs no account.

- Branch: <https://github.com/ademerci/Holm/tree/feature/rust-rewrite>
- This file: <https://github.com/ademerci/Holm/blob/feature/rust-rewrite/ONBOARDING.md>

```sh
git clone --branch feature/rust-rewrite https://github.com/ademerci/Holm.git Holm-Next
cd Holm-Next
git switch -c docs/rust-phase-2
```

If you already have a clone of Holm, do not switch branches in it. Add a second folder:

```sh
git fetch origin
git worktree add -b docs/rust-phase-2 ../Holm-Next origin/feature/rust-rewrite
```

Pushing needs write access to `ademerci/Holm`; the owner of the GitHub repository gives it. Without it, fork and open the
pull request from there.

You need Git and Python 3 (no packages). Phase 2 needs no Rust, no compiler and no running Holm. Check that everything works:

```sh
python tools/check_features.py --index   # expect: HARD (0), SOFT (0), 671 in 19 chapters
python tools/check_design.py --list      # expect: HARD (0), 0 of 41 documents written, then their names
```

**The branch shares no history with `main`** and holds no C# on purpose. Read the old app (2.10.1, tag `v2.10.1`) like this:

```sh
git show v2.10.1:Holm.Core/Sharing/Chat.cs
git grep -n "SendQueue" v2.10.1 -- Holm.Core
git worktree add ../Holm-2.10.1 v2.10.1   # or as a folder; read only
```

In Git Bash on Windows, put `MSYS_NO_PATHCONV=1` before `git show`.

## 2. What is on the branch, and in which order to read it

About two hours; the chapters can wait until you write the document that needs them.

| Order | File | What it is |
| --- | --- | --- |
| 1 | this file | overview and procedure |
| 2 | `docs/design/README.md` | **your work order**: the 41 documents, who owns which feature, what each must contain, when it is finished |
| 3 | `docs/architecture.md` | crates, threads, data flow, storage, network, budgets, risks. Chapter 16 says what was not checked |
| 4 | `docs/open-decisions.md` | every decision. Read the head, tier 1 (25 large questions) and tier 2 (nine rules); look up the rest |
| 5 | `docs/features/README.md` | how a chapter is built, and the privacy rule |
| 6 | `docs/features/<area>.md` | 19 chapters: what Holm must do, with edge cases and acceptance lines. **These are binding** |
| 7 | `docs/features.md` | index of all 671 features |
| 8 | `docs/baseline.md` | measured cost of old Holm, and the limits for the new one |
| 9 | `docs/status.md` | detailed state, results of experiments, rules of the project |

`tools/` has the two checks above and `measure.py`, which the workflow *Baseline* uses.

## 3. What has been done

**Phase 1, understanding (2026-12-22 to 24).**

1. The code of 2.10.1 was read area by area into 20 analyses. A second reader compared the parts that other computers,
   servers or files depend on with the code.
2. Five independent searches looked for forgotten features, each from another side: changelog, texts on screen, settings and timers,
   the 693 old tests, and all source files. They found few gaps; those are filled.
3. From this came the catalogue: 671 features in 19 chapters.
4. All questions were collected in `docs/open-decisions.md` (442 rows). The owner answered some and let the planner decide the
   others, by this measure: keep look and behaviour of 2.10.1, endanger no data, least new code. The owner can overturn any of them.
5. Released 2.10.1 was measured on GitHub's runners: file size, start, memory, processor time (`docs/baseline.md`).
6. The architecture was made from independent drafts; its chapter 0 says what each said and what was chosen.

**Preparation of Phase 2 (2026-12-24).**

- Every feature got exactly one owning design document, and `tools/check_design.py` checks it.
- The chapters now say what was decided, not what was once proposed.
- Gaps in storing were closed: what the app remembers over a restart (`architecture.md` 7.1), in which order files are written so
  that no message is lost (4.2 and 7.7), and what happens when somebody goes back to old Holm and forward again (4.4).
- Small experiments replaced assumptions. The table is in `docs/status.md`. The results that shape the design most:

| Question | Result |
| --- | --- |
| Do .NET and Rust treat texts alike? | yes, in 57,267 of 57,267 compared texts |
| Can Rust read secrets that old Holm sealed with Windows' DPAPI, and the other way round? | yes |
| Do old and new Holm see each other's lock file? | yes, on Windows and Linux |
| Does a transparent overlay without a graphics card work? | the system calls do, on Windows 11 and on X11 inside WSL; no real click was sent through it |
| How much memory does a bare Rust program take on Windows? | 3.1 MiB private, but 20 to 25 MiB working set, so the working set (limit 43) is the tight one |
| Can the check of the front window every 1.5 s go on Windows? | no: Windows' own message was missing for 1 of 12 changes |

**Not done:** no design document, no Rust code, no build. `winit`, `aws-lc-rs`, Windows 10, GNOME and KDE are untried. No fresh reader
has tested the architecture yet.

## 4. What you do not have

The planner's raw notes (`docs/analysis/`) are private by the owner's decision and are not on GitHub. Several files still mention them:
every `analysis/...` in a *Source* line points there. You can work without them, because the chapters hold the
result and the old code is public. Ask the owner whether you may have them; if you get them, they never go into a commit, issue or pull request.

| Missing | What you do instead |
| --- | --- |
| Byte layouts already collected per format | read them in the old code; section 7 says where |
| `pack.py`, which prints the reading for one document | search the feature IDs in `docs/`: `git grep -n "CHT-015" -- docs` |
| Ready test values for the formats | compute them with your own script and test keys, mark them *computed* |
| `make_decisions.py`, which generates `docs/open-decisions.md` | **do not edit that file.** Write a wanted change into the pull request |
| `leak_check.py` | the owner runs it. You follow rule 1 in section 8 |

## 5. The work, step by step

| Step | Documents | How |
| --- | --- | --- |
| 1 | `formats-basics.md` | first and alone; every other contract refers to it. Section 6 has the measured facts for it |
| 2 | the other ten contracts, in this order: identity, notes, channel, files, account, relay, transfer, streams, update, neighbours | one writer each |
| 3 | the same ten | another reader compares each with the old code, field by field, and corrects it |
| 4 | `events-and-effects`, `crates`, `storage`, `dialler` | one draft each; all others lean on them |
| 5 | `overlay-window`, `first-start`, `crypto`, `chat`, `transfer`, `update` | **three independent drafts each**, then you merge them. The owner fixed this number |
| 6 | the other 20 | one draft each |

After every document: run `python tools/check_design.py`, read the text once with rule 1 of section 8 in mind, commit.

**Then comes Phase 3, the goldfish test:** a fresh reader who may open only `docs/` explains the process, makes a building plan and
lists every gap and guess. The gaps are closed in the document and another fresh reader tries again. After that comes STOP 1: the owner says
yes or no before anything is built.

**Merging three drafts.** Compare them decision by decision in a table. Choose in this order: no data lost; works with 2.10.1; looks and
behaves as 2.10.1; fewest parts; cost at rest; easiest to test. Take one as the base, take only whole ideas from the others, and write the reasons
under *Not in this document*. Keep the drafts out of `docs/` and out of commits.

**Cost, if you work with AI agents.** Steps 2 to 6 are about 57 agent runs. Estimated from Phase 1, they take 25 to 40 % of one week of a Claude Max
plan, and Phase 3 another 10 to 45 %. Nobody has measured a Phase 2 agent, so correct the estimate after the first three.

### Briefs for agents

Start a fresh agent for each task and never tell it what another one found. Put this first in every brief:

> You work in the folder `Holm-Next`. Holm is a notch overlay for Windows and Linux with media, tools, friends, encrypted chat, file transfer,
> streams and calls. The released app is 2.10.1 (C#); it is being rebuilt from scratch in Rust, and for the user nothing may change except that
> it is better. Old code, read only: `git show v2.10.1:<path>`. Never read real Holm data, keys or chats. Never contact Holm's relay,
> account service, ntfy.sh or the transit relay. Never copy a secret. Build, commit and push nothing. Prove every statement with file and line, a test or a
> measurement; write "not found" instead of guessing. Write only the file named in your task, in plain English.

**Write a contract:**

> Write `docs/design/formats-<name>.md` by sections 2 and 4 of `docs/design/README.md`. Sources: the feature chapters and the old code.
> `formats-basics.md` exists: refer to it, do not repeat it. A reader who knows Rust but not Holm must be able to write a program that 2.10.1
> accepts, from your file and `formats-basics.md` alone. Name no old source file. Obey the privacy rule in `docs/features/README.md`. Finish with
> `python tools/check_design.py`.

**Check a contract:**

> Read `formats-basics.md` and `formats-<name>.md` as if you had to build them, and write down every place where you would have to guess. Then
> read the old code and compare field by field: order, type, length, encoding, default, limits, order of checks, refusals. Correct the contract in place.
> Report counts, corrections and remaining guesses.

**Write a design document:**

> Write one complete draft of `docs/design/<name>.md`. Binding: `docs/design/README.md` sections 3 and 5, `docs/architecture.md`,
> `docs/open-decisions.md` and the contracts. Read every feature the document owns completely, and every other line in `docs/` that names one of them.
> Every acceptance line must follow from your text. Think first about what can go wrong between two steps: a crash, a second event, sleep, an old Holm on the
> other side, a full disk, no network. Fill every cell of the state table. If two chapters disagree, or the architecture does not fit, do not smooth it over:
> list it at the top under "Conflicts for the planner".

For the six risky documents, give each of the three a different start: a) from the failure cases, b) from the data and its states, c) from the
smallest number of parts.

**Goldfish (Phase 3).** Give the reader a copy that holds only `docs/`:

> You may open only files under `docs/`. There is no old code and nobody to ask. Subject: `docs/design/<name>.md`. 1. Explain the process in your own
> words, including what happens when something fails. 2. Make the building plan: files, types, functions, order, tests. 3. List every gap, contradiction and
> guess, with the sentence that caused it and the readings it allows. 4. For each acceptance line of its features, quote the sentence it follows from, or
> write "no". Do not judge the style and propose no features.

## 6. Measured facts for `formats-basics.md`

Measured with .NET 10.0.15 on Windows and on Linux.

- **Private key:** PKCS#8, always the same 138 bytes on both systems. Decided: the new Holm writes exactly this form.
- **JSON, default encoder** (`System.Text.Json`): as they are stay only `20-21 23-25 28-2A 2C-3B 3D 3F-5B 5D-5F 61-7E`. Everything else becomes
  `\uXXXX` with capital hex digits, also `"`, `+`, `<`, `>`, `&`, `'`, the backtick and all non-ASCII. Short forms: `\b \f \n \r \t \\`. The slash stays.
- **JSON, relaxed encoder** (`UnsafeRelaxedJsonEscaping`): escaped are control characters, `"` as `\"`, `\`, `7F-A0`, all spaces other than `20`,
  U+2028, U+2029, U+FEFF, private use, code points .NET 10 does not know, and everything beyond U+FFFF as two `\u` escapes. So U+1F600 is
  `\uD83D\uDE00`, while U+2764 stays as it is. Make the exact list again with a small .NET program.
- **Numbers:** the shortest form that reads back, whole numbers without `.0`, `-0` stays. A `double` gets an exponent from 1E+17 upward and below
  0.0001 (`1E+17`, `9E-05`), a `float` from 1E+09 upward and below 0.0001.
- **Times:** up to 7 decimals without trailing zeros; UTC ends in `Z`, `DateTimeOffset` in `+00:00`, unspecified in nothing.
- **Reading JSON:** the last of two equal names wins; unknown members are ignored; `1.0`, `1e2` and `"1"` are refused for whole numbers; `null` for a
  text or list gives null, not the default. A design import also takes comments and a comma at the end, depth 8; Focumon has depth 4.
- **Base64 reading:** blank, tab, CR and LF are skipped anywhere; missing or extra padding and `-` `_` are refused; the URL form is mapped and padded first.
- **Text length** counts what a reader sees as one character: a family emoji is 1, two flags are 2. White space and control characters are the same sets in
  .NET and Rust. *Letter* means the categories Lu, Ll, Lt, Lm, Lo; Rust's `char::is_alphabetic` takes more, also some emoji.
- **Order of texts** goes by UTF-16 units, so an emoji sorts before U+F000.
- **Raw text matters in `account.json`:** 2.10.1 compares the text of each value with what it would write itself. Another escape or number form looks like a
  change made by the user and overwrites the account. So the new Holm writes that file in exactly the relaxed form.

Which file or message uses which form (none is indented):

| Written | Encoder | Null | Names |
| --- | --- | --- | --- |
| `settings.json` | default | written | C# names; renamed are `TeamsMessages`, `AirDrop`, `Scale`; `Scale` is left out when null |
| `achievements.json`, invite card, nearby packet, `totp.json`, account service, update plan | default | written | C# names, or as the service demands |
| `chats.json` | default | written | C# names, enums as text |
| Friend code | default | left out | camel case, one letter |
| Beam offer | default | left out (`Text`) | C# names |
| `account.json` and the five account sections | relaxed | written | C# names |
| Notes | relaxed | written | one capital letter |
| Group part inside a note | relaxed | left out | one small letter |

## 7. Where the formats are in the old code

Paths at tag `v2.10.1`. This is where to start, not a complete list. The files are for reading only: no design document may name them.

| Contract | Start here |
| --- | --- |
| `identity` | `Holm.Core/Sharing/Friends.cs`, `FriendInvite.cs`; `Holm.Platform.Windows/WindowsIdentityPlatform.cs` |
| `notes` | `Holm.Core/FriendsService.cs`, `FriendsService.Chat.cs`; `Holm.Core/Sharing/Friends.cs`, `Chat.cs`, `GroupChat.cs`, `OwnDevices.cs` |
| `channel` | `Holm.Core/Sharing/SecureChannel.cs`, `ShareCode.cs`, `RelayLink.cs`, `NearbyService.cs` |
| `files` | `Holm.Core/Settings.cs`, `Achievements.cs`, `Totp.cs`, `InstanceWake.cs`, `SecurityGuards.cs`; `Holm.Core/Sharing/ChatCrypto.cs` |
| `account` | `Holm.Core/Account/`; `firebase/firestore.rules` |
| `relay` | `relay/src/index.js`, `relay/README.md` |
| `transfer` | `Holm.Core/Sharing/FileTransfer.cs`, `NearbyService.cs`, `RelayLink.cs`; `Holm.Core/SendLater.cs` |
| `streams` | `Holm.Core/Sharing/ScreenStream.cs`, `VideoCall.cs`; `Holm.Core/Calls.cs` |
| `update` | `Holm.Core/Updates/`; `.github/workflows/release.yml` |
| `neighbours` | `Holm.Core/Focumon.cs` with `extension/focumon/`; `Design.cs`, `Totp.cs`, `Weather.cs`, `AiUsage*.cs`, `*Limits.cs`, `Media/LyricsService.cs`; `Holm.App/Gifs.cs`; `Holm.Platform.Windows/Native/HandyBridge.cs` |

`Holm.Tests/` shows many rules by example.

## 8. Rules that are not negotiable

1. **This repository is public, and people use the old app today.** Write what the new Holm must do, never how a released version can be made to fail.
   This covers documents, commit messages, issues and pull requests. If you find such a fault, tell the owner privately. A push cannot be taken back.
2. **No release, tag, prerelease or merge into `main` or `dev`.** Installed copies look for updates by themselves and would offer a release to every user.
3. **Never contact the live services** (relay, account service, ntfy.sh, transit relay) from a test or an unfinished program.
4. **No real data.** No real Holm folder, key or chat; test data only.
5. **Users see the same Holm.** Look, texts and operation are those of 2.10.1. Anything that would look or feel different is the owner's decision.
6. **Always Windows and Linux.** What one system cannot do is hidden there.
7. **Stay compatible.** Chat and Beam work with old Holm, old data is taken over without loss, and the old updater can install the new version.
8. **No own cryptography**, only established, maintained crates.
9. **Never weaken or skip a check so that it passes.** Say openly what is unknown.

## 9. How to hand in work

- Work on `docs/rust-phase-2` and open pull requests **into `feature/rust-rewrite`**, not into `main`. GitHub suggests `main`; change it.
- Small pull requests: `formats-basics.md` alone first, so that the owner sees early whether the style fits.
- No workflow runs on these pull requests. Run both checks yourself and write their results into the description.
- Commit subject: one plain English line, at most 72 characters, saying what changed, for example `Docs: format contract for the relay`. An agent adds
  itself as the last line, `Co-Authored-By: <agent and model> <its noreply address>`. The full rules are in `AGENTS.md` on `main`.
- Never force-push `feature/rust-rewrite`.
- Update the table of phases and *Next step* in `docs/status.md` when a step is finished.
- If a chapter and a design disagree, the chapter wins until it is settled in both. If the architecture is wrong, say so in the pull request.

## 10. Settle these with the owner first

1. **There is a second Rust version of Holm.** `feature/rust-parity-2100` and the open pull requests 48 to 51 hold a Rust app with code, made by others beside the C#
   projects. This branch is a separate design from scratch and uses nothing from it. Ask whether both go on, before you put weeks into Phase 2.
2. May you have the private notes (section 4)? They save work mainly in steps 1 to 3.
3. Who reviews your pull requests, and who says yes at STOP 1?

## 11. Your first day

1. Clone, run the two checks (section 1).
2. Read files 1 to 4 of section 2.
3. Settle section 10 with the owner.
4. Write `docs/design/formats-basics.md` from section 6 and the rules in `docs/design/README.md` section 4.
5. Run `python tools/check_design.py`: HARD (0), 1 of 41 written. Open the first pull request.
