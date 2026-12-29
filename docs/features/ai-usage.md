# AI usage (AI)

Shows how much of their limits the AI coding tools on this computer have used, when those limits reset and what the agents are doing right now. Closed, the notch can carry a small ring at each end; open, the *AI usage* page has one card per tool. Almost everything comes from files, sign-ins and programs that belong to **other applications**. The separate *AI button* (opens an AI site or a chosen program) belongs here too, but reads no usage.

Features: 21 (5 from the delta or the second pass). Owner decisions: 21.

**Supported tools (2.10.1), in the order of the page.** `~` is the user's home folder. A non-empty variable replaces the default folder.

| Tool | Local activity from | Limits from | Ring | Features |
| --- | --- | --- | --- | --- |
| Claude | `~/.claude/projects/**/*.jsonl` (`CLAUDE_CONFIG_DIR`) | `https://api.anthropic.com/api/oauth/usage`, with Claude Code's sign-in from `.credentials.json` or `credentials.json` in the same folder; else an estimate from the logs | yes | AI-003, AI-004, AI-005, AI-010 |
| Codex | `~/.codex/sessions/**/rollout-*.jsonl` (`CODEX_HOME`) | the same logs; no request, no sign-in | yes | AI-006, AI-010 |
| Gemini CLI | `~/.gemini/tmp/*/chats/session-*.jsonl` and `.json` (`GEMINI_CLI_HOME`, its `.gemini` subfolder) | none | no | AI-009 |
| Antigravity | `~/.gemini/{antigravity,antigravity-ide,antigravity-cli}/brain/*/.system_generated/logs/transcript.jsonl`, else `transcript_full.jsonl` | the running desktop app on `127.0.0.1` (port and token from `~/.gemini/antigravity/daemon/hub_*.json`), else the program `agy -p /usage` | no | AI-007, AI-008, AI-009 |
| GitHub Copilot | `~/.copilot/session-state/*/events.jsonl` (`COPILOT_HOME`) | `https://api.github.com/copilot_internal/user`, with the sign-in of a Copilot editor plugin (`github-copilot/apps.json`, else `hosts.json`) | no | AI-009, AI-019 |
| Pi | `~/.pi/agent/sessions/**/*.jsonl` (`PI_CODING_AGENT_SESSION_DIR`, else `PI_CODING_AGENT_DIR` + `/sessions`) | none | no | AI-009 |
| Cursor | none | `https://api2.cursor.sh/…/GetCurrentPeriodUsage`, then `https://cursor.com/api/usage-summary`, with Cursor's own sign-in from its `state.vscdb` (opened with `Local State` on Windows; account id also from `~/.cursor/cli-config.json`) | yes, once it has a percentage and a place is free | AI-017, AI-018 |

**Consent.** In the old app all of this is on by default and starts 8 seconds after launch, without asking. Every feature that reads another application's credentials or private files, sends its token, or starts another program has the status `decide`. The new Holm asks once per computer before it reads anything (question 16 in `docs/open-decisions.md`, decided by the planner): how it asks stands in AI-001.

## Features

### AI-001 The two switches and the refresh cycle
- **Behaviour:**
  - `AiUsage` (default `true`), *AI usage* on Settings › Start page, is the **only** switch that stops the reading. Off: no AI tool's file is opened, no request goes out, no program is started; rings, page and tool button disappear, and an open AI page closes.
  - `AiRings` (default `true`), *AI usage rings* on Settings › General, **only hides the rings** in the closed notch. Reading files and asking vendors goes on for the page.
  - **The question before the first reading** (question 16, decided by the planner; new). As long as `AiUsage` is on and this computer has no answer, no AI tool's file is opened, no request goes out and no program is started. If at least one of the tools is here, 8 s after the start a card (OVL-024) asks for 15 s: "Show your AI usage?" / "Holm would read your AI tools' session files and sign-ins here, and ask their makers for your limits." with *Allow* and *Not now*. The AI page shows the same question with *Allow* and the list of what is read and who is asked. *Allow* starts a pass at once. After *Not now* the card never comes again and the question stays on the page; a card that ran out without an answer comes again at the next start.
  - The answer holds for this computer only: it is kept in `holm3.json` and never syncs. Below the numbers the page says "Allowed on this computer" with *Stop here*: the reading ends at once, everything read is forgotten, the rings go and the question is back on the page.
  - First pass 8 s after start, then every minute; every 5 minutes while no tool was found and the page is closed. Opening the page or switching `AiUsage` on starts a pass at once.
  - Limits of Claude, Antigravity, Cursor and Copilot are asked for at the same time as the logs are read, without blocking the notch.
  - A tool is listed if it has a percentage, a session at work, activity in the last 24 hours or limits. Cursor is also listed when it only has a reason why there are none; so are Claude and Copilot when they only have a reason why there are none and the tool is here (as AI-013) *(proposal; in 2.10.1 only Cursor is; decided with AI-013)*.
  - Nothing read is written to disk. Reading positions, token counts, project folder, latest step and the last limits stay in memory until Holm ends, also after `AiUsage` is switched off. With diagnostics on, `diag.log` gets the reasons for missing limits and error messages, never a token or session content.
  - Settings, help texts and the privacy texts name every tool that is read, every vendor that is asked, and `AiUsage` as the switch that stops it.
- **Edge cases:**
  - One pass at a time; a second trigger is dropped. Opening the page does not shorten the waiting times of the vendors (5 minutes, AI-005).
  - No pass while the notch is hidden for a fullscreen app. *Hide the notch* does not pause it.
  - Switched off during a pass: the result is thrown away.
  - A tool folder that is missing or empty is no error: the tool is not listed.
  - Results appear together, once the slowest request has finished.
  - Installed Cursor counts as activity even with only a reason, so the pace stays at one minute.
  - Both switches sync with the account. Switching `AiUsage` on for one computer switches it on for the others too, but each of them reads only after its own *Allow*.
  - Whether a tool is here is decided by looking whether its folder or file exists (table above); nothing is opened for that. Without any tool no card comes.
  - Someone who comes from 2.10.1 with `AiUsage` on is asked like everybody else; the rings are missing until the answer. If `holm3.json` is lost, Holm asks again.
  - Folders and environment variables are looked up once per run.
  - In self-test mode nothing is read; fixed sample data is shown.
- **Platform:** both; paths differ.
- **Acceptance:**
  - Given 2.10.1 had `AiUsage` on and Claude Code is installed, when the new Holm starts for the first time, then the card comes once, and until *Allow* no AI tool's file is opened, no request goes out and `agy` is not started.
  - Given *Not now*, when Holm is restarted, then no card comes, and the page shows the question with *Allow*.
  - Given two signed-in computers, when *Allow* is chosen on one, then the other still reads nothing.
  - Given *Stop here*, then the rings are gone and no further pass runs, also after a restart. Given no AI tool on this computer, then no card comes.
  - Given `AiUsage` off, when Holm runs for 10 minutes, then no AI tool's file is opened, no request goes out and `agy` is not started.
  - Given `AiUsage` on and `AiRings` off, then no ring shows, the page still has current numbers, and the text beside the switch says that reading goes on.
  - Given a fullscreen app in front, then no pass runs. Given the page is opened, then a pass starts unless one is running.
  - Given one tool's file or answer is malformed in any way, then all other tools still update.
  - Given a server that starts its answer and then sends nothing more, then that request ends after 15 s and later passes run.
  - Given the privacy text, then it names all seven tools, all vendors, `agy`, and *AI usage* as the switch.
- **Old behaviour:** Nobody was asked before the first reading. *AI usage* had only the help text "Limits and recent activity for supported AI tools", *AI usage rings* only "Requires AI usage on the Start page". Cursor alone was listed with just a reason. The privacy text of the Store knows only Claude and Codex, and wrongly says that *AI usage rings* stops the reading; the website's privacy page mentions none of Claude, Codex and Anthropic.
- **Status:** `keep, fix` (one question per computer before anything is read; one tool's error no longer blocks the others; privacy texts name the right switch and all tools)
- **Source:** `analysis/ai-usage.md AI-001`, its section *Security decisions*; DLT-001, DLT-004; P2T S-079, S-080, E-010, T-006, T-007, N-008 and section 6 (AI-001); P2C C244; `AiUsageTests.Missing_folders_mean_nothing_to_show`.

### AI-002 Reading the tools' logs piece by piece
- **Behaviour:** Holm finds each tool's session files, remembers how far it read each one and then reads only what was added. It never writes to them and never locks them. Every pass (once a minute) lists the folders of all six tools that keep logs.
- **Edge cases:**
  - Files not written for 7 days (Claude, Codex) or 24 hours (the others) are skipped and forgotten.
  - A file over 8 MiB that is read from the start (first time, or rewritten): only its last 8 MiB, without the first partial line. For Codex the first 64 KiB are read as well, because only the first line names the folder.
  - A line counts only once its line end is written; both `LF` and `CRLF` work. Exception: Antigravity's last line counts without a line end, and its file is read again whenever it changed.
  - Unchanged size and time: not read. Changed but not longer: read from the start.
  - A line that is not JSON is skipped. A locked or denied file is tried again in the next pass. Links and inaccessible folders found while listing are skipped; a tool's main folder may itself be a link, and the transcript of Antigravity and Copilot is read even if it is a link.
  - Many files, a large addition between two passes or a very long line do not stop the reading.
- **Platform:** both. On Linux two files whose names differ only in upper and lower case are two files.
- **Acceptance:**
  - Given a log with two messages, when one and a half lines are added, then only the whole line counts, and the other one once completed.
  - Given an old message, then more than 8 MiB, then a new message, when the file is first read, then only the new one counts.
  - Given a line that is JSON of an unexpected shape, then only that line is skipped.
  - Given Holm is reading a log, then the tool can still write, rename and delete it.
- **Old behaviour:** on Linux, two files whose names differ only in case had one reading position together.
- **Status:** `decide` (reads other applications' private session transcripts, on by default without asking)
- **Source:** `analysis/ai-usage.md AI-002`, S4; `AiUsageTests.A_reader_only_reads_what_was_added_and_waits_for_whole_lines`, `AiUsageTests.A_long_log_is_read_from_near_its_end`.

### AI-003 Claude: estimate from the logs
- **Behaviour:** without real limits (AI-005) Holm estimates Claude's usage from Claude Code's logs. Input, cache creation and output tokens count; cache reads do not. They are grouped into 5-hour windows, each opening at the full UTC hour of the first message after the previous window closed. Estimate = tokens in the current window ÷ the busiest window of the last 7 days (at least 2,000,000), at most 100 %, one decimal. The current window counts as a candidate too, so a new record above 2,000,000 reads 100 %. Ring, headline and text show whole numbers. Reset = window start + 5 hours. The page shows a bar "Estimate · 5 hours" and below it the reason there are no real limits, or "{n} % of your busiest 5 hours".
- **Edge cases:** a message logged several times counts once, with its last numbers and its first time. No open window: 0 %, no reset, and "Quiet right now" if there is no reason to show. Without a message in 7 days, but with a log written in that time, Claude still shows 0 %. Subagent logs add tokens but are no session of their own.
- **Platform:** both.
- **Acceptance:**
  - Given messages at 09:20 (150 tokens), 10:00 (300) and 16:30 (1000), then at 17:00 the window starts at 16:00 with 1000 tokens, and at 11:00 at 09:00 with 450.
  - Given 5450 tokens in a quiet week, then the estimate is 0.3 % and the page shows "0%".
  - Given an estimate, then the page calls it an estimate and never a limit.
- **Status:** `decide` (reads Claude Code's private transcripts; also, an estimate is drawn in the same ring and colours as a real limit)
- **Source:** `analysis/ai-usage.md AI-003`, S4; P2S T087, T292; `AiUsageTests.Claude_tokens_are_counted_per_five_hour_window_once_per_message`, `AiUsageTests.A_message_logged_block_by_block_counts_with_its_last_usage`.

### AI-004 Claude: reading Claude Code's sign-in
- **Behaviour:** Holm reads the access token and its expiry from `.credentials.json`, else (missing or unusable) `credentials.json`, in Claude Code's folder, at most every 5 minutes and once more after a 401. The refresh token is not used. It keeps the token in memory only, never writes, logs or renews it, and gives it to nobody but Anthropic (AI-005).
- **Edge cases:** a file that is missing, a link, empty, over 64 KiB, unreadable, malformed (also JSON of the wrong shape) or without a token counts as not signed in. A token that expires within one minute counts as expired and is never sent. Without an expiry it counts as valid. A token with a line break counts as not signed in.
- **Platform:** both, same file names. No keychain or credential manager is read.
- **Acceptance:**
  - Given an expired token, then no request goes out and the reason reads "Sign-in expired · run claude once to renew it".
  - Given no file, then the reason reads "Not signed in to Claude Code".
  - Given a file whose JSON has the wrong shape, then it counts as not signed in and the other tools still update.
  - Given any outcome, then no log or file of Holm contains the token.
- **Old behaviour:** without a log by Claude Code from the last 7 days the reason did not show.
- **Status:** `decide` (reads another application's credentials without asking)
- **Source:** `analysis/ai-usage.md AI-004`, S1; P2S T298; P2X (`ClaudeLimits` has no tests).

### AI-005 Claude: real limits from Anthropic
- **Behaviour:** one GET to `https://api.anthropic.com/api/oauth/usage` with Claude Code's token, at most every 5 minutes. The answer replaces the estimate. The current session comes first and gives the percentage of ring and headline. Names: "Current session", "Weekly · all models", "Weekly · Opus", "Weekly · model-scoped"; others from the name Anthropic sends. Without a current session the first of the others does. Limits show even without any Claude log. Sent are the token and `Holm/<version>`, never log content.
- **Edge cases:**
  - 401: the sign-in is read again; one more request only if the token changed and is still valid. Otherwise "Sign-in no longer valid · run claude once".
  - 429: "Asked too often · trying again later". The wait doubles with each refusal up to 15 minutes; in effect 5 minutes for the first three, then 8, then 15. A longer `Retry-After` wins.
  - No answer within 15 s, network error or an answer over 256 KiB: "Offline". Other status: "Claude answered {code}".
  - A failure, also signing out, keeps the last limits until Holm ends. They are dimmed once older than 10 minutes (a passed reset alone does not dim them, it reads "Resetting") and never replaced by an invented number.
  - An item of `limits` without a kind, percentage or reset is left out; a window reported both there and as `five_hour` or `seven_day` (these two need no reset) shows once; percentages are clamped to 0–100.
  - An answer without limits: back to the estimate.
  - Redirects are refused. Anthropic's address must be a public one; a proxy set in the system is not subject to that check.
- **Platform:** both.
- **Acceptance:**
  - Given two passes within 5 minutes, then one request.
  - Given a 500 after a good reading, then the old numbers stay, are dimmed once older than 10 minutes, and the page says why.
  - Given a malformed answer, then the old numbers stay and the other tools still update.
  - Given a company network whose proxy has a private address, then the request works.
- **Old behaviour:** as long as older numbers existed, the reason did not show, not even after signing out. With a proxy on a private address the result was probably always "Offline" (inferred). Every version gave its name as `Holm/1.0.0` in the request (derived, not observed).
- **Status:** `decide` (sends another application's token to its vendor; the endpoint is Claude Code's own and no public documentation was found)
- **Source:** `analysis/ai-usage.md AI-005`, S1; P2C C212; P2S T298, T299; P2T T-007; P2X (no tests exist for this).

### AI-006 Codex: limits from its logs
- **Behaviour:** the newest limit report in Codex's logs gives up to two limits; the first drives ring and headline. No request and no sign-in. The name follows the reported length: 7 days "Weekly limit", 1 day "Daily limit", whole hours "5-hour limit", other lengths "90-minute limit", unknown "Reported limit".
- **Edge cases:** the first limit is never assumed to be five hours. Each report replaces the whole set, so a limit that is no longer reported disappears. Marked stale when the report is over 15 minutes old or any reset has passed; the last percentage stays and never becomes 0. Percentages are clamped to 0–100. The reset is a point in time, or the time of the report plus the given seconds. Logs without limits and without a session at work: Codex is not listed. The last report shows, dimmed, until its log is 7 days old. With a session but no limits: the ring shows "–".
- **Platform:** both.
- **Acceptance:**
  - Given 42 % reported 10 minutes ago with a reset after 60 s, then still 42 %, stale.
  - Given a new report with only a weekly limit of 31 %, then exactly one limit, "Weekly limit".
  - Given window lengths of 10080, 1440, 300, 90 minutes and none, then the five names above.
  - Given a reset time outside any valid date, then that reset is left out and everything else shows.
- **Status:** `decide` (reads Codex's private transcripts, on by default without asking)
- **Source:** `analysis/ai-usage.md AI-006`, S4; P2C C209; P2X PARTLY AI-006 (names); `AiUsageTests.Codex_limits_come_from_the_newest_token_count`, `AiUsageTests.Codex_keeps_the_last_reported_usage_when_its_window_has_run_out`, `AiUsageTests.Codex_weekly_primary_uses_the_reported_duration_and_clears_removed_limits`, `AiUsageTests.Limit_names_follow_the_duration`.

### AI-007 Antigravity: quota from the running desktop app
- **Behaviour:** Holm reads the Antigravity app's descriptor `~/.gemini/antigravity/daemon/hub_*.json` (port, process, access token), newest first, and asks that app's server at `http://127.0.0.1:<port>` for its quota, sending the descriptor's token. Shown: "Weekly limit" and "5-hour limit" for each of "Gemini Models" and "Claude and GPT models". Asked every 5 minutes after success, every minute after failure.
- **Edge cases:**
  - The descriptor is refused if it is a link, over 4 KiB, not named `hub_<port>.json`, or has an impossible port, process number or token.
  - The process must be called `language_server` or `language_server_…`, lie in a `resources/bin` folder that has `resources/app.asar` beside it, and be older than the file. Otherwise nothing is sent.
  - No proxy and no redirects; answers up to 128 KiB; 4 s for all descriptors together.
  - A failure keeps the last numbers until Holm ends.
  - Used = 100 % minus the remaining share. A limit without a remaining share between 0 and 1, without an id or with a repeated id is left out. A switched-off limit is marked "Paused".
  - Stale once a reset has passed or the reading is over 5 minutes old.
- **Platform:** both by code; whether the Linux app has this layout is unknown.
- **Acceptance:**
  - Given a descriptor whose process belongs to another program, then no request is sent.
  - Given the sample report, then four limits: 8, 23, 50 and 100 % used.
  - Given Antigravity was used today, is not running, `agy` is missing and no earlier numbers exist, then the page still works and says "Live limits unavailable".
- **Status:** `decide` (uses another application's secret to call its private local interface, which any update may break)
- **Source:** `analysis/ai-usage.md AI-007`, S2; P2S T294; P2T T-007; P2X (finding and calling the server is untested); `AdditionalAiUsageTests.Antigravity_desktop_report_yields_all_four_quota_bars`.

### AI-008 Antigravity: quota by starting `agy`
- **Behaviour:** only when AI-007 gave nothing and `agy` is installed: Holm starts `agy -p /usage --output-format json`, hidden, in the user's home folder, and reads the quota from its output. Shown as in AI-007.
- **Edge cases:** the places are, in this order: `~/.local/bin/agy` (Linux) or `%LOCALAPPDATA%\agy\bin\agy.exe` (Windows), then all absolute folders in `PATH`. It has 12 s; then it and all it started are ended. A failure code, malformed output and output from 128 Ki characters on do not count. The next start comes 5 minutes after a success and about a minute after a failure, even when Antigravity was last used long ago. It gets no input, and nobody reads its error output.
- **Platform:** both.
- **Acceptance:**
  - Given `agy` hangs, then it is gone after 12 s and the rest of the page still updates.
  - Given the desktop app answered, or `agy` is not installed, then nothing is started.
- **Status:** `decide` (starts another program unasked, up to once a minute; whether this costs quota, uses the network or leaves a session behind is unknown)
- **Source:** `analysis/ai-usage.md AI-008`, S3; P2T E-011, T-007; `AdditionalAiUsageTests.Antigravity_quota_keeps_both_model_groups_and_each_reset`.

### AI-009 Tokens of the last 24 hours: Gemini CLI, Antigravity, GitHub Copilot, Pi
- **Behaviour:** Holm adds up the tokens of the last 24 hours from each tool's transcripts. The page shows them as "{n} tokens · 24 h" when the tool has no limits to show.
- **Edge cases:** entries dated in the future are ignored; repeated messages count once within a transcript; a token number counts only from 1 to 2,147,483,647. A tool with prompts but no tokens has a card without a number. Gemini: a `.json` snapshot is ignored if a `.jsonl` of the same name exists or it is over 32 MiB. Antigravity: only finished steps; one transcript per session; cache reads count. Copilot: input and output count, cache reads do not; the same usage in several transcripts counts once, running totals are ignored. Pi: summaries count too.
- **Platform:** both.
- **Acceptance:**
  - Given the sample transcripts, then Gemini 130 then 143, Antigravity 131 then 1130, Copilot 540, Pi 240 tokens.
  - Given no new activity, when 25 hours have passed, then nothing is left.
- **Status:** `decide` (reads four applications' private transcripts, on by default without asking)
- **Source:** `analysis/ai-usage.md AI-009`, S4; P2C C317; DLT-004; `AdditionalAiUsageTests.Gemini_reads_snapshots_and_appended_messages_without_counting_checkpoints_twice`, `.Antigravity_reads_finished_model_steps_and_only_one_transcript_per_session`, `.Copilot_uses_per_call_records_and_skips_replayed_usage_and_cumulative_checkpoints`, `.Pi_counts_recorded_assistant_and_summary_tokens`.

### AI-010 Sessions at work
- **Behaviour:** Claude and Codex only. Newest first. A session is at work while its log changed in the last 5 minutes and its turn has not ended. The page shows its project (the last part of the working folder, else "A session") and latest step, such as "Bash: Run the tests" or "shell: npm test". Without a tool call: Claude "Thinking" or "Writing", Codex "Working".
- **Edge cases:** Claude's turn ends when it stops for anything but a tool call, and a user message or tool result reopens it. Codex's ends when its task is complete or aborted, and a new task, user message or tool call reopens it. The latest tool call stays shown until the next one. For Claude the step names, in this order: description, file name, command, search pattern. Commands and patterns are cut to 40 characters, a step to 60, each including the "…", always on one line. The closed notch never shows project or step. Tools of extensions show their short name. Windows paths are also read correctly on Linux. Subagents are no sessions of their own.
- **Platform:** both.
- **Acceptance:**
  - Given a tool call was the last entry, then the session is at work; given the turn ended, then it is not.
  - Given an edit of `C:\x\Gifs.cs`, then the step reads "Edit: Gifs.cs".
  - Given Codex ran `["bash","-lc","npm test"]`, then the step reads "shell: bash -lc npm test".
- **Status:** `decide` (project names and command lines from private transcripts reach the screen; a command line can contain a secret)
- **Source:** `analysis/ai-usage.md AI-010`, S4; P2C C211; P2S T088, T293; `AiUsageTests.A_session_works_until_its_turn_ends`, `AiUsageTests.Claude_step_names_the_latest_tool`, `AiUsageTests.Codex_step_names_the_latest_command`.

### AI-011 Rings in the closed notch
- **Behaviour:**
  - With `AiUsage` and `AiRings` on, the closed notch shows at most two rings: the **first two present of Claude, Codex, Cursor**, in that order. The first is on the left, the second on the right; a single one is on the right. Each widens the notch by 48 px.
  - A ring is 18 px with the tool's mark inside and the whole-number percentage beside it, "–" if unknown: 11 px, semibold, 5 px from the ring; the ring is on the outer side, 10 px from the end. The arc runs clockwise from twelve o'clock.
  - Colours: green `#00FF88` below 50 % or unknown, yellow `#F2FF00` from 50 %, red `#FF3F00` from 70 %, the same in every design. The empty part of the ring follows the design *(proposal, DSN-011)*; in 2.10.1 it is `#303030` everywhere. The exact value decides, so 49.9 % reads "50%" in green.
  - A thin inner arc in the ink colour, about a fifth of a circle, circles (1.4 s a turn) while a session is at work.
  - A stale reading: arc at 45 % opacity, number dimmed.
- **Edge cases:**
  - Cursor gets a ring only once it has a percentage; Claude and Codex also without one. With Claude and Codex both present, Cursor gets none. Gemini CLI, Antigravity, Copilot and Pi never get one.
  - Shown when idle and with media, badge, timer, Focumon, call and dictation. Not in the slim shape, over a maximized browser, in fullscreen, or with other pop-outs.
  - Below 0.5 % no arc; from 99.5 % a full circle.
  - Fades in over 260 ms after 120 ms, out over 110 ms. Animations off: no fade, and the inner arc stands still.
- **Platform:** both.
- **Acceptance:**
  - Given Claude 24 % and Codex 15 %, then Claude left, Codex right, and the notch is 96 px wider.
  - Given Claude and Cursor with numbers and no Codex, then Claude left, Cursor right.
  - Given only Codex, then one ring, on the right. Given only Cursor without a percentage, then no ring.
  - Given 49.9, 50 and 70 %, then green, yellow and red.
  - Given no session is at work, then the rings cause no redraw.
- **Status:** `keep, fix` (the empty part of the ring, with DSN-011)
- **Source:** `analysis/ai-usage.md AI-011`; DLT-005; P2C C210, C244; P2T T-008, S-002 and section 6 (AI-011, OVL-030). No old test covers which tools get a ring: write one.

### AI-012 Hovering or clicking a ring
- **Behaviour:** opening the notch from a ring lands on the AI page: by resting on it (the normal 140 ms delay) or at once by a left click. What counts is where the pointer is when the notch opens. Elsewhere the notch opens as usual. Over a ring the pointer is a hand. This also works when the AI tool is hidden from the tool bar.
- **Edge cases:** a right click opens the notch's menu, as everywhere on the notch. The rings are part of the notch's own clickable area, which grows with them.
- **Platform:** both.
- **Acceptance:**
  - Given the pointer rests on a ring, then the notch opens on the AI page.
  - Given a right click on a ring, then the menu opens and the AI page does not.
  - Given a click beside the widened notch, then it reaches the window below.
- **Old behaviour:** any mouse button opened the page, so a right click did too (from the code, not tried).
- **Status:** `keep, fix` (only the left button opens the page)
- **Source:** `analysis/ai-usage.md AI-012`; P2C C210; P2S I039.

### AI-013 AI usage page in the open notch
- **Behaviour:** tool `ai`, tooltip "AI usage". Small dim heading "AI usage", then one card per tool in the order Claude, Codex, Gemini CLI, Antigravity, GitHub Copilot, Pi, Cursor.
  - Head: a 34 px ring with the mark, the name, and the percentage; without percentage and limits "{n} tokens · 24 h"; else nothing. Antigravity has no single percentage, so its ring stays empty. Name 12 px semibold, percentage 22 px light, tokens 16 px light.
  - Each limit: name (11 px), reset at the right, a 4 px bar in the ring colours on `#2D2D2D` (at least 4 px long above 0 %), "{n}% used", plus " · Paused" if switched off. Grouped where the tool has groups: Antigravity by model family, longest window first; Cursor's split under "By model".
  - Reset: "Resetting" once passed; under an hour "Resets in {n} min" (rounded up, at least 1); today "Resets 18:00"; later days "Resets Thu 09:00". More than 6 calendar days ahead the date stands instead of the weekday, "Resets 8 Jan 09:00" *(proposal)*. Local time, 24 hours.
  - Stale: "Last reported {date and time} · may be outdated", with ring and percentage dimmed; the bars are not.
  - No live numbers: the reason is shown for every tool that has a sign-in or is known to be installed; "Live limits unavailable" for Antigravity and if none is known. Gemini CLI and Pi never show one. If older numbers are still shown, the reason stands beside them.
  - At most two sessions at work, each a green dot and "{project} · {step}" on one line, then "and {n} more at work". The inner arc of the card's ring shows but stands still.
- **Edge cases:** nothing found: "Local AI activity appears here after you use a supported coding tool on this device." Higher than 260 px: it scrolls and keeps its place on refresh. There are no account or setup buttons.
- **Platform:** both.
- **Acceptance:**
  - Given sample data for all seven tools, then each has one card with its own mark, every limit has a bar, and the page scrolls.
  - Given Antigravity with limits, then no token count shows; without limits, then "Live limits unavailable" and no bar.
  - Given a Copilot reset 25 days away, then the text contains the date, not only a weekday.
  - Given numbers from an hour ago and an expired sign-in, then the page shows the numbers dimmed and the reason.
  - Given any of the six languages, then every text on the page is translated ("Included usage" is "Inklusive Nutzung" in German).
- **Old behaviour:** every reset after today showed only a weekday, which misleads for monthly quotas. Reasons were hidden while older numbers existed, and Copilot's never appeared. English in every language: all reasons, "{n} % of your busiest 5 hours", day and month names, Codex limits of other lengths ("90-minute limit"), "Resetting", "Working", "Thinking", "Writing", "Quiet right now", "A session", "may be outdated"; in German also "Resets in {n} min".
- **Status:** `keep, fix` (date for far resets, reasons visible, texts translated)
- **Source:** `analysis/ai-usage.md AI-013`; DLT-001, DLT-004, DLT-012; P2C C211; P2S T083, T086–T089, T292, T293 and *In no catalogue*; old self-test pictures `ai-usage.png`, `ai-usage-antigravity.png`, `ai-usage-scrolled.png`.

### AI-014 AI usage circle beside the notch
- **Behaviour:** 1.12.6 had a black circle at the notch's right shoulder with a hover card. 1.12.8 replaced it with the rings (AI-011). It does not exist in 2.10.1.
- **Edge cases:** none.
- **Platform:** none.
- **Acceptance:** Given usage data, then nothing is drawn or clickable outside the notch's own shape.
- **Status:** `unnecessary?` (superseded by AI-011)
- **Source:** `analysis/ai-usage.md AI-014`; P2C C206.

### AI-015 AI button
- **Behaviour:** a button beside the volume in the open notch, tooltip "Open {name}" (Claude, Gemini, ChatGPT, Microsoft Copilot, GitHub Copilot, or the program's file name without extension). A click closes the notch and opens the target. `Ai` (default `"claude"`):

  | `Ai` | Opens |
  | --- | --- |
  | `claude` | `https://claude.ai/new` |
  | `gemini` | `https://gemini.google.com/app` |
  | `chatgpt` | `https://chatgpt.com/` |
  | `copilot` | `https://copilot.microsoft.com/` |
  | `github-copilot` | `https://github.com/copilot` |
  | `custom` | the program in `AiPath` |
  | null | no button |

  Chosen in the right-click menu › Customize › AI button: the five services, the last chosen program if there is one, "Choose app…" and "Off". Independent of `AiUsage`; it reads and sends nothing.
- **Edge cases:** an unknown value, or `custom` without a path: no button. Choosing a service keeps the chosen program in the menu. If opening fails: pop-out "Can't open {name}". Symbolic links, network paths, missing files and unusual address types are refused. `Ai` syncs with the account but `AiPath` does not; `custom` neither overwrites another computer's choice nor is overwritten.
- **Platform:** both. Windows offers `.exe`, `.lnk`, `.url`, `.appref-ms` or any file. Linux starts `.desktop` entries and other programs; the picker opens in `/usr/share/applications`.
- **Acceptance:**
  - Given `Ai = "gemini"`, when clicked, then the notch closes and Gemini opens in the default browser.
  - Given a program that no longer exists, when clicked, then "Can't open {name}" shows.
  - Given the choice changes on another computer, when it syncs, then icon, name and target change here at once.
- **Old behaviour:** after a sync the button kept its old icon and name, or stayed absent, until the next start, while a click already used the new target.
- **Status:** `keep, fix` (the button follows a synced change at once)
- **Source:** `analysis/ai-usage.md AI-015`; P2T S-020, S-021, P2T-001; P2C C008, C187, C252; P2S T079–T082, I038; `AccountTests.A_chosen_app_on_this_pc_is_not_replaced`, `AccountTests.Device_settings_and_private_things_never_go_to_the_account`.

### AI-016 Marks of the tools
- **Behaviour:** Claude: a drawn spark of 13 rays; Codex: OpenAI's knot; Antigravity: its one-colour mark; Cursor: a plain isometric cube with a filled top, deliberately not brand artwork; Pi: "π". These use the design's ink colour. Gemini CLI and GitHub Copilot: the AI button's picture on a white rounded tile. The AI tool itself has a speedometer icon.
- **Edge cases:** the licences and credits of borrowed marks ship with Holm: Codenotch (MIT) for the rings and the way Claude's limits are read, Simple Icons for the knot, Lobe Icons (MIT) for the Antigravity mark and the pictures.
- **Platform:** both.
- **Acceptance:** Given no network, then every card and the AI button show their mark, readable in light and dark designs.
- **Status:** `keep`
- **Source:** `analysis/ai-usage.md AI-016`; DLT-006; P2C C187; P2S T030.

### AI-017 Cursor: usage from Cursor's servers
- **Behaviour:** if Cursor's `state.vscdb` exists, the page has a Cursor card with "Included usage" (the headline) and, under "By model", "Auto and Composer" and "API models", each with its reset. Holm asks at most every 5 minutes with Cursor's own sign-in (AI-018): first `POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage`; if that gives no numbers and was not a 429, also `GET https://cursor.com/api/usage-summary`, when the account id is known (from the token, else from `~/.cursor/cli-config.json`, up to 256 KiB, no link). The first request carries the token as a sign-in header, the second carries account id and token as the session cookie of Cursor's website.
- **Edge cases:**
  - Cursor not installed: no card, no text, no request.
  - Installed without numbers: the card shows the reason (table below).
  - The second address is asked also after the first was unreachable or refused the sign-in. The reason shown is the first answer's, unless that was a good answer without numbers: then the second's. A malformed answer counts as one without numbers.
  - No total reported: the larger of the two parts. The split shows only if both parts are reported. Percentages are clamped to 0–100; percentages sent as text are ignored.
  - A plan switched off: "Paused" on the total only. Team plans: one bar, used ÷ limit.
  - A failure, also signing out, keeps the last numbers until Holm ends. Stale after 10 minutes or once a reset has passed.
  - 429 waits as in AI-005. Redirects are refused; answers up to 256 KiB, 15 s each.

  | Situation | Reason shown |
  | --- | --- |
  | no usable sign-in stored | "Not signed in to Cursor" |
  | Linux, sign-in in the system keyring | "Cursor keeps its sign-in in the system keyring · not readable yet" |
  | the sealed sign-in cannot be opened | "Couldn't open Cursor's stored sign-in" |
  | expired | "Sign-in expired · open Cursor once to renew it" |
  | 401 or 403 | "Sign-in no longer valid · open Cursor once" |
  | 429 | "Asked too often · trying again later" |
  | an answer without numbers | "No usage reported for this plan" |
  | no answer / other status | "Offline" / "Cursor answered {code}" |
- **Platform:** both; paths differ (AI-018).
- **Acceptance:**
  - Given no `state.vscdb`, then no Cursor card and no request.
  - Given an expired token, then no request and the card gives the reason.
  - Given total 7.09, auto 5.5, API 1.5 and a 7-day period, then three bars in that order with that reset.
  - Given a team plan with 2500 of 10000 used, then one bar at 25 %.
- **Old behaviour:** the changelog promised one request per five minutes; it can be two. Every version gave its name as `Holm/1.0.0` in the request (derived, not observed).
- **Status:** `decide` (sends another application's token to its vendor; the interfaces are undocumented)
- **Source:** `analysis/delta-2.10.1.md` DLT-001; P2C C366; P2T T-007; `CursorAndCopilotLimitsTests`: `CurrentPeriodGivesTotalThenTheSplitWithAWeeklyWindow`, `CurrentPeriodAcceptsIsoTimesAndOnlyATotal`, `CurrentPeriodWithoutPercentagesGivesNothing`, `SummaryReadsTheIndividualPlan`, `SummaryOfATeamPlanUsesOverallUsedOverLimit`, `ADisabledPlanIsMarkedPaused`, `TimesAreEpochMillisecondsOrIso`, `NoCursorStateMeansNothingToShow`, `ExpiredSignInIsNeverSent`.

### AI-018 Cursor: opening its stored sign-in
- **Behaviour:** at most every 5 minutes Holm reads one value, `cursorAuth/accessToken`, from Cursor's database `Cursor/User/globalStorage/state.vscdb` (under `%APPDATA%`; on Linux `$XDG_CONFIG_HOME` if it is an absolute path, else `~/.config`), read-only. Newer Cursor versions store it encrypted: on Windows Holm opens it with the key in Cursor's `Local State`, which Windows releases to programs of the same user; on Linux with the fixed key Chromium uses when there is no keyring. The token stays in memory and goes only to Cursor's two hosts (AI-017).
- **Edge cases:** links are refused. A value that is damaged, of an unknown kind or sealed with another key gives "Couldn't open Cursor's stored sign-in". What comes out must look like a sign-in token (20 to 8192 letters, digits, `-`, `_` and exactly two dots; else "Not signed in to Cursor"), so nothing else can slip into a request. The stored value may have at most 64 KiB, the sealed part 16 KiB, `Local State` 1 MiB. A busy database is waited for at most 500 ms. A missing database is never created.
- **Platform:** both. Linux with the system keyring: not supported, the card says so. Without a usable SQLite on Linux, old Holm showed "Not signed in to Cursor".
- **Acceptance:**
  - Given a value sealed with the key in `Local State`, then the token is read; given one changed byte, then it fails and nothing is sent.
  - Given a value with a line break and a second header in it, then it is refused.
  - Given the database is missing, then no file is created; given it is read, then its contents are unchanged.
  - Given any outcome, then no log or file of Holm contains the token.
- **Status:** `decide` (decrypts another application's credential without asking; security software may take this for a password stealer)
- **Source:** `analysis/delta-2.10.1.md` DLT-002, DLT-003; P2T N-010, E-012; `CursorAndCopilotLimitsTests`: `SafeStorageGcmOpensWhatWasSealedWithTheLocalStateKey`, `SafeStorageCbcUsesChromiumsFallbackKey`, `SafeStorageLeavesPlainValuesAndRefusesGarbage`, `TokenMustLookLikeAJwt`, `ClaimsGiveSubjectAndExpiry`, `AccountIdIsTheSubjectsLastPart`, `DefaultStateDbIsInCursorsGlobalStorage`, `SqliteValueReadsOneKeyReadOnly`.

### AI-019 GitHub Copilot: monthly quotas from GitHub
- **Behaviour:** if a Copilot editor plugin is signed in, Holm reads its token from `github-copilot/apps.json`, else `hosts.json` (under `%LOCALAPPDATA%`; on Linux `$XDG_CONFIG_HOME` if it is an absolute path, else `~/.config`), and asks `https://api.github.com/copilot_internal/user` at most every 5 minutes. Shown: "Premium requests", "Chat" and "Code completions" with the monthly reset; the first gives the headline percentage and replaces the token count.
- **Edge cases:**
  - Used = 100 % minus the reported remaining percentage, else worked out from allowance and remainder. Unlimited quotas are left out. The free plan compares the monthly allowance with what is left.
  - Not signed in: no request and no reason; local activity shows as in AI-009.
  - Only the `github.com` sign-in is used, never GitHub Enterprise. A token must be 20 to 512 letters, digits, `_` or `-`; links and files over 64 KiB are refused. If `apps.json` gives none, `hosts.json` is tried.
  - Signed in but no numbers, reason: "Sign-in no longer valid · sign in to Copilot in your editor" (401, 404), "Asked too often · trying again later" (403, 429, waits as in AI-005), "No quotas reported for this plan", "Offline", "GitHub answered {code}".
  - A failure, also signing out, keeps the last numbers until Holm ends. Stale after 10 minutes or once the reset has passed.
- **Platform:** both; the folder differs.
- **Acceptance:**
  - Given 40 % of the premium requests left and the rest unlimited, then exactly one bar, "Premium requests" at 60 %.
  - Given the free plan with 40 of 50 chats and 500 of 2000 completions left, then "Chat" 20 % and "Code completions" 75 %.
  - Given a sign-in GitHub refuses, then the card says so.
- **Old behaviour:** the reasons were only logged, never shown. Without numbers and local activity the card was missing without explanation. Every version gave its name as `Holm/1.0.0` in the request (derived, not observed).
- **Status:** `decide` (reads another application's token and sends it to its vendor; the interface is internal)
- **Source:** `analysis/delta-2.10.1.md` DLT-004; P2C C367; P2T E-012, T-007; `CursorAndCopilotLimitsTests`: `CopilotReadsLimitedQuotasAndSkipsUnlimitedOnes`, `CopilotFreePlanComparesMonthlyWithWhatIsLeft`, `CopilotEntitlementWithoutPercentIsComputed`, `CopilotTokenComesFromTheGithubComEntry`.

### AI-020 AI button opens the installed app first
- **Behaviour:** **Not built for the first release** (decided by the planner): the button opens the website as in 2.10.1 (AI-015). The idea: for a built-in service the AI button opens the installed app, and the website only if there is none.
- **Edge cases:** the last version before the Avalonia move did this for Claude, Gemini and ChatGPT, and also found Store apps and web apps installed from Edge or Chrome. The search must not delay opening the notch. That version also showed a chosen program's own icon and product name; 2.10.1 shows a general icon and the file name.
- **Platform:** the old search was Windows only. Linux would need its own (`.desktop` entries).
- **Acceptance:** Given the Claude desktop app is installed, when the button is clicked, then the website opens. Only if the owner wants the idea: the app opens, and if it is not installed, then `https://claude.ai/new` opens.
- **Old behaviour:** promised in 1.1.0, lost in the move to Avalonia; 2.10.1 always opens the website.
- **Status:** `restore?` (not for the first release, decided by the planner)
- **Source:** P2C-021, P2C C008; old tag `v1.12.11`.

### AI-021 Name of a ring for screen readers
- **Behaviour:** each ring in the closed notch has a name for assistive technology: "{tool} usage {percent}", translated, for example "Claude usage 24%".
- **Edge cases:** with an unknown percentage the name ends in "–". The name follows every update.
- **Platform:** both; not tried with Narrator or Orca.
- **Acceptance:** Given Claude at 24 %, when a screen reader asks for the left ring, then it gets "Claude usage 24%".
- **Status:** `keep`
- **Source:** P2S-012 (AI part), P2S T085; P2C-006.

## Cross-area behaviour

- OVL-012: resting on a ring uses the notch's normal opening delay, then lands on the AI page (AI-012).
- OVL-028: the rings widen the closed notch by 48 px each. Which tools: AI-011.
- OVL-030: the circling inner arc is one of the endless animations in the closed notch, on by default while a session works; it counts against the idle budget (AI-011).
- OVL-032, TLA-001: the AI tool button shows whenever `AiUsage` is on and the tool is not hidden, whether or not there is usage. The page stays reachable from a ring when the button is hidden.
- OVL-034, HUB-018: the switch `AiUsage` is on the Start page and acts at once. Showing the AI tool while it is off gives a hint, not a switch-on.
- HUB-011, SET-011: the switch `AiRings` stays visible with `AiUsage` off and says that it needs it.
- ACC-011, ACC-012: `AiUsage`, `AiRings` and `Ai` sync, `AiPath` does not. A synced `AiUsage` starts reading on a computer nobody is sitting at (AI-001).
- DSN-011, DSN-038: the ring's green, yellow and red ignore the design; whether its empty part follows it is decided in DSN-011. The marks are listed there too.
- MED-017, P2C-015: the AI button sits beside the volume. If AI-020 returns, its app search runs after the notch has opened.
- OVL-044: translated texts of the page (AI-013). OVL-046: the visual self-test shows sample data and reads no real usage.
- Notifications area (NTF, WIN): one SQLite reader is enough for the notification database and Cursor's state (AI-018).
- LNX: SQLite is an optional system library on Linux in the old app (AI-018).
- CRY: opening Cursor's sign-in is not part of Holm's own crypto contract (AI-018).
- UPD: the updater has the same problem with company proxies on a private address (AI-005).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| AI-001 | Should an error in one tool leave the others working, and should the privacy texts name every tool and the switch that really stops the reading? | fix both / keep as is | Fix both |
| AI-001 (question 2) | Should the help texts beside the two switches say which tools are read, and that *AI usage rings* only hides the rings? Today they say neither. | longer texts / keep as is | Longer texts |
| AI-002 | May Holm read the session files of AI tools on this computer without asking? This is the basis of AI-003, AI-006, AI-009 and AI-010. | keep as is / ask for consent first / drop | Ask for consent first, once per computer |
| AI-003 | May Holm read Claude Code's session files to estimate usage? The estimate is not a real limit but looks like one. | keep as is / ask for consent first / drop | Ask for consent first; keep the label "Estimate" |
| AI-004 | May Holm read the sign-in that Claude Code stores on this computer? | keep as is / ask for consent first / drop | Ask for consent first |
| AI-005 | May Holm send Claude Code's sign-in to Anthropic to ask for your limits? Whether Anthropic allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check Anthropic's terms before release |
| AI-005 (question 2) | Should the request also work in company networks whose proxy has a private address? Today it probably always says "Offline" there. | fix / keep as is | Fix, as for updates (UPD-032) |
| AI-006 | May Holm read Codex's session files to show its limits? Nothing leaves the computer. | keep as is / ask for consent first / drop | Ask for consent first |
| AI-007 | May Holm use the Antigravity app's internal access token to ask that app for its quota? | keep as is / ask for consent first / drop | Ask for consent first |
| AI-008 | May Holm start the program `agy` in the background, up to once a minute, to read Antigravity's quota? It is not known whether this costs quota. | keep as is / ask for consent first / drop | Ask for consent first; drop it if the cost cannot be ruled out |
| AI-009 | May Holm read the session files of Gemini CLI, Antigravity, Copilot and Pi to count tokens? | keep as is / ask for consent first / drop | Ask for consent first |
| AI-010 | May Holm show which project an agent works on and its latest command? A command can contain a password, and others may see the screen. | keep as is / ask for consent first / drop | Ask for consent first |
| AI-011 | Should the empty part of the ring follow the design instead of always being dark grey? Decided with DSN-011. | see DSN-011 | as there |
| AI-012 | Should a right click on a ring open the menu, as elsewhere on the notch, instead of the AI page? | fix / keep as is | Fix |
| AI-013 | Should the page show the date for resets that are weeks away, always say why numbers are old or missing (also for Claude and Copilot when nothing else is known about them), and be fully translated? | fix all three / keep as is | Fix all three |
| AI-014 | The old usage circle beside the notch was replaced by the rings. Leave it out? | leave out / bring back | Leave out |
| AI-015 | Should the AI button change at once when you pick another service on another computer? | fix / keep as is (after the next start) | Fix |
| AI-017 | May Holm send Cursor's sign-in to Cursor to ask for your usage? Whether Cursor allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check Cursor's terms before release |
| AI-018 | May Holm open the encrypted sign-in Cursor stores on this computer? Antivirus programs may find this suspicious. | keep as is / ask for consent first / drop | Ask for consent first |
| AI-019 | May Holm read the Copilot plugin's sign-in and send it to GitHub to ask for your quotas? Whether GitHub allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check GitHub's terms before release |
| AI-020 | Should the AI button open the installed app first, as promised in 1.1.0, and the website only without one? | restore (Windows, or both systems) / leave as is; "Choose app…" already covers it by hand | Leave as is, and decide after the first release |

## Not carried over

- Prompt and session counts of the local tools: counted by the old app, never shown.
- Claude's and Codex's token totals, busiest window and separate weekly percentage: calculated, never shown.
- The texts "No limits reported yet" and "of the {limit}" for Codex: set, never shown.
- The note "From the logs, compared with your busiest 5 hours": cannot appear, because a more exact text always takes its place.
- The letters "AI" as a stand-in mark: every tool has its own mark.
- Two unused translations of the old AI page ("Claude Code and Codex show up here…", "Claude and Codex limits and sessions.").
- Several separate clickable areas for one notch, made for the circle of AI-014: the app never used them.
- A second SQLite reader only for Cursor: one shared reader is enough.
- The manual checks against the real Cursor and Copilot sign-ins of a developer's computer: not a feature; if repeated, never record their output.
