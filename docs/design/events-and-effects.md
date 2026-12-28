# Events and effects

Draft for Phase 2 step 4. Binding sources: `docs/architecture.md` chapters 2.6, 3 and 9, and the feature chapters named
in the tables below. Every value marked *proposal* is a guess of this draft that the prototype or the planner must confirm.

**Conflicts for the planner**

1. Architecture 3.5 says "every timer in the app is an entry in one scheduler in the core". Architecture 3.6 lets the relay
   thread wait "at most 30 s" on its own socket, and 3.2 lets the nearby thread wait "with a timeout". These two waits are
   timers outside the core. This draft keeps them in their workers (a socket wait cannot sit on the main thread) and counts
   their wake-ups in the same budget (section *Limits*). If the planner wants the strict reading, the core has to send a
   `Ping` effect every 30 s instead, which costs one more wake-up of the main thread per ping.
2. Architecture 3.7 lets a separate timer thread end the process 10 s after the end began. That is a timer outside the
   scheduler too; this draft accepts it, because the scheduler stops with the core at the end.
3. Architecture 3.2 says jobs threads "end after 10 s without work". That timeout belongs to the job pool, not to the core.
   Same treatment as point 1.
4. Settled between shared asks: `first-start.md` removes "a second start asked for it" from `Ending`, while `update.md`
   still lists a second start among its reasons. Chosen: a second start only opens Settings and never ends Holm, as
   2.10.1 behaves; `update.md` drops that reason.
5. Settled between shared asks: `first-start.md` adds `update` to the reasons of `Ending`, and `update.md` asks for an
   effect `RequestEnd`. Both kept, as one path: the update asks with `RequestEnd(EndReason::Update)` and the program
   answers with `Ending { reason: Update }`, so there is one way to end and no second one.

## Purpose

All parts of the new Holm talk through four kinds of message: events into the core, effects out of it, intents from the
UI and view updates to the UI. This document lays down their shape, the numbers that tie an answer to the request that
caused it, and the one scheduler that decides when the main thread wakes up. For the user it means a Holm that reacts at
once, never shows the answer to a cancelled action, and stays asleep while nothing happens (architecture 3.5).

## Features

This document owns no feature (`docs/design/README.md`, section 3). It serves every document that owns one: each of them
names its events and effects in its own *Inputs and outputs* with the types defined here. The wake-up limits of
architecture 3.5 and 11.1 are checked by the tests of this document.

## State

Everything below lives in the core on the main thread and is lost when the program ends. Nothing of it is written to disk.

| What | Type | Owner | Notes |
| --- | --- | --- | --- |
| Next operation number | `OpId` counter | core | starts at 1 at every start of the program, grows by 1, never reused within one run |
| Live operations | map `OpId` → `OpEntry { area, kind, started: Mono }` | core, one map | an entry exists from the effect that starts the work until its final answer, its cancel or the end |
| Scheduler entries | map `TimerKey` → `Due { at, tolerance, repeat }` | core, one map | at most one entry per key |
| Wake-up counter | two numbers: wake-ups in the current minute, wake-ups in the last minute | core | development builds report it; release builds write the last-minute value to `diag.log` once an hour (*proposal*) |
| Worker table | per worker: alive or dead, number of restarts, next restart time | program `holm` | the core sees only events about it |

**Time.** The core never reads a clock. Each call gets `Now { mono: Mono, wall: Wall }`. `Mono` is milliseconds since the
start of the program from the system's monotonic clock; `Wall` is milliseconds since 1970-01-01 UTC, as in
`formats-basics.md`. All timeouts and periods use `Mono`; only things the user set to a clock time (alarms, reminders, the
clock minute, the date change) use `Wall`.

**Random.** The core never reads a random source. Each call gets `Seed`, 32 bytes from the system's random source, taken
fresh by the main thread for every batch. The core uses them only for spread of retry times and for local ids. Keys,
nonces and everything else secret are made inside `holm-crypto` and never pass through `Seed`.

## Inputs and outputs

### The four top types

Each top type is an enum with one variant per area and nothing else (architecture 2.6). The list of areas is written once,
in the foundation step, and is the same in all four types:

| Area | Owning document | Event | Effect | Intent | View update |
| --- | --- | --- | --- | --- | --- |
| `System` | this document | yes | yes | no | no |
| `Overlay` | `overlay-window`, `motion`, `notch-cards` | yes | yes | yes | yes |
| `Look` | `look`, `winter-and-verity` | yes | no | yes | yes |
| `Media` | `media` | yes | yes | yes | yes |
| `Notify` | `notifications` | yes | yes | yes | yes |
| `Tools` | `tools` | yes | yes | yes | yes |
| `Outside` | `tools-outside` | yes | yes | yes | yes |
| `Ai` | `ai-usage` | yes | yes | yes | yes |
| `Hub` | `hub`, `view-models` | yes | yes | yes | yes |
| `Data` | `storage`, `first-start` | yes | yes | no | yes |
| `Relay` | `relay` | yes | yes | no | yes |
| `Friends` | `friends` | yes | yes | yes | yes |
| `Chat` | `chat` | yes | yes | yes | yes |
| `Beam` | `transfer` | yes | yes | yes | yes |
| `Calls` | `streams-and-calls` | yes | yes | yes | yes |
| `Account` | `account-sync` | yes | yes | yes | yes |
| `Update` | `update` | yes | yes | yes | yes |

An area that has nothing in one column still gets its variant, with an empty enum, so that adding the first message never
changes the top file. Each area defines its own enums in its own file: `Event::Chat(chat::Event)`.

### Events

An event is a fact that already happened outside the core: a worker finished, a system service reported something, a
timer came due, the user did something. Rules:

1. An event carries plain owned data: no reference, no callback, no system type, no open file or socket.
2. An event that answers an effect carries the `OpId` of that effect as its first field.
3. An event that a worker produces from outside data carries the typed value made by the one parser of that kind
   (architecture 8.5), never raw bytes, except picture and sound frames, which carry a handle to decoded pixels or samples.
4. Picture and sound events go through a bounded queue (section *Limits*); every other event goes through the fact queue,
   which never drops.

`System` events, owned here:

| Event | Sent by | Meaning |
| --- | --- | --- |
| `Started { instance, start_kind, store_data, last_backup }` | program | first event of a run, after `settings.json` was read; carries the instance state, the kind of start, the Store data found and the name of the newest finished backup (`first-start.md`) |
| `Timer(TimerKey)` | main loop | a scheduler entry came due; sent by the main loop itself, never by a worker |
| `Resumed { slept: bool }` | platform backend | the computer woke from sleep or hibernation, or the screen was unlocked |
| `ClockChanged` | platform backend | the wall clock or the time zone was changed |
| `WorkerDied { worker: WorkerId, ops: Vec<OpId> }` | program | a worker thread panicked or ended; `ops` are the operations it held |
| `WorkerBack(WorkerId)` | program | the worker was started again |
| `Ending { reason: EndReason }` | program | the user chose *Quit*, restart or update, the system ends the session, or the lock was found held late (`LockLost`, `first-start.md` P1). `EndReason` is `Quit`, `Restart`, `Update`, `SessionEnd` or `LockLost` |
| `Copied { op: OpId, ok: bool }` | platform backend | answer to `Ui(Clipboard::Put)`, which carries the `OpId`; `ok` is false when the clipboard could not be taken (`chat.md` P4, `friends.md` C3) |

### Effects

An effect is a request the core cannot carry out itself. `handle` returns them as a list, in the order they must be
carried out. Rules:

1. An effect that starts work which answers later carries a fresh `OpId` taken from the counter in the same call.
2. Each effect names exactly one target: `Disk`, `Job`, `Net`, `Session`, `Platform`, `Sound`, `Log` or `Ui`. The program
   maps the target to one queue. The core does not know threads.
3. Two effects to the same target are carried out in the order of the list. Effects to different targets have no order
   among each other. A document that needs "B only after A" waits for the answer event of A and sends B then.
4. An effect never waits for another effect.

`System` effects, owned here:

| Effect | Target | Meaning |
| --- | --- | --- |
| `Cancel(OpId)` | the target of the original effect | stop the work; a socket is shut down, a job is told to stop at its next check |
| `Log { level, area: &'static str, code: ErrorCode, number: i64 }` | `Log` | one line in `error.log` or `diag.log`; architecture 9.3 forbids any other text |
| `RestartWorker(WorkerId)` | program | start a dead worker again |
| `RequestEnd(EndReason)` | program | end the run; the program answers with `Ending { reason }`, as for *Quit*. Used by `update.md` with `EndReason::Update` |
| `Exit` | program | the last effect of a run; see *Steps*, part E |

### Intents and view updates

An intent is what the user did, with no decision in it (architecture 5.1). It enters the core as `Event::Ui(Intent)`
through the same fact queue, so it keeps its order with all other events. A view update is the set of view models that
changed in a batch; `view-models.md` defines them. This document only fixes when they are made: once per batch (part B).

## Steps

### A. One call of the core

`core.handle(event, now, seed) -> Vec<Effect>`:

1. If the event carries an `OpId`: look it up in the live operations. If it is not there, drop the event, add 1 to the
   counter "late answers" in `diag.log`, return no effects. Nothing else is checked first, so a late answer can change no
   state.
2. If it is there and the event is final (the area's event says so in its type: `Done`, `Failed`, `Refused`), remove the
   entry before the area sees the event.
3. Hand the event to its area. The area changes its own state and returns effects and facts.
4. Look up each fact in the fact table (architecture 2.6) and hand it to every area that hears it, in the order of the
   table. Facts made there are handled the same way, at most 8 levels deep; a ninth level is a mistake in our program and
   ends the call with a panic in development builds and a `Log` line in release builds (*proposal*).
5. Register every new `OpId` of the returned effects in the live operations.
6. Apply the scheduler changes the areas asked for (`arm`, `disarm`), see part C.
7. Return the effects.

`handle` never waits and never fails. In development builds a call longer than 4 ms is reported (architecture 3.4).

### B. The main loop

1. Wait for the earliest of: an event in the fact queue, a frame in a bounded queue, a window system message, the wake
   time of the scheduler (part C).
2. Take the time `now` once and the `seed` once for the whole batch.
3. If the scheduler has entries due at `now`, put one `Timer(key)` event per due entry in front of the batch, in the order
   of their `at`, then of their key.
4. Take all events that are waiting, at most 256 (*proposal*), and call `handle` for each, in queue order. Window
   messages become intents in the UI first and are handled in the same batch.
5. Send each effect to its target queue, in list order. Window effects (`OverlayWindow`) are carried out on the main
   thread, in list order, before step 6 gives the view updates to the UI. So a hit area, a place or a capture exclusion is
   in force before the picture that needs it is drawn.
6. Ask the core once for the view models that changed and give them to the UI, which draws at most once.
7. Count one wake-up if step 1 ended because of the scheduler or a queue. A wake-up caused only by the window system
   for drawing an animation frame counts too.
8. Go back to step 1.

### C. The scheduler

A scheduler entry is `Due { at: Time, tolerance: Ms, repeat: Repeat }` under a `TimerKey`. `Time` is either `Mono` or
`Wall`. `Repeat` is `Once` or `Every(Ms)`. `TimerKey` is an enum with one variant per area, like the top types, so that
each area names its own timers.

1. **Arm.** `arm(key, due)` replaces any entry with the same key. There is never a second entry for one key.
2. **Disarm.** `disarm(key)` removes the entry. Disarming a key that has no entry does nothing.
3. **Window.** An entry may fire anywhere in `[at, at + tolerance]`. It never fires before `at`.
4. **Wake time.** The main loop sleeps until `wake = min over all entries of (at + tolerance)`, turned into a `Mono`
   time. With no entries it sleeps without a time limit.
5. **Merging.** At a wake-up every entry with `at <= now` fires, whatever its tolerance. So entries whose windows overlap
   run in the same wake-up, as architecture 3.5 asks.
6. **Repeating.** After an `Every(p)` entry fired at `now`, its next `at` is `old at + p`, stepped forward by whole
   periods until it is later than `now`. Missed runs are dropped, never made up in a burst.
7. **Wall entries.** A `Wall` entry is turned into `Mono` at each wake-up from the current `now.wall`. After
   `ClockChanged` and after `Resumed`, all `Wall` entries are turned again; one that is now in the past fires once.
8. **Sleep.** After `Resumed`, every `Mono` entry whose `at` is past fires once in the same batch as `Resumed`, and
   repeating entries continue from there by rule 6. The monotonic clock may or may not count the sleep (it differs by
   system); with this rule both give the same result.
9. **Tolerance.** An area chooses the tolerance by this rule unless the feature chapter gives a time:

   | Kind of entry | Tolerance |
   | --- | --- |
   | Something the user set or watches: alarm, timer, countdown, reminder, clock minute, a shown second, a ringing sound | 0 |
   | Animation frame | 0 |
   | A check whose result the user sees later (a poll, a sign of life, a retry) | a tenth of its period, at most 5 s (*proposal*) |
   | A once-only background step without a period (a retry after a failure) | a tenth of its delay, at most 60 s (*proposal*) |

10. **Animations.** A running animation arms `Overlay(Frame)` with `Every(period)` and disarms it when it stops. No entry
    means no frame (architecture 3.5, *Drawing*). `motion.md` owns which animations run.

### D. Operations

An operation is work that the core started and that answers later: a disk write, a job, an HTTPS request, a session.

1. The core takes the next `OpId` and puts it in the effect.
2. The worker sends zero or more progress events and exactly one final event, each with the `OpId`.
3. On a final event the entry is removed (part A, step 2).
4. To cancel, the area sends `Cancel(OpId)` and removes the entry at once, in the same call. Whatever the worker still
   sends is dropped by part A, step 1. The bytes stop because the worker shuts its socket or ends its job.
5. An area that keeps one operation at a time ("one task card at a time") stores the `OpId` in its own state and cancels
   the old one before it starts a new one.
6. `OpId` lives only in memory. Work that has to survive a restart (send later, waiting messages, the Beam waiting list)
   has its own id on disk, defined by its contract; after a start it gets a new `OpId` when it is started again.

**State table of one operation**

| State \ Event | Progress event | Final event | `Cancel` from the area | `WorkerDied` naming it | `Ending` |
| --- | --- | --- | --- | --- | --- |
| Running (entry exists) | area handles it; stays Running | area handles it; entry removed; Gone | entry removed, `Cancel` effect sent; Gone | area gets its `Failed(WorkerDied)` event; entry removed; Gone | area decides by its document (disk writes finish, everything else is cancelled); entry removed at `Exit` |
| Gone (no entry) | dropped, counted as late | dropped, counted as late | nothing happens | nothing happens | nothing happens |

**State table of one scheduler key**

| State \ Event | `arm` | `disarm` | Wake-up with `at <= now` | `Resumed` | `ClockChanged` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| Absent | Waiting | stays Absent | nothing | nothing | nothing | nothing |
| Waiting, `Once` | replaced, stays Waiting | Absent | `Timer(key)` sent; Absent | fires once if past (rule 8), then Absent; else stays Waiting | `Wall`: turned again, fires if past; `Mono`: unchanged | Absent |
| Waiting, `Every(p)` | replaced, stays Waiting | Absent | `Timer(key)` sent; next `at` by rule 6; stays Waiting | fires once if past, next `at` by rule 6 | as for `Once`, but stays Waiting | Absent |

### E. Workers

1. The program starts each worker with an explicit stack size (architecture 3.2) and catches a panic at the thread's edge.
2. A caught panic or an unexpected end becomes `WorkerDied` with the `OpId`s the worker had taken and not answered. The
   worker keeps that list itself, because it owns the work.
3. The core ends each named operation in its area and sends `RestartWorker` at once for the first death, then after 2,
   4, 8, 16, 32 and 60 s for each further death within 10 minutes (*proposal*); 10 minutes without a death reset the count.
4. The disk worker is special: while it is dead nothing is written, and every area that wants to save keeps its value in
   memory and saves again after `WorkerBack(Disk)`. `storage.md` owns what the user sees then.

### F. Start and end

1. The first event is `Started`, sent after `settings.json` was read (architecture 3.7, step 2). Areas arm their first
   timers in the call that handles it.
2. `Ending` makes every area return its last effects: final disk writes, closing notes, `Cancel` for all running network
   operations. The effects of the `Data` area come first in the list: with a take-over backup not yet done, `Disk::Backup`
   and `Disk::OpenPermit` stand before every save (`first-start.md` P3). The core then disarms all timers and returns `Exit` as the very last effect.
3. The program carries out `Exit` after the disk queue is empty and the sockets are closed. Independent of that, a timer
   thread ends the process 10 s after `Ending` and writes one line to `error.log` (OVL-052, architecture 3.7).
4. Events that arrive after `Ending` was handled are dropped without counting.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A, step 1 | An answer comes for an operation that was cancelled or belongs to a dead worker | nothing | all state as it was | never |
| A, step 4 | The fact table makes a circle | nothing in release builds; development builds stop | state of the call so far | never; it is a mistake in our program, found by the test of the fact table |
| A, any | A panic on the main thread | "Holm has a problem" with *Restart* (architecture 9.4) | the last complete files; nothing more is saved | when the user chooses *Restart* |
| B | More events wait than one batch takes | nothing; the rest comes in the next batch, at once | everything | at once |
| B | A bounded queue is full | an older picture or sound block is missing | every fact | not needed |
| C | The system wakes the thread late (busy computer, timer resolution) | a timer fires late by that amount | the entry | not needed; rule 5 fires everything that is due |
| C | The clock jumps or the computer slept | alarms and reminders fire once if their time passed | entries | rule 7 and 8 |
| D | A worker never answers | the area's own timeout, which each area arms as a scheduler entry with its operation | the area's state | by the area's document |
| E | A worker dies | the area shows its own failure text; for transfers, streams and calls with the code of architecture 9.2 | all core state | the worker after the pauses of E, step 3; the operation by the area's document |
| F | Ending takes longer than 10 s | nothing; the process ends; one line in `error.log` | files written so far | at the next start |

## Limits

| Limit | Value | Reason |
| --- | --- | --- |
| Wake-ups of the main thread and our own workers at rest, Linux | at most 10 a minute | architecture 3.5 and 11.1 |
| The same, Windows | at most 50 a minute | architecture 3.5 and 11.1; 40 of them are the front window check every 1.5 s (WIN-011) |
| One call of `handle` | 4 ms, reported in development builds | architecture 3.4 |
| Events per batch | 256 | *proposal*; keeps one drawing per batch from waiting behind a flood |
| Depth of facts | 8 | *proposal* |
| Bounded queue for pictures | 2 pictures per stream, the oldest dropped | *proposal*; architecture 3.4 says "drop the oldest picture" |
| Bounded queue for sound | 20 blocks of 10 ms per device, the oldest dropped | *proposal*; WIN-021 and WIN-037 read sound every 10 ms |
| `OpId` | 64 bits, starts at 1 | cannot run out in one run |
| Tolerance for background checks | a tenth of the period, at most 5 s | *proposal* |
| Worker restart pauses | 0, 2, 4, 8, 16, 32, 60 s | *proposal* |
| End of the process | 10 s after `Ending` | OVL-052, architecture 3.7 |

**Scheduler entries at rest.** These are the timers that exist while the notch is closed and nothing plays. Periods come
from the chapters and from architecture 3.5; tolerances follow rule C.9.

| Key | Period | Tolerance | Source |
| --- | --- | --- | --- |
| `Overlay(FrontWindow)` (Windows only) | 1.5 s | 0 | WIN-011, OVL-011, architecture 3.5 |
| `Notify(SafetyLook)` (Windows only) | 60 s | 5 s | architecture 3.5 |
| `Notify(Compare)` (Windows only) | once, 0.7 s and 2.5 s after a folder event | 0.07 s and 0.25 s | architecture 3.5 |
| `Tools(ClockMinute)` | next whole minute of `Wall` | 0 | architecture 3.5 |
| relay sign of life, in the relay worker | 30 s | 3 s | SRV-001 chapter, architecture 3.6; see conflict 1 |
| nearby announcement, in the nearby worker | 30 s | 3 s | BEA chapter (at least every 30 s); see conflict 1 |
| `Ai(Pass)` (if switched on) | 60 s, 300 s without a tool | 5 s | AI-001 chapter |
| own computers, weather, disk, account, updates | each longer than 1 minute | 5 s | architecture 3.5, their own documents |

**Entries while something is active** (examples, owned by their documents): open notch refresh every 500 ms, equalizer
every 40 ms, a ringing call or incoming file every 3 s, a stream picture every 42 ms on Windows, a moving drag of the
volume every 35 ms. Each is armed when its cause starts and disarmed when it ends.

## Windows and Linux

- **Waiting.** The main thread waits in the window system's event loop with one timeout, the scheduler's wake time. With
  `winit` that is "wait until" a time; how the toolkit chosen by the prototype waits decides the exact call.
- **Timer resolution on Windows.** A plain wait on Windows can end up to about 15.6 ms late. Entries with tolerance 0 and
  a period under 50 ms (animation frames, the 35 ms and 42 ms checks) need a high-resolution wait; this draft proposes a
  high-resolution waitable timer, only while such an entry exists, and the plain wait otherwise. Not tried.
- **Timer resolution on Linux.** `poll` takes milliseconds; that is enough for every entry in this document.
- **Sleep.** On Linux the monotonic clock does not count suspend; on Windows it may. Rule C.8 makes both behave the same.
  Both backends send `Resumed`: Windows from the power and session messages, Linux from the sleep signal of the login
  service on D-Bus. `platform-windows.md` and `platform-linux.md` own the calls.
- **Clock changes.** Windows sends a time change message to top-level windows; Linux has no single message, so the Linux
  backend sends `ClockChanged` when the difference between `Wall` and `Mono` moves by more than 2 s between two wake-ups
  (*proposal*). Both are checked at every wake-up anyway, which costs nothing extra.
- **Front window check.** Exists only on Windows (conflict-free with architecture 3.5: Linux gets an X property event).

## Tests

All core tests are lists of events with a fake `Now` and a fixed `Seed`; no test sleeps (architecture 10.1).

| Test | Proves |
| --- | --- |
| Late answer: start an operation, cancel it, send its final event | the event changes no state and is counted once (D.4, A.1) |
| Unknown `OpId` from a fresh core | dropped (A.1) |
| `WorkerDied` with two `OpId`s | both areas get `Failed`, both entries are gone, `RestartWorker` comes after the pauses of E.3 |
| Two entries with overlapping windows | they fire in one wake-up (C.5); the wake time is the smaller `at + tolerance` (C.4) |
| An entry never fires early | property test over random entries and wake times (C.3) |
| Repeating entry after a 3-hour gap | fires once, next `at` in the future (C.6) |
| `Resumed` after sleep with a past alarm | alarm fires once in the same batch (C.8) |
| `ClockChanged` an hour back | a `Wall` reminder fires at its new local time, not twice |
| Arm twice with one key | one entry (C.1) |
| Order inside a batch | timers first by `at`, then queued events in queue order (B.3, B.4) |
| Fact table | no circle; every fact is heard by at least one area (A.4) |
| Ending | `Exit` is the last effect; all timers are disarmed; events after it are dropped (F) |
| Wake-ups at rest | counted by the app and from outside for 10 minutes: Linux at most 10 a minute, Windows at most 50 (needs a real system on both, in the measurement job of `ci.md`) |
| High-resolution wait on Windows | a 40 ms entry fires within 2 ms of its `at` on average (needs a real Windows; *proposal* for the bound) |

## Not in this document

- The messages of each area and their fields: the owning document of that area.
- View models, intents in detail, page state and drafts: `view-models.md`.
- Which crate holds which type: `crates.md`. This draft assumes `holm-base` holds `Mono`, `Wall`, `OpId`, `Seed` and
  `ErrorCode`, and `holm-core` holds the top types, the fact table and the scheduler.
- What the disk worker does with a write and what the user sees when it fails: `storage.md`.
- Which addresses a network effect may reach: `dialler.md`.
- The spring step and when an animation runs: `motion.md`.
- Left open: the numbers marked *proposal*; whether the relay and nearby waits move into the core (conflict 1); the
  high-resolution wait on Windows, to be tried in the prototype.
