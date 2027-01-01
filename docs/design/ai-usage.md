# AI usage

Draft for Phase 2 step 6. Binding sources: the AI usage chapter (`docs/features/ai-usage.md`), `docs/architecture.md`,
`docs/open-decisions.md` (question 16 and the AI table), `formats-neighbours.md` section 9 (every file, request and
answer field), `events-and-effects.md`, `storage.md` S8 (`Answers` in `holm3.json`), `crypto.md` F19 and `dialler.md`.
Every value marked *proposal* is a guess of this draft that the prototype or the planner must confirm.

**Conflicts for the planner**

1. AI-005 names the user agent `Holm/<version>`; `formats-neighbours.md` 2.1 says 2.10.1 sends `Holm/1.0.0` and leaves
   the choice open (its open point 3). This document sends `Holm/<version>` of the new app (*proposal*); the servers
   cannot tell the difference that matters to the user.
2. `agy` is covered by the one consent of AI-001 (decided by the planner, question 16 of `open-decisions.md`), so it
   ships. Whether it costs quota is row 12 of *Checks only the owner can do* there; the planner's default is to drop it
   if a cost cannot be ruled out. Dropping it removes step 12 and the effect `RunAgy` and nothing else.
3. AI-005, AI-017, AI-019: the same row 12 asks to check the makers' terms before release. Not a design question;
   listed so it is not forgotten. Each vendor is a separate constant in the table of services of `dialler.md`, so one
   vendor can be removed without touching the others.
4. AI-001 lists Claude and Copilot with only a reason "when a stored sign-in exists"; AI-013 shows the reason for every
   tool that "has a sign-in or is known to be installed". This document follows AI-013 (the owner default of AI-013):
   an installed Claude Code without a sign-in file is listed and reads "Not signed in to Claude Code".
5. AI-011 gives the rings to "the first two present of Claude, Codex, Cursor". "Present" there means *listed* (step 14),
   as in 2.10.1: a tool with nothing to show gets no ring. It is not the folder check of *Present and listed*.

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
| AI-008 | *Steps* 12 (`agy`); conflict 2 |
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

The parsers (bytes in, `Line` or a sign-in out) and the pure rules (file positions, estimate, waits, staleness, limit
names, ring colour, reset time) are functions of the module `ai_usage` of the crate `holm-tools`, which sees only
`holm-base` and `holm-data`. The phase machine, events, effects and the building of the views are the area `ai` of
`holm-core`, on the main thread. The view types are in `holm-view`. The jobs, which open files, send requests, read
SQLite, open Cursor's sign-in and start `agy`, are in the program crate `holm` and answer with events. Nothing read from
an AI tool is ever written to disk.

| What | Type | Owner | On disk | At the end of the program |
| --- | --- | --- | --- | --- |
| `AiUsage` (default `true`), `AiRings` (default `true`) | bool | settings | `settings.json`, synced (ACC-011) | kept |
| `Ai` (default `"claude"`), `AiPath` | text or null | settings | `settings.json`; `Ai` synced, `AiPath` not | kept |
| Consent for this computer | `Answers["ai-usage"] = { Yes, At }`, missing = no answer | core | `holm3.json`, never synced (`storage.md` S8) | kept |
| Tool folders and environment variables | `ToolPaths`, resolved once per run by the first job that needs them | job side | no | lost |
| Which tools are here | `present: set of tools`, replaced by every `ToolsFound` | core | no | lost |
| When the first pass or card may run | `start_at: Mono` = `Started` + 8 s | core | no | lost |
| Page shown, notch covered, self-test | `page: bool`, `covered: bool`, `sample: bool` | core | no | lost |
| Phase | `Phase`: `Unknown` (switch or answer not loaded yet), `Off`, `Asking`, `Declined`, `Idle`, `Passing(Pass)` | core | no | lost |
| Running pass and unanswered operations | `Pass { ops: set of OpId }`; `pending: map OpId → kind` (a kind is the log read of one tool, one vendor's sign-in or request, the desktop app, `agy`, the tool check), which outlives the pass | core | no | lost |
| A pass has ended or been cut off | `seen: bool`, false again after *Stop here* | core | no | lost |
| Per vendor: chain in progress | `VendorRun { token: Option<Secret>, account, first_reason, retried: bool }`, kept outside the pass; emptied, the token wiped, with the vendor's last answer, with the `Cancel` of its operation (*Stop here*, `AiUsage` off) and with a `WorkerDied` naming it | core | no | lost |
| Per log: position and parsed data | `map path → LogState` (below) | core | no | lost |
| Per tool: results of vendors and the desktop app | `ToolUsage { limits, last_reported: Wall, reason }`; Codex limits, the estimate, tokens and sessions are computed from the `LogState`s, so Codex limits go with their log after 7 days | core | no | lost, also kept after `AiUsage` off until the end (AI-001) |
| Per vendor: next allowed request and refusal count | `VendorGate { next: Mono, refusals: u8 }` | core | no | lost |
| Sign-in tokens (Claude, Copilot, Cursor) | `Secret` text, memory only, wiped when dropped | the job that read it, then `VendorRun` until that vendor's last answer | no | lost |
| Antigravity: next try of the desktop app and of `agy` | `desktop_next: Mono`, `agy_next: Mono` | core | no | lost |
| View of the rings, the page and the button | the view types below | core | no | lost |

**Logs.** The reading job keeps nothing between passes; the core gives it the positions and merges what comes back.

- `LogRequest { tool, known: map path → Position { length, written, offset } }`, one per tool and one job each, so a
  folder that hangs holds back only its own tool (*Threads*, below). The job lists the folders itself. `offset` is the byte after the last LF, so an unfinished line is read again and no partial line is stored.
- `LogDelta { tool, path, position, subagent, from_start, lines: Vec<Line> }`. The job also returns the paths it found
  too old or gone; their `LogState` is removed. Gone means that the listing of its folder worked, or the folder no
  longer exists, and the file is not in it. A locked file, and a file in a folder that exists but cannot be listed, gives
  no delta, so its state stays; the core drops a state whose write time has passed the age limit of its tool. A log that
  was read but has no line with a marker still gives a delta, with no lines (so a Claude log alone gives the 0 % estimate).
- `LogState { position, data }`. `from_start = true` empties `data` before the lines are applied, so a reread replaces
  and never adds. `data` per tool, fields as `formats-neighbours.md` 9.3 to 9.8:
  - Claude: `entries: map sequence number → (tokens, time)`, kept for 7 days, and beside it `ids: map message id →
    sequence number`. A known id replaces the tokens of its entry and keeps its time; an unknown or missing id, or one
    whose entry is gone, makes a new entry. The 512-id rule of 9.3 empties `ids` only, when it holds more than 512; the
    entries and their tokens stay. Also folder, step, `last_was_user`, `ended`.
  - Codex: folder, step, `ended`, the session's total tokens, the last limit report with its time.
  - Gemini CLI, Antigravity, Copilot, Pi: entries (key, time, tokens, prompt); a prompt is an entry with 0 tokens and
    `prompt` set, and counts as activity. Keys count once per log; Copilot keys once over
    all its logs.

**Threads.** A job that opens files of another program or starts one (`FindTools`, `ReadLogs`, `ReadSignIn`,
`AskDesktop`, `RunAgy`) runs on a thread of its own, started for the job and ended with it (as the file dialogs of
`platform-windows.md` C.30), not in the job pool: a folder on a dead drive can block such a thread for good, and it
must not take a pool thread from updates or the account. A kind still in `pending` is not started again, so there are
at most twelve such threads (the tool check, six logs, three sign-ins, the desktop app, `agy`). `Request` and
`OpenTarget` run in the pool; a request ends by its time limit.

**Message types** (names are free, members are not):

| Type | Members |
| --- | --- |
| `Tool` | `Claude`, `Codex`, `Gemini`, `Antigravity`, `Copilot`, `Pi`, `Cursor` |
| `Vendor` | `Claude`, `Copilot`, `Cursor` |
| `Line` | `ClaudeUser { folder }`; `ClaudeReply { folder, ended, step, usage: Option<{ id, time, tokens: u64 }> }`; `CodexEnded`; `CodexOpen`; `CodexFolder(text)`; `CodexReport { time, total_tokens, limits }`; `CodexCall { step }`; `Entry { key, time, tokens: u64, prompt: bool }`; a member that a line can lack is an `Option` |
| `Limit` | `name`, `group: Option`, `used: f64`, `reset: Option<Wall>`, `window_minutes: Option<u32>`, `paused: bool` |
| `SignInResult` | `Token { token: Secret, expires: Option<Wall>, account: Option }`, `Reason(NotSignedIn, Expired, NotOpenable, Keyring or Database)`, `Absent`; `Database` shows the text of `NotSignedIn` |
| `HttpOutcome` | `Offline`, or `Answer { status: u16, retry_after: Option, body: Malformed or Limits(Vec<Limit>) }`; an empty list is an answer without limits |
| `Report` | `Vec<Limit>` |
| `DesktopFail` | `NotHere`, `Refused`, `Offline`, `BadAnswer` |
| `AgyOutcome` | `Report(Report)`, `NotFound`, `Failed` |
| `AiChoice` | one of the five sites, `LastProgram`, `ChooseApp`, `Off` |
| `AiTarget` | `Site(address)` or `Program(PathBuf)` |
| `ToolPaths` (job side only) | the folders of `formats-neighbours.md` 9.1 and 9.9 to 9.13, `state.vscdb`, `cli-config.json`, the folders of `PATH` |

**View types** (area `Ai`; every `Text` is a finished string, `view-models.md` rule 3: the core takes it from the
catalogue with `holm_view::t` or `fill` and formats numbers and dates; project names and steps are `CleanText`):

- `AiPageView { question: Option<{ title, body, reads: Vec<Text> }>, cards: Vec<ToolCard>, empty: Option<Text>,
  allowed: bool }`; `allowed` shows "Allowed on this computer" with *Stop here*.
- `ToolCard { tool, ring: Option<f32>, head: Option<Text>, stale: Option<Text>, groups: Vec<{ title: Option<Text>, rows:
  Vec<{ name: Text, reset: Option<Text>, used: f32, used_text: Text, paused: bool }> }>, reason: Option<Text>,
  sessions: Vec<Text>, more: Option<Text>, working: bool }`.
- `RingView { tool, percent: Option<f32>, stale: bool, working: bool, name: Text }`; `percent` is the exact value.
- `AiButtonView { choice: Option<{ name: Text, tooltip: Text, picture }>, last_program: Option<text> }`; `picture` is the
  service's picture, or the general program icon for `custom`; `name` is the service's name or the file name without
  extension. `last_program` comes from `AiPath`.

**Sample data** (self-test, OVL-046): the program builds the area with `sample = true`; it then reads nothing, treats
the phase as `Idle`, sends `allowed: false` (2.10.1 had no *Allowed* line, so the pictures have none), gives the session
"WinNotch" no step (it reads "Working") and fills
the views with the data of the row `ai-usage.png` of the picture table in `ci.md`, which is the one source of these
values (the pictures are compared). Where that row names no bar, Claude has one bar "Current session". In the
Antigravity groups the weekly bars reset in 6 days and the 5-hour bars in 4 h, counted from the fixed clock of
`ci.md`. The session "WinNotch" is Codex's and counts as working. Its trailing
figures are tokens, prompts and sessions; only what step 14 shows is drawn, so a card with limits shows no token count
and prompts are never shown.

**Consent.** `Phase` follows from `AiUsage`, the consent and the card:

- `settings.json` or `holm3.json` not loaded (also while a failed load is retried, `storage.md`): `Unknown`; nothing is
  asked and nothing is read, because the switch or the answer is not known. The event that makes the second of the two
  known sets the phase: `Started` (which carries the settings), `Loaded(Settings)` of a retry, or `Loaded(Holm3)`.
- `AiUsage` off: `Off`.
- On, no answer: `Asking` (card or page question).
- On, answer `Yes = false` (*Not now*): `Declined`; the page shows the question, the card never comes.
- On, answer `Yes = true`: `Idle` or `Passing`.

*Stop here* removes the answer from `Answers` (not `Yes = false`), so the page asks again and the card stays away in
this run (AI-001: "the question is back on the page"). At the next start without an answer the card comes again
(*proposal*; the chapter does not say whether *Stop here* counts as *Not now* for the card).

**Present and listed.** A tool is *present* (it is here) if its folder of `formats-neighbours.md` 9.1 exists; for Antigravity that is one of
`antigravity`, `antigravity-ide` or `antigravity-cli` inside `<home>/.gemini` (the bare `.gemini` of Gemini CLI does not
count); Copilot also
if its sign-in folder (9.10) exists; Cursor if `state.vscdb` exists and is not a link. `agy` alone makes nothing present. Presence decides
the card and the pace. A tool is *listed* (step 14) only with something to show; rings follow listing (step 15).

## Inputs and outputs

All messages are variants of the `Ai` area (`events-and-effects.md`, *The four top types*).

**Events in**

| Event | Sent by | Meaning |
| --- | --- | --- |
| `System::Started`, `System::Timer(Ai(Pass))`, `System::Timer(Ai(Card))`, `System::Resumed`, `System::WorkerDied` | program, main loop | start, pass due, card due, woke from sleep, a job died |
| `DiskEvent::Loaded(Holm3, ..)`, `Loaded(Settings, ..)` of a retry | disk | the stored consent answer or the switch is known |
| `Ai::Event::ToolsFound(OpId, present)` | job | which tools are here (only existence is checked) |
| `Ai::Event::LogsRead(OpId, tool, Vec<LogDelta>, gone)` | job | see *State*, *Logs* |
| `Ai::Event::SignIn(OpId, Vendor, SignInResult)` | job | token and expiry, not yet judged (Cursor also the account id, if one exists), a reason, or `Absent` (no sign-in to use and nothing to say, also a signed-out Copilot: nothing sent, the vendor's old reason is cleared; presence comes from `ToolsFound` alone) |
| `Ai::Event::Answer(OpId, Vendor, HttpOutcome)` | job | *State*, *Message types* |
| `Ai::Event::DesktopDone(OpId, Result<Report, DesktopFail>)` | job | the desktop app's limits, or why there are none: `NotHere` (Antigravity not present or no descriptor), `Refused`, `Offline`, `BadAnswer` |
| `Ai::Event::AgyDone(OpId, AgyOutcome)` | job | parsed report, not found, or failed (time limit, exit code, too long, malformed: all the same) |
| `Ai::Event::Opened(OpId, bool)` | job | the AI button's target opened or not |
| `Ai::Event::ProgramPicked(OpId, Option<PathBuf>)` | UI | the file picker closed |
| fact `NotchVisibility(..)` | `notch-cards.md` | `HiddenFullscreen` sets `covered`, the other two clear it; *Hide the notch* does not pause |
| fact `AiPageShown(bool)` | `notch-cards.md` | the open notch began or stopped showing `Tool(Ai)`, however it got there |
| facts `CardAnswered(AiConsent, id, Button(n))`, `CardTimedOut(AiConsent, id)`, `CardDismissed(AiConsent, id)`, `CardRefused(AiConsent, id, why)` | `notch-cards.md` | `Button(0)` = *Allow*, `Button(1)` = *Not now* |
| fact `SettingsChanged(set)` | `storage.md`, account sync | `AiUsage`, `AiRings`, `Ai`, `AiPath` changed, here or by sync |
| `Ai::Intent::Allow`, `StopHere`, `AiButton`, `Choose(AiChoice)` | UI | *Allow* on the page, *Stop here*, the button, a menu entry (a service, the last program, *Choose app…*, *Off*) |

**Effects and facts out**

| Effect | Target | Meaning |
| --- | --- | --- |
| `Ai::Effect::FindTools(OpId)` | `Job` | resolve folders and variables once per run; check existence only |
| `Ai::Effect::ReadLogs(OpId, LogRequest)` | `Job` | read from each offset (AI-002); parsers run in the job and return typed lines |
| `Ai::Effect::ReadSignIn(OpId, Vendor)` | `Job` | read one sign-in (steps 8 to 10) |
| `Ai::Effect::Request(OpId, VendorRequest)` | `Job` | one HTTPS request through the dialler (`dialler.md`, kind *fixed*). `VendorRequest` is `Claude(token)`, `Copilot(token)`, `CursorPeriod(token)` or `CursorSummary(account, token)` |
| `Ai::Effect::AskDesktop(OpId)` | `Job` | the Antigravity descriptor check and the request (9.12) over the dialler service `Antigravity` (`dialler.md`, kind *local*: no proxy) |
| `Ai::Effect::RunAgy(OpId)` | `Job` | start `agy` (9.13), 12 s, then end it and its children; needs no `UserAct` (step 12) |
| `Ai::Effect::OpenTarget(OpId, AiTarget)` | `Job` | open a site or program (AI-015, step 17) |
| `Ai::Effect::PickProgram(OpId)` | `Ui` | the system's file dialog for one program |
| `Setting::Set(Ai or AiPath, value)` | `Disk` | the menu choice |
| `System::Cancel(OpId)` | as the original | switched off, *Stop here*, or a pass cut off |
| `Disk::Save(Holm3, …)` | `Disk` | the member `Answers["ai-usage"]` after a change (1 s wait, `storage.md`) |
| fact `CloseNotch { stay_closed: false }` | `notch-cards.md` | a click on the AI button |
| fact `Popout(Request { kind: ToolLine, look, length: None, sender: None })` | `notch-cards.md` | the peek "Can't open {name}", for the peek's usual 3 s |
| fact `Card(Request { kind: AiConsent, id, .. })`, `CardDone(AiConsent, id)` | `notch-cards.md` | the consent card (step 2) |
| fact `SourceChanged(AiRings(Vec<RingView>))` | `notch-cards.md` | ring count, order and content; sent when it changes |
| fact `AiWorking(bool)` | `motion.md` | a ring's session is at work: the arc animation `Overlay(AiRing)` runs |
| `Log::Diag("ai", tool, number)` | `Log` | a reason for missing limits, written when a tool's reason changes; `diag.log` only; never a token or session content |

## Steps

**1. Start.** `Started` carries the settings; the answer is not known yet (`architecture.md` 3.7 reads `holm3.json` in
a job). When the phase is first set (*State*, *Consent*): with no answer and `AiUsage` on, arm `Ai(Card)` for 8 s after
`Started`; with `Yes`, arm `Ai(Pass)` for the same moment; if that moment has passed, for now. Nothing else happens
before these timers. With `sample = true` no timer is armed. The first `AiButtonView` is built on `Started`.

**2. The question.** When `Ai(Card)` comes due: send `FindTools` (existence only, AI-001 "nothing is opened for that").
On `ToolsFound` with at least one tool present, and `Phase` still `Asking`, ask for the card `AiConsent`: "Show your AI
usage?" / "Holm would read your AI tools' session files and sign-ins here, and ask their makers for your limits." with
*Allow* (main) and *Not now*; the look is the speedometer icon (step 14), the question as title and the sentence as
line, no progress and no picture; `auto_hide` 15 s, `waits: false`, `running: false`. No tool: no card. Quiet hours and *Mute
pop-outs* do not stop it; hidden by choice or for fullscreen it waits (silence table of `notch-cards.md`).

The page shows the same question with *Allow* whenever `Phase` is `Asking` or `Declined`, and under it the list:
"Reads: session files of Claude Code, Codex, Gemini CLI, Antigravity, GitHub Copilot and Pi; the stored sign-ins of
Claude Code, GitHub Copilot and Cursor; the access file of the Antigravity app." "Asks: Anthropic, GitHub, Cursor, and the Antigravity app on this computer; may
start `agy`." (*proposal*, text ids in the catalogue.)

- *Allow* (card or page): `Answers["ai-usage"] = { Yes: true, At: now }`, `Disk::Save(Holm3)`, `CardDone(AiConsent, id)`,
  start a pass (step 3). The view is updated at once: the question goes and "Allowed on this computer" shows. There are
  no cards and no empty text until the first pass has ended.
- *Not now*: `{ Yes: false }`, `Disk::Save(Holm3)`; the card never comes again.
- `CardTimedOut` or `CardDismissed`: nothing is written; next start asks again. A busy card slot queues the card
  (`notch-cards.md`), so `CardRefused` means another refusal: arm `Ai(Card)` again in 60 s (*proposal*). There is only
  one consent card, so its `id` is a constant.

**Help and privacy texts** (*proposal*, catalogue ids, shown by `hub.md`): beside `AiUsage` "Reads Claude Code, Codex,
Gemini CLI, Antigravity, GitHub Copilot, Pi and Cursor on this computer and asks Anthropic, GitHub, Cursor and the
Antigravity app for your limits; may start agy"; beside `AiRings` "Requires AI usage on the Start page. Only hides the rings;
reading goes on while AI usage is on."

The privacy text is the website's privacy page (`ci.md`, *Website*). The app itself holds no privacy text. The page gets
this paragraph, in an element marked `data-topic="ai-usage"` (*proposal*): "AI usage. Only after you allow it on a
computer, Holm reads there the session files of Claude Code, Codex, Gemini CLI, Antigravity, GitHub Copilot and Pi, the
access file of the Antigravity app, and the sign-ins stored by Claude Code, GitHub Copilot and Cursor. Each of these
sign-ins is sent only to its maker, Anthropic, GitHub or Cursor, to ask for your limits. Holm also asks the Antigravity
app on the same computer and may start its program agy. Nothing read is saved to disk. Turning off AI usage stops all of
this; AI usage rings only hides the rings."

**3. Pass cycle.** A pass starts on `Ai(Pass)`, on *Allow*, on `AiPageShown(true)`, on `Resumed` (*proposal*; also after
a screen unlock, the vendor waits still hold), and when `AiUsage` is switched on with a `Yes` answer. For every trigger:

1. `Phase` is `Idle`. Others drop it. The one exception: `Ai(Pass)` while `Passing` ends the old pass first (below).
2. `covered` is false; otherwise `Ai(Pass)` is re-armed for the normal period and nothing else happens.
3. Then `Passing`, and in the same call: `FindTools`; one `ReadLogs` for each of the six log tools; for each vendor
   whose `VendorGate.next` has passed: `ReadSignIn`, setting `next = now + 5 min` at once; `AskDesktop` if
   `desktop_next` has passed. A kind that is still in `pending` is not started again. All three waits (`VendorGate.next`, `desktop_next`,
   `agy_next`) count as passed when at most 5 s remain. `Ai(Pass)` is armed for 60 s (the cut-off
   below).

The pass ends when every operation of it has answered. The view is updated once, with all tools together (AI-001
"results appear together"). Then `Idle`, and `Ai(Pass)` is armed again, counted from this end: 60 s; 300 s if no tool is present and the page is not
shown; tolerance 5 s. If the 60 s timer fires while the pass still runs (a job hangs, for example on a dead
network drive), the pass ends with what arrived and the next one starts (*proposal*). Nothing is cancelled: the open
operations stay in `pending`, their answers are handled like answers in time (with a view update of their own, and
with the same follow-up: `Request`, `CursorSummary` or `RunAgy`, which joins the pass running then, if any), and so a
long first read finishes and a dead folder holds at most one job. `WorkerDied` removes its operations from the pass and
from `pending`.

**4. Switching off and *Stop here*.** `AiUsage` off: `Cancel` every pending operation, throw away its result,
disarm both timers, `CardDone(AiConsent, id)`, `Phase = Off`; send `SourceChanged(AiRings([]))` and `AiWorking(false)`;
rings, page and tool button go and an open AI page closes.
A cancelled log job stops before its next file and a cancelled request is
cut; a started `agy` cannot be cancelled and lives to its end, at most 12 s, and its answer is dropped.
Parsed results stay in memory (AI-001) but are not shown. *Stop here*: cancel the same way, remove the answer,
`Disk::Save(Holm3)`, forget all log states, results, `VendorRun`s, `present` and `seen`, send the same two facts, `Phase = Asking`. The
waits (`VendorGate`, `desktop_next`, `agy_next`) are kept, so after a new *Allow* the limits can take up to 5 minutes.
`AiRings` off hides the rings and sends `AiWorking(false)`; passes go on.
`AiUsage` switched on by sync or by hand while there is no answer: `Asking`, the page asks; the card comes at the next
start (*proposal*).

**5. Folders.** The jobs use the table of `formats-neighbours.md` 9.1 and the paths of 9.9 to 9.13. Paths and environment
variables are resolved once per run; whether a folder or file exists is looked at again in every pass, so a tool
installed while Holm runs appears. Every job checks this itself, so no job waits for `FindTools`.

**6. Reading a log (AI-002).** Exactly as `formats-neighbours.md` 9.2: per file a position; unchanged length and
write time is not read; not longer than before means from the start; from the start and over 8 MiB only the last
8 MiB without the first partial line (Codex also the first 64 KiB; a Gemini `.json` snapshot is not cut: it is read whole
up to 32 MiB); a line counts once its LF is written (Antigravity's
last line counts without it and its file is read again on each change); files not written for 7 days (Claude, Codex)
or 24 hours (the others) are skipped and their positions forgotten. The job opens every file read only and with full
sharing (read, write, delete), so the tool can write, rename and delete it meanwhile. A locked or denied file keeps its
old position and is tried in the next pass. Links found while listing are skipped, except the tool's own folder and the
Antigravity and Copilot transcripts. On Linux names are compared with case, on Windows without. Each tool's lines are
parsed in its own guard: an error in one tool's file gives that tool no new data and changes nothing for the others.

**7. What the lines give.** Rules of 9.3 to 9.8 and the chapter:

- **Whole numbers** everywhere are rounded half away from zero (49.9 reads "50%", 0.3 reads "0%").
- **Claude estimate (AI-003):** tokens per message id (last numbers, first time); entries older than 7 days are left
  out first (as 2.10.1), the rest grouped into 5-hour windows opening
  at the full UTC hour of the first message after the previous window closed. Estimate = current window ÷ max(busiest
  window of 7 days including the current one, 2,000,000), at most 100 %, one decimal, half to even. Reset = window
  start + 5 h. The estimate exists while Claude has a `LogState` (a log written in the last 7 days),
  even one without entries; without it Claude has no percentage. No open window: 0 %, no reset, "Quiet right now" when there is no reason to show. Bar name "Estimate ·
  5 hours"; below it the reason, or "{n} % of your busiest 5 hours" (both go into
  `ToolCard.reason`). Ring, headline and text show whole numbers.
- **Codex tokens:** shown only on a card without limits: the sum of the session totals of the logs written in the last
  5 hours (9.4).
- **Codex limits (AI-006):** the newest report over all logs replaces the whole set; names by window length
  (10080 "Weekly limit", 1440 "Daily limit", whole hours "<hours>-hour limit" (60 "1-hour limit", 300 "5-hour limit"), other "<minutes>-minute limit" (90 "90-minute limit"), unknown "Reported
  limit"); stale after 15 minutes or once a reset passed, the percentage kept.
- **Tokens of 24 hours (AI-009):** Gemini CLI, Antigravity, Copilot, Pi; each key once; events in the future ignored.
  Entries older than 24 hours are dropped at every pass.
- **Sessions at work (AI-010):** Claude and Codex; at work while the log changed within 5 minutes and the turn has
  not ended; step text built as 9.3 and 9.4 (40 and 60 units, one line). Subagent logs add tokens but no session.

**8. Claude sign-in (AI-004).** At most every 5 minutes, and once more after a 401: read `.credentials.json`, else
`credentials.json` (9.9). Missing, a link, empty, over 64 KiB, unreadable, malformed, wrong shape or without token:
"Not signed in to Claude Code". Expired within one minute: "Sign-in expired · run claude once to renew it", nothing
sent. A token with a line break counts as not signed in. The refresh token is never read. The core judges the expiry
when the job answers.

**9. Vendor requests (AI-005, AI-019).** `next = now + 5 min` is set when the attempt starts (step 3), so a missing
sign-in and a failure wait as long as a good answer; a refusal replaces it with the longer wait, counted from the
answer. An answer with limits, from any vendor and also from Cursor's second request, replaces the kept limits, sets
`last_reported` and clears the reason. After `SignIn` with a
token `VendorRun` keeps the token and sends one `Request`. Anthropic: 9.9; the answer replaces the estimate, current
session first; an answer without limits goes back to the estimate. Copilot: 9.10, only the `github.com` sign-in; not
signed in: no request and no reason; the headline is "Premium requests". 401 from Anthropic: send `ReadSignIn(Claude)`
once more in the same pass and set `retried`; a second `Request` only if the new token differs from the kept one and is valid.
A 401 while `retried` is set is final. Without a second request, or after a second 401, the
reason is "Sign-in no longer valid · run claude once". Kept tokens are dropped with the vendor's last answer. A 429
(Copilot also 403) counts one refusal; any 200 sets the count back to 0. `Retry-After` is read as seconds or as an HTTP
date.

**10. Cursor (AI-017, AI-018).** Only if `state.vscdb` exists and is not a link, else `Absent`. `ReadSignIn(Cursor)` is one job in `holm`
(it needs `holm-tools`, `holm-crypto` and the backend) that runs the whole chain, so the sealing key never enters the core: it reads the one value (9.11) through
the trait `ForeignDb` (architecture 6.3), and for a sealed value on Windows reads `Local State`, opens its key with the
foreign-seal call of `Secrets` and calls `cursor_open` (`crypto.md` F19); on Linux it calls `cursor_open` with the fixed
key. It checks the token shape, takes the account id from the token, else from `cli-config.json`, and returns token, expiry and
account. A token that expires within one minute is not sent: "Sign-in expired · open Cursor once to renew it"; one
without expiry counts as valid. Else `Request(CursorPeriod)`. If that answer has no limits, is not a 429 and an account exists, the core adds
`Request(CursorSummary)` to the pass and `VendorRun` keeps the first reason. The reason shown is the first answer's, unless that was
a good answer without numbers; then the second's. If the second
answer has limits there is no reason at all. Reasons: the table of AI-017.

**11. Antigravity desktop app (AI-007).** Every job answers exactly once. This one answers `NotHere` if Antigravity is
not present; else it checks each
`hub_*.json` newest first (9.12: name, size, port, pid, process name and folder, process older than the file, token),
within 4 s for all, and sends the quota request to `127.0.0.1` only for a descriptor that passed every check. Start time
and program path of the pid come from the platform trait `Processes`. `DesktopDone` with limits:
`desktop_next = now + 5 min`; without: `now + 1 min`.

**12. `agy` (AI-008).** Only as a follow-up: when a `DesktopDone` has no limits (every `DesktopFail`, `NotHere` too) and `agy_next` has passed,
`RunAgy` is added to the pass. While the desktop app's last answer was good and it is not due, neither runs. The job
answers `NotFound` without starting anything if Antigravity is not present or `agy` is not found (9.13). `RunAgy` rests
on this computer's stored consent (`Answers["ai-usage"]` with `Yes`), not on a `UserAct`, so a timer may send it, as
`StartHandy` may at start; a synced `AiUsage` gives no pass without that answer. Started hidden, in the home folder, input closed,
error output discarded, 12 s, then it and all it started are ended (`Processes`). `run` gets an `output_limit` of
393,216 bytes (no text under 131,072 units of 9.13 is longer). Ended at the limit, an exit code other than 0, output
that fills `output_limit` or decodes to 131,072 units (UTF-16) or more, and malformed output are one failure. `agy_next` is 5 minutes after success,
1 minute after failure and after
`NotFound` (which gives no reason).

**13. Old numbers.** A failure of any vendor, also a sign-out, keeps the last limits until the end of the program. Stale:

| Source | Stale after | A passed reset also dims |
| --- | --- | --- |
| Anthropic | 10 minutes | no (AI-005) |
| Cursor, Copilot | 10 minutes | yes |
| Antigravity | 5 minutes | yes |
| Codex | 15 minutes | yes |

A passed reset reads "Resetting". A number is never invented and never set to 0 by staleness. Reset and stale texts are
made again at every pass, so they are at most one period old while the page is shown.

**14. The page (AI-013, AI-016).** Tool `ai`, tooltip "AI usage", heading "AI usage", cards in the order Claude, Codex,
Gemini CLI, Antigravity, GitHub Copilot, Pi, Cursor. A tool is listed if it has a percentage, a session at work,
an entry or prompt in the last 24 hours, or limits (so Codex, which has no such entries, needs limits or a session, as
AI-006 says); Claude, Copilot and Cursor also with only a reason while the tool is present (AI-013: the reason shows
for every tool that is known to be installed; Claude without any sign-in file then reads "Not signed in to Claude
Code"; Copilot without a sign-in has no reason).

A limit row's "{n}% used" gets " · Paused" when `paused`. Within an Antigravity group the longest window comes first.
A bar above 0 % is at least 4 px long.

*Reason lines*, below the limits and the stale text: Claude its reason, or with an estimate the line of step 7. Copilot
and Cursor their reason while one is known. Cursor without limits and without a reason (no answer yet): "Live limits
unavailable". Antigravity without limits: always "Live limits unavailable" and no other text. Codex, Gemini CLI and Pi:
never. A Copilot that is not signed in has no reason and no "Live limits unavailable" (AI-019, as 2.10.1): it is listed
only with local activity, and shows that.

*Before the first result* (`Unknown`, or `seen` false): heading only, plus the question in `Asking` and `Declined` or
"Allowed on this computer" after *Allow*; no cards and no empty text. `Off` has no page.

*Layout* (2.10.1; sizes in device-independent pixels; "dim" and "faint" are the notch's secondary and faint ink of
`look.md`; cards have no background, border or padding):

- Page: one column, 16 between the heading and each card, margins left 2, right 4. Heading "AI usage" 11, dim.
- Card head: the 34 ring at the left, then 10, then the column name (12 semibold) and under it the percentage (22 light;
  dim when stale) or the tokens (16 light), centred on the ring's height.
- Group title: 11, dim, 10 above.
- Limit row, 9 above: line 1 the name (11, cut with "…") and at the right the reset (10.5 faint, 8 from the name); 4
  below it the bar, 4 high, corners 2, track `#2D2D2D`; 2 below that "{n}% used" (10.5, dim).
- Stale, reason, "and {n} more at work" and the empty text: 10.5, faint, wrapped, 6 above.
- Session row, 8 above: a `#00FF88` dot 6×6, 1 below the middle, then 7, then the text 11 dim, cut with "…".
- *Ring* of size s (18 closed, 34 on the page): stroke w = max(1.8, s/11), centre-line radius R = (s − w) / 2. The track
  is a full circle of R and width w (colour: DSN-011 in `look.md`); the arc has the same R and width, round caps,
  clockwise from twelve. Mark in the middle, size 0.46 × s rounded (8 and 16). Inner arc: radius R − w − 0.8, width
  max(1, 0.55 × w), round caps, 22 % of a circle, ink; on the page it stands, starting at twelve.
- Tool icon (speedometer): on a 14×14 grid, stroke 1.2, round caps:
  `M2.3,10.9 A5.45,5.45 0 1 1 11.7,10.9 M7.8,7.8 L9.7,5.6 M8.1,8.6 A1.1,1.1 0 1 1 5.9,8.6 A1.1,1.1 0 1 1 8.1,8.6 Z`.

*Texts.* Summary: "{n}%" or "{n} tokens · 24 h". `{n} tokens` is grouped by thousands as Holm's language does (*proposal*
table, the picture compare confirms it: `en` 102,200; `de`, `es`, `it` 102.200; `fr` with U+202F; `gsw` with U+2019).
"Last reported {date and time} · may be outdated" and resets more than 6 days ahead write the date and time as
`d MMM HH:mm` ("8 Jan 09:00"), nearer days as `ddd HH:mm`, today as `HH:mm`, with the day and month names of
`widgets-and-text.md` and this order in all six languages (*proposal*).

Reset rules, stale text, reasons, at most two sessions plus "and {n} more at work" and the empty text are those of
AI-013, all translated in the six languages (OVL-044). Below the numbers: "Allowed on this computer" with *Stop here*.
Marks: AI-016, in the design's ink colour, Gemini CLI and Copilot on a white rounded tile. More than 260 px high: it
scrolls and keeps its place on refresh.

**15. Rings (AI-011, AI-021).** With `AiUsage` and `AiRings` on and `Phase` `Idle` or `Passing`: the first two listed
tools (step 14) of Claude, Codex, Cursor, Claude and Codex also without a percentage, Cursor only with one
(conflict 5); first left, second right, a single one right; each widens the
notch by 48 px. Size, colours (`#00FF88` below 50 %, `#F2FF00` from 50 %, `#FF3F00` from 70 %, decided on the exact
value), empty part per DSN-011, no arc below 0.5 %, full from 99.5 %, inner arc at 1.4 s a turn while a session works,
stale at 45 % opacity, fades 260 ms after 120 ms in and 110 ms out, no fade after `AnimationsInForce(false)` (`motion.md` M8.4): as AI-011. The fade is
drawn by `holm-ui` (in: ease-out quadratic, out: ease-in quadratic) and is not the arc animation. Shown in
the states AI-011 lists, not in the slim shape, over a maximized browser, in fullscreen or with other pop-outs. Each
ring has the accessible name "{tool} usage {percent}" ("–" when unknown), updated with every view update. Without a
session at work the rings cause no redraw.

**16. Ring hover and click (AI-012).** `notch-cards.md` does both: it opens the page from a ring on the 140 ms rest or a
left click, and the menu on a right click; `overlay-window.md` owns the clickable area (only the notch's own shape, rings included, so a click beside it
reaches the window below) and the hand pointer. This area
only hears `AiPageShown`.

**17. AI button (AI-015).** Independent of `AiUsage` and of the consent. `Ai` maps to the five sites of AI-015,
`custom` to `AiPath`; null, an unknown value or `custom` without a path give no button. A click sends the fact
`CloseNotch { stay_closed: false }` and `OpenTarget`. A site is opened with the trait `Shell`. For a program the job first refuses a path that starts with
two slashes or backslashes, has a scheme other than a drive letter, is not absolute, does not exist or is a link; then `Shell` opens it
(Linux: a `.desktop` entry is started as an application). `Opened(false)` (also `WorkerDied` naming `OpenTarget`): the
`ToolLine` pop-out "Can't open {name}".

The menu (*Customize › AI button*) lists the five services, the last program if `AiPath` is set, "Choose app…" and
"Off". A service sets `Ai` and leaves `AiPath`; *Off* sets `Ai = null`; the last program sets `Ai = "custom"`; *Choose
app…* sends `PickProgram` (Windows offers `.exe`, `.lnk`, `.url`, `.appref-ms` or any file; Linux starts in
`/usr/share/applications`), and a picked path sets `AiPath` and `Ai = "custom"`; cancel changes nothing. A change, here
or by sync, updates `AiButtonView` in the same batch. `custom` neither overwrites another computer's choice nor is
overwritten by one (`account-sync.md`).

**State table** (`Phase` against every event; "–" means dropped, nothing changes). `NotchVisibility`, `AiPageShown` and
`SettingsChanged` always update `covered`, `page` and the button view first. `AiButton`, `Choose`, `ProgramPicked` and
`Opened` act the same in every phase.

| Event \ Phase | `Unknown` | `Off` | `Asking` | `Declined` | `Idle` | `Passing` |
| --- | --- | --- | --- | --- | --- | --- |
| `Started`, `Loaded(Settings)` of a retry, `Loaded(Holm3)` | once switch and answer are both known: phase by *State*, arm (step 1); else stays | – | – | – | – | – |
| `AiUsage` on | – | `Asking`, `Declined` or `Idle` by the answer; `Idle` starts a pass | – | – | – | – |
| `AiUsage` off | – (`Off` once loaded) | – | to `Off`, `CardDone` | to `Off` | to `Off` | cancel ops, to `Off` |
| `AiRings` changed | keep | keep | keep | keep | send or clear the rings, `AiWorking` | send or clear the rings, `AiWorking` |
| `Ai`, `AiPath` changed | button view | button view | button view | button view | button view | button view |
| `Timer(Ai(Card))` | – | – | `FindTools` | – | – | – |
| `ToolsFound` | – | – | card if a tool is present | – | store | store |
| `Allow`, `CardAnswered(0)` | – | – | save `Yes`, pass | save `Yes`, pass | – | – |
| `CardAnswered(1)` | – | – | save `No`, to `Declined` | – | – | – |
| `CardTimedOut`, `CardDismissed` | – | – | stays | – | – | – |
| `CardRefused` | – | – | arm card 60 s | – | – | – |
| `Timer(Ai(Pass))` | – | – | – | – | pass unless covered | cut off, then pass unless covered |
| `AiPageShown(true)` | – | – | page asks | page asks | pass unless covered | – |
| `Resumed` | – | – | – | – | pass unless covered | – |
| answer of a pending op | – | – | – | – | handle, view update | handle; last one of the pass: view update, to `Idle`, arm pass |
| `WorkerDied` naming a pending op | – | – | arm card 60 s (`FindTools`) | – | drop it | drop it; same as an answer |
| `StopHere` | – | – | – | – | cancel pending, forget, remove answer, to `Asking` | cancel pending, forget, remove answer, to `Asking` |

Answers of cancelled operations are dropped by `events-and-effects.md` part A.

## When something goes wrong

| Step | What fails | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| 2 | `holm3.json` cannot be written | nothing; the answer holds for this run | memory | next save (`storage.md`) |
| 2 | `holm3.json` lost or damaged | the question again | nothing | at the next start |
| 5 | folder missing or empty | tool not listed | – | next pass |
| 2 | `holm3.json` cannot be read | no card, no reading | the file, untouched | when it loads (`storage.md`) |
| 6 | file locked, denied, vanished | nothing for that tool | old position and results | next pass |
| 6 | line not JSON, or of an unexpected shape | nothing | the rest of the file | never for that line |
| 6 | one tool's data malformed in any way | that tool unchanged | everything else updates | next pass |
| 8 | sign-in missing, malformed, expired | the reason of AI-004 | last limits, dimmed when stale | 5 minutes |
| 9 | Anthropic 401 | "Sign-in no longer valid · run claude once" | last limits | next allowed time |
| 9 | 429 (Copilot also 403) | "Asked too often · trying again later" | last limits | waits 5, 5, 5, 8, 15 minutes, then 15; a longer `Retry-After` wins; a good answer resets the count |
| 9 | no answer in 15 s, network error, over 256 KiB, a server that stops sending | "Offline" | last limits | 5 minutes |
| 9 | other status | "Claude answered {code}", "GitHub answered {code}" | last limits | 5 minutes |
| 9 | Anthropic or Copilot answer not JSON or not an object | the old reason | last limits | 5 minutes |
| 9 | a JSON object without limits | Anthropic: the estimate again; Copilot: "No quotas reported for this plan" beside old numbers | Anthropic: nothing; Copilot: last limits | 5 minutes |
| 10 | Cursor answer malformed or without numbers | "No usage reported for this plan" | last limits | 5 minutes |
| 9 | Copilot 401 or 404 | "Sign-in no longer valid · sign in to Copilot in your editor" | last limits | 5 minutes |
| 10 | Cursor sign-in sealed with another key, damaged, unknown kind | "Couldn't open Cursor's stored sign-in" | last limits | 5 minutes |
| 10 | Linux sign-in in the system keyring | "Cursor keeps its sign-in in the system keyring · not readable yet" | – | 5 minutes |
| 10 | database busy over 500 ms, damaged, without the table or row, or no SQLite library | "Not signed in to Cursor" (9.11) | last limits | 5 minutes (a missing library: until a restart) |
| 11 | descriptor fails a check, process is another program | nothing sent; "Live limits unavailable" if no numbers exist | last numbers | 1 minute |
| 12 | `agy` hangs, fails, too much or malformed output | nothing more; the rest of the page updates | last numbers | about 1 minute |
| 3 | a job dies (`WorkerDied`) | that pass ends with what arrived | everything | next pass |
| 3 | a job hangs | the page keeps the last numbers of that kind | everything | the pass ends after 60 s; that kind again once its job has answered |
| 4 | switched off during a pass | rings and page go | memory, not shown | when switched on |
| 17 | target cannot be opened | "Can't open {name}" | the choice | next click |

A reason is logged as `Log::Diag("ai", tool, number)` when its number differs from the tool's last one, never a token, path or
session text (architecture 9.3, AI-001, AI-004, AI-018); `tool` is `claude`, `copilot`, `cursor` or `antigravity`. The
number is the HTTP status when it is not 2xx, else (also for a 2xx answer that is malformed or without limits or numbers): 1 not signed in, 2 sign-in expired, 3 offline, 4 bad
answer, 5 stored sign-in not openable, 6 system keyring, 7 database busy or missing library, 8 desktop descriptor
refused, 9 `agy` failed (*proposal*). `NotHere` and `NotFound` write nothing.

## Limits

| What | Value | Source |
| --- | --- | --- |
| first pass and card after start | 8 s | AI-001 |
| card shown | 15 s | AI-001 |
| pass period | 60 s; 300 s with no tool present and page closed; tolerance 5 s | AI-001, `events-and-effects.md` |
| passes at once | 1 | AI-001 |
| vendor requests | each at most every 5 minutes, after success or failure | AI-004, AI-005, AI-017, AI-019 |
| waits after refusal | 5, 5, 5, 8, 15 minutes, at most 15, unless `Retry-After` is longer | AI-005 |
| request time and size | 15 s, 256 KiB (Anthropic, Copilot, Cursor) | AI-005, `formats-neighbours.md` 2.1 |
| Antigravity desktop | 4 s for all descriptors, 128 KiB, descriptor 4 KiB | AI-007 |
| `agy` | 12 s, output below 131,072 units (read up to 393,216 bytes) | AI-008 |
| log age | 7 days Claude and Codex, 24 hours the others | AI-002 |
| first read of a long log | last 8 MiB; Codex also first 64 KiB | AI-002 |
| Gemini `.json` snapshot | 32 MiB | AI-009 |
| sign-in files | 64 KiB; Cursor value 64 KiB, sealed part 16 KiB, `Local State` 1 MiB, `cli-config.json` 256 KiB | AI-004, AI-018, AI-017 |
| token shape | Cursor 20 to 8192 units; Copilot 20 to 512 | AI-018, AI-019 |
| SQLite busy wait | 500 ms | AI-018 |
| Claude estimate floor | 2,000,000 tokens | AI-003 |
| Claude id memory | 512 ids per log, then the ids (not the entries) are emptied | `formats-neighbours.md` 9.3 |
| stale | the table of step 13 | AI-005 to AI-019 |
| a pass is cut off | 60 s (*proposal*) | this document |
| AI threads | at most 12, one per kind | this document |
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
- **SQLite.** Windows `winsqlite3.dll`, Linux `libsqlite3.so.0`, loaded at run time behind the trait `ForeignDb`
  (architecture 6.3). Missing on Linux: Cursor shows "Not signed in to Cursor".
- **Processes.** The trait `Processes` of `holm-platform` gives `info(pid) -> Option<{ started: Wall, program: PathBuf }>`
  and `run(program, args, folder, time_limit, output_limit) -> { exit, output }` with input closed, no window, error
  output discarded and the whole process tree ended at the limit. Both backends implement it. Whether the Linux app has the `resources/bin` layout is unknown (AI-007); if it does not, the check
  fails and nothing is sent.
- **`agy`.** `%LOCALAPPDATA%\agy\bin\agy.exe` or `~/.local/bin/agy`, then `PATH`. The tree is a job object on Windows,
  a process group on Linux.
- **AI button.** Windows offers `.exe`, `.lnk`, `.url`, `.appref-ms` or any file; Linux starts `.desktop` entries and
  other programs, the picker opens in `/usr/share/applications`.
- Nothing is hidden on one system only; Cursor's keyring case is a reason on the card, not a hidden switch.

## Tests

Core tests are event lists with fake `Now` (`events-and-effects.md`); parser tests use the vectors AI1 to AI16 of
`formats-neighbours.md` 9.14 and synthetic files only. No test reads a real home folder, sign-in or AI log, and no test
contacts Anthropic, GitHub or Cursor: the dialler is given a local fake server
(dev addresses for the three AI services, `dialler.md`).

| Test | Proves |
| --- | --- |
| T1 consent first | AI-001: with `AiUsage` on and a Claude folder present, until *Allow* no `ReadLogs`, `ReadSignIn`, `Request`, `AskDesktop` or `RunAgy` effect exists, also before `Loaded(Holm3)`; the card comes once; `CardRefused` brings it again |
| T2 not now, restart | no card, page shows *Allow* |
| T3 two computers | a synced `AiUsage` gives no pass without this computer's answer |
| T4 stop here | rings gone, no pass after restart; no tool: no card |
| T5 switched off 10 min | no AI effect at all |
| T6 rings off | no ring, page numbers current, help text says reading goes on |
| T7 covered, page opened | no pass while covered; opening starts one unless one runs |
| T8 one tool malformed | all others update (one case per tool) |
| T9 stalled server | request ends after 15 s, next pass runs |
| T10 privacy text | website test: the `data-topic="ai-usage"` element of the privacy page names all seven tools, the three vendors, `agy` and *AI usage* |
| T11 piece by piece | AI-002 four lines, with a sharing check that renames and deletes the file while open (real file system, both systems) |
| T12 estimate | AI-003 three lines (vectors AI1); the bar is named an estimate, never a limit |
| T13 Claude sign-in | AI-004 four lines; no file of Holm contains the token (grep over the test data folder and `diag.log`) |
| T14 Anthropic | AI-005: one request in 5 minutes; 500 keeps and dims; malformed keeps; the private proxy: a `release` dialler whose `proxy` answers `10.0.0.1:8080` and whose recording `wire` refuses every connect (`dialler.md`) connects there for the Anthropic row |
| T15 Codex | AI-006 four lines (AI3, AI5) |
| T16 Antigravity | AI-007 three lines (AI15; a fake `Processes` whose `info` names a `resources/bin/language_server` beside an `app.asar` in a temporary folder, the descriptor pointing to a local fake server); AI-008 two lines with a fake `Processes` whose `run` of `agy` ends at the time limit (the real tree kill: `platform-windows.md` T54) |
| T17 tokens | AI-009: the lines below this table, giving Gemini 130 then 143, Antigravity 131 then 1130, Copilot 540, Pi 240; the 25-hour line; a reread from the start does not double |
| T18 sessions | AI-010 three lines (AI2, AI4) |
| T19 rings | AI-011 five lines; no redraw without a session (frame counter) |
| T20 ring input | AI-012 three lines (with `notch-cards.md`); `AiPageShown` starts a pass; the click-through line needs a real window (both systems) |
| T21 page | AI-013 five lines, all six languages, screenshot compare in the self-test |
| T22 no rings outside | AI-014: nothing drawn outside the notch's shape |
| T23 AI button | AI-015 three lines; picker cancel and pick; a link and a network path are refused |
| T24 marks | AI-016 in a light and a dark design without network |
| T25 Cursor | AI-017 four lines (AI11, AI12) |
| T26 Cursor sign-in | AI-018 four lines (AI13, AI14; a Windows vector sealed in the test with a test DPAPI key); database unchanged by hash |
| T27 Copilot | AI-019 three lines (AI8, AI9, AI10) |
| T28 AI-020 | the Claude line opens the website |
| T30 pass rules | a pass with a hung job ends at 60 s, no second job of that kind starts, a late answer is stored; 600 Claude ids keep every token; a failed request is not repeated for 5 minutes; no `RunAgy` while the desktop app's last answer was good; a passed reset does not dim Anthropic |
| T29 accessible name | AI-021 with the platform's accessibility tree; Narrator and Orca by hand |

Lines of T17 (`t` = now; only the members shown matter):

- Gemini: `.json` `{"messages":[A]}` and `.jsonl` of the same name with A and `{"$set":{"messages":[A,OLD]}}`, a second
  `.json` `{"messages":[B]}`; A = `{"type":"gemini","timestamp":t,"id":"a","tokens":{"total":110}}`, OLD the same with id
  `old`, total 9999, two days ago, B id `b`, total 20: 130. Then a line with id `c`, total 13: 143 once its LF is there.
- Antigravity (`step_index`, `source`, `type`, `status`, `created_at` = t): a user step 0; step 1 `MODEL`
  `PLANNER_RESPONSE` `DONE` with `input_tokens` 40, `cache_read_tokens` 72, `output_tokens` 19, written twice; step 2 the
  same kind `RUNNING` with `input_tokens` 999: 131; step 2 rewritten as `DONE`: 1130.
- Copilot: a `user.message`; a `session.usage_record` with `data.usage` `inputTokens` 500, `outputTokens` 40,
  `cacheReadTokens` 100, `accounting.usageId` `stable`, repeated under another `id` in a second session: 540.
- Pi: a `message` of role `assistant` with `message.usage.totalTokens` 150 and a `compaction` with `usage.totalTokens`
  90: 240.

Needs a real system: T11 (file sharing), T20 (click-through), T26 Windows part (DPAPI), T29 (screen readers),
and the self-test pictures of T21.

## Not in this document

- **Neighbours.** Every file layout, request and answer field: `formats-neighbours.md` section 9. Connections, proxy
  and certificate checks: `dialler.md`. Cursor's cipher and Windows key: `crypto.md` F19. `holm3.json` and its
  `Answers`: `storage.md` S8. The consent card's look and slot: OVL-024 in `notch-cards.md`, as are hover and click on a
  ring. Ring shape in the notch, the clickable area and the slim shape: `overlay-window.md`. Switches on the Start page and in General: `hub.md`.
  The empty part of the ring: DSN-011 in `look.md`. Sync of `AiUsage`, `AiRings`, `Ai`: `account-sync.md`.
- **AI-014**, the old usage circle: left out (R4).
- **AI-020**, the AI button opening the installed app: not for the first release.
- **Licences** of borrowed marks (Codenotch, Simple Icons, Lobe Icons): shipped with Holm, listed by the release
  document.
- **Open:** conflicts 1 to 5 above; the lines marked *proposal*.
