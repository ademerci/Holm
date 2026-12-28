# AI usage

Draft for Phase 2 step 6. Binding sources: the AI usage chapter (`docs/features/ai-usage.md`), `docs/architecture.md`,
`docs/open-decisions.md` (question 16 and the AI table), `formats-neighbours.md` section 9 (every file, request and
answer field), `events-and-effects.md`, `storage.md` S8 (`Answers` in `holm3.json`), `crypto.md` F19 and `dialler.md`.
Every value marked *proposal* is a guess of this draft that the prototype or the planner must confirm.

**Conflicts for the planner**

1. `events-and-effects.md` *Limits* lists `Ai(Pass)` with "300 s without a tool". AI-001 says 300 s only while no tool
   was found **and** the page is closed, and Cursor installed counts as a tool. This document follows the chapter.
2. AI-005 names the user agent `Holm/<version>`; `formats-neighbours.md` 2.1 says 2.10.1 sends `Holm/1.0.0` and leaves
   the choice open (its open point 3). This document sends `Holm/<version>` of the new app (*proposal*); the servers
   cannot tell the difference that matters to the user.
3. AI-008: the planner's default is "ask for consent first; drop it if the cost cannot be ruled out", and question 12
   of `open-decisions.md` (does `agy` cost quota) is unanswered. This document keeps `agy` behind the one consent of
   AI-001 and behind a constant `AGY_ALLOWED` in the code, so that dropping it is one change. Until question 12 is
   answered, the release build has `AGY_ALLOWED = false` (*proposal*).
4. AI-005, AI-017, AI-019: the planner asks to check the makers' terms before release (question 12). Not a design
   question; listed so it is not forgotten. Each vendor is a separate constant in the table of services of
   `dialler.md`, so one vendor can be removed without touching the others.
5. AI-001 says "no pass while the notch is hidden for a fullscreen app". `events-and-effects.md` has no event for that
   state. This document takes it as the event `Ai::Event::Covered(bool)` sent by the overlay area (*proposal*, name to
   be moved to `overlay-window.md`).

## Purpose

Holm shows how much of their limits the AI coding tools on this computer have used, when the limits reset and what the
agents are doing now: two small rings in the closed notch and one card per tool on the *AI usage* page. It reads only
after the user said *Allow* once on this computer, reads files of other programs without ever writing them, and asks
the makers of Claude Code, Cursor and GitHub Copilot for limits with their own sign-ins. The *AI button* beside the
volume opens a chosen AI site or program and reads nothing.

## Features

| ID | Explained in |
| --- | --- |
| AI-001 | *State* (switches, consent); *Steps* 1 to 4 (question, pass cycle, *Stop here*); state table; *Limits* |
| AI-002 | *Steps* 6 (reading a log piece by piece); *Limits* |
| AI-003 | *Steps* 7 (Claude estimate) |
| AI-004 | *Steps* 8 (Claude sign-in) |
| AI-005 | *Steps* 9 (Anthropic request, waits after refusal); *When something goes wrong* |
| AI-006 | *Steps* 7 (Codex limits) |
| AI-007 | *Steps* 11 (Antigravity desktop app) |
| AI-008 | *Steps* 12 (`agy`); conflict 3 |
| AI-009 | *Steps* 7 (tokens of 24 hours) |
| AI-010 | *Steps* 7 (sessions at work) and 14 (what the page and the closed notch show) |
| AI-011 | *Steps* 15 (rings) |
| AI-012 | *Steps* 16 (hover and click on a ring) |
| AI-013 | *Steps* 14 (page) |
| AI-014 | *Not in this document* (left out, R4) |
| AI-015 | *Steps* 17 (AI button) |
| AI-016 | *Steps* 14 (marks); *Not in this document* (licences) |
| AI-017 | *Steps* 10 (Cursor requests) |
| AI-018 | *Steps* 10 (Cursor sign-in); *Windows and Linux* |
| AI-019 | *Steps* 9 (Copilot request) |
| AI-020 | *Not in this document* (not for the first release) |
| AI-021 | *Steps* 15 (name for screen readers) |

## State

All rules live in the crate `holm-tools` (architecture chapter 2), in the core on the main thread. File reading,
requests, the SQLite read, the opening of Cursor's sign-in and the start of `agy` are jobs or network work that answer
with events. Nothing read from an AI tool is ever written to disk.

| What | Type | Owner | On disk | At the end of the program |
| --- | --- | --- | --- | --- |
| `AiUsage` (default `true`), `AiRings` (default `true`) | bool | settings | `settings.json`, synced (ACC-011) | kept |
| `Ai` (default `"claude"`), `AiPath` | text or null | settings | `settings.json`; `Ai` synced, `AiPath` not | kept |
| Consent for this computer | `Answers["ai-usage"] = { Yes, At }`, missing = no answer | core | `holm3.json`, never synced (`storage.md` S8) | kept |
| Card shown and not answered this run | bool | core | no | lost; the card comes again next start |
| Tool folders and environment variables | `ToolPaths`, looked up once per run | core | no | lost |
| Phase | `Phase`: `Off`, `Asking`, `Declined`, `Idle`, `Passing { op: OpId }` | core | no | lost |
| Reading position per log | map path → `{ length, written, offset, partial_line }` | core | no | lost |
| Per tool: parsed results | `ToolUsage { limits, estimate_windows, tokens_24h, sessions, last_reported: Wall, reason }` | core | no | lost, also kept after `AiUsage` off until the end (AI-001) |
| Per vendor: next allowed request and refusal count | `VendorGate { next: Mono, refusals: u8 }` | core | no | lost |
| Sign-in tokens (Claude, Copilot, Cursor) | `Secret` text, memory only, wiped when dropped | job that read it, then the request | no | lost |
| Antigravity: next try | `Mono` | core | no | lost |
| View of the rings and the page | view models (`view-models.md`) | core | no | lost |

**Consent.** `Phase` follows from `AiUsage`, the consent and the card:

- `AiUsage` off: `Off`.
- On, no answer: `Asking` (card or page question).
- On, answer `Yes = false` (*Not now*): `Declined`; the page shows the question, the card never comes.
- On, answer `Yes = true`: `Idle` or `Passing`.

*Stop here* removes the answer from `Answers` (not `Yes = false`), so the page asks again and the card stays away in
this run (AI-001: "the question is back on the page"). At the next start without an answer the card comes again
(*proposal*; the chapter does not say whether *Stop here* counts as *Not now* for the card).

## Inputs and outputs

All messages are variants of the `Ai` area (`events-and-effects.md`, *The four top types*).

**Events in**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `System::Started`, `System::Timer(Ai(Pass))`, `System::Timer(Ai(Card))`, `System::Resumed` | program, main loop | start, pass due, card due, woke from sleep |
| `Ai::Event::ToolsFound(OpId, ToolPaths)` | job | which folders and files exist (only existence is checked) |
| `Ai::Event::LogsRead(OpId, Vec<LogDelta>)` | job | for each log: new positions and the parsed lines of 9.3 to 9.8 |
| `Ai::Event::SignIn(OpId, Vendor, SignInResult)` | job | a token and expiry, or a reason (9.9, 9.10, 9.11) |
| `Ai::Event::Answer(OpId, Vendor, HttpOutcome)` | net | status, `Retry-After`, parsed limits or a failure kind |
| `Ai::Event::AgyDone(OpId, AgyOutcome)` | job | parsed report, or timeout, exit code, too long, malformed |
| `Ai::Event::Covered(bool)` | overlay | a fullscreen app hides the notch (conflict 5) |
| `Ai::Intent::Allow`, `NotNow`, `StopHere`, `OpenPage`, `RingHover(Side)`, `RingClick(Side, Button)`, `AiButton`, `ChooseAi(AiChoice)` | UI | what the user did |
| `Data::Event::SettingsChanged` | data | `AiUsage`, `AiRings`, `Ai` changed, here or by sync |

**Effects out**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Ai::Effect::FindTools(OpId)` | `Job` | look up folders and variables once per run; check existence only |
| `Ai::Effect::ReadLogs(OpId, Vec<LogRequest>)` | `Job` | read from each offset (AI-002); parsers run in the job and return typed lines |
| `Ai::Effect::ReadSignIn(OpId, Vendor)` | `Job` | read one sign-in file or Cursor's SQLite value; Cursor's sealed value is opened with `crypto.md` F19 `cursor_open` |
| `Ai::Effect::Request(OpId, Vendor, Secret)` | `Net` | one HTTPS request through the dialler (`dialler.md`, kind *fixed*) |
| `Ai::Effect::AskDesktop(OpId)` | `Job` | the Antigravity descriptor check and the `127.0.0.1` request (9.12), no proxy |
| `Ai::Effect::RunAgy(OpId)` | `Job` | start `agy` (9.13), 12 s, then end it and its children |
| `Ai::Effect::OpenTarget(AiChoice)` | `Platform` | open a site or program (AI-015) |
| `System::Cancel(OpId)` | as the original | switched off or *Stop here* during a pass |
| `Data::Effect::SaveOwn` | `Disk` | `holm3.json` after a change of `Answers` (1 s wait, `storage.md`) |
| `Overlay::Effect::Card(...)` | `Ui` | the consent card of OVL-024, 15 s |
| `System::Log { area: "ai", code, number }` | `Log` | reason codes for missing limits, only with diagnostics on; never a token or session content |

## Steps

**1. Start.** On `Started`, if `AiUsage` is on and the consent answer is missing: arm `Ai(Card)` at 8 s. If the answer
is `Yes`: arm `Ai(Pass)` at 8 s. Nothing else happens before these timers; in self-test mode (OVL-046) no timer is
armed and fixed sample data fills the view.

**2. The question.** When `Ai(Card)` comes due: send `FindTools` (existence only, AI-001 "nothing is opened for that").
If at least one tool is present, show the card "Show your AI usage?" / "Holm would read your AI tools' session files and
sign-ins here, and ask their makers for your limits." with *Allow* and *Not now*, for 15 s. No tool: no card. The page
shows the same question with *Allow* and the list of tools read and vendors asked, whenever `Phase` is `Asking` or
`Declined`.

- *Allow* (card or page): `Answers["ai-usage"] = { Yes: true, At: now }`, `SaveOwn`, start a pass at once.
- *Not now*: `{ Yes: false }`, `SaveOwn`; the card never comes again.
- The card runs out: nothing is written; next start asks again.

**3. Pass cycle.** A pass starts on `Ai(Pass)`, on *Allow*, on `OpenPage`, and when `AiUsage` is switched on with a
`Yes` answer. Order of checks when a trigger comes:

1. `Phase` is `Idle` (not `Off`, `Asking`, `Declined`, `Passing`); a trigger while `Passing` is dropped.
2. Not covered by a fullscreen app (`Covered(false)`); a timer that comes due while covered is re-armed for the
   normal period. *Hide the notch* does not pause.
3. Then `Passing { op }`, and in the same call: `ReadLogs` for every present log tool, and for each vendor whose
   `VendorGate.next` has passed: `ReadSignIn`, or `AskDesktop`/`RunAgy` for Antigravity (steps 11, 12).

The pass ends when every operation of it has answered. The view is updated once, with all tools together (AI-001
"results appear together"). Then `Idle`, and `Ai(Pass)` is armed: 60 s; 300 s if no tool is present and the page is
closed (conflict 1); tolerance 5 s.

**4. Switching off and *Stop here*.** `AiUsage` off: `Cancel` every operation of the pass, throw away its result,
disarm both timers, `Phase = Off`; rings, page and tool button go and an open AI page closes. Parsed results stay in
memory (AI-001) but are not shown. *Stop here*: the same, plus remove the answer, `SaveOwn`, forget all positions,
results and tokens, `Phase = Asking`. `AiRings` off only hides the rings; passes go on.

**5. Folders.** `FindTools` uses the table of `formats-neighbours.md` 9.1 and the paths of 9.9 to 9.13, with the
environment variables read once per run. A tool is *present* if its folder or file exists.

**6. Reading a log (AI-002).** Exactly as `formats-neighbours.md` 9.2: per file a position; unchanged length and
write time is not read; not longer than before means from the start; from the start and over 8 MiB only the last
8 MiB without the first partial line (Codex also the first 64 KiB); a line counts once its LF is written (Antigravity's
last line counts without it and its file is read again on each change); files not written for 7 days (Claude, Codex)
or 24 hours (the others) are skipped and their positions forgotten. The job opens every file read only and with full
sharing (read, write, delete), so the tool can write, rename and delete it meanwhile. A locked or denied file keeps its
old position and is tried in the next pass. Links found while listing are skipped, except the tool's own folder and the
Antigravity and Copilot transcripts. On Linux names are compared with case, on Windows without. Each tool's lines are
parsed in its own guard: an error in one tool's file gives that tool no new data and changes nothing for the others.

**7. What the lines give.** Rules of 9.3 to 9.8 and the chapter:

- **Claude estimate (AI-003):** tokens per message id (last numbers, first time), grouped into 5-hour windows opening
  at the full UTC hour of the first message after the previous window closed. Estimate = current window ÷ max(busiest
  window of 7 days including the current one, 2,000,000), at most 100 %, one decimal, half to even. Reset = window
  start + 5 h. No open window: 0 %, no reset, "Quiet right now" when there is no reason to show.
- **Codex limits (AI-006):** the newest report over all logs replaces the whole set; names by window length
  (10080 "Weekly limit", 1440 "Daily limit", whole hours "5-hour limit", other "90-minute limit", unknown "Reported
  limit"); stale after 15 minutes or once a reset passed, the percentage kept.
- **Tokens of 24 hours (AI-009):** Gemini CLI, Antigravity, Copilot, Pi; each key once; events in the future ignored.
  Entries older than 24 hours are dropped at every pass.
- **Sessions at work (AI-010):** Claude and Codex; at work while the log changed within 5 minutes and the turn has
  not ended; step text built as 9.3 and 9.4 (40 and 60 units, one line). Subagent logs add tokens but no session.

**8. Claude sign-in (AI-004).** At most every 5 minutes, and once more after a 401: read `.credentials.json`, else
`credentials.json` (9.9). Missing, a link, empty, over 64 KiB, unreadable, malformed, wrong shape or without token:
"Not signed in to Claude Code". Expired within one minute: "Sign-in expired · run claude once to renew it", nothing
sent. A token with a line break counts as not signed in. The refresh token is never read.

**9. Vendor requests (AI-005, AI-019).** One request per vendor per pass at most, and only when `VendorGate.next` has
passed. After a good answer `next = now + 5 min`. Anthropic: 9.9; the answer replaces the estimate, current session
first. An answer without limits: back to the estimate. Copilot: 9.10, only the `github.com` sign-in; not signed in:
no request and no reason; the headline is "Premium requests". 401 to Anthropic: read the sign-in again; one more
request only if the token changed and is valid. Waits after a refusal: step *When something goes wrong*.

**10. Cursor (AI-017, AI-018).** Only if `state.vscdb` exists. At most every 5 minutes the job reads the one value
(9.11) with the shared read-only SQLite reader (architecture 6.3), opens a sealed value with F19 (`crypto.md`; on
Windows the key comes from `Local State` through the platform's DPAPI call), and checks the token shape (20 to 8192
units, two dots, only the allowed characters). Then request 1, and request 2 only as 9.11 says. The reason shown is
the first answer's, unless that was a good answer without numbers; then the second's. Reasons: the table of AI-017.

**11. Antigravity desktop app (AI-007).** When Antigravity is present and its next try has passed: the job checks
each `hub_*.json` newest first (9.12: name, size, port, pid, process name and folder, process older than the file,
token), within 4 s for all, and sends the quota request to `127.0.0.1` only for a descriptor that passed every check.
Next try: 5 minutes after success, 1 minute after failure.

**12. `agy` (AI-008).** Only if `AGY_ALLOWED` (conflict 3), step 11 gave nothing this pass, and `agy` is found (9.13).
Started hidden, in the home folder, input closed, error output discarded, 12 s, then it and all it started are ended.
Next start 5 minutes after success, about 1 minute after failure (60 s plus the pass tolerance).

**13. Old numbers.** A failure of any vendor, also a sign-out, keeps the last limits until the end of the program.
Stale: Anthropic, Cursor, Copilot after 10 minutes or once a reset passed; Antigravity after 5 minutes or a passed
reset; Codex as step 7. A passed reset reads "Resetting". A number is never invented and never set to 0 by staleness.

**14. The page (AI-013, AI-016).** Tool `ai`, tooltip "AI usage", heading "AI usage", cards in the order Claude, Codex,
Gemini CLI, Antigravity, GitHub Copilot, Pi, Cursor. A tool is listed if it has a percentage, a session at work,
activity in 24 hours or limits; Cursor also with only a reason; Claude and Copilot also when a stored sign-in exists
but gave no numbers. Sizes, texts, reset texts (including the date beyond 6 calendar days), stale text, reasons,
"Live limits unavailable", at most two sessions plus "and {n} more at work", and the empty text are those of AI-013,
all translated in the six languages (OVL-044). Below the numbers: "Allowed on this computer" with *Stop here*. Marks:
AI-016, in the design's ink colour, Gemini CLI and Copilot on a white rounded tile. More than 260 px high: it scrolls
and keeps its place on refresh.

**15. Rings (AI-011, AI-021).** With `AiUsage` and `AiRings` on and `Phase` `Idle` or `Passing`: the first two present
of Claude, Codex, Cursor (Cursor only with a percentage); first left, second right, a single one right; each widens the
notch by 48 px. Size, colours (`#00FF88` below 50 %, `#F2FF00` from 50 %, `#FF3F00` from 70 %, decided on the exact
value), empty part per DSN-011, no arc below 0.5 %, full from 99.5 %, inner arc at 1.4 s a turn while a session works,
stale at 45 % opacity, fades 260 ms after 120 ms in and 110 ms out, no fade with animations off: as AI-011. Shown in
the states AI-011 lists, not in the slim shape, over a maximized browser, in fullscreen or with other pop-outs. Each
ring has the accessible name "{tool} usage {percent}" ("–" when unknown), updated with every view update. Without a
session at work the rings cause no redraw.

**16. Ring hover and click (AI-012).** Resting on a ring for the normal 140 ms, or a left click, opens the notch on the
AI page, also when the AI tool is hidden from the tool bar; what counts is where the pointer is when the notch opens.
A right click opens the notch's menu. The pointer is a hand over a ring. The rings are part of the notch's own
clickable area (`overlay-window.md`).

**17. AI button (AI-015).** Independent of `AiUsage` and of the consent. `Ai` maps to the five sites of AI-015,
`custom` to `AiPath`, null, an unknown value or `custom` without a path to no button. A click closes the notch and
sends `OpenTarget`; the platform refuses links, network paths, missing files and unusual address types. Failure:
pop-out "Can't open {name}". A synced change of `Ai` updates icon, name and target in the same view update. `custom`
neither overwrites another computer's choice nor is overwritten by one.

**State table** (`Phase` against every event; "–" in a cell means: dropped, nothing changes).

| Event \ Phase | `Off` | `Asking` | `Declined` | `Idle` | `Passing` |
| --- | --- | --- | --- | --- | --- |
| `Started` | – | arm card 8 s | – | arm pass 8 s | cannot occur |
| `AiUsage` on | to `Asking`, `Declined` or `Idle` by the answer; `Idle` starts a pass | – | – | – | – |
| `AiUsage` off | – | to `Off`, card hidden | to `Off` | to `Off` | cancel ops, to `Off` |
| `Timer(Ai(Card))` | – | find tools, card if any | – | – | – |
| `Allow` | – | save `Yes`, pass now | save `Yes`, pass now | – | – |
| `NotNow` / card runs out | – | save `No` / nothing, to `Declined` / stay | – | – | – |
| `Timer(Ai(Pass))` | – | – | – | pass unless covered | dropped |
| `OpenPage` | page closed (switch off hint, OVL-034) | page shows question | page shows question | pass unless covered | dropped |
| answer of an op of this pass | – (op cancelled) | – | – | – | store; last one: view update, to `Idle`, arm pass |
| late answer | – | – | – | – | – (dropped by `events-and-effects.md` part A) |
| `StopHere` | – | – | – | forget, remove answer, to `Asking` | cancel ops, forget, to `Asking` |
| `Covered(true/false)` | – | – | – | remembered | remembered; the pass runs to its end |
| `Resumed` | – | – | – | pass now (*proposal*) | – |
| `RingHover`/`RingClick` | – (no rings) | – | – | open page or menu | open page or menu |
| `AiButton` | open target | open target | open target | open target | open target |

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 2 | `holm3.json` cannot be written | nothing; the answer holds for this run | memory | next save (`storage.md`) |
| 2 | `holm3.json` lost or damaged | the question again | nothing | at the next start |
| 5 | folder missing or empty | tool not listed | – | next pass |
| 6 | file locked, denied, vanished | nothing for that tool | old position and results | next pass |
| 6 | line not JSON, or of an unexpected shape | nothing | the rest of the file | never for that line |
| 6 | one tool's data malformed in any way | that tool unchanged | everything else updates | next pass |
| 8 | sign-in missing, malformed, expired | the reason of AI-004 | last limits, dimmed when stale | 5 minutes |
| 9 | Anthropic 401 | "Sign-in no longer valid · run claude once" | last limits | next allowed time |
| 9 | 429 (Copilot also 403) | "Asked too often · trying again later" | last limits | waits 5, 5, 5, 8, 15 minutes, then 15; a longer `Retry-After` wins; a good answer resets the count |
| 9 | no answer in 15 s, network error, over 256 KiB, a server that stops sending | "Offline" | last limits | 5 minutes |
| 9 | other status | "Claude answered {code}", "GitHub answered {code}" | last limits | 5 minutes |
| 9 | answer not JSON or wrong shape | the old reason | last limits | 5 minutes |
| 9 | Copilot 401 or 404 | "Sign-in no longer valid · sign in to Copilot in your editor" | last limits | 5 minutes |
| 10 | Cursor sign-in sealed with another key, damaged, unknown kind | "Couldn't open Cursor's stored sign-in" | last limits | 5 minutes |
| 10 | Linux sign-in in the system keyring | "Cursor keeps its sign-in in the system keyring · not readable yet" | – | 5 minutes |
| 10 | no SQLite library on Linux | "Not signed in to Cursor" (as 2.10.1) | – | next start |
| 10 | database busy over 500 ms | the old reason | last limits | 5 minutes |
| 11 | descriptor fails a check, process is another program | nothing sent; "Live limits unavailable" if no numbers exist | last numbers | 1 minute |
| 12 | `agy` hangs, fails, too much or malformed output | nothing more; the rest of the page updates | last numbers | about 1 minute |
| 3 | a job dies (`WorkerDied`) | that pass ends with what arrived | everything | next pass |
| 4 | switched off during a pass | rings and page go | memory, not shown | when switched on |
| 17 | target cannot be opened | "Can't open {name}" | the choice | next click |

With diagnostics on, each reason becomes one `Log` line with an `ErrorCode` and a number (status code), never a token,
path or session text (architecture 9.3, AI-001, AI-004, AI-018).

## Limits

| What | Value | Source |
| --- | --- | --- |
| first pass and card after start | 8 s | AI-001 |
| card shown | 15 s | AI-001 |
| pass period | 60 s; 300 s with no tool present and page closed; tolerance 5 s | AI-001, `events-and-effects.md` |
| passes at once | 1 | AI-001 |
| vendor requests | each at most every 5 minutes | AI-004, AI-005, AI-017, AI-019 |
| waits after refusal | 5, 5, 5, 8, 15 minutes, at most 15, unless `Retry-After` is longer | AI-005 |
| request time and size | 15 s, 256 KiB (Anthropic, Copilot, Cursor) | AI-005, `formats-neighbours.md` 2.1 |
| Antigravity desktop | 4 s for all descriptors, 128 KiB, descriptor 4 KiB | AI-007 |
| `agy` | 12 s, output below 131,072 characters | AI-008 |
| log age | 7 days Claude and Codex, 24 hours the others | AI-002 |
| first read of a long log | last 8 MiB; Codex also first 64 KiB | AI-002 |
| Gemini `.json` snapshot | 32 MiB | AI-009 |
| sign-in files | 64 KiB; Cursor value 64 KiB, sealed part 16 KiB, `Local State` 1 MiB, `cli-config.json` 256 KiB | AI-004, AI-018, AI-017 |
| token shape | Cursor 20 to 8192 units; Copilot 20 to 512 | AI-018, AI-019 |
| SQLite busy wait | 500 ms | AI-018 |
| Claude estimate floor | 2,000,000 tokens | AI-003 |
| Claude id memory | 512 ids per log, then emptied | `formats-neighbours.md` 9.3 |
| stale | Codex 15 min; Anthropic, Cursor, Copilot 10 min; Antigravity 5 min; or a passed reset | AI-005 to AI-019 |
| session at work | log changed within 5 minutes | AI-010 |
| step texts | commands 40, steps 60 units | AI-010 |
| token counts | 1 to 2,147,483,647 | AI-009 |
| rings | 2, 48 px each, 18 px ring | AI-011 |
| page | 260 px before it scrolls; two sessions per card | AI-013 |
| wake-ups | 1 a minute (0.2 with no tool), architecture 3.5 table | architecture |

## Windows and Linux

- **Paths.** As `formats-neighbours.md` 9.1 and 9.9 to 9.13: `%APPDATA%`, `%LOCALAPPDATA%` on Windows; `XDG_CONFIG_HOME`
  if absolute, else `~/.config` on Linux. Case of names: see step 6.
- **Opening files without blocking the tool.** Windows: share mode read, write and delete. Linux: plain read-only open,
  which never blocks the writer.
- **Cursor sign-in.** Windows: key from `Local State` opened by DPAPI (platform backend), then AES-256-GCM. Linux:
  `v10` with the fixed key (`crypto.md`); `v11` (keyring) is not read, the card says so.
- **SQLite.** Windows `winsqlite3.dll`, Linux `libsqlite3.so.0`, loaded at run time by one shared reader (architecture
  6.3). Missing on Linux: Cursor shows "Not signed in to Cursor".
- **Antigravity process check.** Windows and Linux each read the start time and program path of a process id through
  their backend. Whether the Linux app has the `resources/bin` layout is unknown (AI-007); if it does not, the check
  fails and nothing is sent.
- **`agy`.** `%LOCALAPPDATA%\agy\bin\agy.exe` or `~/.local/bin/agy`, then `PATH`. Ending it with its children: a job
  object on Windows, a process group on Linux.
- **AI button.** Windows offers `.exe`, `.lnk`, `.url`, `.appref-ms` or any file; Linux starts `.desktop` entries and
  other programs, the picker opens in `/usr/share/applications`.
- Nothing is hidden on one system only; Cursor's keyring case is a reason on the card, not a hidden switch.

## Tests

Core tests are event lists with fake `Now` (`events-and-effects.md`); parser tests use the vectors AI1 to AI16 of
`formats-neighbours.md` 9.14 and synthetic files only. No test reads a real home folder, sign-in or AI log, and no test
contacts Anthropic, GitHub or Cursor: the dialler is given a local fake server.

| Test | Proves |
| --- | --- |
| T1 consent first | AI-001: with `AiUsage` on and a Claude folder present, until *Allow* no `ReadLogs`, `ReadSignIn`, `Request` or `RunAgy` effect exists; the card comes once |
| T2 not now, restart | no card, page shows *Allow* |
| T3 two computers | a synced `AiUsage` gives no pass without this computer's answer |
| T4 stop here | rings gone, no pass after restart; no tool: no card |
| T5 switched off 10 min | no AI effect at all |
| T6 rings off | no ring, page numbers current, help text says reading goes on |
| T7 covered, page opened | no pass while covered; opening starts one unless one runs |
| T8 one tool malformed | all others update (one case per tool) |
| T9 stalled server | request ends after 15 s, next pass runs |
| T10 privacy text | names all seven tools, the vendors, `agy` and *AI usage* |
| T11 piece by piece | AI-002 four lines, with a sharing check that renames and deletes the file while open (real file system, both systems) |
| T12 estimate | AI-003 three lines (vectors AI1) |
| T13 Claude sign-in | AI-004 four lines; no file of Holm contains the token (grep over the test data folder and `diag.log`) |
| T14 Anthropic | AI-005: one request in 5 minutes; 500 keeps and dims; malformed keeps; private proxy works (fake proxy on `127.0.0.1`) |
| T15 Codex | AI-006 four lines (AI3, AI5) |
| T16 Antigravity | AI-007 three lines (AI15, a fake descriptor pointing to the test's own process); AI-008 two lines with a fake `agy` that hangs |
| T17 tokens | AI-009 sample numbers and the 25-hour line |
| T18 sessions | AI-010 three lines (AI2, AI4) |
| T19 rings | AI-011 five lines; no redraw without a session (frame counter) |
| T20 ring input | AI-012 three lines; the click-through line needs a real window (both systems) |
| T21 page | AI-013 five lines, all six languages, screenshot compare in the self-test |
| T22 no rings outside | AI-014: nothing drawn outside the notch's shape |
| T23 AI button | AI-015 three lines |
| T24 marks | AI-016 in a light and a dark design without network |
| T25 Cursor | AI-017 four lines (AI11, AI12) |
| T26 Cursor sign-in | AI-018 four lines (AI13, AI14; a Windows vector sealed in the test with a test DPAPI key); database unchanged by hash |
| T27 Copilot | AI-019 three lines (AI8, AI9, AI10) |
| T28 AI-020 | the Claude line opens the website |
| T29 accessible name | AI-021 with the platform's accessibility tree; Narrator and Orca by hand |

Needs a real system: T11 (file sharing), T20 (click-through), T26 Windows part (DPAPI), T29 (screen readers),
and the self-test pictures of T21.

## Not in this document

- **Neighbours.** Every file layout, request and answer field: `formats-neighbours.md` section 9. Connections, proxy
  and certificate checks: `dialler.md`. Cursor's cipher and Windows key: `crypto.md` F19. `holm3.json` and its
  `Answers`: `storage.md` S8. The consent card's look: OVL-024 in `notch-cards.md`. Ring shape in the notch, the
  clickable area and the slim shape: `overlay-window.md`. Switches on the Start page and in General: `hub.md`.
  The empty part of the ring: DSN-011 in `look.md`. Sync of `AiUsage`, `AiRings`, `Ai`: `account-sync.md`.
- **AI-014**, the old usage circle: left out (R4).
- **AI-020**, the AI button opening the installed app: not for the first release.
- **Licences** of borrowed marks (Codenotch, Simple Icons, Lobe Icons): shipped with Holm, listed by the release
  document.
- **Open:** conflicts 1 to 5 above; whether *Stop here* brings the card back at the next start (*State*); whether
  `Resumed` starts a pass at once (state table, *proposal*).
