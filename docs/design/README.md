# Design documents: what they are, who owns what, how they are written

`docs/features/` says **what** Holm does. `docs/architecture.md` says into which parts it is cut.
The files in this folder say **how** each part works, so exactly that a developer who has never seen
the old app, and has nobody to ask, can build it. `python tools/check_design.py` checks the rules below
that a script can check.

There are two kinds:

- **Format contracts** (`formats-*.md`): bytes and texts that old Holm, the relay, a service or a file on
  a user's disk also has to understand. They are laid down by 2.10.1; there is nothing to design.
- **Design documents** (all others): how one process works inside the new app.

## 1. Order of work

1. Format contracts first. Designs refer to them and never repeat a byte layout.
2. The four documents every other one leans on: `events-and-effects`, `crates`, `storage`, `dialler`.
3. The risky ones: `overlay-window`, `first-start`, `crypto`, `chat`, `transfer`, `update`. Each gets three
   independent drafts; the planner compares them and writes down why one won.
4. All others, one draft each.
5. Phase 3: every document goes through the goldfish test (section 6).

## 2. Format contracts

| Document | What it lays down | Read by |
| --- | --- | --- |
| `formats-basics.md` | Rules all others share: base64 kinds, integers, times, how 2.10.1 writes and reads JSON (escapes, numbers, unknown, missing and double fields), text cleaning and length counting | every contract |
| `formats-identity.md` | Key files and key texts, all key derivations with their labels, friend code, invite code, safety numbers, inbox name and read token | `crypto`, `friends`, `first-start` |
| `formats-notes.md` | The sealed note and every kind of note with its fields: friends, presence, profile, chat, groups, reactions, calls, files, own devices | `relay`, `friends`, `chat` |
| `formats-relay.md` | HTTP and WebSocket of Holm's relay: addresses, headers, bodies, replies, close codes, limits | `relay` |
| `formats-channel.md` | Encrypted channel, nearby key exchange, Beam code, the greeting of the transit relay | `crypto`, `transfer`, `streams-and-calls` |
| `formats-transfer.md` | Nearby discovery, offer, data and end messages of Beam, file names, the waiting list on disk | `transfer` |
| `formats-streams.md` | Pictures, sound and control messages of screen streams and calls | `streams-and-calls` |
| `formats-account.md` | Vault, sealed sections, their JSON, the stored documents and sign-in requests | `account-sync` |
| `formats-files.md` | Every file in the data folder, the one new member `Holm3` in `settings.json`, how each is sealed on each system, autostart entries, lock and wake-up between two starts | `storage`, `first-start`, `platform-windows`, `platform-linux` |
| `formats-update.md` | What an old updater accepts, package by package | `update`, `ci` |
| `formats-neighbours.md` | Other software on the same computer or on the internet: Focumon extension, Handy, imported designs, setup keys, AI tools, weather, lyrics, GIFs | `tools-outside`, `ai-usage`, `look`, `chat` |

## 3. Design documents and the features they own

Every feature has exactly **one** owner: the document that has to explain it completely. Others may
mention it. The platform documents own the system calls (WIN, LNX); the documents above them own what
the user sees. Ranges include both ends.

| Document | Drafts | What it settles | Features it owns |
| --- | --- | --- | --- |
| `crates.md` | 1 | Edge table that CI reads, forbidden crates, rule for modules | |
| `prototype.md` | 1 | The seven test pieces, the measuring plan, how the drawing technique is chosen | |
| `events-and-effects.md` | 1 | Message types, numbers of operations, the scheduler with its tolerances | |
| `view-models.md` | 1 | Views, intents, page state and drafts | |
| `overlay-window.md` | 3 | Window creation, presenter, input region, several screens, capture protection | OVL-001, OVL-003..006, OVL-016, OVL-033, OVL-038..039, OVL-045 |
| `motion.md` | 1 | Spring equations and table, view changes, when drawing stops | OVL-002, OVL-017..021, OVL-030, DSN-032, HUB-012 |
| `notch-cards.md` | 1 | Which view wins, slots, sizes, what silence stops, the closing rule | OVL-007..015, OVL-022..029, OVL-031..032, OVL-035..037, OVL-040, OVL-050, NTF-010..011, NTF-028 |
| `widgets-and-text.md` | 1 | Widget set, focus order, input methods, screen reader names, languages, fonts | OVL-044, OVL-051, DSN-033..037, DSN-039, DSN-041, HUB-030 |
| `look.md` | 1 | Designs, colours, contrast, artwork, cover colours, icons | OVL-043, DSN-001..015, DSN-024, DSN-038, DSN-040, SRV-022 |
| `winter-and-verity.md` | 1 | Seasonal scenes and Verity (the yellow ball in the notch): when they run and what they cost | DSN-016..023, DSN-025..031, HUB-014 |
| `media.md` | 1 | Player choice, cover, lyrics, volume, devices, sounds, sleep timer | MED-001..031 |
| `notifications.md` | 1 | Messages, counts, downloads, dots, network and battery notices | NTF-001..009, NTF-012..027, HUB-022 |
| `tools.md` | 1 | Timer, clock, calculator, clipboard, colour, reminders, shelf, notepad | TLA-001..035, HUB-023 |
| `tools-outside.md` | 1 | Weather, screenshots, QR, dictation, two-factor codes, Focumon, web search | TLB-001..029, OVL-049, SRV-017..018 |
| `ai-usage.md` | 1 | Reading the usage of AI tools, consent, limits, rings | AI-001..021 |
| `hub.md` | 1 | The Holm window: pages, drafts with Apply, lock, achievements | HUB-001..011, HUB-013, HUB-015..021, HUB-024..025, HUB-029, OVL-034, SET-008..012, CRY-030 |
| `storage.md` | 1 | Every file and member, also those of `holm3.json` (complete list in architecture 7.1), exact text rules, atomic write, failed parts, logs, error codes | SET-001..005, SET-013..017, SET-019..029, SET-032..033, OVL-048 |
| `first-start.md` | 3 | One running Holm, write permit, quiet time, backup, taking over old data, going back, ending | SET-006..007, SET-030..031, SET-034..035, OVL-041..042, OVL-052, UPD-028, UPD-034, WIN-055, LNX-035 |
| `relay.md` | 1 | Receiving, position, gatekeeper, pacing table, reconnecting | SRV-001..016, SRV-026..027, SRV-029, SRV-031, SRV-034 |
| `friends.md` | 1 | Codes, requests, presence, profile, own computers, blocking, spam | FRD-001..032, CRY-022..025, CRY-028..029, HUB-026..028 |
| `chat.md` | 3 | Messages, groups, reactions, GIFs, waiting messages, history | CHT-001..041 |
| `transfer.md` | 3 | Beam in all its ways, session threads, cancelling, send later | BEA-001..032, SRV-030 |
| `streams-and-calls.md` | 1 | Frames, sound, reconnecting, bounded queues | CAL-001..032 |
| `account-sync.md` | 1 | Merge function, raw texts, conflicts, identity change | ACC-001..025, SET-018, SRV-019 |
| `crypto.md` | 3 | Purposes, labels, key life, list of vectors, choice of library with test results | CRY-001..021, CRY-027, CRY-031..032, CRY-034..040 |
| `dialler.md` | 1 | Proxies, certificates, address rules, table of services | CRY-026, SRV-032, UPD-032 |
| `update.md` | 3 | Conditions of the old updater, own updater, signature, rollback | UPD-001..014, UPD-019..027, UPD-029..031, UPD-033, UPD-035, CRY-033, SRV-021 |
| `platform-windows.md` | 1 | Per trait: system calls, events, thread, fallback, recorded answers | WIN-001..054, UPD-015, UPD-041 |
| `platform-linux.md` | 1 | The same for Linux | LNX-001..034 |
| `ci.md` | 1 | Jobs, reference data, picture comparison, measurement, release, website | OVL-046..047, OVL-053..054, UPD-016..018, UPD-036..040, SRV-020, SRV-023..025, SRV-028, SRV-033 |

### What the catalogue describes and nobody builds

These numbers have an owner in the tables above, so that nothing is lost, but they are not part of the first
release. The owning document names each one in its section *Features* with "not built" and the reason, and designs nothing
for it. The decisions behind it are in `docs/open-decisions.md`.

| Why | Features |
| --- | --- |
| Decided against, or later | AI-020, CAL-032, TLA-034, CHT-036 |
| Dead or replaced in 2.10.1 (rule R4) | AI-014, DSN-040 (only five unused symbols), NTF-027, SET-006, SRV-024 (only the icon script), SRV-025, UPD-013, WIN-049, WIN-055 |
| Described twice; built once, in the other place | OVL-049 (as TLB-027), TLB-028 (as part of OVL-010) |
| Only if a measurement of the new program shows a need (rule R9) | LNX-006, OVL-045, UPD-015, UPD-016, UPD-041, WIN-007, WIN-008, WIN-054 |

## 4. What a format contract contains

1. **Who reads and writes it** today: which versions of Holm, which service, which file.
2. **Layout**, field by field: name or offset, type, length, byte order, encoding, allowed values, default. A
   table per message. Every constant and every label is written out as bytes or as literal text.
3. **Writing:** the exact form the new Holm produces. Where 2.10.1 accepts more than it writes, the new Holm
   writes what 2.10.1 writes.
4. **Reading:** what is accepted, what is refused, what happens on refusal, and in which order the checks run.
   Limits come before allocation.
5. **Vectors:** at least one complete example per message with test keys, and for every refusal rule one example
   that must be refused. A vector says where it comes from: *recorded* (made by 2.10.1 in CI), *computed*
   (from the text of the contract by an independent script) or *missing* (named, with the job that will make
   it). A contract with a missing vector is not finished; it says so in its first paragraph.
6. **Open points**, each with the test that would settle it.

## 5. What a design document contains

Use exactly these headings, in this order; `tools/check_design.py` looks for them.

1. `## Purpose` – three sentences. What the user has from it.
2. `## Features` – every ID it owns, each with one line saying in which section it is explained.
3. `## State` – what is remembered, who owns it, what is on disk, what is lost at the end of the program.
4. `## Inputs and outputs` – events that come in, effects that go out, with the types of `events-and-effects.md`.
5. `## Steps` – the process in numbered steps, including the order of checks. A state table where there are states:
   every state against every event, no empty cell.
6. `## When something goes wrong` – for each step: what can fail, what the user sees (text and error code), what is
   kept, when it is tried again.
7. `## Limits` – every size, time and number, with its reason or the feature that sets it.
8. `## Windows and Linux` – what differs, and what is hidden where it cannot work.
9. `## Tests` – which test proves which acceptance line; which part needs a real system.
10. `## Not in this document` – neighbours, and what was left open and why.

Rules for the text:

- Plain English, short sentences, one name per thing. A term is explained where it first appears.
- "Must" is a rule that a test checks. No "should", "usually", "etc.", "as appropriate".
- No reference to old source files, and none to a file outside `docs/`. A reader without the old app must miss nothing.
- Numbers, texts and colours are copied from the feature chapter, not retold. If the chapter and the design
  disagree, the chapter wins until the planner has settled it in both.
- Look, texts and operation are those of 2.10.1. A visible difference needs an entry in `docs/open-decisions.md`.
- The privacy rule of `docs/features/README.md` holds: write what the new app must do, not how a released
  version can be made to fail.
- No code beyond type names, short tables and formulas. No version numbers of crates outside `crates.md`.

## 6. When a document is finished

1. `python tools/check_design.py` has no hard finding for it.
2. A fresh reader who may open only `docs/` has explained the process, made a building plan and listed every
   gap and every guess. Every gap is closed in the text, not in an answer to the reader.
3. The next fresh reader finds none that would make two developers build different things.
