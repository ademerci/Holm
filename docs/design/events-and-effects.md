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
   Same treatment as point 1. The program and the platform backend each have a job pool of their own, each of at most 4
   threads, while architecture 3.2 counts 0 to 4 jobs; one shared pool would need an interface between the two, which this
   draft does not add.
4. Settled between shared asks: `first-start.md` adds `update` to the reasons of `Ending`, and `update.md` asks for an
   effect `RequestEnd`. Both kept, as one path: the update asks with `RequestEnd(EndReason::Update)` and the program
   answers with `Ending { reason: Update }`, so there is one way to end and no second one.
5. The notification database is watched by a wait inside the Windows backend (`notifications.md`, `Badges`,
   `NotificationsChanged`), so the core has no `Notify(SafetyLook)` or `Notify(Compare)` entry. Its pace is that of
   architecture 3.5 and `platform-windows.md` C.18 (compare 0.7 s and 2.5 s after a folder event, a safety look every 60 s),
   not the 2 s poll of the chapter; that document lists the difference.
6. The table of architecture 3.5 sums causes (at most 7 a minute on Linux, 48 on Windows), but the limits of 10 and 50 are
   checked on thread wake-ups, and one cause can wake more than one thread (one AI pass wakes the main loop and a job
   thread several times). The margin is smaller than it looks. This draft keeps the limits; the measurement decides, and a
   miss is a fault to fix, not a limit to raise.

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
| Live operations | map `OpId` → `OpEntry { area }` | core, one map | an entry exists from the moment the number is taken until its final answer, its cancel or its holder's death; the whole map is cleared in the call that handles `Ending` |
| Scheduler entries | map `TimerKey` → `Due { at, tolerance, repeat }` | core, one map | at most one entry per key |
| Keys due in this batch | set of `TimerKey` | core | filled by `take_due`, see part C |
| Late answers | one number | core | logged once at `Ending` |
| Worker restarts | per worker: number of deaths, time of the last one | core, area `System` | the pauses of part E |
| Worker table | per worker thread: alive or dead, its queue, how to wake it (part E) | program `holm` | the queue belongs to the table, not to the thread. The queues of backend threads live in the backend value, also outside the thread |
| Operations | map `OpId` → `{ area, queue, holder }` | program `holm` | `area` is the variant of the effect that starts the operation, written when the effect is dispatched. The holder is the thread, or the group of threads (part E, step 1), that does the work. It is filled in when the effect is put on the queue of a thread; for a queue that several threads share (a job pool), when a thread takes it, which a job thread of a backend says with `took(OpId)` of `Threads`. Removed at the final report of the worker or at the death of its holder, not at `Cancel`: a late report must still reach its area, which releases what it owns. An entry whose worker never reports (a job that `Cancel` took out of a queue) stays until the run ends and harms nothing. The map lives outside the threads, so a dead thread's operations are known |
| Wake-up counter | one shared number | program `holm` | every own worker and the main loop add 1 each time a wait ends, one per thread, as the outside measurement of `ci.md` counts; threads inside libraries are not counted (that measurement covers them). The counter is a type of `holm-base`; the program hands it to the backend and to `holm-net` when it makes them. Development builds report it at the first wake-up after a minute, release builds write it to `diag.log` at the first wake-up after an hour, so neither arms a timer (*proposal*) |

**Time.** The core never reads a clock. Each call gets `Now { mono: Mono, wall: Wall }`. `Mono` is milliseconds since the
start of the program from a monotonic clock **that also counts the time the computer sleeps**: on Windows the interrupt
time including suspend, on Linux `CLOCK_BOOTTIME` (the standard library's `Instant` does not count sleep on Linux and is
not used for it). The program gets the reading from the platform backend. `Wall` is milliseconds since 1970-01-01 UTC, as in
`formats-basics.md`. All timeouts and periods use `Mono`; only things the user set to a clock time (alarms, reminders, the
clock minute, the date change) use `Wall`.

**Time zone.** `Wall` is UTC. The core turns `Wall` into local time with the offset function of the `holm-platform`
trait `Locale`, which the program hands to `Core::new`: `offset_at(Wall) -> i32` minutes, answered by the backend from the system's zone rules at once, without waiting. It reflects
a changed zone from the moment `ClockChanged` is sent. `Core::new` also takes `system: System` (`Windows` or `Linux`),
set by the program with `cfg`; areas whose rules differ by system (`media.md`) read it, so the core has no `cfg` and both
sides are tested on either system. `Core::new` also takes `notch_keyboard: bool`, the constant `NOTCH_KEYBOARD` of
`holm-view` (`widgets-and-text.md` 7.6); tests pass `true`. The same trait has
`locale() -> LocaleInfo { language: Option<String>, format_locale: Option<String>, decimal_sign: char }`. `Core::new`
takes the trait object, calls `locale()` once and keeps the result for the areas (the decimal sign of
`notifications.md`); the program calls it for the interface language (`widgets-and-text.md`). `language` is the raw interface language (`platform-windows.md` step 28, `platform-linux.md` F.11), `None`
if the system gives none. Tests hand in a fixed rule. The local date changes with a clock
minute, so no timer of its own watches it.

**Random.** The core never reads a random source. Each call of `handle` gets its own `Seed`, 32 bytes that the main thread
takes from the system's random source just before that call, so two events of one batch never see the same bytes. The core
uses them only for spread of retry times and for local ids. Keys, nonces and everything else secret are made inside
`holm-crypto` and never pass through `Seed`.

## Inputs and outputs

### The four top types

Each top type is an enum with one variant per area (architecture 2.6); only `Event` has two more, `Ui(Intent)` and
`Timer(TimerKey)` (documents write the latter `System::Timer`; it is a variant of `Event`, not of `SystemEvent`). `Event`
and `Effect` live in `holm-core`; `Intent` and `ViewUpdate` live in `holm-view`, which the UI may use. The list of areas
is written once, in the foundation step, and is the same in all four types:

| Area | Owning document | Event | Effect | Intent | View update |
| --- | --- | --- | --- | --- | --- |
| `System` | this document | yes | yes | no | no |
| `Overlay` | `overlay-window`, `motion`, `notch-cards` | yes | yes | yes | yes |
| `Look` | `look`, `winter-and-verity` | yes | yes | yes | yes |
| `Media` | `media` | yes | yes | yes | yes |
| `Notify` | `notifications` | yes | yes | yes | yes |
| `Tools` | `tools` | yes | yes | yes | yes |
| `Outside` | `tools-outside` | yes | yes | yes | yes |
| `Ai` | `ai-usage` | yes | yes | yes | yes |
| `Hub` | `hub`, `view-models` | yes | yes | yes | yes |
| `Data` | `storage`, `first-start` | yes | yes | yes | yes |
| `Relay` | `relay` | yes | yes | no | yes |
| `Friends` | `friends` | yes | yes | yes | yes |
| `Chat` | `chat` | yes | yes | yes | yes |
| `Beam` | `transfer` | yes | yes | yes | yes |
| `Calls` | `streams-and-calls` | yes | yes | yes | yes |
| `Account` | `account-sync` | yes | yes | yes | yes |
| `Update` | `update` | yes | yes | yes | yes |

An area that has nothing in one column still gets its variant, with an empty enum, so that adding the first message never
changes the top file. Each area defines its own enums in its own file: `Event::Chat(chat::Event)`.

`Fact` and the fact table name no area module (areas are named by an id of their own). The top types, `TimerKey` and the
dispatch live in root files of `holm-core`; an area returns its own effect and timer key types and `lib.rs` wraps them
(`crates.md` M1).

The messages of `System` are the exception to "each area in its own file": every area sends or hears them, and no area may
use another. So `SystemEvent`, `SystemEffect`, `EndReason` and `Target` are defined in the shared folder
`common` of `holm-core` (`crates.md` M1), and every area may name them. `WorkerId` is defined in `holm-base`, because the
backends and `holm-net` name it too, and `common` passes it on. The area `System` itself only restarts workers and
counts late answers. An area's handler is called with one of four inputs: an event of its own, a `SystemEvent`, a timer key
of its own, or a fact. It returns effects of its own type or `SystemEffect`s. An intent event comes with an
`Option<UserAct>` beside it (`view-models.md`, intent rule 4); the area may use it in the same call or put it into a fact.

The messages of an area are those listed under *Inputs and outputs* in its owning document; they are not copied here. Only
`System` messages and targets are listed here (the cryptography jobs and their answers, for example, are in `crypto.md`). Names are free. Instead of fixed names, each area gives two functions, each a `match` over all
its variants without a catch-all:

- on its events, `answer() -> Option<Answer { op: OpId, last: bool }>`: which operation the event answers, if any, and
  whether it is the final answer (`Posted`, `Done`, `Loaded`, whatever the area calls it);
- on its effects, `starts() -> Option<OpId>`: the number of the operation this effect starts. `Cancel`, `Unfollow`,
  `Answer` and other effects that name an old operation return none.

Workers do not build core events. A backend or a network or media worker reports in types of its own crate (or of
`holm-base`, `holm-wire`); the program converts each report into the area's event, and each effect into the worker's
request, in one file (`holm/src/route.rs`). The conversion moves fields and decides nothing. "Sent by the platform
backend" in any document means this. A report that answers an operation becomes the event of the area that the program's
map holds for that number (the answer to `RetryClaim` becomes `SystemEvent::ClaimResult`, which `Data` hears). So where several areas ask the same thing (`FreeSpace`, `WriteClipboard`, the microphone
mute), each of them has its own event variant for the answer, and the report itself names no area. A value the core has to keep is of a type from a crate `holm-core` may use
(`crates.md` E1).

### Events

An event is a fact that already happened outside the core: a worker finished, a system service reported something, a
timer came due, the user did something. Rules:

1. An event carries plain owned data: no reference, no callback, no system type, no open file or socket.
2. An event that answers an effect carries the `OpId` of that effect as its first field.
3. A report that a worker produces from outside data carries the typed value made by the one parser of that kind
   (architecture 8.5), never raw bytes, except picture frames, which carry a handle to decoded pixels. Call and stream
   sound and camera frames do not pass through the core (`streams-and-calls.md`).
   One exception: the texts of design files travel as text; their one parser is in `holm-view`, because its checks need
   the built-in designs (`look.md`).
4. An event that owns something outside the core (a temporary file, decoded pixels) says so: the area gives a third
   function, `discard(event) -> Option<Effect>`, the effect (of the area's own type) that releases it. Resources not named in an event stay with
   the worker under the operation's number, and the worker releases them on `Cancel`.
5. Stream pictures and `Loudness` values go through bounded queues (section *Limits*); every other event goes through the
   fact queue, which never drops. A push into the fact queue or into a picture queue wakes the main loop. A push into the
   loudness queue does not: `Media(Equalizer)` runs the whole time loudness is wanted (`media.md` E1, E3), and its wake-up
   takes the values.

`System` events, owned here:

| Event | Sent by | Heard by | Meaning |
| --- | --- | --- | --- |
| `Started { instance, start_kind, store_data, last_backup, settings, designs }` | program | every area | first event of a run. The disk thread has read `settings.json` before; `settings` is the loaded value or the reason it failed, so no `Loaded` for that part follows at start; with a loaded value also `defaulted: Vec<member name>`, the members that took their default because of a wrong type (`storage.md` S3, step 6). `designs: Option<list of (file name, text)>` holds the texts of `designs/`, read by the disk thread after `settings.json` when the saved `Design` starts with `custom-` (`look.md` S2), else none. The other fields: instance state, kind of start, Store data found (with the value `Unfinished`), name of the newest finished backup (`first-start.md`). Also `user_name: String`, filled from the backends' plain function `user_name()` and used by `friends.md` for an empty profile name, and `update: { version, island: Option, self_update: Can or Cannot(reason) }`, set before the core is made (`update.md` A.7 and G) |
| `ClaimResult(OpId, Claim)` | program | `Data` | answer to `RetryClaim`; only `Owner`, `Alone` or `Unsure` (`first-start.md` P1) |
| `Capability(name, Available or Missing(reason) or Limited(what))`; `name` is an enum of `holm-platform`, `reason` and `what` are `&'static str` | platform backend | every area; an area ignores names it does not use | what this system can do (`platform-windows.md`, `platform-linux.md`) |
| `Suspending` | platform backend | every area | the computer goes to sleep; an area may ignore it (*proposal*) |
| `Resumed { slept: bool }` | platform backend | every area | the computer woke from sleep or hibernation, or the screen was unlocked |
| `ClockChanged` | platform backend | every area | the wall clock or the time zone was changed |
| `WorkerDied { worker: WorkerId, ops: Vec<OpId> }` | program | every area | a worker thread panicked or ended. Each area gets only its own numbers in `ops`, possibly none; `System` also restarts the worker (part E) |
| `WorkerBack(WorkerId)` | program | every area | the worker was started again |
| `Ending { reason: EndReason }` | program | every area, `Data` first | the user chose *Quit*, restart or update, the system ends the session, or the lock was found held late (`LockLost`, `first-start.md` P1). `EndReason` is `Quit`, `Restart`, `Update`, `SessionEnd`, `LockLost` or `NoWindow` (the notch window could not be made, `first-start.md` P1, step 8; exit code 1) |

"Every area" is in the order of the area table. `WorkerId` is `SystemEvents`, `Media`, `DBus`, `Keyboard`, `Disk`,
`Relay`, `Ntfy` (the second follower of `relay.md`), `Nearby`, `Listener`, `Loopback` (the loudness thread), `Job` or
`Session`; a system has only those it starts. A thread that another document calls `Screens` is `SystemEvents`.

The end of the session is seen by the platform backend (Windows: the session-end window messages; Linux: the session's
shutdown signal or `SIGTERM`), which tells the program; the program then sends `Ending { reason: SessionEnd }`.

### Effects

An effect is a request the core cannot carry out itself. `handle` returns them as a list, in the order they must be
carried out. Rules:

1. An effect that starts an operation (part D) carries a fresh `OpId`, taken in the same call with `ops.next(area)`,
   which enters it in the live operations.
2. Each effect names exactly one target: `Disk`, `Job`, `Net`, `Session`, `Nearby`, `Phone`, `Capture`, `Devices`,
   `Platform`, `Sound`, `Log`, `Ui` or `Program` (`Cancel` alone names none: it goes where its operation is). The program
   maps each effect to a queue by the table below, in an exhaustive match on the effect. The core does not know
   threads. Where another document names a trait instead (`OverlayWindow`, `AudioControl`), that is a part of `Platform`,
   and `route.rs` tells the parts apart by the effect. `SeedGate` and `SetCutOff` of `relay.md` are effects with target
   `Net`, applied by the main thread as `Net(NetSettings)` is. The program writes `Log` effects at once (`storage.md` S9).
3. Effects are handed to their queues in list order. A queue served by one thread (disk, relay, one session, each
   platform thread) carries them out in that order. The job pool starts them in that order and may finish them in any.
   Effects to different queues have no order among each other; a document that needs "B only after A" waits for the
   answer to A.
4. An effect never waits for another effect.

| Target | Effect | Carried out by | `WorkerId` |
| --- | --- | --- | --- |
| `Disk` | all | the disk thread | `Disk` |
| `Job` | all | the program's job pool | `Job` |
| `Net` | `Follow` whose `base` is `Ntfy` (ntfy.sh) | the second follower of `relay.md` O3 | `Ntfy` |
| `Net` | every other `Follow` | the relay thread | `Relay` |
| `Net` | `Post`, `PollInvite`, `FetchCover` | the program's job pool | `Job` |
| `Net` | `Net(NetSettings)` | the main thread, applied to the dialler | none |
| `Net` | `SeedGate`, `SetCutOff` (`relay.md`) | the main thread, applied to the gatekeeper of `relay.md` when taken from the list, before any later effect is handed on | none |
| `Session` | `Listen`, `StopListening` (`tools-outside.md`) | the Focumon listener thread | `Listener` |
| `Session` | every other | the session of its operation; `Start` makes a new one | `Session` |
| `Nearby` | all | the nearby thread | `Nearby` |
| `Phone` | all | the listening thread of the phone link | `Session` |
| `Capture` | `GrabScreen`, `ReadText` | a job of the backend | `Job` |
| `Capture` | the effects that `streams-and-calls.md` gives to the Capturer (`CaptureMask` is written by the main thread into a shared value of `holm-base` as it is dispatched; it does not wait in the capturer's queue) | the capturer thread | `Session` |
| `Devices` | all | the backend's device threads | `Session` |
| `Platform`, `Sound` | all | the backend, by the threads of the platform documents | the one the backend call returns |
| `Log`, `Ui`, `Program` | all | the main thread | none |

`Unfollow`, `Cancel` and the effects of a session that name an old operation go to the holder of that operation.

`System` effects, and the other effects with target `Program` (a row that names an area is a variant of that area's
effect type, not of `SystemEffect`):

| Effect | Target | Meaning |
| --- | --- | --- |
| `Cancel(OpId)` | the holder of the operation | stop the work; a socket is shut down, a job is told to stop at its next check (or taken out of the queue) |
| `Log::Error(area, code, cause)` | `Log` | one line in `error.log`; `area` and `cause` are `&'static str`, `code` is an `ErrorCode` or none (`storage.md` S9). Text codes such as `HM-UI-FONT` or `first.lock-lost` are causes |
| `Log::Diag(area, what, number)` | `Log` | one line in `diag.log`; `area` and `what` are `&'static str` |
| `Platform::HighResTimer(bool)` (Windows only) | `Platform` | stays in the message list; not sent (rule R9, part C, rule 11) |
| `RestartWorker(WorkerId)` | `Program` | start a dead worker again |
| `RetryClaim(OpId)` | `Program` | try the lock again (`first-start.md` P1, step 5) |
| `Net(NetSettings)` | `Net` | the settings the dialler reads (`dialler.md`). Sent by the area `Data`: when it handles `Started`, and when it hears `SettingsChanged` for one of them. `Data` is asked first for both, so it stands before any `Net` effect of the same call. The program does not queue it: it applies it to the dialler when it takes it from the list, before it hands on any later effect |
| `NotchStartFailed { reason }` (area `Overlay`) | `Program` | the notch window could not be made at start; the program does step 8 of `first-start.md` P1 |
| `RequestEnd(EndReason)` | `Program` | end the run; the program answers with `Ending { reason }`, as for *Quit*. Used by `update.md` with `EndReason::Update` and by `look.md` with `EndReason::Restart` and by `notch-cards.md` (*Quit*) with `EndReason::Quit` |
| `StartSuccessor(OpId)` (area `Look`) | `Program` | start the program anew with `--restart` (`look.md` S7); answered by the event `SuccessorStarted { op, ok }` of `Look` |
| `DropCallQueues(number)` (area `Calls`) | `Program` | drop the queues of that call (`streams-and-calls.md`) |
| `Exit { code: u8 }` | `Program` | the last effect of a run, with the exit code of the process: 1 for `NoWindow`, else 0; see *Steps*, part F |

### Intents and view updates

Writing the clipboard is an ordinary operation: the area sends the `Platform` write effect with a new `OpId`, and the
answer is an event of that area (`platform-windows.md`, `platform-linux.md`).

An intent is what the user did, with no decision in it (architecture 5.1). It enters the core as `Event::Ui(Intent)`
through the same fact queue, so it keeps its order with all other events. A view update is the set of view models that
changed in a batch; `view-models.md` defines them. A `ViewUpdate` variant carries all views of its area; a view that has
ended is sent once as `None`. This document only fixes when they are made: once per batch (part B).

## Steps

### A. One call of the core

`core.handle(event, now, seed) -> Vec<Effect>`. Each area's handler gets `now`, `seed`, the operations (`next(area)` for a
new number, `cancel(op)`, which removes the entry and adds the `Cancel` effect, `forget(op)`, which only removes the entry), the scheduler (`arm`, `disarm`), the list
of effects, the list of facts and the `Pacer` (`relay.md` P2; type of the shared folder `pacing`), one value owned by the
core root. The handler of area `Account` also gets borrowed `Loaded` parts from the root: the settings with the profile and
identity members, and the friends; their types are in `common`. The identity state and the trophies are not borrowed, the
area keeps what the facts told it (`account-sync.md`, conflict 4: that choice has fewer parts than borrowing them too).

0. If `Ending` was handled before, part F, step 4 applies and nothing below runs.
1. If the event answers an operation (`answer()`): look the number up in the live operations. If it is not there, drop
   the event, add 1 to "late answers" and return only the effect of `discard`, if any. Nothing else is checked first, so
   a late answer can change no state.
2. If it is there and `last` is true, remove the entry before the area sees the event.
3. Hand the event to the area or areas that hear it, in the order of the area table. There are four exceptions, where
   `Data` is first: `Started`, `Ending`, `WorkerBack(Disk)` and the fact `SettingsChanged`. An area changes its own state and adds effects and facts.
4. Look up each fact in the fact table (architecture 2.6) and hand it to every area that hears it, in the order of the
   table. Facts wait in one first-in, first-out list: those made while hearing a fact are handled after all facts already
   waiting. A fact raised by the event is level 1, a fact raised while hearing level n is level n+1, at most 8; a ninth level is a mistake in our program and
   ends the call with a panic in development builds. In release builds the facts of that level and all still waiting are
   dropped, `Log::Error("core", none, "fact-depth")` is added and the effects made so far are returned (*proposal*).
   A fact is handled after the whole event, so an area that changes a network setting adds in the same call no network
   effect that depends on it: it raises `SettingsChanged`, which `Data` hears first, and acts when it hears the fact
   itself.
5. When the event or timer and every fact it raised have been handled, the root calls area `Overlay` once (`settle`): it
   runs `Pick` and drains the card queue (`notch-cards.md` 1.5 and 4.7), then does the work of `motion.md` (retarget, view
   differences, pulse). Facts raised there are handled as in step 4; `settle` does not run again in this call. An event
   dropped by step 0, step 1 or part C, rule 5, gets no `settle`. In the call that handles `Ending`, `settle` runs before the
   closing steps of part F, step 2.
6. Return the effects.

`handle` never waits and never fails. In development builds a call longer than 4 ms is reported (architecture 3.4).

### B. The main loop

1. Wait for the earliest of: an event in the fact queue, a picture in a picture queue, a window system message, the time
   `core.wake(now)` gives (part C) or the earliest closing time of a socket (part E, step 6). `wake` gets a time read just
   before the wait. If events were left over, the wait is zero.
2. Take the time `now` once for the whole batch. The `seed` is taken anew before each call of `handle`.
3. `core.take_due(now)` returns the keys due, in the order of their `at`, then of their key. Call `handle` with
   `Timer(key)` for each. To order a `Wall` entry among `Mono` ones, its `at` counts as `now.mono + (at - now.wall)`, not
   below 0.
4. Take the events waiting in the fact queue, at most 256 (*proposal*), and call `handle` for each, in queue order, each
   with a fresh `seed`.
   Window messages become intents in the UI first and are put in this queue. Then take everything in the bounded queues for
   stream pictures and loudness and call `handle` for each item in the same way; it does not count in the 256. The queue
   for call pictures is read by the UI.
5. Send each effect to its target queue, in list order. The window effects that the platform documents run on the main
   thread are carried out here, in list order, before step 6 gives the view updates to the UI. A window effect that a
   platform runs on another thread is only queued; an area that needs it in force before a picture waits for its answer.
6. `core.take_views()` returns the view models that changed; give them to the UI, which draws at most once.
7. Add 1 to the wake-up counter if step 1 ended a wait.
8. Go back to step 1.

### C. The scheduler

A scheduler entry is `Due { at: Time, tolerance: Ms, repeat: Repeat }` under a `TimerKey`. `Time` is either `Mono` or
`Wall`. `Repeat` is `Once` or `Every(Ms)`. A `Wall` entry is always `Once`; its owner arms the next one, so a clock that is
set back cannot leave a repeating entry hours ahead; the types allow `Every` only with a `Mono` time. `TimerKey` is an enum with one variant per area, like the top types, so that
each area names its own timers. It is declared beside the top types; the scheduler is generic over the key.

1. **Arm.** `arm(key, due)` replaces any entry with the same key. There is never a second entry for one key.
2. **Disarm.** `disarm(key)` removes the entry. Disarming a key that has no entry does nothing.
3. **Window.** An entry may fire anywhere in `[at, at + tolerance]`. It never fires before `at`.
4. **Wake time.** `wake(now)` is the smallest `at + tolerance` of all entries, as a `Mono` time. With no entries the
   loop sleeps without a time limit.
5. **Merging.** `take_due(now)` returns every entry with `at <= now`, whatever its tolerance. So entries whose windows
   overlap run in the same wake-up, as architecture 3.5 asks. A key stays in the set "due in this batch" until its
   `Timer` event is handled. `arm` and `disarm` take it out of the set, and `handle` drops a `Timer` whose key is not in
   it. So a timer that an earlier timer of the same batch stopped or set anew does nothing (all due timers run before the
   queued events, B.3).
6. **Repeating.** When `take_due` returns an `Every(p)` entry, its next `at` is `old at + p`, stepped forward by whole
   periods until it is later than `now`. Missed runs are dropped, never made up in a burst.
7. **Wall entries.** A `Wall` entry is compared and turned into `Mono` with the `now` of each call of `wake` and
   `take_due`. A `Wall` value is a UTC instant and never moves; an area that means a local clock time computes the
   instant again and re-arms on `ClockChanged`.
8. **Sleep.** `Mono` counts sleep, so after a sleep every entry whose `at` passed meanwhile is due at the first wake-up
   and fires once; repeating entries continue by rule 6. The loop's own wait may not count sleep; `Resumed` wakes it.
9. **Tolerance.** An area chooses the tolerance by this rule unless the feature chapter gives a time:

   | Kind of entry | Tolerance |
   | --- | --- |
   | Something the user set or watches: alarm, timer, countdown, reminder, clock minute, a shown second, a ringing sound | 0 |
   | A delay the user sees: hover, leave, the time a card or pop-out stays, a question after a set time | 0 |
   | Animation frame, front window check | 0 |
   | A check or sign of life that repeats, and whose result the user sees later | a tenth of its period, at most 5 s (*proposal*) |
   | A once-only background step (a retry after a failure) | a tenth of its delay, at most 60 s (*proposal*) |

10. **Animations.** A running animation arms `Overlay(Frame)` with `Every(period)` and disarms it when it stops. No entry
    means no frame (architecture 3.5, *Drawing*). `motion.md` owns which animations run.
11. **Fine waits on Windows.** Not built (WIN-007, rule R9). `Platform::HighResTimer(bool)` stays in the message list but
    no one sends it until a measurement of the new program shows a need.

### D. Operations

An operation is work that the core started and that answers later, where only a number can tell the answers apart or the
work can be cancelled: a job, an HTTPS request, a session, a single disk task such as a backup or an import. Messages
that name their subject need no number: loading and saving a data part (the disk thread joins saves of one file, so they
cannot be counted), the write permit, the lock (`storage.md`), and `Disk::Rejoin` (answered by the parts it reads again). The area's own state table handles those.

1. The area takes the next `OpId` and puts it in the effect.
2. The worker sends zero or more progress events and exactly one final event, each with the `OpId`.
3. On a final event the entry is removed (part A, step 2).
4. To cancel, the area calls `cancel(op)`: `Cancel(OpId)` is sent and the entry removed at once, in the same call. Whatever the worker still
   sends is dropped by part A, step 1. The bytes stop because the worker shuts its socket or ends its job.
5. An area that keeps one operation at a time ("one task card at a time") stores the `OpId` in its own state and cancels
   the old one before it starts a new one.
6. `OpId` lives only in memory. Work that has to survive a restart (send later, waiting messages, the Beam waiting list)
   has its own id on disk, defined by its contract; after a start it gets a new `OpId` when it is started again.

**State table of one operation**

| State \ Event | Progress event | Final event | `Cancel` from the area | `WorkerDied` naming it | `Ending` |
| --- | --- | --- | --- | --- | --- |
| Running (entry exists) | area handles it; stays Running | area handles it; entry removed; Gone | entry removed, `Cancel` effect sent; Gone | entry removed; the area gets `WorkerDied` with the number and ends it as failed; Gone | area decides by its document (disk writes finish, everything else is cancelled); map cleared in the same call, after the areas |
| Gone (no entry) | dropped, counted as late | dropped, counted as late | nothing happens | nothing happens | nothing happens |

**State table of one scheduler key**

| State \ Event | `arm` | `disarm` | Wake-up with `at <= now` | `Resumed` | `ClockChanged` | `Ending` |
| --- | --- | --- | --- | --- | --- | --- |
| Absent | Waiting | stays Absent | nothing | nothing | nothing | nothing |
| Waiting, `Once` | replaced, stays Waiting | Absent | returned by `take_due`; Absent | as at any wake-up (rule 8) | `Wall`: turned again, fires if past; `Mono`: unchanged | Absent |
| Waiting, `Every(p)` (`Mono` only) | replaced, stays Waiting | Absent | returned by `take_due`; next `at` by rule 6; stays Waiting | as at any wake-up (rule 8) | unchanged | Absent |

### E. Workers

1. The program starts each worker with an explicit stack size (architecture 3.2) and catches a panic at the thread's edge.
   No crate starts a thread in another way (threads inside libraries aside), so the program sees every end and every panic.
   A backend gets from the program a value of the `holm-platform` trait `Threads`:
   `spawn(WorkerId, stack size, body)`, and `took(OpId)` for part *State*. `holm-net` gets the same `spawn` as a plain
   function (`crates.md` E1 rule 5), for the threads it starts itself: the second thread of a session, the accept and
   connection threads of nearby and of the phone link.
   **Groups.** A thread started from a worker thread belongs to the group of the thread that started it (`spawn` runs on
   that thread, so the program knows it). A group is one holder: a session's reader and writer, nearby's threads, the
   phone link's threads. When one of them dies, the program ends the others as for `Cancel` (step 6), does not report
   their end, and reports one `WorkerDied` with the operations of the group.
   **Two calls after a death.** When the program handles the death of a backend thread it calls the backend's
   `clear(WorkerId)`, which empties that thread's queue (not for `Job` and `Session`, whose queues are not one thread's).
   It does this in the same pass in which it reads `ops` from its map, before it dispatches any later effect. Later, to
   start the thread again, it calls `restart(WorkerId)`, which spawns a new body and empties nothing. For a queue of its
   own the program does the same itself. Every backend call that starts an operation returns the `WorkerId` that took it
   (none for work done at once on the main thread), for the program's map. If it returns `Unsupported` for an effect with
   a number, the program reports `WorkerDied { worker: Job, ops: [that number] }`: the area ends it as failed and nothing
   is restarted. Without a number nothing is reported. A file-dialog thread is a `Job`.
   A thread started for one AI job (`ai-usage.md`, *Threads*) counts as `Job` too: if it panics or cannot be started,
   `WorkerDied { worker: Job, ops: [its number] }` is sent and nothing is restarted.
   A job may use the network: the lyrics job in `holm` (`FetchLyrics`, target `Job`) builds the URL and parses with
   `holm-tools` and sends the request with the dialler of `holm-net`.
2. A caught panic, an unexpected end or a thread that cannot be started becomes `WorkerDied`. The program fills `ops` from
   its map: all open operations of that holder. A thread of the job pool or a session takes only its own with it.
   If no job thread of a pool can be started, `ops` holds the numbers of all jobs queued in that pool, and they leave the
   queue. The core passes on only numbers that are still live, so cancelled ones are never reported. Effects in the dead
   thread's own queue when the program handles the death are thrown away (their operations are in `ops`). One without a
   number that set a state (a wanted topic, a volume) a backend applies again from what was asked for; for every other
   worker the area sends it again when it hears `WorkerBack`.
3. The core ends each named operation and, for every worker but `Job` and `Session` (started on demand), restarts it:
   `RestartWorker` at once for the first death, then after 2, 4, 8, 16, 32 and 60 s, and 60 s for every death after that
   (*proposal*). The pause is the entry `System(Restart(worker))`. 10 minutes without a death reset the count.
4. Effects dispatched after the death, for a worker that is still down, wait in its queue and are carried out by the new thread; an area's own timeout covers
   the wait. On `RestartWorker` the owner of the queue (the program, or the backend in `restart`) starts the thread if the
   queue holds effects or, for a backend, something asked of that thread still stands; else the next effect put on the
   queue starts it. The program sends `WorkerBack` in both cases. A worker that is started on demand
   for the first time and fails goes the same way as one that died.
5. The disk worker is special: while it is dead nothing is written. An area keeps a value until the disk thread answered
   `Written` for it, and saves every unanswered one again after `WorkerBack(Disk)` and at `Ending`. The write permit died with the thread, so
   `Data` is asked first for `WorkerBack(Disk)` and sends `Disk::Rejoin` before any of these saves (`first-start.md` P2,
   step 13). If the disk worker is
   down when the program carries out the effects of `Ending`, it starts it at once, without a pause. The program keeps the
   `Disk` effects of `Ending` until `Flushed`; if the disk worker dies before that, it starts it once more and hands them
   over again in the same order (the core is not asked). `storage.md` owns what the user sees then.
6. **Waking a blocked worker.** A queue alone does not reach a thread that waits on something else. Each such worker gives
   the program a way to end its wait, used right after an effect is put on its queue: the wake socket or wake event where
   the backend has one; a datagram to the own port for the nearby thread. A thread that waits in `accept` (the Focumon
   listener, the accept thread of nearby, the listening thread of the phone link) registers the address it listens on, and
   the program makes a connection to it and closes it at once; the thread looks at its queue after every `accept`. A thread
   blocked on a TCP or WebSocket
   connection registers a second handle of the socket with the program as soon as it is connected, then looks at its queue
   once, so a stop sent during the connect is not missed. For `Cancel`, `Stop`, `Unfollow` and `Ending` the program shuts
   the receiving side of that socket at once (the same for `Send { what: End }` of a stream or call link,
   `streams-and-calls.md`), which ends a blocked read and leaves the thread able to finish the message
   being written and its closing note (code 1000, a goodbye). The program shuts the whole socket when the closing time
   given with the registration has passed; the owning document sets it (`streams-and-calls.md`: 2 s for a goodbye), else
   1 s (*proposal*). Whether shutting the receiving side ends a blocked read on Windows is not proven (*Tests*); if it does
   not, the read ends when the whole socket is shut at the closing time, and the closing note may be lost. A thread takes
   its registration back when it has closed its socket.

### F. Start and end

1. The first event is `Started` (architecture 3.7, step 2). Areas arm their first timers in the call that handles it.
2. `Ending` makes every area return its last effects: final disk writes, closing notes, `Cancel` for all running network
   operations. `Data` is asked first, so its effects stand first in the list: with a take-over backup not yet done,
   `Disk::Backup` and `Disk::OpenPermit` stand before every save (`first-start.md` P3). The core then disarms all timers
   then adds `Disk::Flush` after all of them (not for `LockLost`, which saves nothing) and returns `Exit` as the very last
   effect. Before `Flush` it adds `Log::Diag("core", "late-answers", n)`. At `Flush` every pending or failed save is tried once at once; one that may not be written or fails again is dropped; then the disk thread answers `Flushed` (`storage.md`, effects table). The program counts the 10 s of
   step 3 from the moment it sends `Ending`, before it calls `handle`.
3. The program carries out `Exit` when `DiskEvent::Flushed` has arrived (the program sees it itself; the core no longer
   does), or at once as far as the disk is concerned if the list held no `Disk::Flush` (`LockLost`), every registered socket
   has been taken back, the session threads have ended and every operation that a `Platform` effect of that list started has
   been reported or its thread has died (the password wipe on quit, `ClipboardCleared`; the core waits for no answer, the
   program does). It never exits
   before the earliest end of `first-start.md` P3 (6 s after the start; not at the end of a session and
   not in the self-test), so that an old updater does not take a quick *Quit* for a failed start. Independent of that, a
   timer thread ends the process 10 s after `Ending` and writes one line to `error.log` (OVL-052, architecture 3.7). With
   reason `SessionEnd` on Windows the program calls the backend's `session_done()` where it would carry out `Exit`, and
   then ends the process; the backend holds the system's end-of-session message until then, at most 4 s
   (`platform-windows.md` C.9). If the system ends the session after `Ending` was already sent for another reason, the
   program sends no second `Ending`: it keeps the list it has, drops the earliest end and calls `session_done()` in the
   same way.
4. Events that arrive after `Ending` was handled change nothing and are not counted, as late answers or otherwise; `handle` returns only the effect of
   `discard`, if any. What can no longer be released then is removed by the start-up cleaning of its owning document.

## When something goes wrong

| Step | What can fail | What the user sees | What is kept | Tried again |
| --- | --- | --- | --- | --- |
| A, step 1 | An answer comes for an operation that was cancelled or belongs to a dead worker | nothing | all state as it was | never |
| A, step 4 | The fact table makes a circle | nothing in release builds; development builds stop | state of the call so far | never; it is a mistake in our program, found by the depth limit in development builds |
| A, any | A panic on the main thread. The program catches it once, never calls the core again and has `holm-ui` show a fixed window that needs no core (architecture 9.4) | "Holm has a problem" with *Restart* | the last complete files; nothing more is saved | when the user chooses *Restart* |
| B | More events wait than one batch takes | nothing; the rest comes in the next batch, at once | everything | at once |
| B | A bounded queue is full. The push returns the item it pushed out, so the pushing worker releases it. It confirms nothing: the Ack of a stream picture already went out at the hand-over (`streams-and-calls.md`) | an older picture or loudness value is missing | every fact | not needed |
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
| Events from the fact queue per batch | 256 | *proposal*; keeps one drawing per batch from waiting behind a flood |
| Depth of facts | 8 | *proposal* |
| Bounded queue for pictures | 2 pictures per stream, the oldest dropped | *proposal*; architecture 3.4 says "drop the oldest picture" |
| Bounded queue for call pictures | 2 friend pictures and 1 own preview, the oldest dropped; read by the UI, a push wakes the main loop | `streams-and-calls.md` |
| Bounded queue for loudness | 4 values, the oldest dropped | `media.md`, `platform-windows.md` WIN-018 |
| Closing time of a socket | 1 s unless the owning document sets one | *proposal*; part E, step 6 |
| `OpId` | 64 bits, starts at 1 | cannot run out in one run |
| Tolerance for background checks | a tenth of the period, at most 5 s | *proposal* |
| Worker restart pauses | 0, 2, 4, 8, 16, 32, 60 s, then always 60 s | *proposal* |
| End of the process | 10 s after `Ending` | OVL-052, architecture 3.7 |

**Scheduler entries at rest.** These are the timers that exist while the notch is closed and nothing plays. Periods come
from the chapters and from architecture 3.5; tolerances follow rule C.9.

| Key | Period | Tolerance | Source |
| --- | --- | --- | --- |
| `Overlay(FrontWindow)` (Windows only) | 1.5 s | 0 | WIN-011, OVL-011, architecture 3.5 |
| notification database watch (Windows): the backend's own wait, not a scheduler entry | none in the core | none | `notifications.md`, `platform-windows.md`; its wake-ups count in the budget |
| `Tools(ClockMinute)` | next whole minute of `Wall` + 50 ms | 0 | architecture 3.5, `tools.md` |
| relay sign of life: the relay worker's own wait, not a scheduler entry | at most 30 s | none | SRV-001 chapter, architecture 3.6; see conflict 1 |
| nearby announcement: the nearby worker's own wait, not a scheduler entry | at most 30 s | none | BEA chapter (at least every 30 s); see conflict 1 |
| `Ai(Pass)` (if switched on) | 60 s; 300 s while no tool is found and the page is not shown; also the cut-off of a running pass | 5 s | AI-001 chapter, `ai-usage.md` |
| `Ai(Card)` (while the question is unanswered) | once, 8 s after the start | 0 | `ai-usage.md` |
| `Media(PowerRead)` (computers with a battery) | next whole minute of `Wall` | 5 s | MED-019, `media.md` |
| own computers, weather, disk, account, updates | each longer than 1 minute | 5 s | architecture 3.5, their own documents |

**Entries while something is active** (examples, owned by their documents): open notch refresh every 500 ms, equalizer
every 40 ms, a ringing call or incoming file every 3 s, a stream picture every 42 ms on Windows, a moving drag of the
volume or a mixer slider every 35 ms (`Media(Drag)`). Each is armed when its cause starts and disarmed when it ends.

## Windows and Linux

- **Waiting.** The main thread waits in the window system's event loop with one timeout, the scheduler's wake time. With
  `winit` that is "wait until" a time; how the toolkit chosen by the prototype waits decides the exact call.
- **Timer resolution on Windows.** A plain wait on Windows can end up to about 15.6 ms late. The resolution is not raised
  (part C, rule 11). Not measured.
- **Timer resolution on Linux.** `poll` takes milliseconds; that is enough for every entry in this document.
- **Sleep.** `Mono` counts sleep on both systems (*State*). Both backends send `Resumed`: Windows from the power and
  session messages, Linux from the sleep signal of the login service on D-Bus. `platform-windows.md` and
  `platform-linux.md` own the calls.
- **Clock changes.** Both backends send `ClockChanged`: Windows from the time change message to top-level windows, Linux
  from a timer file descriptor that is cancelled when the clock is set (`platform-linux.md`).
- **Front window check.** Exists only on Windows (conflict-free with architecture 3.5: Linux gets an X property event).

## Tests

All core tests are lists of events with a fake `Now` and a fixed `Seed`; no test sleeps (architecture 10.1).

| Test | Proves |
| --- | --- |
| Late answer: start an operation, cancel it, send its final event | the event changes no state and is counted once (D.4, A.1) |
| Unknown `OpId` from a fresh core | dropped (A.1) |
| `WorkerDied` with two `OpId`s | each area gets its own number, both entries are gone, `RestartWorker` comes after the pauses of E.3 |
| A timer disarmed by an earlier timer of the same batch | its `Timer` is dropped (C.5) |
| A late event that owns a temporary file | only its `discard` effect is returned (A.1) |
| Two entries with overlapping windows | they fire in one wake-up (C.5); the wake time is the smaller `at + tolerance` (C.4) |
| An entry never fires early | property test over random entries and wake times (C.3) |
| Repeating entry after a 3-hour gap | fires once, next `at` in the future (C.6) |
| First wake-up after sleep with a past alarm and a 10-minute entry | each fires once (C.8) |
| Zone changed by an hour, then `ClockChanged` | the area re-arms; the reminder fires at its local time, once |
| Arm twice with one key | one entry (C.1) |
| Order inside a batch | timers first by `at`, then queued events in queue order (B.3, B.4) |
| Fact table | every fact is heard by at least one area (A.4); a circle is caught by the depth limit in any core test |
| Two events in one batch | each call gets another `Seed` (B.4) |
| A full bounded queue | the push returns the oldest item (B) |
| `Ending` with a save held back | `Disk::Flush` stands after every save, just before `Exit` (F.2) |
| An effect for a dead worker | it waits and the new thread carries it out (E.4) |
| One thread of a session pair made to panic, reader and writer in turn | the other ends, one `WorkerDied` names the operation (E.1) |
| A backend call answers `Unsupported` for an effect with a number | the area ends the operation as failed, no `RestartWorker` (E.1) |
| `StopListening` while the listener waits in `accept` | the thread looks at its queue and closes the port (E.6) |
| Ending | `Exit` is the last effect; all timers are disarmed; events after it are dropped (F) |
| Wake-ups at rest | counted from outside by the measurement job of `ci.md` (M3: 3 runs, a window of 4 minutes each): Linux at most 10 a minute, Windows at most 50 (needs a real system on both). The app's own count (development builds) is for looking into a miss; the job does not read it |
| An answer of a shared kind (`FreeSpace`) asked by two areas | each report becomes the event of the asking area (part *Inputs and outputs*) |
| A backend thread made to panic | `WorkerDied` names its operations, `restart` starts it, a queued request after the death is carried out (E.1, E.4); both systems |
| `Ending` with `LockLost` | no `Disk::Flush`; the program exits without waiting for `Flushed` (F.2, F.3) |
| Disk worker dies after `Ending` | the kept effects are handed over again and `Flushed` arrives (E.5) |
| A read blocked on a socket, receiving side shut | the read ends and the closing note still goes out (E.6); needs a real Windows and Linux |
| Fine waits on Windows | measurement: how late a 40 ms entry fires on average (needs a real Windows); over 2 ms (*proposal*) is the need that rule C.11 asks for |

## Not in this document

- The messages of each area and their fields: the owning document of that area.
- The fact table and its facts: one file in `holm-core` (architecture 2.6); each fact is named by the documents that send
  and hear it.
- View models, intents in detail, page state and drafts: `view-models.md`.
- Which crate holds which type: `crates.md`. `holm-base` holds `Mono`, `Wall`, `OpId`, `Seed`, `WorkerId`,
  the wake-up counter and `ErrorCode`; `holm-view` holds `Intent` and `ViewUpdate`; `holm-core` holds `Event`, `Effect`, the fact table and the
  scheduler.
- What the disk worker does with a write and what the user sees when it fails: `storage.md`.
- Which addresses a network effect may reach: `dialler.md`.
- The spring step and when an animation runs: `motion.md`.
- Left open: the numbers marked *proposal*; whether the relay and nearby waits move into the core (conflict 1); the
  raised timer resolution on Windows, to be measured (part C, rule 11).
