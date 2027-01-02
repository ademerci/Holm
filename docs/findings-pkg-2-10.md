# Findings of package 2.10 (outside tools and AI usage, logic only)

Built from `tools-outside.md`, `ai-usage.md` and `formats-neighbours.md`, as pure functions with the vectors of
those documents as tests:

- `holm-base::url`: the escape of 2.1, the normalisation of 2.3 (UR1 to UR7), the lenient decoding of 5.4.
- `holm-wire::focumon`: head judgement, status, name, picture address, reply (3.3 to 3.7: FO1 to FO15, FO-I1 to
  FO-I7, FO-H1 to FO-H11).
- `holm-data::totp`: 5.1 and 5.3 to 5.8 (TO6, TO10 to TO22; TO1 to TO5 are in `holm-crypto`).
- `holm-tools::weather` (6.1 to 6.3: WE1 to WE7, TLB-001 words and icon kinds), `holm-tools::search` (E1),
  `holm-tools::ai_usage` (9.3 step text, 9.4 Codex lines, 9.9 sign-in file and Anthropic answer: AI2 to AI7, AI17).

Not built yet (the second builder of this package, or a follow-up):

1. **Core area `outside` and area `ai`** (state tables Weather, Place field, Position, Scan, Dictation, Focumon,
   Screenshot card, Code store; `ai-usage.md` phases, pass cycle, consent, rings). `holm-core/src/outside` and
   `src/ai` are still empty. The table tests of both documents are therefore missing.
2. **Focumon listener thread** in `holm-net` (bind `127.0.0.1:47631`, 8 connections, 5 s): the pure checks it calls
   exist; the socket part and its local-socket test (TLB-024) are not written.
3. **AI readers not built**: 9.2 piece-by-piece log reading, 9.5 Gemini, 9.6 Antigravity transcripts, 9.7 Copilot,
   9.8 Pi. Built in round 4 (`holm-tools::ai_usage::vendors`): 9.1 folders, AI-003 estimate (AI1), 9.10 Copilot
   (AI8 to AI10), 9.11 Cursor value shape, token and answers (AI11 to AI13; AI14's opening is tested in
   `holm-crypto`), 9.12 and 9.13 reports (AI15, AI16). `Limit` gained `group` and `paused`. The file, SQLite, DPAPI,
   process and request parts of 9.10 to 9.13 are the jobs' and not written.
4. **Handy** (10.2, 10.3), screenshots (S1 to S6), QR scan, icon drawing (TLB-002): platform or painter parts.
5. **Time text (2.2 item 5)** lives privately in `ai_usage` (marked `shortcut:`); it should move to `holm-base`
   when a second reader needs it. The forecast slot time of 6.2 is read by its own strict `YYYY-MM-DDTHH:MM[:SS]`.
6. AI-006 60 minutes and 7. the twin rule without a reset: settled in `findings-answers.md` Round 3; the code
   already matched, test `round_3_window_names_and_twins` pins 60, 300, 90 and both twin cases.
8. **Gap:** 9.12 says a bucket without a name of its own is "named by its window as AI-006 does"; AI-006's names
   are written capitalised here (`Reported limit`), as the page shows them.

## Round 5 (core areas, listener, 9.2)

Built:

- `holm-core::outside`: the *Weather* table (W4; tests for TLB-005: one request per 30 min, 5 min retry, nothing
  after 3 h, new place at once, nothing with `Weather` off, coordinates in the address, answer without `current`) and
  the *Focumon* table with F1, F3, F4, F5 (TLB-023: 2:00 to 3:00 in 60 wake-ups, gone, 151 s stale, count-up of
  3600 s arriving 1 s after start; picture cancel on a new address; chip and "Can't open Focumon").
- `holm-core::ai`: phases and consent, card, pass cycle, cut-off at 60 s, `pending` kinds never started twice,
  5-minute vendor waits with 5 s slack, switching off and *Stop here* (T1 to T5, T7, the pass rules of T30).
- `holm-net::focumon`: the listener thread (`127.0.0.1:47631`, queue 8, 8 connections, 5 s), with the TLB-024 test
  on a loopback port 0: recorded requests, refusals of 3.7, loopback only, port taken, off closes the port.
- `holm-tools::ai_usage::log`: 9.2 piece-by-piece reading (positions, from the start when not longer, 8 MiB tail
  without its first line, Codex head 64 KiB, lines over 8 MiB skipped, CR, markers, Antigravity's last line, ages).

Gaps (still open):

1. `outside`: the tables *Place field*, *Position*, *Scan*, *Dictation*, *Screenshot card* and *Code store* are now
   pure steps in `outside::tables` with every-cell tests (round 6), but `State::handle` does not drive them yet, so
   their effects (`Net`, `AskPosition`, scan window, Handy, cards, `Disk`) and their views are not sent; Weather builds
   no view text (W1, W5) and only sends `WeatherNow`.
2. `outside` and `ai` send their facts (`CloseNotch`, `ToolLine`, `Card`, `SourceChanged`, `AiWorking`) as own effects:
   `facts::Fact` has no variants for them yet (the owner of `notch-cards.md` adds them).
3. `ai`: the merge of `LogDelta`s into `LogState`, `ToolUsage`, reasons, `VendorRun` retries (401, 429), the desktop
   and `agy` follow-ups and all views (rings, page, button) are not built; events carry no payload yet.
4. The listener hands statuses with the anchor relative to their arrival (`read_status(.., 0)`); the core adds its
   `Mono` on handling, so the time between accept and handling is not counted (at most a few ms).
5. 9.2: a Gemini `.json` snapshot read whole up to 32 MiB is the caller's (it is not a line log); not written.
6. The program crate does not yet start the listener or the log jobs.

## Round 7 (builder part 1: wiring)

Built:

- `outside`: `State::handle` drives the six tables of `outside::tables`. Operations with their own effects and stale
  answers dropped: place search (`PlaceSearch`, `Outside(Suggest)` 250 ms), position (`AskPosition`, the found place
  loads the weather), scan (`Outside(ScanDelay)` 250 ms, `Grab`, `CreateWindow`, `ReadQr`; `Ending` and `WorkerDied`),
  card text (`ReadText`). Every other action goes out as `Effect::Table(table, act)` for the owners of cards, Handy,
  disk and views.
- `facts::Fact::Card(CardFact)` heard by `Overlay`: `CloseNotch`, `ToolLine`, `AiConsent`, `AiConsentDone`,
  `AiRings(Vec<RingView>)`, `AiWorking`. `outside` and `ai` no longer send these as own effects.
- `ai`: `SignIn` and `Answer` carry `SignInResult` and `HttpOutcome`; `VendorRun` (token as `Zeroizing`, wiped with the
  last answer, switch-off and *Stop here*), the Anthropic 401 re-read in the same pass, refusals 5, 5, 5, 8, 15 minutes
  with a longer `Retry-After` winning and 200 resetting, Copilot 403/401/404, reasons with texts and
  `Log::Diag("ai", vendor, number)` only when the number changes; rings of vendors with limits (stale after 10 min,
  never set to 0), sent at the pass end and for late answers.

Still open (part 2): the `LogDelta` merge into `LogState` and the Claude estimate ring, Codex/Antigravity stale rules,
Cursor's `CursorSummary` follow-up and its AI-017 reasons (the Cursor "answered" text is marked `shortcut:`), desktop
and `agy` follow-ups, the page and button views, `AiWorking` from sessions.

## Round 8 (builder part 2: program jobs)

- `holm/src/jobs.rs`: `focumon` runs `outside`'s `Listen`/`StopListening` with `holm_net::focumon::Listener`
  (`ListenerUp`, `ListenerBusy`, `FocumonStatus`; a second `Listen` starts nothing; stop drops and closes the port),
  tested on loopback port 0 (TLB-024 from the program's side). `Listener::start_on` is public for that.
- `read_logs` runs `ai`'s `ReadLogs` over the listed files with 9.2: read only, positions kept per file, too old or
  no longer listed files forgotten, a read error keeps the old position. Cursor has no log and reads nothing.
- AI-006 (60, 300, 90) and the twin rule without a reset stay pinned by `round_3_window_names_and_twins`.

Still open: the program has no core loop yet (wave 4), so `main` does not call these jobs; `jobs.rs` allows dead code
until then (marked `shortcut:`). Deltas are not yet merged into `LogState` (the core's part).

## Round 9 (log merge and estimate)

Built:

- `holm-tools::ai_usage::claude_line` (9.3): user lines (turn open, folder from the raw `"cwd":"` within 1023 bytes,
  never a cut one), assistant lines (folder, ended, last step, usage = input + cache creation + output with id and time).
- `holm-core::ai`: `Event::LogsRead` carries `Vec<LogDelta>` and the gone paths; `LogState` per path with
  `ClaudeLog` (entries by sequence, ids with the 512 rule, known id replaces tokens and keeps time) and `CodexLog`
  (folder, step, ended, total, last report). `from_start` empties first; gone paths and states past 7 days are
  dropped; *Stop here* forgets them. `State::estimate` (AI-003 over all Claude logs, present with a log alone at 0 %)
  and `State::codex_limits` (newest timed report, stale after 15 min or a passed reset). Rings: Claude's estimate
  unless Anthropic gave limits, Codex's first limit, then Copilot and Cursor. Tests T12 (AI1 through the core),
  reread without doubling, id replace, 512 ids, gone, 7-day drop, T15 newest and stale.

Still open:

1. `holm/src/jobs.rs::read_logs` returns `(PathBuf, Delta)`; turning it into `LogDelta` (raw lines as UTF-8 text,
   `subagent` from `is_subagent_log`) is left to the wave 4 loop that calls it.
2. Gemini, Antigravity, Copilot and Pi logs (9.5 to 9.8, AI-009 tokens, T17) are ignored by `merge`; their parsers are
   not written.
3. Sessions at work (AI-010, T18), Codex tokens of 5 hours, the page and button views, `AiWorking`, Cursor's
   `CursorSummary` follow-up and desktop/`agy` follow-ups are not built.
4. `outside`: Weather view text (W1, W5) still not built. No self-test pictures: no view is drawn by this package yet.

## Round 8 (AI-009)

Built: 9.5 to 9.8 readers (`holm-tools::ai_usage::token_events`: Gemini `.jsonl` lines and `.json` snapshots,
Antigravity, Copilot, Pi, marker checks, token counts) and their merge in `holm-core::ai` (`LogData::Tokens`,
`State::tokens_24h`: later key replaces earlier, each key once over a tool's logs, 24 hours, none in the future).
Test `t17_tokens_of_24_hours` holds the T17 lines (Gemini 130 then 143, Antigravity 131 then 1130, Copilot 540,
Pi 240, the 25-hour line, a reread from the start does not double).

Gaps (still open): AI-010/T18 sessions at work and the Codex 5-hour token count; AI page, button and `AiWorking`
views; Cursor `CursorSummary`, desktop and `agy` follow-ups; `read_logs` output to `LogDelta` in the jobs (and a
Gemini `.json` handed as one whole-file line up to 32 MiB); Weather view text W1, W5; self-test pictures. Path order
of the Copilot copy rule uses byte order, not UTF-16 unit order (same for ASCII paths). The 24-hour numbers are
not shown yet (no view).

## Round 10 (jobs to LogDelta)

Built: `holm/src/jobs.rs::read_logs` now returns the core's `LogDelta` (raw lines as UTF-8 text, bad bytes U+FFFD;
`subagent` from `is_subagent_log`; `written`, `from_start` passed on). A Gemini `.json` snapshot is read whole as one
line from the start (never cut, at most 32 MiB), read again only when length or time changed; over 32 MiB, unreadable
or not JSON it is left as last counted. Test `gemini_snapshot_job`.

Still open: AI-010/T18 and the Codex 5-hour token count; AI page, button and `AiWorking` views; Cursor
`CursorSummary`, desktop and `agy` follow-ups; Weather view text W1, W5; self-test pictures (no view drawn yet).

## Round 11 (sessions, follow-ups, weather text)

Built:

- `holm-core::ai`: `State::sessions` (AI-010: Claude and Codex, log written within 5 minutes, turn not ended, newest
  first, project = last folder part else "A session", step of 9.3/9.4 else "Thinking", "Writing" or "Working";
  subagent logs are none) and `State::codex_tokens_5h` (9.4). `AiWorking(bool)` is raised when a session of a tool
  with a ring is at work, and again when that ends. Tests T18 (AI2, AI4 through the core, turn ended), 5 minutes,
  subagent, Codex 5-hour sum.
- Cursor follow-up (step 10): `SignInResult::Token` carries `account`; a first answer without limits and not 429,
  with an account, sends `Effect::CursorSummary`; the first reason is kept unless it was a good answer without
  numbers; limits from the summary clear it. Cursor 401/403 read "Sign-in no longer valid · open Cursor once"
  (the `shortcut:` is gone).
- Antigravity (steps 11 and 12): `DesktopDone(op, AgAnswer)`, `AgyDone(op, AgAnswer)`, `Effect::RunAgy`;
  `desktop_next` 5 min after limits, 1 min otherwise; `RunAgy` only after a desktop answer without limits and once
  `agy_next` passed; `agy_next` 5 min after success, 1 min after failure or `NotFound`; `Log::Diag` 8 (3 offline) and
  9 only when the number changes, `NotHere`/`NotFound` write nothing; old limits kept. Test `t30_desktop_then_agy_follow_ups`.
- `holm-core::outside`: W1 and W5 as `Effect::Weather(Option<WeatherText>)` (forecast: degrees, summary, icon code,
  day mark, rain note; else "+ Weather", "Finding approximate location…", "Choose weather city", "Loading weather…",
  "Weather unavailable · will retry"). `Current` carries the rain (minutes, thousandths of a mm). Test `w1_w5_weather_text`.

Gaps:

1. The city of W5 is not in the core view (the label is not in `outside::Settings`); the painter takes
   `holm_tools::weather::city` of the saved label.
2. With a place saved but the weather idle before `Started`, W1 says "Loading weather…" (the document names no text).
3. Antigravity has no ring and no card reason yet: the rings order of AI-011 in the code is Claude, Codex, Copilot,
   Cursor; the page (3.8) shows Antigravity's limits from `State::antigravity`.
4. The jobs of `CursorSummary`, `AskDesktop` and `RunAgy` in `holm` are not written (dialler, `Processes`); the
   job's ForecastDone does not yet fill `Current::rain` (no forecast job exists in `holm` yet).
5. Local Windows run: `holm-platform-windows` tests t12_clipboard, t26_grab_screen, folder_watches fail on this
   desktop (untouched by this package).
