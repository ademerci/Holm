# Format contract: Holm's relay (HTTP and WebSocket)

This contract lays down every request new Holm sends to Holm's relay and every answer it reads from it: addresses,
headers, bodies, replies, close codes and limits. Text, JSON and Base64 rules are in `formats-basics.md` and are not
repeated. The inbox name, the read token and the invite inbox are derived in `formats-identity.md`; the inner layout
of a note is in `formats-notes.md`, that of an invite card in `formats-identity.md` 7.
This file says only what the relay checks of them.
**State:** not finished. All vectors below are *computed* (section 5); none is *recorded* yet. Section 6 names the job
that records them.

Words used below:

- **Relay** is the server at `https://relay.holmnotch.ch`. It is not changed by the rewrite (SRV-026).
- **Inbox** is a personal inbox, name `wnf-` and 26 letters. **Invite inbox** is the inbox of an invite code, name
  `holm-inv-` and 20 letters. **Topic** means either of them.
- **Note** is the text of one message left in a topic. **Kept** notes are stored by the relay; **live-only** notes are
  passed on to connected followers and then forgotten.
- **Follower** is one WebSocket connection that listens to an inbox.
- **Fault** is a request the relay counts against the sending address (SRV-011). New Holm sends none (SRV-027).

## 1. Who reads and writes it

| Side | Who | What |
| --- | --- | --- |
| Client | Old Holm 2.4.0 to 2.10.1, new Holm | sends notes, polls invite inboxes, follows its own inbox |
| Client | Old Holm 1.18 to 2.3 | sends notes; it sends no read token, so today's relay refuses its reads (SRV-031) |
| Server | The relay (a Cloudflare Worker, one store per topic) | takes notes, keeps them, hands them out |

The relay also answers on `/`, `/robots.txt`, `/.well-known/security.txt` and `/admin...`. New Holm never requests
any of them (SRV-001, SRV-015, SRV-027 acceptance 5). A request to any path other than the three of section 2 is a
fault.

Holm can also be set to use a user's own ntfy-compatible server (FRD-009) or the public `ntfy.sh` (FRD-011). Those
servers are not the relay; what Holm sends to them and reads from them is section 7. Sections 2 to 6 are about the
relay unless they say otherwise.

## 2. Layout

### 2.1 Address

| Part | Value |
| --- | --- |
| Base, HTTPS | `https://relay.holmnotch.ch` (no trailing slash, port 443) |
| Base, WebSocket | `wss://relay.holmnotch.ch` |
| Topic in the path | the topic text as it is; it holds only `a-z`, `0-9`, `-`, so no percent escape is needed |

A `dev` build uses the local relay named by `HOLM_DEV_RELAY` (`dialler.md`) instead (SRV-028); the paths and rules
below are the same. Only such a build may use plain `http` and `ws`, and only as `formats-identity.md` 6.4 allows.
Prereleases are `release` builds and use the live relay (SRV-034).

### 2.2 Topic names

| Kind | Pattern (whole text) | Length |
| --- | --- | --- |
| Inbox | `^wnf-[a-z2-7]{26}$` | 30 |
| Invite inbox | `^holm-inv-[a-z2-7]{20}$` | 29 |

The pattern is matched against the whole text with no trailing line break. Any other first path segment is answered
`404 no such inbox`. A friend's card may hold an inbox name that section 7.1 allows but these patterns do not; nothing
is sent to the relay for it (FRD-032).

How the relay ties an inbox to its read token (new style, called *v2*): the inbox name is `wnf-` followed by 26
characters; character *i* is `abcdefghijklmnopqrstuvwxyz234567[b & 31]`, where *b* is byte *i* (0..25) of the SHA-256
of the UTF-8 bytes of the read token text. An inbox made this way can always be taken back by its owner (section 4.4).
An old-style inbox (*v1*, made before 2.4.2) does not follow from its token. How Holm makes either token is in
`formats-identity.md`.

### 2.3 Read token

| Field | Value |
| --- | --- |
| Pattern | `^[A-Za-z0-9_-]{32,128}$` after removing blanks at both ends |
| What Holm sends | 43 characters: base64url without padding of 32 bytes (`formats-basics.md` 6.4; derivation in `formats-identity.md`) |
| Header | `X-Holm-Read-Token: <token>` |

The relay also takes `Authorization: Bearer <token>` when `X-Holm-Read-Token` is absent. Old Holm never sends that
form; new Holm does not either. A header that is present but does not match the pattern is a fault (`401`).

### 2.4 Headers on every request to a topic

| Header | Value new Holm writes | What the relay demands |
| --- | --- | --- |
| `User-Agent` | `Holm-Friends/1` | matches `^Holm-Friends/\d+(?:\.\d+)*$` after trimming blanks; else `403 Holm clients only` |
| `X-Holm-Client` | `holm/<major>.<minor>.<patch>` of the running app, digits only, for example `holm/3.0.0` | if present, matches `^holm/\d+(?:\.\d+)*$`; else `403`. Today it may be missing, but a server setting can make it required, so new Holm always sends it |

The program hands the app version to the code that builds the headers; that code and the version rules are in `holm-wire`
beside the topic and note checks. Rules for the version text (vectors V1 to V5): take the app version, cut it at the first `-` or `+`, split it at `.` and
keep the first three groups; further groups are dropped and a missing group is `0`. Each group is written as a number
(no leading zeros), one above 999 as `999`. If the version is empty, a kept group is empty or holds anything but the
digits `0-9`, or the first group is 0, write `holm/2` (old Holm writes this when it knows no version or the major number
is 0). The relay counts versions only in the form `holm/` with one to three groups of one to three digits (SRV-013).

Headers new Holm never sends to the relay: `Origin`, `Referer`, `Cookie`, `Sec-CH-UA*`, `Sec-Fetch-*`,
`Sec-WebSocket-Protocol`, `Authorization`. No header value contains `holynotch`, `elifox`, or `holm` followed by
`bridge` with or without one of `-`, `_`, space between them, in any case. The relay treats each of these as a fault.
Holm adds no header beyond those of this section, 2.5 and the read token of 2.3. The HTTP or WebSocket library also writes what the protocol
needs (`Host`, `Content-Length`, `Connection`, `Upgrade`, `Sec-WebSocket-Key`, `Sec-WebSocket-Version`; an `Accept`
header does no harm). New Holm sends no `Accept-Encoding`, so the size limits of 4.2 count the bytes as they arrive.
The read token goes only to the inbox it belongs to, never to another topic and never on a POST.

### 2.5 Leave a note: `POST /<topic>`

Request:

| Part | Value |
| --- | --- |
| Method | `POST` (the relay also takes `PUT`; Holm never sends it) |
| Path | `/<topic>`, nothing after it, no query |
| `Content-Type` | `text/plain; charset=utf-8` |
| `Cache` | `no` for a live-only note; absent for a kept note. The relay also reads `X-Cache` and matches `no` in any case; Holm writes exactly `Cache: no` |
| Body | the note, UTF-8, no byte order mark, nothing before or after it |

Note patterns the relay takes (whole body, no line break at the end, at most 4096 UTF-16 units; all valid notes are
ASCII, so this is 4096 bytes):

| Topic kind | Pattern |
| --- | --- |
| Inbox | `^wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE[A-Za-z0-9_-]{86}={0,2} [A-Za-z0-9_-]{30,}={0,2}$` |
| Invite inbox | `^hinv1 [A-Za-z0-9_-]{30,}={0,2}$` |

The fixed text `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE` is the base64url of the 27-byte header of a P-256 public key
in SubjectPublicKeyInfo form; with the 64 key bytes that follow, the key text is 122 characters. Its exact making is
in `formats-identity.md`, the rest of the note in `formats-notes.md`. A note to an inbox never goes to an invite inbox
and the other way round.

Answer 200 (`Content-Type: application/json`), one line ending in `\n`:

```
{"id":"<12 chars>","time":<unix seconds>,"event":"message","topic":"<topic>","message":"<the note>"}
```

`id` is 12 characters of `A-Za-z0-9`. `time` is a whole number of seconds since 1970 by the relay's clock. A 200 means
"taken by the relay", not "read by the friend" (SRV-002).

### 2.6 Poll an invite inbox: `GET /<topic>/json?poll=1&since=<since>`

Request: method `GET`, path `/<topic>/json`, query exactly `poll=1&since=12h`, the headers of 2.4, no body. Old Holm
polls only invite inboxes and so sends no read token. The relay serves polling of a personal inbox too, but only with
its read token; new Holm does not poll its own inbox (it follows it, 2.7).

An invite inbox needs no token: a poll of one that is empty or that the relay does not know (an expired or mistyped
code) is answered `200` with no lines and is not a fault. It does count against the limits of 2.10 (reads, new topics).

Query values the relay reads:

| Name | Values | Meaning |
| --- | --- | --- |
| `poll` | `1`, `true` or `yes` | required; anything else is `400 only polling: use /ws to follow` |
| `since` | missing or empty | only new notes, so the poll answer is empty |
| | `all` | every kept note |
| | 1 to 12 digits | kept notes with `time` at or after this Unix second |
| | 1 to 6 digits and one of `s m h d` | kept notes from this long ago (seconds, minutes, hours, days) |
| | anything else | as missing |

Answer 200, `Content-Type: application/x-ndjson`: zero or more lines, each one JSON object and `\n`, oldest first:

```
{"id":"<12 chars>","time":<unix seconds>,"message":"<note>","event":"message","topic":"<topic>"}
```

The member order differs from the POST answer. Readers take members in any order (2.8).

### 2.7 Follow the own inbox: `GET /<inbox>/ws?since=<unix seconds>`

Request: a WebSocket opening handshake (`Upgrade: websocket`) on `wss://relay.holmnotch.ch/<inbox>/ws?since=<n>`,
with the headers of 2.4 and `X-Holm-Read-Token`. *n* is the Unix second to catch up from (section 3.3). No
subprotocol, no extension is asked for. Invite inboxes are never followed: the relay answers
`405 invites use polling: /json?poll=1`.

After the switch (`101`) the relay sends text messages only, each one JSON object without a line break:

| Order | Message |
| --- | --- |
| 1 | `{"id":"<12 chars>","time":<relay now>,"event":"open","topic":"<inbox>"}` |
| 2 | each kept note with `time` ≥ *since*, oldest first, in the poll form of 2.6 |
| 3 | each new note when it arrives, kept or live-only, in the POST answer form of 2.5 |

The relay sends no keep-alive of its own. It answers protocol pings. The client sends no text or binary message at
all: the relay closes on the first one with `1008 listen only`, and it is a fault.

Close codes the relay uses:

| Code | Reason text | When |
| --- | --- | --- |
| 1000 | `bye` | it echoes the client's close (a close without code is echoed as 1000) |
| 1008 | `listen only` | the client sent a data message |
| 4001 | `rebound` | the owner of a v2 inbox has taken it back from a follower with another token (4.4) |
| 1000 | `idle` | about 60 s after opening; the relay does this only to clients it has cut off (SRV-012) |

### 2.8 One line or message from the relay (for the reader)

| Member | JSON type | Use |
| --- | --- | --- |
| `event` | text | `message` is a note; `open` opens a connection; any other value is ignored except for its `time` |
| `id` | text of 1 to 64 bytes | the relay's id of the note (it sends 12 characters); used to skip a note seen before. An empty or longer text counts as missing |
| `time` | whole number | Unix seconds by the relay's clock |
| `topic` | text | not used by Holm |
| `message` | text | the note, only on `event` = `message` |

Unknown members are ignored. A member of the wrong JSON type counts as missing, and so does a `time` that is not a
whole number fitting 64 bits signed. This reader is deliberately lenient: it is an exception to rule 13 of
`formats-basics.md` section 5, so one bad member does not refuse the line. Of a member that appears twice the last
counts, whatever the type of an earlier one. A `time` written with a fraction or an exponent (`1767225000.0`, `1e9`) is not
such a whole number: only `time` counts as missing, the line stays. `message` is read only when `event` is `message`; on
another line its value is skipped like an unknown one. A missing `time` counts as 0. The other rules of `formats-basics.md` section 5 hold for the whole line: one that
breaks them (too deep, a lone surrogate in a member name or in a text that is read) is skipped whole. `topic` is not read, so a lone surrogate
in its value skips nothing.
On a follow connection a `message` line without an `id` gives no note (its `time` still counts in 4.3). A poll (4.2)
does not look at `id`: a card without one is taken.

### 2.9 Refusals

Every refusal is `Content-Type: application/json`, one line ending in `\n`:

```
{"code":<status>,"error":"<text>"}
```

| Status | `error` text | Request |
| --- | --- | --- |
| 400 | `not a Holm note` | POST body does not match 2.5 |
| 400 | `only polling: use /ws to follow` | `/json` without a valid `poll` |
| 401 | `unauthorized` | read without token, with a malformed token, with a token the inbox is not bound to, or an empty v1 inbox (4.4) |
| 403 | `Holm clients only` | headers of 2.4 wrong |
| 404 | `no such inbox` | topic not as 2.2, or more than two path segments |
| 405 | `not here` | any other method or second segment |
| 405 | `invites use polling: /json?poll=1` | `/ws` on an invite inbox |
| 413 | `note too large` | POST body over 8192 bytes, by `Content-Length` or by counting |
| 426 | `a WebSocket only` | `/ws` without `Upgrade: websocket` |
| 429 | `too many requests, wait a minute` | all requests of the address, or reads of the address |
| 429 | `too many WebSocket connections, wait a minute` | WebSocket openings of the address |
| 429 | `too many notes, wait a minute` | all notes of the address |
| 429 | `too many notes from this address to this inbox` | notes of the address to this topic in a minute |
| 429 | `too many kept notes from this address to this inbox` | kept notes of the address to this topic in an hour |
| 429 | `too many live notes from this address to this inbox` | live-only notes of the address to this inbox in an hour |
| 429 | `this inbox takes no more notes this minute` | notes to this topic from everybody |
| 429 | `too many new inboxes, wait an hour` | topics new to the relay, per address |
| 429 | `too many followers` | ninth follower of one inbox |
| 500 | `internal error` | the relay failed |

Any status not in this table, a 3xx included, is treated like 500: an error with the status, nothing paused, and a
redirect is never followed. How the relay answers on a day when it can't serve (SRV-009) is not known; this rule covers
it. How long new Holm waits after each refusal is set in the `relay` design.

A client the relay has cut off (SRV-012) can get answers that mean nothing: a 200 is then no proof, reading can bring
invented notes (they fail the checks of `formats-notes.md`), answers can take up to 9 s, and more than 2 followers at
once or more than 30 requests a minute get `429`. The sign of this state is the `idle` close of 2.7.

Every answer except `101` carries `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`,
`Strict-Transport-Security: max-age=63072000; includeSubDomains` and `Referrer-Policy: no-referrer`. Holm needs none
of them.

### 2.10 Limits of the relay

Copied from SRV-009 and SRV-010; "this many are accepted, the next is refused". Windows slide (the last 60 s or 3600 s
by arrival), they are not clock minutes.

| What | Limit |
| --- | --- |
| Note length | 4096 characters (2.5); body hard cap 8192 bytes |
| Notes from one address to one topic | 20 a minute, kept and live-only together |
| Kept notes from one address to one inbox | 100 an hour |
| Kept cards from one address to one invite inbox | 6 an hour |
| Live-only notes from one address to one inbox | 180 an hour |
| Notes to one topic from everybody | 60 a minute |
| Notes from one address in all | 120 a minute |
| Reads and WebSocket openings from one address | 60 a minute, of these 30 WebSocket openings |
| All requests from one address | 300 a minute |
| Topics new to the relay, per address, reading and writing | 20 an hour; a topic stays known 24 h after its last use |
| Followers of one inbox | 8 |
| Kept notes per inbox | newest 300, at most 60 from one address; 7 days |
| Kept cards per invite inbox | newest 20, at most 6 from one address; 12 hours |
| Binding of a read token to an inbox | 30 days, renewed to 30 days by an accepted read (poll or follow) with 15 days or less left |

An IPv6 address counts as its `/64`. Everybody behind one public address shares these limits.

## 3. Writing

### 3.1 Before any request

For a request to the relay, new Holm checks, in this order, and sends nothing if one fails (SRV-027): the base address
is the relay or, in a `dev` build (2.1), the configured local relay; the topic matches 2.2; for a POST the note
matches 2.5 for this topic kind and has at most 4096 characters; the headers are those of 2.4 and 2.5 (and the read
token only on its own inbox's `/ws`, where it matches 2.3).
A note that fails one of these is an error shown at the sender, never sent. Apart from these checks, the pace of its own
requests stays inside 2.10 with the reserve set in the `relay` design: a request over the pace is not an error, it waits
and is sent later (`relay` design, steps G2 and P3). Requests to another server have the checks of section 7 instead.

### 3.2 The three requests

| Purpose | Request | Old Holm's timeout |
| --- | --- | --- |
| Note to a friend or to an own device | `POST /<inbox>`; `Cache: no` for the kinds `ping`, `here` and `device` only (SRV-003; `waiting` is kept), except the kept `device` note a v1 inbox leaves for itself (`relay` design, step Q2) | 20 s for the answer headers |
| Invite card | `POST /<invite inbox>`, kept | 20 s |
| Fetch invite cards | `GET /<invite inbox>/json?poll=1&since=12h` | 20 s for the whole answer |
| Follow the own inbox | `GET wss://…/<inbox>/ws?since=<n>` with `X-Holm-Read-Token` | 20 s to open |

New Holm uses the same times as old Holm. Each 20 s runs from the start of the request, so the proxy question and the dial (`dialler.md`, *Limits*) fall inside it.
The 20 s for the answer headers also cover a body that is read after them (4.2): when they run out once the status is
known, the status decides, the body is dropped and the connection closed.

On the WebSocket new Holm sends a protocol ping whenever 30 s pass without a message, and ends the connection when no pong
comes within 30 s of it (`relay` design, step R3).
It keeps one follower per computer; a renewal closes it before the next one opens (`relay` design, step R9). To close,
it sends a close frame with code 1000 and closes the TCP connection without waiting for the echo. When the relay sends a
close frame, Holm answers with a close frame where its library does so by itself, then closes the TCP connection without
waiting; no answer frame is also right. The connection then counts as lost (4001: 4.4).
After a lost connection it waits 2 s, doubling up to 2 minutes; the wait goes back to 2 s only after a connection that held
at least 60 s (SRV-027 11). Up to 10 % is taken off each wait (`relay` design, step R8).

### 3.3 The value of `since` on `/ws`

New Holm always writes a Unix second (old Holm does too), never `all`, never a duration. It is the catch-up point of
4.3, kept on disk as `FriendsRelaySince` (`formats-files.md`). When there is none yet, new Holm writes the current time
minus 604800 (the 7 days the relay keeps notes), which covers all kept notes when the computer's clock is right; old Holm
wrote the current time.

A stored value below 1, or more than 300 s ahead of the computer's clock, counts as none: new Holm writes the current time
minus 604800 then too. Such a value is also dropped from memory: for 4.3 there is no catch-up point, so the next one saved
replaces it on disk ("never back" does not hold against it). Every other value is sent as stored. Notes that come again are skipped by id (4.3).

## 4. Reading

### 4.1 Order of the relay's checks (so that new Holm can predict every answer)

For a request on a topic path the relay checks, in this order: the rate of all requests of the address (429); for a
`GET` whose path ends in `/ws` and that carries `Upgrade: websocket`, WebSocket openings of the address (429); topic
pattern and segment count (404); headers of 2.4 (403); then per request:

- **POST:** notes of the address (429); body size (413, before the body is kept); note pattern (400); notes of the
  address to this topic per minute (429); new topic (429); then in the topic's store: notes to the topic per minute,
  the same limit of the address to this topic a second time (same text), kept or live-only per hour (429). Then the note is passed to followers and, if kept,
  stored, and 200 comes back.
- **`/json`:** `poll` value (400); reads of the address (429); for an inbox, the token (401); new topic (429); the
  token against the inbox's binding (401); the lines.
- **`/ws`:** invite inbox (405); `Upgrade` (426); reads of the address (429);
  token (401); new topic (429); token against the binding (401); followers (429); then `101`.

### 4.2 What new Holm accepts from the relay

| Answer | Limit, checked before the bytes are kept | Then |
| --- | --- | --- |
| POST | 2xx: the body is not needed; up to 4 KiB are read and thrown away, a longer one closes the HTTP connection. Otherwise the body is read up to 4 KiB for the `error` text of 2.9 | 2xx: sent. Anything else: an error with status and text, handled by the `relay` design |
| Refused WebSocket opening | the body, up to 4 KiB | the same: status and `error` text |
| Poll | at most 256 KiB (`Content-Length` above it is refused at once, otherwise counted while reading) | any 2xx (an empty body, or `204`, is a success without cards); another status, a body over the limit or one that breaks off fails the whole poll and no card is taken. Otherwise split at `\n`, a `\r` before it is dropped; each line read as 2.8; a line that is not a JSON object is skipped; only `event` = `message` whose `message` starts with `hinv1 ` is taken; the first 32 such lines in answer order (the oldest), then reversed so the newest is first |
| WebSocket message | text only; at most 65,536 bytes and 32 frames (the first and its continuations; control frames do not count) per message. On a binary message, one over a limit or one that is not valid UTF-8 Holm closes the TCP connection without sending a close frame; it then counts as lost | read as 2.8; a message that is not a JSON object is skipped |

A refusal body gives its text when it is at most 4 KiB and is a JSON object whose `error` is a text; `code` is not read, the
status is that of the answer. Any other body (too long, not JSON, no `error` text) leaves only the status. In poll
lines (and the lines of 7.3), bytes that are not valid UTF-8 are replaced by U+FFFD and the line is then read as usual, as
old Holm does: this is the exception of `formats-basics.md` section 2. A WebSocket text message is different: the
WebSocket standard requires the connection to fail on bad UTF-8, and the relay sends none (every note it takes is ASCII).

The WebSocket library need not report how many frames a message had. Holm then counts them in its own thin layer under the
library, from the frame headers it passes on. JSON is read by the rules of `formats-basics.md` section 5, with the exception named in 2.8. A note that comes through is then checked fully by
`formats-notes.md`; this layer decides nothing about its content.

### 4.3 Time and catch-up point

Steps 1 to 3 give the age of a note and are the same in old and new Holm. For each line or message:

1. Clamp: a `time` ≤ 0 counts as 0; a `time` more than 300 s after the computer's clock counts as that clock + 300.
2. *Relay now* is the largest clamped `time` seen on this connection. The `open` event sets it first.
3. For a `message` with an `id`: its age is *relay now* − clamped `time`, never below 0. A note whose `message`
   starts with `wnf1 ` goes on with `id`, age and text.

The clamp never makes an age larger: a computer clock more than 300 s slow gives smaller ages, so no note is hidden by
it (FRD-008).

The catch-up point is a clamped `time` above 0. Old Holm sets it after every `message` with an `id` (whatever its text),
and from `open` only when it had none. New Holm moves it by step R6 of the `relay` design instead: never past a note
that is not yet safe on disk, and never back.

Because the relay sends notes with `time` ≥ *since*, the last note of the previous connection comes again. The
reader skips an `id` it has handled (SRV-006).

### 4.4 Read tokens and binding

- An inbox stores the SHA-256 of the first token it is read with, for 30 days (2.10).
- A different token gets `401`, unless the inbox's v2 name follows from that token (2.2): then the binding moves to
  it and every follower connected until then is closed with `4001 rebound`. A Holm that receives `4001` connects again
  with its own token after its usual wait. If its token is the owner's, it is let in; if not, it gets `401` and the last
  rule of this list applies.
- An inbox with no binding and no stored note is opened only by its v2 token. An empty v1 inbox answers `401` until a
  note is left in it (SRV-031). The `401` text is the same in all cases.
- After a `401` on its own inbox, new Holm does not try again with the same token within 24 hours, except as SRV-031
  allows (SRV-027 8).

## 5. Vectors

All *computed* on 2026-12-27 by throwaway scripts (Python 3 and Node) in a temp folder, from the text of this
contract. Test token values only.

| # | Input | Result |
| --- | --- | --- |
| R1 | read token `AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8` (base64url of bytes 00..1F) | SHA-256 `ea866a757e4c38babfa8127cbe9a409d3e1f93a00ff1488ff735fcf917afffd0`; inbox `wnf-kgkv6my27is462a567tapripxv` |
| R2 | read token of 43 × `A` | inbox `wnf-patfwzuxosugfpbjead7dquq6k` |
| R3 | note `wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE` + 86 × `B` + space + 30 × `C`, to `wnf-kgkv6my27is462a567tapripxv` | taken (pattern of 2.5 matches) |
| R4 | POST answer for R3 with id `abcdefghijkl` at time 1767225600 | `{"id":"abcdefghijkl","time":1767225600,"event":"message","topic":"wnf-kgkv6my27is462a567tapripxv","message":"<R3>"}` and `\n` |
| R5 | open event on the same inbox, same id and time | `{"id":"abcdefghijkl","time":1767225600,"event":"open","topic":"wnf-kgkv6my27is462a567tapripxv"}` |

Complete request of R3 (lines end in CR LF; the body follows the empty line):

```
POST /wnf-kgkv6my27is462a567tapripxv HTTP/1.1
Host: relay.holmnotch.ch
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
Content-Type: text/plain; charset=utf-8
Content-Length: 158

wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEBBBB…(86 × B)… CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC
```

The other requests to the relay (lines end in CR LF; the order of the header lines is free; a header-only request ends
with an empty line). `Sec-WebSocket-Key` is random; the value here is an example.

```
POST /wnf-kgkv6my27is462a567tapripxv HTTP/1.1        live-only note
Host: relay.holmnotch.ch
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
Content-Type: text/plain; charset=utf-8
Cache: no
Content-Length: 158

<the note of R3>
```

```
POST /holm-inv-aaaaaaaaaaaaaaaaaaaa HTTP/1.1        invite card
Host: relay.holmnotch.ch
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
Content-Type: text/plain; charset=utf-8
Content-Length: 36

hinv1 DDDDDDDDDDDDDDDDDDDDDDDDDDDDDD
```

```
GET /holm-inv-aaaaaaaaaaaaaaaaaaaa/json?poll=1&since=12h HTTP/1.1
Host: relay.holmnotch.ch
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
```

```
GET /wnf-kgkv6my27is462a567tapripxv/ws?since=1767225600 HTTP/1.1
Host: relay.holmnotch.ch
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
X-Holm-Read-Token: AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8
Upgrade: websocket
Connection: Upgrade
Sec-WebSocket-Version: 13
Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==
```

Version text (2.4):

| # | App version | `X-Holm-Client` |
| --- | --- | --- |
| V1 | `3.0.0-beta.2` | `holm/3.0.0` |
| V2 | `3.1` | `holm/3.1.0` |
| V3 | `3.0.1000.7` | `holm/3.0.999` |
| V4 | empty, or `3.x.0` | `holm/2` |
| V5 | `0.9.0` | `holm/2` |

Refusals (each must be refused by new Holm before sending, so that the relay never sees it):

| # | Input | Why |
| --- | --- | --- |
| X1 | R3 with `\n` at the end | 2.5: no line break at the end |
| X2 | R3 with 29 × `C` | 2.5: at least 30 characters after the second space |
| X3 | R3 with 85 × `B` | 2.5: exactly 86 key characters |
| X4 | R3 sent to `holm-inv-aaaaaaaaaaaaaaaaaaaa` | 2.5: a `wnf1` note never goes to an invite inbox |
| X5 | topic `wnf-KGKV6MY27IS462A567TAPRIPXV` | 2.2: small letters only |
| X6 | topic `wnf-kgkv6my27is462a567tapripx1` | 2.2: `1` is not in the alphabet |
| X7 | a note of 4097 characters | 2.5 |
| X8 | `X-Holm-Client: holm/3.0.0-beta` | 2.4 (relay answers 403) |
| X9 | `/ws` on `holm-inv-aaaaaaaaaaaaaaaaaaaa` | 2.7 (relay answers 405) |
| X10 | read token `short` | 2.3 (relay answers 401) |
| X11 | a request that carries `Origin` or `Authorization` | 2.4: never sent |
| X12 | read token on a POST, on a poll or for another topic | 2.4: only on its own inbox's `/ws` |
| X13 | to an own server: a topic of 65 × `a`; the topic `a.b` | 7.1: 1 to 64 characters, no dot |
| X14 | to an own server: the note of X7; the note of X2 | 7: the inbox pattern of 2.5 and at most 4096 characters |
| X15 | an invite card for an own server or `ntfy.sh` | 7.1: cards go only to the relay |

`FriendsServer` values that count as not set (7.1), so that the relay is used and nothing goes to them:
`http://ntfy.example.com` (release build), `https://127.0.0.1`, `https://relay.holmnotch.ch/`,
`https://relay.holmnotch.ch:443`, and `https://ntfy.sh` while `AllowLegacyNtfy` is off.

Reading vectors (*computed*; the computer's clock reads 1767225600):

| # | Input | Result |
| --- | --- | --- |
| P1 | poll answer of three lines: `{"id":"a","time":1767225000,"message":"hinv1 X","event":"message"}`, then `not json`, then `{"id":"b","time":1767225100,"message":"hinv1 Y","event":"message"}` | cards `hinv1 Y`, `hinv1 X`, in this order |
| P2 | `open` with time 1767225600, then a `message` with `id` `a`, time 1767225000, text `wnf1 X` | note `a`, age 600 |
| P3 | a `message` with time 1767229999 | clamped to 1767225900 |
| P4 | a `message` with `"time":"1767225000"` (a text) | time 0 |
| P5 | a `message` without `id` | no note |
| P6 | POST answer `429`, body `{"code":429,"error":"too many notes, wait a minute"}` | status 429 with that text |
| P7 | POST answer `429`, body `busy` | status 429, no text |
| P8 | POST answer `429`, a body in the form of 2.9 but longer than 4 KiB | status 429, no text |
| P9 | poll body of 262,145 bytes | the poll fails, no card |
| P10 | WebSocket text message of 65,536 bytes; then one of 65,537 | the first is read; the second ends the connection |
| P11 | one text message in 32 frames; then one in 33 | the first is read; the second ends the connection |
| P12 | a binary message | ends the connection |
| P13 | poll line `{"message":"hinv1 Z","event":"message"}` | card `hinv1 Z` |
| P14 | a poll answered `404` with `{"code":404,"error":"no such inbox"}` | the poll fails, no card |
| P15 | a poll answer whose body ends before its `Content-Length` | the poll fails, no card |
| P16 | poll answer of 33 card lines with messages `hinv1 1` to `hinv1 33` | 32 cards, `hinv1 32` first, `hinv1 1` last |
| P17 | poll lines with `"event":"message","message":"wnf1 X"` and `"event":"open","message":"hinv1 X"` | no card |
| P18 | P1 with every line ending in CR LF | as P1 |
| P19 | P2 with an `id` of 64 × `a`; then of 65 × `a` | a note; no note |
| P20 | P2 with `"time":5,"time":1767225000` | the last counts: age 600 |
| P21 | a line whose unknown member holds 63 nested arrays; then 64 | read; skipped (65 levels with the outer object) |
| P22 | a `message` line with `"message":"wnf1 \ud800"`; then P2 with `"topic":"\ud800"` added | skipped; note as P2 |
| P23 | poll line whose message is `hinv1 X` and then the byte FF | card `hinv1 X` and U+FFFD |
| P24 | a poll answered `200` with an empty body | success, no cards |
| P25 | stored `since` -1; 1767225901; 1767225900 | `since` written: 1766620800; 1766620800; 1767225900 |
| P26 | a WebSocket text message that holds the byte FF | ends the connection |
| P27 | P2 with `"time":1767225000.0`; with `"time":1e9` | time 0, the note is made (age 1767225600) |
| P28 | P2 with `"time":"x","time":1767225000` | age 600 |
| P29 | POST answer `429`, body `{"error":"busy"}` | status 429 with `busy` |
| P30 | stored `FriendsSince` -1; 1767225901; 1767225900 (own server) | no `since`; no `since`; `since=1767225900` |
| P31 | a follow body of another server ending in a whole `message` line without `\n`: ended cleanly; broken off | a note; no note |

P14 to P31 and X13 to X15 were worked out by hand from the rules above on 2026-12-29.

Missing (*recorded*): the same requests made by 2.10.1 and the relay's answers, captured against a local relay. Section 7
has its examples in 7.4.

## 6. Open points

| Point | Test that settles it |
| --- | --- |
| No vector is *recorded* | CI job *reference data* (`ci.md`): the recorder sets 2.10.1's relay address to a local relay, has 2.10.1's own posting function send R3 as it stands, poll an invite and follow an inbox; the requests and answers are stored and compared with sections 2 and 5. The same job has 2.10.1 send R3 live-only and an invite card to the local relay, and, against a small local stand-in server of the recorder that stores each request, send R3 kept and live-only and follow with and without a catch-up point (section 7) |
| How long Cloudflare keeps a quiet WebSocket with pings every 30 s | Not found. A follower on a local relay and, with the owner's consent (SRV-034), one on the live relay, held for 14 days |
| Exact `X-Holm-Client` text of 2.10.1 | Not measured: it comes from the assembly version cut to three groups. The recording job above captures it |
| Whether a note left in an empty v1 inbox by its owner opens it (SRV-031 proposal) | A test on a local relay, as SRV-031 asks |
| Section 7 against a real ntfy server | By hand before the first release, old and new Holm against a local ntfy server: post, live-only post, follow with and without `since`, keep-alive lines |

## 7. Other inbox servers (own server, ntfy.sh)

Old Holm speaks the plain ntfy protocol to them; new Holm does the same. The relay's refusals and their texts, its limits
(2.10), its close codes and the `since` rules of 3.3 do not apply; ages, ids and the catch-up point follow 4.3 as 7.3 says. Holm writes its requests as for the relay all the same: the two Holm
headers of 2.4 and no header that 2.4 forbids; a note matches the inbox pattern of 2.5 and has at most 4096 characters.

### 7.1 When, address, topic

| Server | Used | Base |
| --- | --- | --- |
| User's own (`FriendsServer` is set) | replaces the relay for the own inbox and for friends whose card names the same server (same host and port, `dialler.md` step 3) | the setting, trimmed, every `/` at the end removed; must pass the server check of `formats-identity.md` 6.4 |
| `ntfy.sh` | only with `AllowLegacyNtfy` on; what may be sent there is FRD-011 | `https://ntfy.sh` |

A `FriendsServer` counts as not set, so that sections 2 to 6 apply and nothing of this section is sent to it, when it
fails that check, when its host and port are the relay's, or when they are `ntfy.sh`'s while `AllowLegacyNtfy` is off.
The value stays in the settings file unless the server check removes it (`storage.md`).

In a `dev` build, what this section sends to `https://ntfy.sh` goes to the server of `HOLM_DEV_NTFY` (`dialler.md`, step 1
of its rules); without that variable the request fails there and nothing leaves the computer.

The topic is the inbox name as `formats-identity.md` reads it (1 to 64 of `A-Z a-z 0-9 _ -`), written into the path as
it is; the narrower patterns of 2.2 are the relay's only. Invite cards are always left at and fetched from the relay, never these servers. The read token is never sent to
them. No redirect is followed.

### 7.2 Requests

| Purpose | Request | Times |
| --- | --- | --- |
| Note | `POST <base>/<topic>`, headers and body of 2.4 and 2.5 (`Cache: no` for live-only); never the read token | 20 s for the answer headers |
| Follow | `GET <base>/<topic>/json` with `?since=<unix seconds>` when a catch-up point exists, else no query; headers `User-Agent` and `X-Holm-Client` of 2.4 | 20 s for the answer headers; a connection that brings no line for 100 s is dead (the server sends a keep-alive line about every 45 s) |

A note is sent on any 2xx; anything else is an error with the status. The body of a 2xx is handled as in 4.2 (up to 4 KiB
read and thrown away, a longer one closes the HTTP connection); any other body is not read.

### 7.3 The follow answer

A 2xx answer stays open and brings one JSON object per line, each ending in `\n` (a `\r` before it is dropped), at most
64 KiB a line (65,536 bytes, the `\r` and `\n` not counted); a longer line ends the connection. When the body ends
cleanly, bytes after the last `\n` are read as a line; when the connection breaks off, they are dropped. The body of an answer
that is not 2xx is not read. Lines are read as 2.8; a line that is not a JSON object is skipped.
`event` = `message` is a note, every other value (`open`, `keepalive`) counts only for its `time`. Ages and ids as in 4.3.
The connection is reopened after any end, error or other status, with the waits of 3.2 (the 2 s reset and the 10 % included).

While an own server is followed there is no second follower on `ntfy.sh`, as in 2.10.1 (with `ntfy.sh` itself as the own
server there is one follower). So at most one of these followers runs, and its catch-up point is kept as `FriendsSince`,
apart from the relay's. It moves and is saved only as new
Holm's rule in 4.3 says, so only for notes. A stored `FriendsSince` below 1 or more than 300 s ahead of the computer's clock
counts as none and is dropped from memory, as in 3.3, but no 604800 s value takes its place. While none is saved, a reconnect of the same run writes as `since` the largest
clamped `time` above 0 of any line this run has received (`open` and `keepalive` included), kept in memory only; without
such a time there is no `since`, and only new notes come.

### 7.4 Examples

Base `https://ntfy.example.com`, the note of R3, header lines as in section 5:

```
POST /wnf-kgkv6my27is462a567tapripxv HTTP/1.1
Host: ntfy.example.com
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
Content-Type: text/plain; charset=utf-8
Content-Length: 158

<the note of R3>
```

```
GET /wnf-kgkv6my27is462a567tapripxv/json?since=1767225600 HTTP/1.1
Host: ntfy.example.com
User-Agent: Holm-Friends/1
X-Holm-Client: holm/3.0.0
```

A follow line that only moves the in-memory time: `{"id":"abcdefghijkl","time":1767225645,"event":"keepalive","topic":"wnf-kgkv6my27is462a567tapripxv"}`.
Refused: a follow line of 65,537 bytes (ends the connection); a `3xx` answer (not followed).
