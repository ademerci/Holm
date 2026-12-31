# Architecture of Holm in Rust

Status: chosen from three independent drafts on 2026-12-22, before the goldfish test and before the
owner's yes. Nothing here has been built or measured. "Estimate" marks a number without a source. Ids such as `OVL-017` point to
the chapters in `docs/features/`. Crate versions and dates were read from crates.io on 2026-12-22.

## 0. Where this document comes from

Three architects wrote one draft each without seeing the others. This document is the first draft
with parts of the other two. The reasons, so that a later reader can check the choice:

**What all three found independently, and what is therefore taken as settled:** one process; the main
thread owns all state; a core without I/O that turns an event into effects; view models as the border
to the UI; one thread that writes files, behind a gate that stays shut until the start has succeeded
and a verified backup exists; one object through which every request to the relay passes;
`aws-lc-rs` as the one cryptography library; a presenter of our own, because the usual crate cannot
show transparent pixels; a thin shell of our own with `vello_cpu` and `parley` as the first UI
candidate and Skia on the processor as its twin.

**Where they differed, and what was chosen:**

| Point | Drafts | Chosen | Reason |
| --- | --- | --- | --- |
| Async runtime | none (two drafts); `tokio` with one thread for network and D-Bus (one draft) | none | 3.6. The three reasons given for `tokio` have an answer without it |
| The rules as crates | four crates `tools`, `social`, `account`, `core` (one draft); one core crate with modules (two drafts) | four crates | Cargo proves a border between crates and only a text check proves one between modules; four crates also let packages of one wave work without touching one common crate root (2.6) |
| Rules between areas | function calls inside the core; a table of facts and listeners | the table | One place to read who reacts to what (2.6) |
| A list of draw commands between view models and painter | one draft | left to the design document of the UI | It is inside `holm-ui` and changes no border |
| Who owns windows and pixel buffers | the toolkit may (one draft); always Holm (one draft) | always Holm | 5.4: both toolkits that own their windows show processor pixels through a crate without transparency |
| UI candidates | Slint; Slint and iced; iced | neither | 5.6, read first-hand |
| Wake-ups at rest on Windows | at most 8; 5 to 45 until measured | 48 (old: 76) | 3.5: measured; the system message that would have allowed 8 was missing for one of 12 changes |
| Quiet time at the first start | 8 s; 6 s | 6 s | The catalogue says 6 s (UPD-027) |
| Files that must change together | not treated; a journal | the journal | 7.7 |
| Signature of updates | Ed25519; an algorithm named in the file | the named algorithm | 8.7 |
| The curve P-256 | not treated; a notion of suites | suites | 8.6 |

The first draft was taken as the base because it turns the rules against data loss into types (a
failed load cannot be saved or synced, because no such call compiles) and because its borders are
checked by Cargo. Sizes, memory and times in all drafts are estimates.

## 1. Summary

1. The main thread owns the whole state of the app and draws it; there are no locks around state.
2. Everything that can wait (disk, network, D-Bus, decoding) runs in workers that own no app state.
3. Workers send events, the core changes its state and returns effects, the program carries them out.
4. The core has no UI, clock, disk, network or random source of its own, so tests are lists of events.
5. The UI gets view models (plain data) and returns intents; sizes, colours and springs live outside it.
6. Writing old files needs a permit that exists only after a quiet start and a checked backup.
7. A file that failed to load can be neither saved nor synced, because no type for that exists.
8. No async runtime: few connections, blocking threads started when needed, and no timer that only polls.
9. Outside data becomes a typed value in one place per kind; one crate calls cryptography, one object the relay.
10. Sixteen library crates and one program; what sets this design apart is removed parts, not added ones.

## 2. Crates

### 2.1 The table

Sizes are estimates in lines of Rust without tests. They serve to spot a crate that grows out of its
job, not to plan time.

| Crate | Its one job | May depend on (own crates) | Must never depend on | Size |
| --- | --- | --- | --- | --- |
| `holm-base` | Small types everybody needs: time stamps, ids, cleaned text, decoded pictures (`Pixels`), size limits, the stable error codes `HM-…` | none | anything that does I/O | 800 |
| `holm-crypto` | The only crate that calls cryptography: identity keys, note sealing, channel keys, chat key, vault, TOTP, lock hash | `base` | network, files, UI | 2,000 |
| `holm-wire` | Every byte format exchanged with another Holm or the relay: notes, invites, share codes, channel frames, transfer, stream, call, group lists | `base`, `crypto` | sockets, files, UI | 4,000 |
| `holm-data` | The data files of old Holm: types, reading, exact writing, atomic replace, backup, write permit | `base`, `crypto` | network, UI, `wire` | 4,500 |
| `holm-media` | Decoding untrusted pictures and sound: GIF check and decode, JPEG, PNG, QR, WAV | `base` | network, UI, files | 2,000 |
| `holm-net` | Moving bytes: HTTPS, relay socket, relay gatekeeper, transit relay, LAN, proxies, address rules, and the sessions that read or write the user's files during a transfer | `base`, `wire` | `data`, `core`, UI | 4,500 |
| `holm-tools` | Rules of the local tools: calculator, notes, reminders, timers, clipboard history, weather, lyrics, messengers, downloads, AI usage, achievements | `base`, `data` | network, OS, UI | 8,000 |
| `holm-social` | State machines of friends, chat, groups, Beam, send later, streams, calls; pacing and replay protection | `base`, `wire`, `data` | network, OS, UI, `crypto` calls by itself | 9,000 |
| `holm-account` | Sign-in state, the five sealed sections, merge rules, sync plan | `base`, `crypto`, `data` | network, UI, `social` | 2,500 |
| `holm-update` | Is this release for us, is the package genuine, swap with rollback | `base`, `crypto` | network, UI, `data` | 1,200 |
| `holm-view` | What the UI may know: view models, intents, text ids and catalogues, designs, sizes, shapes, springs | `base` | everything else | 7,000 |
| `holm-platform` | Traits and plain types for the operating system, capabilities, empty and scripted backends | `base` | OS crates, UI | 2,000 |
| `holm-core` | The app's state and its rules between areas: which card shows, silence, clipboard order, scheduler, building view models | `base`, `data`, `wire` (types), `tools`, `social`, `account`, `view`, `platform` (types) | `net`, `ui`, both backends, OS crates | 9,000 |
| `holm-platform-windows` | The Windows backend | `base`, `platform` | every other own crate | 9,000 |
| `holm-platform-linux` | The Linux backend | `base`, `platform` | every other own crate | 8,000 |
| `holm-ui` | Drawing view models, turning input into intents, focus, screen reader | `base`, `view` | `core`, `data`, `net`, `social`, `crypto` | 14,000 |
| `holm` (program) | Wiring: start order, worker threads, effects to workers, self-test, logging | all | none | 3,500 |

`xtask` (developer commands: edge check, package check, picture comparison) is not part of the app and
nothing depends on it. That makes sixteen library crates and one program.

### 2.2 Why these borders and not others

- **`holm-wire` and `holm-data` are separate**, although both hold formats. One is fixed by friends'
  computers, the other by the file on this computer. They change for different reasons.
- **`holm-social` is one crate.** Chat, Beam, streams and calls all rest on the same inbox, the same
  pacing (FRD-031), the same rule "one task card at a time" and the same friend list. Splitting them
  would need a common crate that contains most of the code.
- **`holm-tools` is one crate with one module per tool.** A module may use `holm-base` and
  `holm-data`, not another tool. Rules between tools (the order of clipboard checks) are in the core.
- **`holm-view` holds the designs and the springs**, because they decide the look and must not depend
  on the toolkit. It contains no drawing.
- **Neither backend may see the core.** A backend reports facts ("the front window changed"). What the
  fact means is decided in the core, once for both systems.

### 2.3 The edges

```text
base            -> (nothing)
crypto          -> base
media           -> base
view            -> base
platform        -> base
wire            -> base, crypto
data            -> base, crypto
update          -> base, crypto
net             -> base, wire
tools           -> base, data
account         -> base, crypto, data
social          -> base, wire, data
core            -> base, data, wire, tools, social, account, view, platform
platform-windows-> base, platform
platform-linux  -> base, platform
ui              -> base, view
holm            -> everything above
```

**Why there is no cycle.** Give every crate a level: `base` 0; `crypto`, `media`, `view`, `platform` 1;
`wire`, `data`, `update`, both backends, `ui` 2; `net`, `tools`, `account`, `social` 3; `core` 4;
`holm` 5. Every edge in the list goes from a higher level to a lower one. A cycle would need at least one
edge that goes up or stays level, and there is none.

### 2.4 How CI proves it

1. Cargo itself refuses a cycle of normal dependencies between crates. That is free, but it does not
   stop a *wrong* edge, for example `core -> net`, as long as it closes no circle.
2. `xtask edges` reads `cargo metadata`, takes all own-crate edges of all three kinds (normal, build,
   development) and compares them with the table in `docs/design/crates.md`. A missing or an extra
   edge fails. Development edges matter, because Cargo allows a circle through them.
3. The same command checks a list of forbidden outside crates per own crate, through the whole tree:
   `windows`, `windows-sys`, `x11rb`, `zbus`, `winit`, `ureq`, `rustls` and every toolkit must not be
   reachable from `holm-core` or anything below it. `cargo-deny` 0.22.3 (2026-12-03) checks licences,
   known faults and duplicate versions of outside crates. One is known already: `fontique` 0.14.0 (2026-12-02), used by
   `parley`, asks for `windows` 0.62.2. We take that version too, or allow this one exception.
4. Modules inside one crate can still form circles; the compiler allows that. For `tools`, `social` and
   `core` each area is one folder with one public file, and `xtask edges` reads the `use` lines between
   these folders and refuses a circle. This is a text check of about 100 lines, not a proof about the
   language; it catches honest mistakes, which is its purpose.

### 2.5 Outside crates in one view

Dates are those of the last stable release seen on crates.io on 2026-12-22.

| For | Crate | Version, date | Note |
| --- | --- | --- | --- |
| Cryptography | `aws-lc-rs` | 1.20.0, 2026-12-12 | one library for all primitives, see 8.4 |
| TLS | `rustls`, `rustls-platform-verifier` | 0.23.49, 2026-12-11; 0.7.1, 2026-09-24 | trust comes from the system's store |
| HTTPS | `ureq` | 3.6.0, 2026-12-05 | blocking, no runtime |
| WebSocket | `tungstenite` | 0.30.0, 2026-07-11 | blocking, over our own TLS stream |
| JSON | `serde`, `serde_json` | 1.0.230, 2026-12-08; 1.0.157, 2026-12-07 | own output formatter, see 7.3 |
| Wiping keys | `zeroize` | 1.9.2, 2026-11-17 | |
| Unicode forms | `unicode-normalization` | 0.1.26, 2026-10-16 | sign-in names, safety numbers |
| Unicode text rules | `unicode-segmentation`; `unicode-general-category` | 1.14.0, 2026-12-08; 1.1.0, 2025-09-16 (both seen on 2026-12-24) | counting and cutting names by visible characters; the rule that a reaction is not a letter. `char::is_alphabetic` is no substitute: it takes the emoji U+1F170 for a letter |
| GIF, JPEG, PNG | `gif`; `zune-jpeg`; `jpeg-encoder`; `png` | 0.14.2, 2026-04-09; 0.5.17, 2026-12-16; 0.7.1, 2026-07-27; 0.18.1, 2026-02-14 | |
| QR codes | `qrcode`, `rqrr` | 0.15.0, 2026-11-19; 0.11.0, 2026-09-02 | |
| ZIP | `zip` | 9.10.0, 2026-12-18 | folders in Beam, the updater |
| Windows | `windows` | 0.101.0, 2026-11-30 | Win32, COM and WinRT |
| X11 | `x11rb` | 0.14.0, 2026-07-16 | speaks the protocol itself; libX11 not needed for our part |
| D-Bus | `zbus` | 5.19.0, 2026-08-09 | 6.8.0 (2026-12-19) exists, but `accesskit_unix` 0.24.2 asks for `^5.19`; one version is enough |
| Linux system calls | `rustix` | 1.1.7, 2026-12-22 | files, `inotify`, sockets |
| Loading system libraries | `libloading` | 0.9.1, 2026-11-13 | libpulse, SQLite |
| Paths and curves | `kurbo` | 0.13.2, 2026-12-17 | reads the SVG paths of the designs |
| Resource block in the exe | `winresource` | 0.1.34, 2026-10-12 | version, name, manifest |
| Error types | `thiserror` | 2.0.21, 2026-09-23 | |

Toolkit crates are in chapter 5. The current stable compiler is 1.100.1 (2026-11-25), which satisfies
the highest minimum in this list and in chapter 5 (1.96 for `parley`). The compiler version is pinned.

### 2.6 Shared files and parallel work

Packages of one wave must not change the same file. Some files look as if every feature had to
change them. The rule that prevents it:

- **Messages are nested.** `Event`, `Effect`, `Intent` and `ViewUpdate` at the top have one variant
  per area and nothing else: `Event::Chat(chat::Event)`. The top file is written once, with all areas,
  in the foundation step before the first wave. An area adds its messages in its own file.
- **Rules between areas are one table.** An area never calls another area. It returns facts
  (`Fact::CallStarted`), and one table in `holm-core` says which area hears which fact. The table, the
  order of the notch cards, the silence table and the order of clipboard checks are each one file
  with one owner: one package per wave may change it, and the wave plan names that package.
- **The capability list, the error codes and the text catalogue** are split by area in the same way:
  one file per area, collected by a top file from the foundation step.
- **A new outside crate** enters through the edge table of 2.4, which belongs to the same one package.

## 3. Processes and threads

### 3.1 One process

Holm is one process. The new program must not start a helper that replaces it, because the old
updater watches exactly the process it started (UPD-027). Two short exceptions exist: the
update helper that swaps the file after Holm has ended, and system programs such as `grim` or
`tesseract` on Linux, which are searched only in system folders and never by bare name.

### 3.2 Threads

| Thread | Lives | Owns | Waits on |
| --- | --- | --- | --- |
| main | always | the core with all app state, the UI, all windows | the window system's event queue, with one timeout: the next due time |
| system events | always | nothing but its registrations | Windows: a message loop of its own; Linux: `poll` over the X, `inotify` and wake sockets |
| D-Bus (Linux) | always | the bus connections | the bus sockets (inside `zbus`) |
| keyboard (Windows) | only while a feature needs the hook | a small table "swallow this key?" | the hook's message queue |
| disk | always | the data folder; the only thread that writes there | its message queue |
| relay | while an identity exists and Beam is on | the relay socket | the socket: waits until it can be read, at most 30 s, then reads without blocking |
| nearby | while Beam and nearby are on | the UDP socket | the socket, with a timeout |
| Focumon listener | while the switch is on | the listening socket on 127.0.0.1 | the socket |
| jobs | 0 to 4, started on demand, end after 10 s without work | one job at a time | the job queue |
| session threads | during a transfer, stream or call | one connection direction, or one sound device | that connection or device |

So 5 to 8 threads of our own exist at rest, against 26 (Windows) and 18 (Linux) in the old process.
System libraries add some of their own (COM, the sound client); that number must be measured.

Every thread gets an explicit stack size: 256 KiB for workers (estimate, to be confirmed with the JPEG
and TLS code), the default for the main thread. The keyboard hook has its own thread because Windows
sends every key press of the whole computer through it: a busy UI thread must never delay typing
(WIN-014, WIN-015). The table it reads is one atomic value that the core sets.

### 3.3 Who owns which state

- **The core owns all app state**: settings, friends, chats, reminders, open card, running transfer,
  what plays, unread counts. It is an ordinary value on the main thread. No other thread has a
  reference to it, so there is nothing to lock.
- **Workers own only what belongs to their wire or device**: the socket, the send counter of a channel,
  the open file, the undelivered bytes. If a worker dies, the core still knows the full truth.
- **The disk thread owns the files.** It receives complete values to write and answers "written" or an
  error. It keeps the text of each file as last read or written, so that it can leave members alone that it
  does not know and skip writes that would change nothing.

### 3.4 How they talk

```text
        events                                effects
worker ---------> [queue + wake] -> core.handle(event, now, random) -> Vec<Effect> -> worker queue
UI intent --------------------------^          |
                                               +-> changed view models -> UI draws once
```

- The queue is the channel of the standard library plus one "wake up" call into the event loop.
- `handle` never waits. In development builds it reports any call that takes longer than 4 ms.
  Anything that can take longer is a job: password hashing (600,000 rounds), decoding, file listing,
  encrypting the chat history, comparing a safety number against many friends.
- Every long operation has a number. The core ignores an answer whose number it no longer knows. That
  is how cancelling works for the state; the bytes stop because the worker's socket is shut down.
- Queues for frames and sound are bounded and drop the oldest picture; queues for facts (messages, file
  answers) are never dropped. A stream picture must not push out a chat message.
- After a batch of events the core is asked once for the view models that changed. Ten media events in
  one moment cause one drawing, not ten.

### 3.5 What runs when Holm is idle

"Idle" is the measured state of the baseline: notch closed, nothing plays, nothing arrives. Every
timer in the app is an entry in one scheduler in the core. The main thread sleeps until the earliest
entry. Entries carry a tolerance, and entries whose windows overlap run in the same wake-up.

| Cause | Old Windows / min | Old Linux / min | New Windows / min | New Linux / min |
| --- | --- | --- | --- | --- |
| Which window is in front, is it fullscreen, does a window cover the notch (Windows) | 40 | 40 | 40 (the old check stays, see below) | 0 (X property event) |
| Notification database | 30 | 0 | 1 (folder event, plus a safety look every 60 s) | 0 (bus message) |
| Camera in use | 0 | 60 | 0 (registry event) | 0 (`inotify`) |
| Clock minute | 1 | 1 | 1 | 1 |
| Relay "still there?" | 2 | 2 | 2 | 2 |
| Nearby announcement | 2 | 2 | 2 | 2 |
| AI usage pass, if switched on | 1 | 1 | 1 (0.2 without a tool) | 1 (0.2 without a tool) |
| Own computers, weather, disk, account, updates | under 1 | under 1 | under 1 | under 1 |
| **Sum** | **about 76** | **about 106** | **at most 48** | **at most 7** |

The old sums are 2 higher than "about 74" and "104", because this table adds the relay row, which counts
only with an identity. Merging entries with a tolerance of a few seconds can
save two or three more. The limit to test is **10 wake-ups a minute** from our own code on Linux and **50** on Windows,
where the old check every 1.5 s stays; it fits into the processor limit, because the old app does
the same and more within its measured 31 to 78 ms a minute.

Four points need care:

- *Front window on Windows.* A window can become fullscreen without a change of the front window (F11
  in a browser). The event for a changed window position is **not** the way to see it: registered for the front window's process only, it
  came 12,572 times in 13 minutes of normal use (2026-12-24), because it also reports text cursors and parts of windows; 35 of them were about
  the front window. That is 24 times as often as the old check.
  The documented message `ABN_FULLSCREENAPP`, which Windows sends to a registered app bar when a program goes to fullscreen or back, is **not enough
  either**. Compared with the rule of WIN-011 for 23 minutes of normal use (2026-12-24, Windows 11): of 12 changes, 11 had a message of the same kind
  within 1.9 s; for one change to fullscreen the nearest was 163 s away. The rule set before the measurement was: missing once, and the old check stays. So **the check every 1.5 s
  stays**, together with the event for a change of the front window. Not known: which case was missed, and whether the front window event would have
  caught it (the probe did not count that event). The prototype may count all three together; the check goes only if nothing is missed then.
- *Staying on top on Windows (WIN-005).* The same tick also brings the notch back when another topmost
  window covers it, within 1.5 s. As the tick stays, it goes on doing this, and Holm needs nothing else. Two events could replace this part if the tick
  ever goes. Tried on 2026-12-24 on Windows 11 (26300) with small windows of our own
  and of a second program: when the order of top-level windows changes, `EVENT_OBJECT_REORDER` comes for the desktop window; when a window
  appears, `EVENT_OBJECT_SHOW` comes for it; an unchanged order gives nothing. In normal use these two and the event for the front window came
  44 times a minute together (7 to 212), about as often as the old tick; at rest they do not come at all. Not tried: windows of programs that run as administrator.
- *Notification database.* The old app compares 48 undocumented bytes every 2 s. The folder event replaces this. Measured on 2026-12-24 on Windows 11
  for 15 minutes: the bytes changed 28 times (ten of them by our own silent test notifications) and the folder reported 21 writes to the `-wal` file. Every
  change had a report between 1.0 s before and 1.8 s after it; changes close together share one, and four had theirs before the change was seen. So Holm compares the bytes 0.7 s and again 2.5 s after an event. The safety look once a minute limits the
  damage if an event is missing; Holm counts in `diag.log` how often it was needed.
- *Drawing.* No frame is drawn unless a spring moves, a visible animation runs or a view model changed.
  The circling arc of the AI ring (OVL-030) runs only while a session works, at 30 pictures a second,
  and redraws only its own 20 x 20 px.

### 3.6 No async runtime

The decision is blocking threads, for these reasons:

- **The count is small.** At rest there is one connection to the outside (the relay) and one UDP
  socket. A transfer uses one connection, a call one, a stream at most 16.
- **Stopping is simple.** Shutting down a socket ends a blocked read at once. The channel format forbids
  cancelling a write halfway (the channel format, see chapter 15); a blocking write cannot be cancelled halfway by
  accident, a future can.
- **The parts agree.** `ureq` and `tungstenite` are blocking. The transit relay is plain TCP (our own
  encryption is inside), so one thread may read and another write without sharing a TLS state.
- **The relay socket needs one thread only.** Notes are sent by HTTPS POST; on the WebSocket Holm sends
  nothing but pings. The loop: wait until the socket can be read or 30 s have passed (the system's
  `poll`), read without blocking until nothing is left (TLS can hold more than one
  message), send a ping when one is due. `tungstenite` treats a read that would
  block as the one I/O error that is not fatal (read in its source on 2026-12-22). A blocking read
  with a time limit (`set_read_timeout`) is used only where a timeout ends the connection anyway: on Windows, "if a
  blocking receive call times out, the connection is in an indeterminate state and should be closed"
  (Microsoft, *SOL_SOCKET Socket Options*, read on 2026-12-24; the same for sending). The UDP socket of `nearby` waits with `poll` too.

The price is up to 32 threads while 16 viewers watch, at 256 KiB reserved and much less used each. This
is a rare, active state. One reader thread and one writer thread per viewer also keep one slow viewer from
holding up the others.

`zbus` runs its own small executor on one thread; that is inside the Linux backend and invisible to the
rest. `tokio` 1.55.0 (2026-12-20) is not used by us; `accesskit_unix` lists it only as an
optional dependency, to be left off. If a chosen toolkit brings an async executor,
it stays inside `holm-ui`.

One of the three drafts chose `tokio` with one thread for the network. Its reasons and the answers:
waits that must be cancellable (here: shutting the socket down ends the wait, and the core forgets the
operation's number); reading and pinging on one TLS connection at once (here: the `poll` loop above,
on one thread); `zbus` and the screen reader adapter need an executor on Linux (`zbus` brings its own).
If the prototype shows that one of the answers does not hold, the runtime can be added inside
`holm-net` alone: no other crate sees a socket.

### 3.7 Start and end

Start order, with the target of 0.45 s (Windows) and 0.50 s (Linux) until the notch is visible:

1. Take the instance lock (`holm-app.lock`). If another Holm holds it: wake it through the named event or
   socket, stay alive for 6 s without a window, then end. (Ending at once would make the old updater
   put the old program back, UPD-027.) Old and new Holm see each other's lock only in this form: on Windows the
   file is opened with share mode 0 (`share_mode(0)`; the second one gets error 32), on Linux with `flock`, exclusive and
   without waiting (`File::try_lock`). A POSIX lock (`fcntl`) is not seen. Measured on 2026-12-24 with .NET 10: Rust against .NET on
   Windows, `flock` and `fcntl` of another program against .NET on Linux, both directions each.
2. The disk thread reads `settings.json` first; the main thread waits for it, because nothing can be drawn without the design.
3. Create the notch window and draw the closed notch.
4. In parallel, as jobs: read chats, `holm3.json`, account, codes, achievements; start the system backends; scan system
   fonts only when a character is missing in the built-in fonts. Nothing is sent before `holm3.json` is read, because it holds the pace.
5. After the first drawing: relay, nearby, account sync (5 s later), update check.

End: the core returns the last effects, the disk thread finishes its queue, sockets are closed. A timer
thread ends the process after 10 s and writes one line into `error.log` (OVL-052).

## 4. Data flow

Names in `code` are messages. "Main" is the main thread with core and UI.

### 4.1 A song changes and the notch shows it

1. The media player tells the system. Windows calls the callback of the media session API; on Linux a
   `PropertiesChanged` signal arrives over D-Bus.
2. The **backend** merges what comes within 120 ms, but waits at most 1 s in total, so a player that
   never pauses its events cannot delay the display for ever. It sends `Media::Changed` with a plain
   snapshot: session, title, artist, length, position with its time, buttons, reference to the cover.
3. The **core** cleans the texts (length, control and direction characters) and compares with the last
   snapshot. If nothing visible changed, the event ends here and nothing is drawn.
4. If the cover is new, the core returns the effect `DecodeCover` with a new number. A **job** decodes
   it in `holm-media`, scales it to the size shown and computes the 24 x 24 colour wash and the
   darkening. It answers `CoverReady(number, pictures)`. If a newer song came meanwhile, the core drops it.
   On Linux a cover on a web address is loaded through `holm-net` with the public-address rule.
5. If lyrics are on, `FetchLyrics` goes to a job in the same way. Counters for the achievements change in
   the core; the data model marks `achievements` as changed.
6. The core recomputes the card of the closed notch. The order of the 14 states (OVL-007) is one function:
   state in, card out. The view model `ClosedNotch::Media` changes, and with it the target size.
7. The **UI** gets the changed view model, sets the new targets of the springs (`holm-view`) and asks for
   a frame. It draws until every spring is at rest, then stops.
8. The equalizer draws only while music plays and the notch is visible, one bar step every 40 ms, and
   redraws only the bars.

### 4.2 A chat message arrives, is shown, stored and answered

1. The **relay thread** reads one text frame. `holm-net` checks the size and the outer JSON and sends
   `Inbox::Note{relay_id, time, text}`. It decides nothing about the content.
2. The **core** gives it to `holm-social`. The checks run in the fixed order of FRD-012: seen this relay
   id already; does it have the form of a note; does it open (`holm-wire`, `holm-crypto`); is the sender
   blocked; is the time within -605,100 s and +300 s; is the sender's server blocked; is it set aside;
   is the replay id known; own computer, friend or stranger; rate limit; remember the replay id; act.
   Every step that says no ends the way silently, with a counter in the log and no name.
3. The message becomes a `ChatMessage` in the conversation, sorted by its time. The unread count rises
   unless that chat is in front. If the message is an edit or a reaction, it changes the existing one.
4. The **silence table** decides about the card (one table for all areas, NTF-028). The core sets the
   view model of the notch card and of the open chat page, if it is open.
5. `holm-data` marks `chats` as changed. After 0.75 s without a further change, the core hands a copy to a
   job, which writes the JSON, encrypts it and passes the bytes to the **disk thread**.
6. When the disk thread answers "written", the core moves the inbox position forward, adds the replay ids of these notes to
   `settings` and marks it as changed. Two rules make this safe:
   - Position and replay ids reach `settings.json` **only after** `chats.json` holds the message (for an "added you" offer: `holm3.json`). If `settings` is saved for another
     reason in between, it still gets the old ones. Otherwise a crash would leave an id without its message, and the note would be refused when it comes again.
   - The position never passes a note that still waits in memory: one above a friend's limit (FRD-025), or a message for a group whose
     list has not come yet (CHT-015). After a restart the relay delivers it again.
   So a crash between 3 and 6 fetches the note again, and the message id (not the replay id, which is not on the disk yet) prevents a second
   copy. No message is lost, none shows twice. Reactions, edits and leavings name a state and do not switch it (old code
   `Holm.Core/Sharing/Chat.cs:447-462`, `:474`, `:535-543`), so taking them again in the same order ends in the same state. A card shown before the stop may show again; the
   conversation is right either way.
7. The user presses Enter. The UI returns `Chat::Send{conversation, text}`. The core adds the message with
   the state `Sending`, builds the note (`holm-wire`) and puts it into the pacing queue of this friend
   (CHT-037: ten at once, then at most one per 4 s). If it must wait, the view model says so.
8. The scheduler releases it. The effect `Relay::Post` goes to the **relay gatekeeper** in `holm-net`,
   which checks form and rate once more and posts it. The answer sets `Sent` or `Failed`. A copy for the
   user's own computers takes the same way.
9. Messages that wait must survive a restart. Old Holm has no field for "waiting", so the file says
   `Failed` for them, which old Holm understands, and the new app's own file `holm3.json` lists their
   ids. If the user goes back to old Holm, the message is there with "not sent".

### 4.3 A file is sent to a friend

1. The user drops a file on a friend. The UI returns `Beam::Drop{targets, paths}`. The core checks "one
   transfer at a time" and shows "Asking X...".
2. A **job** lists the files: names, sizes, no links followed, folders packed into a ZIP in the private
   temporary folder. It answers `Beam::Prepared`.
3. The core lets `holm-social` make a new secret from the random bytes it was handed, and builds the
   sealed `files` note. The note goes through the relay gatekeeper as in 4.2.
4. A **session thread** connects to the transit relay: resolve once, use only public addresses, keep-alive 60 s, send
   `please relay <token> for side <side>`, wait for `ok`. The side is made once per meeting and stays the same for every
   try, and a changed network starts a new try (why: 8.1). It runs the channel of `holm-wire` over the socket.
   The sender speaks first: offer at once.
5. The session thread reports `Transfer::Phase` and, at most ten times a second, `Transfer::Progress`.
   The core turns them into the card with the known texts. After 40 s without the friend the core moves the
   send into the queue "send later" (BEA-019) or shows "X isn't available".
6. The receiver's side: the core gets the offer as a typed value, already checked (1 to 1000 files, sum at
   most 100 GiB, clean names) and shows the question under the name this user knows the friend by. *Accept*
   returns an intent; only then the session thread opens a file.
7. The receiver writes to `name.<12 hex>.tmp` in the target folder, never through a link, and gives the
   file its final free name after the last byte. The check for dangerous files is applied to
   every file of the batch before a button *Open* is offered.
8. `Received` (05) ends the send. The card shows the result for 5 or 8 s; counters go to the achievements.
9. *Cancel* shuts the socket down from outside. The blocked read ends at once, the temporary file is
   deleted, and the core has already forgotten the transfer's number.

Reading and writing use two threads on one TCP socket. That solves the "one read must stay open while the
user decides" rule (the transfer format, see chapter 15) without cancelling anything: the reader thread simply keeps
reading and hands every whole frame on.

### 4.4 The first start after an update from 2.10.1

The write permit has three states: `Quiet`, `BackingUp`, `Open`. Only `Open` contains the value that the
disk thread needs in order to write an old file. No other code can create that value.

1. The old updater swaps the program and starts it. The new process takes the lock (3.7) and enters
   `Quiet`. It creates no old file, changes none, and writes only `diag.log`.
2. The disk thread reads every data file. Each part (settings, identity, chats, account, codes,
   achievements, designs) becomes `Loaded` or `Failed(reason)`. A `Failed` settings part means: no defaults
   are saved, no sync, no new identity.
3. The notch appears with the user's design, position and content. The relay connects and shows messages,
   but the inbox position stays in memory only. Nothing is sent to friends or to the account.
4. The process stays alive for at least 6 s (UPD-027), whatever happens: *Quit* in this time hides the notch and
   ends later; a panic in a worker is caught; if another Holm holds the lock, the process waits
   without a window. The old updater looks after 5 s and is content.
5. After 6 s the state changes to `BackingUp`. The disk thread copies all data files into
   `backup-before-3.0.0.partial-<12 hex>`, forces them to the disk, reads them back, compares the SHA-256 of each,
   writes a list with sizes and sums, and only then renames the folder to `backup-before-3.0.0`. A finished backup is
   never touched. If the sums of one agree with the files as they are now, it is the backup of this start; if not, the new copy takes the
   next free name (`backup-before-3.0.0-2`, `-3`). A `.partial` folder is never taken for a backup.
6. If a file changed or could not be copied, the state stays `BackingUp`. Holm works from memory, tells the
   user once, and tries again every 10 minutes and when it quits.
7. Then the state is `Open`. The first save adds the one member of ours to `settings.json`: `Holm3`, with the version that
   wrote it. Then the tidying that old files need runs in this order: encrypt a plain chat file, move the old send queue, clean
   helper files. Each of these can be repeated, so a later start finishes what was cut off. Then account sync and sending start.
8. **The way back, automatic:** if the process dies within 5 s, the old updater restores 2.10.1. All old files
   are byte-identical, because no permit existed.
9. **The way back, by hand:** old Holm finds files in its own format (chapter 7). What only the new app
   knows is in `holm3.json`, which old Holm ignores. If the old files should ever get a new format, the
   backup is the way back, and the app says so before.
10. **And forward again:** old Holm reads over members it does not know and drops them at its first save. So a `settings.json`
    without `Holm3` was last written by an old Holm, whether for the first time or after the way back. Every such start goes through steps 1 to 7,
    with a new backup if the files have changed. What then counts in `holm3.json` is in the last column of the table in 7.1: nothing that the old
    Holm may have changed meanwhile is acted on, and no message is sent weeks later by itself. If an old Holm ran without saving its settings, `Holm3` is still
    there and nothing has to be taken over: every start reads the other files anew anyway.

A user without old data has nothing to protect; `Quiet` still lasts 6 s, but no backup is made. On later starts
`Holm3` names this version and the permit is `Open` at once. If it names another one, this is the first start of a new version: it
keeps the 6 s, because our own updater rolls back in the same way, and makes no backup.

### 4.5 A setting changed on another computer arrives through the account

1. The scheduler starts a sync: 5 s after the start, every hour, 8 s after a local change.
2. A **job** in the program crate reads all five documents through `holm-net` and opens them with `holm-account`
   (the program is the only crate that knows both). Only when all five have arrived and opened is anything used.
3. The job sends `Account::Fetched` with typed sections and the document versions.
4. The core runs the merge on the main thread: a pure function of (local values with stamps, account values
   with stamps) that returns the new local values, the sections to write and the list of changed names.
   Its input types accept only `Loaded` parts, so an unreadable friends list can never look like "all
   friends were removed".
5. Every changed setting goes through the **same function as a click** in the Holm window, with the
   origin `Synced`. For that origin the function has no way to start a program, open a system page or
   ask for a permission: these effects need a proof value that only a user intent carries.
6. View models change. An open settings page shows the new value; a field the user is editing keeps the
   draft (ACC-024), because drafts live in the UI's page state and not in the settings.
7. `settings.json` and the memory of the sync in `account.json` are saved as a pair (`sync.journal`, 7.7). Sections to write go back to the job, which writes them
   only if the document is unchanged since the read, and starts over otherwise, up to 4 times.
8. Because old Holm compares the written text, a value that did not change is sent with the very text the
   account had. Only a really changed value gets new text from our writer.

## 5. UI boundary

### 5.1 What the UI layer gets and gives

```text
core  --ViewUpdate-->  ui      ui  --Intent-->  core
```

- **View models.** Plain values without functions: `NotchView { card, side_items, chips, menu }`,
  `HubView { sidebar, page }`, `StreamView`, `CallView`, `OverlayPickerView`. Texts are finished strings in
  the user's language. Pictures are handles to decoded pixels. Numbers are already formatted.
- **Intents.** One enum, for example `Notch::Open`, `Chat::Send`, `Setting::Set(name, value)`. An intent never
  carries a decision ("send if online"), only what the user did.
- **From `holm-view` directly:** the design (colours, fonts, corner form), all sizes per state (OVL-008), the
  outline of the notch, the spring equations and their table (OVL-017), the timings of the view changes.
- **Page state stays in the UI:** focus, scroll position, text drafts, hover, open menus.

Why not a scene or draw commands as the boundary? A scene made by the core would force every toolkit
candidate to be a mere painter. That excludes toolkits with their own layout, text fields and screen
reader support. View models are the highest boundary at which all candidates can still be compared fairly.
The drawn pixels are compared instead (5.3).

### 5.2 What the UI may not do

It may not read files, open connections, ask the clock for anything except animation, call the operating
system beyond its own window, or decide which card is shown. The dependency table enforces this: `ui` knows
only `base` and `view`. System work for a window (dock type, input shape, "never activate", exclusion from
screen capture) goes through the trait `OverlayWindow` of the platform crate, which receives the raw window
handle from the program crate. The presenter goes the other way: `holm-ui` declares a small trait "show these pixels, these areas
changed", and the program crate connects it to the backend. So neither crate knows the other.

### 5.3 The exact look of 2.10.1

1. **Numbers first.** Sizes, colours, radii, shadows, texts and spring tables are taken from the overlay and
   design chapters into `holm-view` and tested there as numbers.
2. **The self-test** (`HOLM_SELFTEST=<folder>`, OVL-046) is kept: about 23 pictures at scale 2, taken from the
   painter's buffer and not from the screen (the CI computers have no compositor), a frozen
   clock (09:41 on 16 November 2026), made-up data. It uses view models written by hand, so it needs no
   account, no network and shows nothing private (OVL-054).
3. **Reference pictures** come from 2.10.1 itself, made once in CI on both systems and stored with the tests.
4. **Three comparisons:** new Windows against new Linux with the old rule (a pixel differs if a channel is off
   by 24 or more; more than 1 % fails); new against old per system with the same rule; and new against the
   last accepted new picture with a stricter limit, so that small drifts are seen.
5. **Motion** is compared as numbers: for each spring, position after 0, 16, 33, ... ms against values recorded
   from the old equations. Pictures of a moving notch are not stable enough for a test.
6. Text will not be identical to the last pixel between two font engines. If text alone breaks the 1 % limit,
   text areas are compared by position, width and mean brightness instead, and the owner sees both pictures
   side by side once. This is the one place where "identical" may need the owner's eye.

### 5.4 The candidates

Two candidates go into the prototype, and they are one shell of our own with two painters. That is
fewer than the four the plan allowed, on purpose: the list is not filled up with candidates that fail on
paper. The fact that decides it, read on crates.io on 2026-12-22: the two toolkits that bring their own
windows and a processor painter, Slint (`renderer-skia-software`) and iced (`iced_tiny_skia`), both show
their pixels through `softbuffer`, and `softbuffer` 0.4.8 has no transparency. The notch needs a
transparent window with pixels drawn on the processor. So **Holm creates its windows and owns the pixel
buffers, and the painter only fills a buffer it is handed.** 5.6 lists what was removed and why. If
`softbuffer` releases its transparency, that list is worth reading again, not this rule.

**Common to 1 and 2: a thin shell of our own**

- *Windows and input:* `winit` 0.30.13 (2026-03-02; a 0.31 beta exists and is not used). It can be forced to X11
  (`with_x11`), can create a window of a given X11 type and visual, and gives the raw handle on both systems.
  Its `set_content_protected` does nothing on X11, so hiding from capture there stays our own work.
- *Click-through:* `set_cursor_hittest` of `winit` is all or nothing for the window. Holm needs a region.
  The backend sets it itself: a window region on Windows (as old Holm does), an input shape on X11.
- *Bringing pixels to a transparent window:* the usual crate `softbuffer` 0.4.8 (2025-12-13) has no transparency;
  support was merged on 2026-03-05 (request 321) but is not released. Until then the backend has a presenter of
  its own, about 200 lines per system (estimate): `UpdateLayeredWindow` on Windows, shared-memory images into a
  32-bit window on X11. The Windows half was tried on 2026-12-24 with plain system calls on Windows 11 (26300), without `winit`:
  pictures with alpha, a window region, clicks that go through and the exclusion from capture (`WDA_EXCLUDEFROMCAPTURE`) work
  together, also when the picture changes while excluded. **See-through pixels let clicks through by themselves** (Windows names the window below
  at such a point, asked with `WindowFromPoint`; no real click was sent), so the region is
  not needed there. Place, size and picture change in one call. One picture takes 0.3 ms at 840 x 90 pixels, 0.6 to 0.9 ms at
  840 x 900, 0.2 ms with a changed area of 40 x 40; opening in 120 steps took 1.7 ms a step (median), 4.2 ms at most.
  The X11 half was tried the same day on XWayland (Ubuntu 26.04 in WSL): a 32-bit window keeps half see-through pixels; without an input shape it
  is hit everywhere, also where nothing is drawn; with one, a point beside it hits the window below; an empty shape is never hit (asked of the
  X server, no real click was sent). So the input shape is **needed** on X11. A picture of 560 x 300 pixels takes 0.4 ms, with shared memory 0.1 ms (median, until the X server is done with it).
  Still the **first question of the prototype**: the same with a `winit` window, on Windows 10, and on the usual Linux desktops (WSL has a window
  manager of its own, which put a frame around a window of the type *dock*). The Holm window is opaque except
  for its corners and uses the same presenter.
- *Text:* `parley` 0.14.0 (2026-12-02) does shaping (with HarfRust), line breaking, right-to-left order and
  font fallback; its `PlainEditor` has selection, word movement and the calls for text that is being composed
  (`set_compose`, `ime_cursor_area`). Built-in fonts first; system fonts for emoji, Cyrillic, Chinese,
  Japanese, Korean. On Linux system fonts come through fontconfig, which `fontique` can load at run time.
- *Layout:* `taffy` 0.17.0 (2026-12-16) for the Holm window. The notch uses the fixed positions of the old app.
- *Screen reader:* `accesskit` 0.25.2 (2026-10-25) with `accesskit_winit` 0.34.3 (2026-12-06).
- *Widgets:* our own small set: text, button, switch, slider, list with scrolling, text field, menu, tooltip,
  question card, picture. All of them look special in Holm anyway and would be restyled in any toolkit.
- *GIF:* `holm-media` checks and decodes; the UI shows the picture whose time has come, only while it is visible.
- *Risk they share:* the widget set, input methods and accessibility are our work, estimated at 5,000 to 7,000
  of the 14,000 lines of `holm-ui`.

**Candidate 1: thin shell with `vello_cpu`**

| Question | Answer |
| --- | --- |
| Software path | `vello_cpu` 0.5.0 (2026-12-07) draws only on the processor. Paths, gradients, clips, layers, glyphs, blurred rounded rectangles for shadows |
| Memory | Pixel buffers plus its strips. Estimate: 2 to 4 MiB besides the buffers |
| File size | Estimate: 2 to 3 MiB with text and layout |
| Emoji | Bitmap glyphs through its `png` feature; colour outline glyphs were not checked and must be tested with both systems' emoji fonts |
| Blur | Filters are called experimental and fail with several threads. We use one thread, and blur the picture behind questions (radius 5) with a simple box blur of our own |
| Native window | `winit` raw handle on both systems |
| Ruled out if | text or edges break the picture comparison; the open window with snow needs more than the old 11.3 s a minute; a needed drawing function is marked experimental at the time of the decision |

Its README calls it solid and at the same time "under active development", and names x86 speed as a place for
improvement. The drawing calls sit behind a small module so that `tiny-skia` 0.12.0 (2026-02-02) can replace
the path painter: it aims at the same pixels as Skia, but has no text, and its README names no blur, so it is
a fallback and not a candidate of its own.

**Candidate 2: thin shell with Skia on the processor**

| Question | Answer |
| --- | --- |
| Software path | `skia-safe` 0.159.0 (2026-12-13), raster surface. The old app draws with the same library, so edges and gradients should match best |
| Memory | Estimate: 3 to 6 MiB besides the buffers, mostly glyph and resource caches, which can be limited |
| File size | 3 to 8 MiB for Skia itself, according to the README of `tiny-skia` |
| Text, emoji | Glyphs drawn by Skia, layout by `parley`. Skia's own text layout module is not used: its prebuilt packages are 13 MiB larger |
| Blur, shadow | Mature, the same filters as in the old app |
| Native window | as candidate 1 |
| Ruled out if | it cannot be built reproducibly in our CI; the exe with a static C runtime does not start on a clean Windows; private memory is over the limit |

A finding of today: the old updater needs a program that does not depend on `vcruntime140.dll`, so everything
must be linked with the static C runtime. The build script supports that, but the release 0.159.0 of the
prebuilt packages has no static variant for Windows. Skia would have to be **built from source** in CI (LLVM,
Python and Ninja are needed) and kept in a cache of our own. That costs build time and a supply chain to look after.

### 5.5 How the prototype decides

Each candidate builds the same seven things, on both systems: the closed notch over other windows; opening and
closing with the springs; click-through beside the notch; a window with a text field, German and Japanese
input, Arabic text; the emoji "family" and a flag; a GIF; a list of 200 chat bubbles that scrolls. Then
`tools/measure.py` measures it as in the baseline.

Order of judgement: (1) hard rules of the brief; (2) private memory on Windows; (3) picture comparison;
(4) drawing time with snow; (5) screen reader reads the test window; (6) lines of code we must own. If all
fail (2), the owner is told; the limit is not raised quietly.

**Expectation:** candidate 1 wins if its text passes the comparison, because its painter is Rust without
a C++ build and small. Candidate 2 is the safe choice for the look.

### 5.6 Removed on paper

| Toolkit | Version, date | Reason |
| --- | --- | --- |
| `iced` | 0.14.0, 2025-12-07 | Its software painter `iced_tiny_skia` 0.14.1 shows pixels through `softbuffer` (5.4). The dependency lists of `iced`, `iced_winit` and `iced_tiny_skia` name no screen reader library, and a fully readable Holm window is asked for from the start |
| Slint | 1.19.1, 2026-11-24 | Its own software painter is limited to western scripts and has no rotation or scaling (its documentation). Its Skia painter in software mode shows pixels through `softbuffer` (optional dependency of `i-slint-renderer-skia` 1.19.1), so the transparent notch is not possible on that path today. Licence: GPL-3.0, commercial, or royalty-free with a visible attribution. Worth a new look for the Holm window alone if our own widget set fails (risk 3) |
| `egui`, `eframe` | 0.38.1, 2026-12-15 | Has AccessKit. A processor painter exists only as a small third-party crate, `egui_software_backend` 0.0.3 (2026-03-29), made for egui 0.34. The exact look of 2.10.1 works against its style |
| `masonry`, `xilem` | 0.5.0, 2026-12-03 | Same family as candidate 1 with AccessKit, but young and little used (about 8,000 downloads in 90 days). Worth reading, not worth depending on yet |
| `gpui` | 0.3.0, 2026-12-09 | To our knowledge draws only with the graphics card (not checked today) |
| `floem` | 0.2.0, 2024-11-14 | No release for two years |
| WebView based | not checked | Needs a runtime and folder beside the exe, and far more memory |
| GTK, Qt | not checked | Cannot be shipped as one file on Windows under the updater's rules in a reasonable way |

### 5.7 Pixel buffers

The arithmetic, at 4 bytes a pixel:

| Surface | Scale 1 | Scale 2 |
| --- | --- | --- |
| Closed notch, 170 x 30 plus shadow, about 230 x 60 | 0.05 MiB | 0.2 MiB |
| Open notch, 820 x 420 at most (estimate of the height) | 1.3 MiB | 5.3 MiB |
| Holm window, 980 x 740 | 2.8 MiB | 11.1 MiB |

Scale 1.5 needs 2.25 times the first column. The worst case is a maximized Holm window on a 4K screen: 32 MiB for
one buffer, so there is never a second full copy, and this case is outside the idle limits.

A buffer for the largest notch state, kept for ever, would cost up to 5 MiB at scale 2. The rule is: the buffer
has the size of the **larger of the two states** of a running movement and shrinks when the springs are at
rest. On Windows the window takes the size of each picture (5.4), so it is never larger than what is drawn; on X11 it
keeps its fixed size, as in the old app, and only our memory follows the content. When
the Holm window closes, its buffer, glyph cache and pictures are dropped (HUB-008).

Only changed areas are drawn and sent to the window. Winter snow over the open window is the worst case: the
snow is a layer of small sprites, and only the old and new boxes of the flakes are redrawn from a cached
picture of the page. That, and not a faster painter, is what should bring the 11.3 and 29 s a minute down.

## 6. Platform boundary

### 6.1 Shape of the traits

A backend is a value with small traits, one per topic. Calls that return at once are functions; everything
that takes time or comes by itself is an event. No trait returns a future, a callback or a system type.

```text
trait Platform {
    fn capabilities(&self) -> Capabilities;            // facts at the start, later changes as events
    fn media(&self) -> &dyn MediaControl;              // play, pause, next, seek
    fn audio(&self) -> &dyn AudioControl;              // volume, devices, per-app levels
    ...
}
fn start(events: EventSender, wanted: WantedEvents) -> Box<dyn Platform>;
```

| Trait | Windows | Linux |
| --- | --- | --- |
| `OverlayWindow` | region, tool window, never activate, topmost, display affinity, presenter | dock type, input shape, always above, presenter |
| `Screens` | monitors, scale, front window, fullscreen | RandR, `_NET_ACTIVE_WINDOW`, window state |
| `MediaControl` | system media sessions | MPRIS over D-Bus |
| `AudioControl`, `AudioStreams` | Core Audio with callbacks, loopback, microphone | `libpulse`, loaded at run time |
| `Power`, `Bluetooth` | battery status, device properties, radio | UPower or `/sys`, BlueZ |
| `Connectivity` | network list manager, adapters | NetworkManager |
| `Privacy` | consent registry, sound sessions | recording streams, `inotify` on `/dev/video*` |
| `Notifications` | database, or the listener after consent | bus monitor, launcher counts |
| `Keyboard` | shortcut, hook for media keys and Caps Lock | key grabs, XKB |
| `Clipboard`, `DragDrop` | formats with privacy marks, OLE | selections, XDND |
| `Capture` | screen, camera, text recognition | X11 or helper programs, V4L2, `tesseract` |
| `Drives`, `Shell` | volumes, eject, open file or page | `udisksctl`, `xdg-open` |
| `Secrets` | `CryptProtectData` with purpose bytes | reports "no system seal"; `holm-data` then reads `secret.key` and `holm-crypto` seals with it |
| `Autostart`, `Instance`, `Proxy`, `Locale`, `Location` | registry, named event, WinHTTP settings | desktop file, socket, environment and desktop settings, GeoClue |

`WantedEvents` is a set of topics. The core switches a topic off when no enabled feature needs it, and the
backend then removes the hook, the listener or the watch. A feature that is off costs nothing.

### 6.2 Capabilities

Each capability is one of three values, never a plain yes or no:

- `Available`
- `Missing(reason)`: for example "libpulse was not found". The feature is hidden, and the settings page can
  say why.
- `Limited(what)`: for example "3 of 7 media keys", "screen capture asks each time".

A capability can change while Holm runs (Bluetooth adapter plugged in). It then comes as an event. The core
turns capabilities into "shown", "hidden" or "shown with a hint" in one function; the UI never asks for the
operating system. The capability list of both systems is itself a test file: a change must be deliberate.

### 6.3 Notes on single points

- **libpulse.** `libpulse-binding` 2.30.1 (2025-04-19) belongs to a `-sys` crate that links to the library. If the
  library were missing, Holm would not start at all, which breaks the rule "missing means hidden". So the
  backend loads `libpulse.so.0` itself with `libloading` and declares the about 40 functions it needs.
- **X11.** One connection with one event loop for everything outside the window (old Holm opened up to seven).
  Errors of single requests are handled at the request and never end the app.
- **Two X connections remain**: `winit` has its own. That is accepted.
- **SQLite** is needed only for reading two foreign databases (Windows notifications, Cursor). Windows ships
  `winsqlite3.dll`, Linux usually `libsqlite3.so.0`. Both are loaded at run time through one small reader of
  about 150 lines. `rusqlite` 0.44.0 (2026-12-10) would add about 1 MiB (estimate) and a copy to maintain.
- **Camera on Linux:** `v4l` 0.14.0 has had no release since 2023-05-12. The few V4L2 calls are planned through
  `rustix`, which has an `ioctl` module (not tried).
- **Sound on Windows** goes through the `windows` crate directly. `cpal` 0.18.2 (2026-08-16) is for
  streams; its README does not mention volumes (not checked further), so it would be a second way beside the first.
- **Wayland.** The overlay runs under XWayland as today. Screen capture on Wayland starts with the helper
  programs and a warning (CAL-005); the desktop portal is a later second implementation of `Capture`.

### 6.4 Testing without the system

1. **`ScriptedPlatform`** in `holm-platform`: a test gives it a list of events and reads the list of calls. All
   core tests use it. **`EmptyPlatform`** reports everything as missing; the app must start and draw with it.
2. **Splitting each backend file in two:** the thin part calls the system; the other part turns raw answers
   into our types and is tested with recorded answers (bytes of a D-Bus message, a registry listing, an X
   property). The Linux parsing code compiles and is tested on Windows too, and the other way round, because
   that half uses no system crate.
3. **Real system tests in CI:** Linux under Xvfb with a private D-Bus and scripted services (a fake player, a
   fake battery); on Windows real windows, clipboard, registry and lock. Devices such as Bluetooth, cameras and
   real players need a manual list per release.
4. **One contract test** runs against every backend, the scripted one included: calling any function when the
   capability is missing returns a clean error and does not panic.

## 7. State and storage

### 7.1 The files

The data folder and all old names stay (`%APPDATA%\Holm`, `$XDG_CONFIG_HOME/Holm` or `~/.config/Holm`).

| File | Holds | Format | Written after |
| --- | --- | --- | --- |
| `settings.json` | settings, friends, requests, notes, reminders, shelf, send queue, inbox position | old, about 130 members | 0.8 s (notes), 1.5 s (inbox), else at once |
| `chats.json` | conversations, groups, unread | old, `HMC1` and encrypted | 0.75 s |
| `account.json` | sign-in, sealed tokens, last account values | old | each sync |
| `totp.json` | codes, sealed | old, `HOLMTOTP1.` | at once |
| `achievements.json` | counters, trophies | old | 5 s, at the end |
| `secret.key` (Linux) | 32 random bytes | old | once; never if sealed data exists without it |
| `designs/`, `Later/` | imported designs, waiting files | old | on use |
| `gifs/` | loaded GIFs, only a cache | old folder and names, content sealed with the key of the chats (CHT-023) | on use |
| `holm3.json` | only what old Holm has no place for; the complete list stands below | new, with a version number | 1 s |
| `sync.journal` | an account sync between its two writes (7.7) | new | removed when both are done |
| `backup-before-3.0.0/` (`-2`, `-3`) | the copy of 4.4 | copies plus a list of sums | once per take-over from old Holm |
| `error.log`, `diag.log` | logs | text, limited size | at once |

Two rules for `holm3.json`: nothing important may exist only there, and deleting it must leave a working Holm. It never syncs.
It names friends and says when they were written to, so it is protected like `settings.json`. A time in it that lies in the future counts as now.
That an old Holm has written last is seen in `settings.json`, not here (4.4, step 10). This is the complete list; a design that needs another member adds it here first:

| Kept in `holm3.json` | For | If it is lost | If an old Holm has written since (4.4, step 10) |
| --- | --- | --- | --- |
| ids of messages that wait to be sent; one counts only as long as its message stands as `Failed` in `chats.json` | CHT-006, CHT-037 | they show "Not sent", and a click sends them | dropped |
| what else still has to go out, as ids, keys and kinds only: edits and reactions a friend does not have yet; who lacks a group message, the newest list of a group or the news that the user has left it; copies for the user's own computers; who lacks the newest profile or the new address of the inbox. What is sent is made at that moment from the other files | CHT-010, CHT-011, CHT-013, CHT-015, CHT-016, CHT-018, CHT-038, FRD-010, FRD-020, FRD-031 | nobody learns that somebody lacks something, as in 2.10.1 | stays: what goes out says what the other files say then |
| ids of waiting files that a friend declined | BEA-019, CHT-035 | Holm offers them once more by itself | stays as long as the send is in `SendQueue` |
| what was sent when, per inbox and kind, for the last 24 h; the last "no" of a friend and its step; until when the relay wants to be left alone, also after its 401 | FRD-031, BEA-026, CAL-031, CHT-034, CHT-037, SRV-027 | Holm may send a little too early once | stays; what is older than 24 h does not count anyway |
| "added you" offers that nobody has answered, at most 32 | FRD-006 | they are gone, as in 2.10.1 after a restart | stays, without people who are friends or blocked by now |
| names of blocked people, beside the keys in `BlockedKeys` | FRD-023 | the list shows the short form of the key | stays; a name whose key is no longer in `BlockedKeys` is dropped |
| the running or paused timer: end or rest, and length | TLA-004 | the timer is gone, as in 2.10.1 after a restart | dropped |
| the settings lock: end of the wait, number of tries | HUB-010, SET-012 | the wait is over | stays, at most 300 s |
| answers given for this computer: reading AI tools, starting Handy | AI-001, ACC-025, TLB-014 | Holm asks again | stays |
| the switch "Load GIFs by themselves" | CHT-022 | on | stays |
| a deletion of the account under way, with the number of the account | ACC-007 | the check for the vault (ACC-007) still stops uploads | counts only for this account number |
| a sign-out that could not delete `account.json`, with the SHA-256 of that file | ACC-006 | the user is signed in again | counts only while the file is still that one: a sign-in made with the old Holm is not touched |

### 7.2 Who may write

Only the disk thread writes into the data folder. The logger is the one exception, with its own two files.
To write a data file, three things are needed, and all three are types:

```text
fn save<P: Part>(permit: &WritePermit, part: &Loaded<P>, change: Change<P>) -> Result<Written, SaveError>
```

- `WritePermit` exists only after the quiet time and the backup (4.4), or when there was no old data.
- `Loaded<P>` is returned only by a successful read, or by the user's explicit "start fresh", which first sets the
  original aside under a new unique name. A new user's missing file is a successful read of "nothing"; a file
  that exists but cannot be read is not.
- The account sync takes `&Loaded<...>` as well. So "a failed load must never spread as a deletion" holds because
  the call does not compile otherwise.

### 7.3 Reading and writing old JSON exactly

Three things must fit: unknown members survive, unchanged values keep their text, and new text looks like that of
the old serializer.

1. When reading, `holm-data` keeps each file as an ordered list of (name, raw text) and builds the typed value from it.
   Names are case-sensitive, the last duplicate wins, and a byte order mark is accepted.
2. A member of the wrong type gives this member its default, and the original file is copied aside. If the member is
   the friends list, the identity, the notes or the reminders, the whole load counts as failed.
3. When saving, only members whose *value* changed get new text. All others keep their old text and their place.
   Unknown members stay too. Old Holm drops them at its own next save; that is why nothing depends on them, except `Holm3`,
   which is there to be dropped (4.4, step 10).
4. New text comes from one compact writer with two sets of escape rules: the strict one for the local files (all
   characters outside ASCII, and `<`, `>`, `&`, `'`, `+`, `"`, `` ` `` as `\uXXXX`) and the relaxed one for account
   sections. Whole numbers are written without `.0`. The formatter trait of `serde_json` has hooks for text pieces,
   escapes and numbers, so no JSON library of our own should be needed; fixtures of the old app decide.

### 7.4 One atomic write

1. Compare with the last known text; if equal, stop.
2. Refuse if the target or its folder is a link.
3. Create `<name>.<12 hex>.tmp` in the same folder, new, private from the first byte (0600; on Windows the rights of
   the folder).
4. Write everything, force it to the disk.
5. If the file on disk is not the one last read (size, time, and then content), somebody else wrote it: read
   again and stop with an error instead of overwriting.
6. Replace: `ReplaceFileW` or `MoveFileExW` with write-through on Windows (tried again for 2 s if a virus scanner
   holds the file), `rename` plus a sync of the folder on Linux.
7. Report `Written`. On any error the temporary file is deleted and the old file is untouched.

Left-over helper files are deleted at a later start, by their exact name pattern only.

### 7.5 A file that cannot be read

| Case | What happens |
| --- | --- |
| Locked or a passing error | Tried again after 1, 5, 30 s, then every 5 minutes. When it works, the content is used and changes made meanwhile are merged (chats) or asked about (settings) |
| Damaged, cut off, unknown format | The part stays `Failed`. The original stays. The user reads once which part is affected, with *Try again* and *Start fresh...* |
| Sealed part cannot be opened (other user, lost `secret.key`) | As damaged; in addition no new identity is made. If the account has one, the user is asked (CRY-004) |
| `settings.json` failed | Holm runs with defaults in memory, shows the message, saves nothing, syncs nothing, sends nothing |
| `holm3.json` damaged, or written by a newer version | It is set aside under a new unique name and a new one is begun, without a message: 7.1 says what is lost |
| Disk full, no rights | The change stays in memory and is tried again; the message shows once until it works |

### 7.6 Memory versus files

The chat history is held in memory while it is needed for unread counts and the open page. For long histories the
core keeps per conversation only the newest 80 messages as values and the rest as compact serialized text
(estimate: a third of the memory). This is built only if a measurement with a large history shows the need.

### 7.7 Files that belong together

Each file is replaced atomically, but some changes span two files. The order is fixed, so that a stop
between two writes loses nothing and invents nothing:

- **Message and reading position:** first `chats.json`, then the position and the replay ids in `settings.json` (4.2, step 6). A
  message that comes twice is recognised by its id.
- **Waiting message:** first `chats.json` with the message as `Failed`, then its id in `holm3.json`. After sending, first `chats.json` with
  `Sent`; an id whose message is no longer `Failed` is dropped. A message whose turn has come leaves `Waiting` before it is posted; a stop
  during the post leaves it `Failed` with *try again*, and a try after that uses the same id; old and new receivers show it once.
- **Leaving a group:** first `holm3.json` with the people who have to be told, then `chats.json` without the group. The other way round a
  stop in between would leave nobody who knows whom to tell.
- **New identity:** `secret.key` (Linux), then `settings.json`, then `chats.json` with the new key. When the
  old key is known, the old chat file is kept until the new one has been read back. When it cannot be opened, the file is kept as
  its set-aside copy and an empty history is begun.
- **Account sync:** the values are in `settings.json` and the memory of the sync in `account.json`.
  Either order alone is wrong: a half-done pair would look like a change made by the user. So the disk
  thread writes `sync.journal` with the new values and the new memory, then `settings.json`, then
  `account.json`, then removes the journal. A start that finds a complete journal repeats the two
  writes, but keeps any setting whose value differs from both the journal's old and new value, because
  somebody changed it since. An incomplete journal is removed: nothing had been written yet. So is one whose time has passed: it holds the
  SHA-256 of `account.json` before and after, and if the file is neither, another program (an old Holm after the way back) has synced since,
  and repeating the writes would bring old values back into the account.

`sync.journal` is a file of the new app; old Holm ignores it.

## 8. Network and crypto

### 8.1 Connections

| Connection | How | Kept open | Used by |
| --- | --- | --- | --- |
| Relay, receive: `wss://relay.holmnotch.ch/<inbox>/ws?since=` | `tungstenite` over `rustls`; ping every 30 s; again after 2 s up to 2 min; renewed every 14 days | yes | relay thread |
| Relay, send: `POST /<inbox>` | `ureq`, one kept connection for up to 60 s | no | relay gatekeeper |
| Transit relay `transit.magic-wormhole.io:4001` | plain TCP, our channel inside | per transfer, stream, call | session threads |
| Account store: `identitytoolkit`, `securetoken`, `firestore` (googleapis.com) | HTTPS with JSON | no | jobs |
| GitHub: latest release, download | HTTPS, at most 5 redirects, only to GitHub's hosts | no | jobs |
| Weather, GIF search and pictures, lyrics, speed test, AI usage, Focumon, covers on Linux | HTTPS, one table with host, time limit and size limit per service | no | jobs |
| Computers nearby | UDP 47811; TCP on the local network | while on | nearby thread, session threads |
| Phone share, Focumon extension | a small HTTP/1.1 server with fixed paths and limits, on the LAN address or 127.0.0.1 | while on | session or listener thread |

The transit relay sits behind one trait with one function, "connect these two sides by a token". A later way
through port 443 (an open decision) is a second implementation of it and changes nothing else.

How that relay behaves, by its published source (`magic-wormhole-transit-relay`, `master` of 2026-12-24, release 0.5.0; the version on
the public server is not known, and nothing was tried against it), and what follows:

| The relay | Therefore |
| --- | --- |
| pairs the first two connections with the same token and *different* sides, says `ok` to both and forgets the token; equal sides are never paired | one side per meeting for all tries, or a new try meets our own lost connection |
| on a match, hangs up on waiting connections left over with this token | a hang-up while waiting is normal: try again within the same wait |
| lets a third connection wait for a fourth; the pair is not disturbed | an offer that comes twice is ignored by the receiver, never answered on a second connection |
| has no limit for waiting, bytes or speed, and is silent while a side waits | our own limits (BEA-028); keep-alive; a new try when the network changes |
| ends the connection with `impatient` if a byte comes before `ok`, and with `bad handshake` after a wrong first line | the sender's first frame leaves only after `ok` |
| writes out what it holds before it closes the other side, but can leave that side open if it was slow | the end is known from the messages, never from the hang-up |
| holds about 10 MB for a slow receiver | the sender's progress is ahead of the receiver; no time limit while it waits for `Received` |

### 8.2 The relay gatekeeper

The relay can shut an address out for good after repeated faults. So one object in `holm-net` holds the only access
to the relay's address, and nothing else can build such a request:

1. It checks the inbox name `^wnf-[a-z2-7]{26}$`, the exact note pattern, at most 4096 characters, and both headers
   (`User-Agent: Holm-Friends/1`, `X-Holm-Client: holm/x.y.z` with digits only).
2. It counts per minute and hour against the limits of the server (servers chapter) and keeps 20 % distance, because
   other computers behind the same address share them. Order when there is little left: chat, files and calls,
   profile, presence.
3. After 401 it stops for a day; after 429 it doubles its pause; it never repeats a request the relay called malformed.
4. A development build does not contain the live address at all. It takes the address of a local relay from its
   configuration, or it has none.

Two paces exist on purpose: the gatekeeper protects the *address*, the queue per friend in `holm-social` (FRD-031)
protects the *receiver* on old Holm. Both numbers come from one table in `holm-wire`.

### 8.3 Company networks and addresses

- **One dialler.** All outgoing connections, also the one for the WebSocket, go through one function `dial(host, kind)`.
  The program crate hands it a function that asks the backend for the system proxy (including the configuration script on Windows); it opens `CONNECT` if needed
  and starts TLS. `ureq` 3 reads proxies only from environment variables or from a value we give; we give it.
- **Trust** comes from the system's certificate store through `rustls-platform-verifier`, because company networks
  install their own root certificate there.
- **Address rule by kind of host.** *Fixed hosts* (relay, account, GitHub): any address, also private, because the
  certificate protects them. *Hosts somebody else can name* (relay servers in cards, cover addresses): resolve once, all
  addresses must be public, connect to exactly these, no redirects. *Local network*: only addresses of this network.
- With a proxy, the proxy resolves names. The address check is then impossible for hosts that others can name; the
  proposal is to load nothing from them through a proxy, except from the fixed list of GIF hosts.
- Proxies that want a Windows sign-in (NTLM, Kerberos) are not covered by these crates. Whether old Holm works there was
  not checked (risk 7).

### 8.4 Crates for the primitives

**Choice: `aws-lc-rs` 1.20.0 (2026-12-12) for everything.** `rustls` 0.23 uses it by default, so it is in the program
anyway. A second set of libraries would add about ten crates for the same functions. The price: it is C and
assembler, needs a C compiler, and on Windows NASM or its feature `prebuilt-nasm`. Its build script has a
path for the static C runtime (read, not built); the first prototype build proves it.

| Needed (chapter crypto) | In `aws-lc-rs` | Checked today |
| --- | --- | --- |
| ECDH on P-256 | `agreement`, private key from DER; out as PKCS#8 (`Pkcs8V1Der`, for the account), as the bare number D (`EcPrivateKeyBin`, for the chat key); public key to DER | all exist. Measured on 2026-12-24 with .NET 10 on Windows: the key is exported in one form of 138 bytes, and the code .NET uses on Linux gives the same bytes; .NET also reads a key without its public part. By its source the library reads the 138 bytes. On Linux .NET 10 gives and reads the same (run on 2026-12-24). The library itself is still to be tested in a build |
| Refusing other curves, compressed and invalid points | our strict check of the 91 bytes before the library, which checks the point | by test |
| AES-256-GCM with the tag in front | `seal_in_place_separate_tag`, `open_in_place_separate_tag` | exists |
| HKDF-SHA256, whole and only the second half | `hkdf` with `Prk::new_less_safe` for the second half | exists |
| HMAC with SHA-1, SHA-256, SHA-512; SHA-256 | `hmac`, `digest` | modules exist |
| PBKDF2, 600,000 rounds | `pbkdf2` | module exists |
| AES-CBC (one foreign format on Linux) | `cipher` | module exists |
| Signature of updates (8.7) | `signature` for Ed25519; ML-DSA was reported by one draft and not checked | module exists |
| Random bytes, comparison in constant time | `rand`, `constant_time` | modules exist |

Other small parts: wiping of keys by `zeroize` 1.9.2; base64, base64url and Base32 by about 100 lines of our own, because
the old rules are special (padding optional here and forbidden there, loose last bits accepted); this is encoding, not
cryptography. Sealing for the Windows user is the system's `CryptProtectData`.

**Alternative, if a test fails:** the RustCrypto crates: `p256` 0.14.0 (2026-07-03), `aes-gcm` 0.11.1 (2026-08-21), `hkdf`
0.13.0 (2026-03-30), `hmac` 0.13.0 (2026-03-29), `pbkdf2` 0.13.0 (2026-04-21), `sha2` 0.11.3 (2026-11-30), `sha1` 0.11.0
(2026-03-27), `aes` 0.9.4 (2026-11-02), `cbc` 0.2.1 (2026-05-20), `subtle` 2.6.1 (2024-06-24), `ed25519-dalek` 3.0.0
(2026-07-06). They are maintained, but the README of `p256` says its arithmetic was never independently audited. `ring` 0.17.14
is from 2025-03-11 and is not chosen. Because only `holm-crypto` calls these libraries, the change would stay in one crate.
Measured on 2026-12-24: a throwaway program with `p256`, `aes-gcm`, `hkdf`, `hmac`, `pbkdf2`, `sha1` and `sha2` in these versions, written from the
format descriptions with fixed test keys, gives the same 204 values as .NET 10 (keys, all 22 kinds of notes, invites, share codes, channel
frames, chat file, account envelopes, one-time codes). It reads the private key .NET exported and writes the same 138 bytes. So the
alternative works. `p256` also accepts a compressed public key; our own check of the 91 bytes must therefore come first with every library.

`holm-crypto` offers *purposes*, not primitives: `seal_note`, `open_note`, `ChannelKeys`, `ChatFileKey`, `Vault`, `sas_code`,
`safety_number`, `totp`. Nobody else can choose a nonce, a label or an order of tag and text. The labels with the old name
`WinNotch` are constants there, with the reason beside them. The 54 reference vectors test exactly these functions.

### 8.5 One place of validation per kind of input

The rule: raw bytes or text go in, a typed value comes out, and only the typed value can be passed on.

| Input | Validated in | Becomes | Limits, examples |
| --- | --- | --- | --- |
| Relay frame | `net::relay` | `RawNote` | size, JSON form, id form |
| Note, sender key | `wire::note` | `OpenedNote` | exact pattern, one accepted key form, time window later in `social` |
| Friend card, invite, long code | `wire::invite` | `Card` | inbox name, key, name cleaned, 64 x 64 picture size |
| Share code | `wire::share_code` | `ShareSecret` | form and alphabet; the code has no checksum, a mistyped one just meets nobody |
| Channel frame | `wire::channel` | plain bytes | 16 to 1,048,592 bytes, counter |
| Transfer offer and pieces, file names | `wire::transfer` | `Offer`, `SafeFileName` | 1 to 1000 files, 100 GiB, reserved names, direction characters |
| Stream and call frames | `wire::stream`, `wire::call` | `Frame`, `Pcm` | sizes, only JPEG, at most 1280 px |
| LAN announcement, hello | `wire::nearby` | `NearbyPeer` | size, form, name cleaned |
| Data files | `data::<file>` | `Loaded<P>` | 7.3 |
| Imported design | `view::design` | `Design` | 64 KB, 64 files, colours, path length, contrast |
| GIF, JPEG, PNG, QR | `media` | `Pixels`, `Animation` | block by block before decoding, 10 MB, 1024 px, total time |
| Account documents | `account::section` | `Section<T>` | prefix `v1.`, size per section, tolerant reading |
| Release description, ZIP, EXE | `update::package` | `VerifiedPackage` | tag, name, size, SHA-256, signature, list of files, program header |
| Answers of other services | `tools::<service>` | one type per service | size limit, time limit, value ranges |
| D-Bus, registry, window titles, other programs' output | the parsing half of each backend | platform types | length, characters |
| Clipboard text | `core::clipboard` | one offer at most | order of the table in `tools-a.md` |
| Text typed by the user | `core::intent` | cleaned text | length per field |
| Local HTTP requests | `net::local_http` | `LocalRequest` | method, path, header size, host header, time |

Text that is shown and comes from outside is a type of its own, `CleanText` in `holm-base`. View models accept only `CleanText`
or texts from the catalogue. Each parser of outside bytes also gets a fuzz or property test (10.1).

### 8.6 Suites: P-256 stays, and a second suite is prepared

Every protocol shared with old Holm uses the curve P-256. Read first-hand on 2026-12-22: the README of
the Rust crate `p256` carries a "December 2026 security notice". Its maintainers write that they are
assessing public reports, recommend against P-256 for new applications, say that the reports give too
little detail to judge, and point to ML-KEM and ML-DSA. No attack is published and the RustSec
database has no entry. Nothing else about these reports was verified for this document.

What the architecture does about it:

1. Everything that old Holm reads or writes stays on P-256. Compatibility is binding.
2. `holm-crypto` knows a *suite* from the first day. Suite 1 is the old one, and its functions keep
   their fixed labels and orders. A function that seals for a friend takes the suite as an argument, so
   a second suite is an addition in one crate and not a change in every caller.
3. A second suite, for two new Holms only, would use P-256 **and** a post-quantum key agreement
   together, so that it is never weaker than today. It must follow a published construction from an
   established library. It is not invented here; the rule "no cryptography of our own" holds.
4. A second suite needs a way to tell that a friend's Holm understands it. That is a field old Holm
   ignores, and it belongs to the open decision about announcing the version to friends.
5. Whether and when suite 2 is built is the owner's decision (chapter 13). Until then only point 2
   costs anything, and it costs one argument.

### 8.7 Signature of updates

For the old updater nothing changes: the signature is one more file on the release, and its
conditions (UPD chapter) do not look at it. The new updater also asks for one valid signature in a file of its own beside the package. Two public keys
are in the program, and the second key's private half stays offline, so a lost key does not stop
updates. The signature file begins with the **name of its algorithm**, because an update key must
hold for years and 8.6 shows that a choice can age. Which algorithm is used first is an open point of
`docs/design/update.md`: Ed25519 has simple, established tools; a post-quantum signature is larger,
which does not matter in a separate file, but its offline signing tool has to be chosen and tested.

## 9. Errors

### 9.1 Types

- Each crate has one error enum per topic, made with `thiserror` 2.0.21, for example `NoteError`, `SaveError`, `DialError`. No
  crate returns a text as an error.
- `holm-base` has `ErrorCode` with the nine old codes (`HM-R01`, `R02`, `R03`, `I01`, `C01`, `P01`, `F01`, `S01`, `X00`; `R03` has
  several causes). One function in `holm-wire` turns a transfer error into a code, in the order of the old table.
- `Result` is used for everything that can fail outside. A panic means a mistake in our program, never bad input. `unwrap` is
  refused by clippy in all crates except tests.

### 9.2 What the user sees

- A sentence in the user's language that says what did not work and what they can do. Codes stand beside it only for transfers,
  streams and calls, as today.
- One message per cause, not per try. A message about a data file stays reachable in the Holm window until the cause is gone.
- What the user cannot change and does not miss (a weather update failed once) is not shown.

### 9.3 What is logged

`error.log` and `diag.log` get time, area, code and technical cause. Friend names, device names, file names, message texts, keys,
inbox names and addresses with a query are never logged. To make that hard to get wrong, the log function accepts only
`&'static str`, numbers and error codes, not arbitrary text. Each file is limited to 512 KB (proposal) with one older copy.

### 9.4 What never ends the app

1. Any input from outside, any missing system service, any failed worker.
2. A panic in a worker thread: it is caught at the thread's edge, logged, and reported to the core as "worker died"; the core ends
   the affected action and starts the worker again, with growing pauses.
3. An error of a single X request, a lost D-Bus connection, a missing library.
4. A panic on the main thread is different: the state may be half changed. The event is caught once, nothing more is saved, the
   window shows "Holm has a problem" with *Restart*, and the last complete files stay. During the first 6 s after an update the
   process stays alive, so that the user is not thrown back and forth.

This needs `panic = "unwind"`. It costs file size (estimate: 5 to 10 %).

## 10. Tests and proof

### 10.1 Kinds of tests

| Kind | What it proves | Where it runs |
| --- | --- | --- |
| Unit tests per crate | Rules, limits, tables. Core tests are lists of events with a fake clock; no test sleeps | both systems |
| Reference data from the old app | Same bytes: notes, channel, invites, chat file, account sections, TOTP, settings text. Recorded by a small program that calls the unchanged 2.10.1 code, with test keys made for this purpose | recording: once per system; checking: always |
| Property and fuzz tests | No parser panics or allocates beyond its limit; write then read gives the same value. `proptest` 1.12.0 (2026-10-10); long fuzz runs at night | both; night runs on Linux |
| Old and new talk to each other | A local relay and a local transit relay in CI; 2.10.1 code on one side, new code on the other: friend, chat, group, file, stream, call signals, account merge | both |
| Kill tests | The process is ended at 200 random moments while saving; every file is complete afterwards. Also for first start and backup | both |
| Update by the old updater | See 10.2 | Windows |
| Pictures | See 5.3 | both, compared in a third job |
| Measurements | See 11 | both |
| Edge table, licences, known faults | See 2.4; `cargo-audit` 0.23.0 (2026-11-10) or the same check in `cargo-deny` | Linux |
| Real devices, real desktops | A written list per release: Bluetooth, camera, KDE, GNOME, several screens, screen readers (Narrator, Orca) | by hand |

No test contacts Holm's live services. The local relay is the relay's own source, run by CI.

### 10.2 The old updater installs the new version

The unchanged code of 2.9.1 and 2.10.1 is built from its
tags. It gets the real ZIP of our release job through a fake web answer, must offer it, load it, start its helper, swap a program in a
folder with a space and an apostrophe, and see the new process alive after 5 s. The same run is repeated with a made-up 2.10.1 data
folder. Then the old files are compared byte for byte at 1, 3 and 4.9 s. Seven bad packages (wrong product name, missing version text,
console program, extra DLL, wrong licence file name, wrong tag, a program that ends early) must be refused or rolled back.

A second small job checks the finished program without the updater: x64, GUI, version block, `asInvoker`, one file, and an import table
that names only system libraries.

### 10.3 What CI runs

| Step | windows-latest | ubuntu-latest |
| --- | --- | --- |
| Format, clippy without warnings, edge table | yes | yes |
| All tests that need no device | yes | yes, with Xvfb and a private D-Bus |
| Release build as shipped | `x86_64-pc-windows-msvc`, static C runtime, no special processor features | `x86_64-unknown-linux-gnu`, built against glibc 2.31 (the lower limit of prebuilt Skia) |
| Self-test pictures | yes | yes |
| Package check | ZIP and old updater | `tar.gz`: one program, licences, start in a clean container without libpulse and without a notification service |
| Measurement against the limits | yes, median of 3 | yes, median of 3 |

**On a developer's own Windows PC** the whole program needs Microsoft's C++ build tools, the Windows SDK and NASM or `prebuilt-nasm`, because of
`aws-lc` and Skia. Checked on the planner's PC on 2026-12-24: none is installed. The GNU toolchain that is there builds pure Rust crates only; it already
fails at `getrandom` 0.4, because its `dlltool` finds no assembler. Until the tools are there, `holm-crypto` and all that depends on it are built and
tested in CI; by their lists of crates only `base`, `media`, `view` and `platform` need no C and no random numbers (not tried).

A release needs both columns green. The release job signs the package description with the offline key's daily counterpart
(8.7) and checks its own draft release before it is published.

## 11. Budgets

### 11.1 Limits and how they are split

The tight limits are the private memory and the working set on Windows and the start time. The idle processor limit (80 ms a
minute) is generous against the old 31 and 40 ms; the limits for wake-ups from section 3.5 (Linux 10, Windows 50) are the sharper tool.

**Private memory on Windows, idle, at most 35 MiB** (old: 38.5). All rows but the first are estimates that the prototype must replace:

| Part | MiB | Remark |
| --- | --- | --- |
| Process, heap, system libraries (COM, WinRT, sound) | 5 | measured on 2026-12-24 on Windows 11 with a bare Rust program: 3.1 with an overlay window, window events, volume, media sessions, the WinRT parts for network, Bluetooth, devices, notifications and location, the root certificates and SQLite. Not in it: their events in real use, camera and microphone notices |
| Threads of our own, about 7 | 1 | stacks are used only as far as needed |
| Fonts, shaping tables, glyph cache | 5 | built-in fonts stay in the program file and are not copied |
| Painter and pixel buffers, notch closed | 2 | 5.7 |
| UI tree and view models | 2 | |
| Core state, 25 designs, one language catalogue | 4 | other languages stay in the file |
| Chat history, 5,000 messages | 3 | |
| TLS with the certificate check, relay socket | 3 | |
| Reserve | 10 | |
| **Sum** | **35** | |

| Limit | Value | Split |
| --- | --- | --- |
| Working set Windows / resident Linux | 43 / 75 MiB | Windows: the bare program above has 20 to 25 MiB in its working set, of them only 2.3 MiB private: the rest are pages of system libraries. So about 20 MiB remain for all our private memory and the pages of our program file, and **this limit is tighter than the 35**. The way out is measured too: old Holm gives its memory back when it has come to rest (UPD-015); the bare program then stays at 0.2 MiB while idle. This is built if the prototype ends above 43. Linux: mostly libraries, not split yet |
| Peak working set Windows | 80 MiB | start 45; open Holm window at scale 1 plus 15; one GIF or one picture being decoded plus 15 at most |
| Program file | 40 MiB | code 14, `aws-lc` 2, painter and text 3 to 8, fonts and icons 4, texts 1, sounds and pictures 1, reserve 10 |
| Download | 20 MiB | follows from the file |
| Start | 0.45 / 0.50 s | process and window 0.13 (the bare program shows its first picture 0.06 to 0.11 s after it was started), settings 0.02, first text layout and drawing 0.10, reserve 0.20 |
| Processor idle | 80 ms a minute | Linux: 10 wake-ups of at most 2 ms; Windows: 50 of at most 1 ms on average; the rest reserve |
| Open window with snow | a quarter of the old: 2.8 / 7.3 s a minute | snow layer 60 %, equalizer and seconds 20 %, reserve |

### 11.2 What to measure first

1. An empty transparent `winit` window with our presenter, for memory and start, on both systems. This gives the floor. Without `winit`, on Windows 11: 1.5 MiB
   private, 12.7 MiB working set.
2. The same with the closed notch by candidates 1 and 2: private memory, peak, program size.
3. The same with all Windows backends started, one by one. The WinRT media interface and the sound client are the likely
   surprises, because we cannot make them smaller. In the bare program they took 0.5 and 0.3 MiB; open is what their events cost while music plays.
4. The TLS connection with the platform certificate check: memory before and after.
5. Snow over the open window: seconds a minute with redrawing of flakes only and with redrawing of everything.
6. Wake-ups a minute, counted by the app itself in development builds and checked from outside.

Steps 1, 3 and 4 need no painter. They come first, because they tell whether 35 and 43 MiB are
possible at all before a painter is chosen.

Every merge into the main branch stores the numbers. CI warns when a value grows by more than 5 % and fails at the limit.

## 12. Risks

| No. | Risk | Early sign |
| --- | --- | --- |
| 1 | **Transparent, click-through overlay without a graphics card** does not work with `winit` and our presenter on every Windows 10/11 and X11 desktop | First prototype week: black corners, clicks caught beside the notch, missing exclusion from screen capture. The plain system calls work together on Windows 11 and on XWayland (5.4); open are `winit`, Windows 10 and the usual Linux desktops. Way out: create the notch window in the backend ourselves |
| 2 | **Memory on Windows** stays above the limits. The system libraries are not the danger (3.1 MiB private, 11.1); text, fonts, the widget tree and TLS are not measured | Measurement 2 or 4 of 11.2 is over 20 MiB private, or the working set over 43 MiB also after memory was given back |
| 3 | **Our own widget set** (text field, input methods, screen reader, lists) grows beyond the estimate | The test window of the prototype needs more than 3,000 lines, or Japanese input and Narrator still fail after two weeks |
| 4 | **Text looks different** from the old app | Differences above 1 % in text areas of the first ten pictures |
| 5 | **Loss or false change of data** through the JSON details shared with old Holm | Any fixture that is not byte-identical; an old Holm in the test account that uploads after a sync without changes |
| 6 | **The relay shuts our users out** because of a fault in our requests or our pace | The local relay in CI counts one single fault |
| 7 | **Company proxies** with sign-in, or that break WebSockets, cut off chat and updates | Test with a proxy in CI (plain and with a password); one tester in such a network before the first public test version |
| 8 | **C code in the build** (Skia from source, `aws-lc`) makes CI slow and fragile, or the static link fails | A clean build takes more than 20 minutes, or breaks once without a change of ours |
| 9 | **The main thread gets busy** as features are added, and motion stutters | The 4 ms report of `handle` appears in tests; frames later than 33 ms in the self-test |
| 10 | **Undocumented system details** (notification database, output device switch, foreign AI sign-ins) change | The nightly test on `windows-latest` with a new image; growing count of "unknown form" in `diag.log` |
| 11 | **Public reports about P-256** (8.6) turn into a published attack while every old protocol rests on the curve | A RustSec entry, a new notice of the crate or of AWS-LC. The scheduled audit in CI reports it |

One more, smaller: blocking threads meet a case with many slow connections. The sign would be a stream with more than eight viewers
that uses noticeably more memory than the old app.

## 13. What this needs from the owner

The document follows the defaults proposed in the feature chapters. Another answer would change the
structure only here:

| Question | Default used | If answered differently |
| --- | --- | --- |
| How long must an old Holm work on the same account (ACC-020) | no end | With an end date, new account sections become possible, and the raw-text rules of 7.3 can go one day |
| Way back to old Holm by hand | old formats stay | A new chat format would need a second store beside the old one, or an export |
| Announce the version to friends | later | Adds a field to `holm-wire` and a table "what can this friend do" to `holm-social`; a second suite (8.6) needs it |
| Files through port 443 | later | A second transport in `holm-net`; perhaps a change at the relay, which is outside this project |
| Focumon listener (TLB-024) | on by default, as in 2.10.1 | "Off for new users" removes one thread and one open port for most |
| Screen capture under Wayland (CAL-005) | XWayland with a warning first | The desktop portal needs PipeWire, a library loaded at run time, and a second implementation of `Capture` |
| What quiet hours silence (NTF-028) | today's table | Only the table changes, not the code |
| Screen reader from the start | yes, Holm window complete | If it came later, more toolkits would be candidates again |
| Design and language change at once or at the next start (DSN-002, OVL-043) | at the next start, with the banner of 2.10.1 | Easy here: the view models are rebuilt |

New questions from this document, **decided by the planner on 2026-12-24** and open to the owner's
change; the list for the owner is `docs/open-decisions.md`:

1. **P-256 (8.6):** the first release has the suite argument and nothing more. A second suite adds a
   protocol part that needs an outside review, and no attack is published.
2. **Signature of updates (8.7):** Ed25519 first. Its tools are simple and established; the algorithm's
   name in the file leaves the way open.
3. **Text** may differ from 2.10.1 at the edges of letters, if size, position and weight agree (5.3).
4. **The first start** may hold back sending for 6 to 8 seconds (4.4). It protects the old data.
5. **Through a proxy** covers from web addresses on Linux stay empty (8.3). The address check would be
   impossible, and the notch shows its usual picture for a song without a cover.
6. **Private memory over 35 MiB** (risk 2): the limit gives way, never a feature.
7. **Oldest Linux:** glibc 2.31, the lower limit of prebuilt Skia, so that both painters stay possible.
8. **Version number:** 3.0.0 (UPD-020), as the names `holm3.json` and `backup-before-3.0.0` assume.

## 14. Rejected alternatives

| Alternative | Why not |
| --- | --- |
| **`tokio` for everything** | Good for thousands of connections; we have one at rest. It adds a runtime, a second style of code and the danger of a write cancelled halfway |
| **State behind locks, shared by threads** | Every rule between areas would need a lock order, and each new area would make it harder to get right |
| **One actor per area** (chat, media, friends each with its own thread) | The hard rules are *between* areas: which card shows, silence, one task card. They would become conversations between threads |
| **A core thread separate from the UI thread** | Saves nothing if `handle` stays short, and costs a copy of every view model and a moment of delay per click. The interface (events, effects, view models) would allow it later without changing other crates |
| **A core that draws a scene** | See 5.1; it would exclude toolkits before measuring |
| **SQLite for the new app's own data** | The files must stay readable for old Holm. Two stores for the same data is the best way to lose some |
| **A new clean settings file plus an export for old Holm** | Two truths. The way back would be used rarely and would be broken when needed |
| **One core crate with a module per area** | Chosen by two of the three drafts. Rust allows circles between modules, so the border would rest on a text check alone, and every package of a wave would work inside one crate |
| **A toolkit that owns its windows** (Slint, iced) | 5.4 and 5.6 |
| **`tokio` with one thread, only in the network crate** | Chosen by one draft; 3.6 gives its reasons and the answers. It stays the way out |
| **Fewer crates (one library)** | The rule "core without system and UI code" could not be proved by a tool |
| **More crates (one per feature, about 60)** | Longer builds and a "common" crate that everybody depends on |
| **Plug-ins or dynamic libraries** | One file by rule; nobody asked for it |
| **A helper process for risky decoding** | Safer, but a second process costs memory and start time. Decoders in safe Rust behind strict checks are enough for now |
| **The system's web functions (WinHTTP) on Windows** | Would solve proxies with sign-in and save the TLS library there, but gives two network layers with different behaviour. It is the way out if risk 7 becomes real |
| **`rusqlite` with SQLite inside; `libpulse-binding`** | See 6.3 |
| **Drawing the overlay with the graphics card** | The old app held about 290 MB more private memory that way, and CI cannot measure it |

## 15. Design documents to write next

The list is in `docs/design/README.md`: 11 format contracts and 30 design documents, with the rules for
writing them and the owner of every one of the 671 features. `python tools/check_design.py` fails if a feature
has no owner or two. The contracts come first: without them nothing in this document that talks to old Holm
can be built.

## 16. Not checked

**Read first-hand by the planner on 2026-12-22:** the security notice in the README of `p256`; the
feature list of `slint` 1.19.1 and the dependency lists of `i-slint-renderer-skia` 1.19.1, `iced`
0.14.0, `iced_winit` 0.14.0 and `iced_tiny_skia` 0.14.1 on crates.io; the handling of a read that would
block in the source of `tungstenite`. All other versions, dates and quoted documentation were read by
the three architects on the same day and not read again.

**Not checked:**

- Apart from small probes on 2026-12-24 (named in 3.5, 3.7, 5.4 and 8.4) nothing was built, started or measured. Every memory, size, time and
  line number marked as an estimate is judgement, not data.
- Whether `winit` windows accept our presenter; the system calls themselves work together on both systems (5.4).
- Whether `skia-safe` has a prebuilt Windows package for the static C runtime. One draft found none
  for 0.159.0; then candidate 2 means building Skia from source in CI.
- Colour emoji in `vello_cpu` with both systems' emoji fonts.
- Whether `aws-lc-rs` reads the old private key and links with the static C runtime was read in its source,
  not run; how large it is in the program is open. It cannot be built without a C compiler, and the planner's PC has none (10.3).
- Behaviour behind proxies with sign-in; `ureq`'s resolver and transport hooks are marked as not
  covered by its version promise.
- Whether `ABN_FULLSCREENAPP` and the event for the front window together see every change to fullscreen; the message alone does not (3.5). The folder event for notifications was measured on one computer
  for 15 minutes, not on Windows 10.
- Whether all common Linux systems ship `libsqlite3.so.0`. Checked on 2026-12-24: the `winsqlite3.dll` of Windows 11 (SQLite 3.53.4) exports every
  function the small reader needs, and Ubuntu 26.04 has the library. Without it the two features say so (AI-018, WIN-051).
- Wayland without XWayland.
- The full tree of indirect crates was not listed.
- The architects read the feature chapters to different depths. Hub pages, winter scenes and the
  single tools were read least; sizes and widget numbers for these areas are weak.
