# Format contract: neighbours

Other software on the same computer or on the internet that old Holm talks to, reads or imitates: the Focumon
browser extension, imported designs, two-factor setup keys and backups, Open-Meteo, LRCLIB, GIPHY and GIF links, the
logs, sign-ins and services of seven AI tools, and the dictation app Handy. Text, JSON writing, numbers, times and
Base64 follow `formats-basics.md`; this file does not repeat them. **State: not finished.** Every vector below is
*computed*: made on 2026-12-27 and 2026-12-28 by throwaway programs on .NET 10 (SDK 10.0.402, Windows), partly with
the same library calls 2.10.1 uses, partly by running 2.10.1's own reading functions unchanged outside the app. No
vector is *recorded* from a running 2.10.1, and none was taken from a live service: the answers of the services are
made up in the shape this contract describes. Section 11 names the missing vectors and the jobs that make them.

Words used below:

- **Old Holm**, **new Holm**, **unit**, *refused*: as in `formats-basics.md`.
- **Document reader**: how old Holm reads every JSON in this file. It is not the strict reader of `formats-basics.md`
  section 5 (which maps JSON onto records), but walks the parsed tree and looks at each member's JSON kind itself.
  Section 2.2 gives its rules.
- **Guarded web client**: the HTTPS client of `dialler.md`. Its table says for each service which hosts and which
  addresses are allowed and what a proxy does (only public addresses for Anthropic, the GIF picture servers and the
  Focumon picture; not for every service). Section 2.1 gives what each service adds to it.
- **Data folder**, `settings.json`, `holm3.json`: as in `formats-files.md`.
- `<home>` is the user's home folder; `%APPDATA%` and `%LOCALAPPDATA%` are the Windows roaming and local
  application data folders.

## 1. Who reads and writes what

| Neighbour | Direction | Who on the other side | Section |
| --- | --- | --- | --- |
| Focumon status messages | in, HTTP/1.1 on `127.0.0.1:47631` | the browser extension "Focumon for Holm" 1.0.13 | 3 |
| Focumon monster picture | out, HTTPS GET | `focumon.com` and its subdomains | 3.6 |
| Imported design | in, JSON file the user picks or puts in `designs/` | the user, an AI, another Holm user | 4 |
| Accent colour text | in, member `AccentColor` of `settings.json` | old and new Holm | 4.3 |
| Two-factor setup keys and backups | in, text from the clipboard, a QR code, a file or a text field | `otpauth://` links, Google Authenticator, Aegis, 2FAS | 5 |
| Two-factor codes | out, shown | the service's own authenticator check (RFC 6238) | 5.2 |
| Weather | out, HTTPS GET, JSON back | Open-Meteo geocoding and forecast | 6 |
| Lyrics | out, HTTPS GET, JSON back | LRCLIB | 7 |
| GIF search | out, HTTPS GET, JSON back | GIPHY | 8.3 |
| GIF links and GIF files | in (chat), out (download) | GIPHY and Tenor picture servers | 8 |
| AI tool logs | in, files, read only | Claude Code, Codex, Gemini CLI, Antigravity, GitHub Copilot CLI, Pi | 9.1 to 9.8 |
| AI tool sign-ins | in, files, read only | Claude Code, GitHub Copilot editor plugins, Cursor | 9.9 to 9.11 |
| AI usage services | out, HTTPS | Anthropic, GitHub, Cursor | 9.9 to 9.11 |
| Antigravity quota | out, HTTP on `127.0.0.1`; or a started program | the Antigravity desktop app; the program `agy` | 9.12, 9.13 |
| Handy | in, window events and files (Windows); out, program start | Handy (Windows and Linux) | 10 |

On Linux 2.10.1 reads nothing from Handy that says it is listening. How new Holm learns that there (the recording
streams of `handy` on the sound server) is `tools-outside.md`'s; it is no format of Handy's.

Old Holm writes none of these neighbours' files. The only bytes it writes towards a neighbour are the Focumon
replies (3.4), the HTTP requests of sections 3.6 and 6 to 10, the copy of an imported design (4.4) and the
command line of `agy` and Handy (9.13, 10.3). New Holm must write exactly these, except where a section states a
difference (the user agent of 2.1).

## 2. Shared rules

### 2.1 Outgoing HTTPS

Every request below goes through the guarded web client, is a single request (no retry inside one attempt), refuses
redirects unless the section says otherwise, and reads the answer only up to the size limit; a larger answer, or one
whose `Content-Length` says it is larger, is a failure. An answer that is not 2xx is a failure unless the section
says otherwise. The time limit covers the whole attempt, from the request to the last byte of the body; for a GIF
picture it covers all redirects together (`chat.md` F2).

Besides `Host`, and `Content-Length` where there is a body, a request carries only the headers this file names for
it: no `Accept` unless named, no `Accept-Encoding`, and no automatic `User-Agent` of the HTTP library. Answers are
not decompressed; the size limit counts the body bytes as received.

| Service | Method and address | Time limit | Answer limit | `User-Agent` and other fixed headers |
| --- | --- | --- | --- | --- |
| Focumon picture | GET, the picture address (3.6) | 8 s | 512 KiB | no `User-Agent`: the HTTP library's default is switched off |
| Open-Meteo geocoding | GET (6.1) | 15 s | 512 KiB | `Holm (+https://github.com/ademerci/Holm)` |
| Open-Meteo forecast | GET (6.2) | 15 s | 512 KiB | the same |
| LRCLIB | GET (7.1) | 8 s | 512 KiB | the same |
| GIPHY search | GET (8.3) | 12 s | 4 MiB | `Holm-Chat/1` |
| GIF picture | GET (8.2), up to 3 redirects | 25 s | 10 MiB | `Holm-Chat/1` |
| Anthropic usage | GET (9.9) | 15 s | 256 KiB | `Holm/1.0.0`; `anthropic-beta: oauth-2025-04-20` |
| GitHub Copilot | GET (9.10) | 15 s | 256 KiB | `Holm/1.0.0`; `Accept: application/json`; `X-GitHub-Api-Version: 2025-04-01` |
| Cursor | POST and GET (9.11) | 15 s | 256 KiB | `Holm/1.0.0` |
| Antigravity desktop | POST on `127.0.0.1` (9.12) over the `Antigravity` connection of `dialler.md`: no TLS, no proxy, no cookies | 4 s for all descriptors together | 128 KiB | none |

`Holm/1.0.0` is what every 2.10.1 sends to Anthropic, GitHub and Cursor: the library that holds these readers carries
no version of its own (derived from the build files, not observed). New Holm sends `Holm/<version>` with its own
three-part version to all three (AI-005). This is a proposal (`ai-usage.md`, conflict 1); open point 3 only
checks what 2.10.1 sends.

Address texts below are written as old Holm builds them: parameter values are escaped with RFC 3986 percent
encoding of UTF-8 (unreserved `A-Z a-z 0-9 - . _ ~` stay, everything else becomes `%XX` with capital hex digits,
so a space is `%20` and `/` is `%2F`). Section 6 to 8 vectors show it.

### 2.2 The document reader

1. Syntax as `formats-basics.md` section 5 items 1 and 2: one value, no comments, no comma at the end, at most 64
   nested objects and arrays. Two readers differ: the design reader (section 4) allows comments (`//` and `/* */`)
   and a comma at the end, at most 8 levels; the Focumon reader (section 3) allows at most 4 levels. A level is one
   object or array; a plain value inside the deepest one adds none (vectors FO11, DE17).
2. Member names are compared case-sensitively. When a name appears twice, the **last** one is found (vector ND1).
3. Each reader checks the JSON kind of a member before it takes it. **Unless a section says otherwise**, a member of
   the wrong kind counts as missing; where an object is needed and something else stands there, all its members are
   missing; a list item of the wrong kind is skipped; none of this fails the line or the document. A text that is read
   and holds a lone surrogate escape (`\ud800`) is of the wrong kind; a member whose name holds one matches no name and is ignored.
   New Holm reads all JSON of this file with its own small reader of these rules: a library reader that refuses
   comments or a number such as `1e400` does not do (vectors DE1, DE22).
4. A whole number is taken where the section says *whole*: a JSON number without fraction or exponent that fits a
   32-bit (*int*) or 64-bit (*long*) signed integer. `6.0` is not whole. A *number* is any JSON number read as a
   64-bit float; a number beyond the float range reads as infinity (vector FO14 shows where that is refused).
5. A *time text* is read by the .NET rule "parse with invariant culture, assume UTC when no offset is given, convert
   to UTC". New Holm takes: RFC 3339 with `Z` or an offset, the same without an offset (UTC), with 0 to 7
   decimals, and a date alone (`2027-01-15` is midnight UTC). `t`, `z` and a space in place of `T` are taken, as are
   hours and minutes without seconds, more than 7 decimals (rounded to 7), offsets written `+0100` or `+01`, and white
   space (`char::is_whitespace`) at both ends (*computed*). A date alone may carry `Z` or an offset. An offset is at
   most 14:00 either way. A result outside the years 1 to 9999, after the offset or the rounding, is not a time. Any
   other text is not a time; if the table of open point 4
   shows that 2.10.1 takes a further form a neighbour sends, it is added here.
6. **Network bodies** of Open-Meteo, LRCLIB, GIPHY, Anthropic, GitHub and Cursor, and the body of a Focumon request,
   are turned into a text before they are parsed, every bad UTF-8 sequence becoming U+FFFD (the exception of
   `formats-basics.md` 2.2); a byte order mark at the start makes them refused (vector J18). The Antigravity desktop
   answer, the lines of a log, the sign-in files, `cli-config.json` and the Antigravity descriptor are read from their
   bytes by the default of `formats-basics.md` 2.2; a byte order mark at the start of one of these files makes it
   unreadable (in a log read line by line it spoils only the line it stands before, which is then not JSON). Cursor's
   `Local State` and the middle part of its token are read from their bytes in the same way. In all of these, a text
   holding a bad UTF-8 byte is of the wrong kind and a member name holding one matches no name (item 3); the rest of
   the line or file is read. **Imported designs,
   authenticator files, a Gemini `.json` log, Handy's `settings_store.json` and the output of `agy`** are decoded by their byte order mark
   (UTF-8, UTF-16 LE or BE, UTF-32 LE or BE; UTF-32 is more than DSN-007 names), else as UTF-8; damaged bytes become
   U+FFFD.

| ID | Input | Result (*computed*) |
| --- | --- | --- |
| ND1 | `{"a":1,"a":2}`, member `a` | 2 |
| ND2 | `{"a":1}`, member `A` | missing |

### 2.3 Address normalisation

Used for the Focumon picture address (3.6) and GIF links (8.1). The address is parsed as an absolute address; its
*normalised* form is:

1. scheme and host in ASCII small letters; a port `:443` removed; a trailing `.` of the host stays; an empty user part
   (`@` directly before the host) stays;
2. an empty path becomes `/`; in the path `\` becomes `/`; then the segments `.` and `..` (also written `%2e`) are
   resolved, `..` never above the root; empty segments stay (`a//b/.` gives `a//b/`);
3. in path, query and fragment: every control character (00-1F, 7F), every non-ASCII character, the space, and `"` `<` `>` `^` `` ` `` `{` `|` `}` become
   `%XX` of their UTF-8 bytes, capital hex; in query and fragment `\` becomes `%5C`; dot segments there stay;
4. a `%` not followed by two hex digits becomes `%25`;
5. an escape of an unreserved ASCII character (`A-Z a-z 0-9 - . _ ~`) is decoded; escapes that together form a valid
   UTF-8 non-ASCII character other than U+FFFD are rewritten with capital hex; every other escape stays as written
   (`%2f` stays `%2f`, `%ff` stays `%ff`).

A host with any non-ASCII character is in no list of this file (no conversion of full-width letters or other dots).
The checks of 3.6 and 8.1 compare the host with fixed names, so any other odd form (an IP address, a percent escape, a
character other than ASCII letters, digits, `-`, `.`, `_`) or an address that does not parse is simply refused.
An `https` address parses only if it is the scheme (any case), `://`, optionally `@` (the empty user part of step 1), the host, then optionally `:` and a port, then
`/`, `?`, `#` or the end. So `https:\\host`, `https:/host`, `https:host`, `https:///host`, `//host`, a `\` or a tab
directly in or after the host, and `..` at the end of the host are refused. A port is ASCII digits of a value up to
65535 (leading zeros allowed); an empty port means the default. All of 2.3 applies to the `otpauth` path of 5.4 too
(vector UR7).
As in .NET, white space (09, 0A, 0D, 20) at both ends of an address is ignored by the parser.

| ID | Input | Normalised (*computed*, .NET 10) |
| --- | --- | --- |
| UR1 | `https://MEDIA.GIPHY.COM./A.gif?q=ü#f%41` | `https://media.giphy.com./A.gif?q=%C3%BC#fA` |
| UR2 | `https://media.giphy.com/a/./b/../c.gif`, `…/a\b.gif` | `…/a/c.gif`, `…/a/b.gif` |
| UR3 | `https://media.giphy.com/%c3%bc%41%2f%2F%20\|{}.gif` | `…/%C3%BCA%2f%2F%20%7C%7B%7D.gif` |
| UR4 | `https://media.giphy.com/%zz%4.gif`, `…/%2e%2e/x.gif` | `…/%25zz%254.gif`, `…/x.gif` |
| UR5 | `HTTPS://media.giphy.com:443`, `…/a?b/../c\d` | `https://media.giphy.com/`, `…/a?b/../c%5Cd` |
| UR6 | `…/%e2%80%ae%ef%bf%bd.gif`, `…/%ff%c3%28.gif` | `…/%E2%80%AE%ef%bf%bd.gif`, unchanged |
| UR7 | `otpauth://totp/a\b`, `otpauth://totp/x/%2e%2e/y`, `otpauth://totp/A%c3%bc%ff%41 b` | paths `/a/b`, `/y`, `/A%C3%BC%ffA%20b` |

## 3. Focumon

### 3.1 Who

The extension "Focumon for Holm" 1.0.13 (Manifest V3, Chromium browsers; Holm also accepts the Firefox origin) reads
the Focumon page once a second and on every change of the page, and sends a status only when its JSON text differs
from the last one sent, plus a `gone` status when the page is closed. Old and new Holm listen; nobody else is meant
to reach the port. The extension is not changed by the rewrite (SRV-017).

### 3.2 The request the extension sends

One HTTP/1.1 request per status, from the extension's background worker:

| Part | Value |
| --- | --- |
| Request line | `POST /focumon HTTP/1.1` |
| `Host` | `127.0.0.1:47631` (the browser writes it) |
| `Origin` | `chrome-extension://<id>` (Chromium) or `moz-extension://<id>` (Firefox), written by the browser |
| `Content-Type` | `application/json` (not checked by Holm) |
| `X-Holm-Focumon` | `1` |
| `Content-Length` | length of the body in bytes |
| Body | the status JSON, UTF-8, as the browser's `JSON.stringify` writes it (no spaces) |

The status JSON (reader depth at most 4):

| Member | Kind | Values | Meaning |
| --- | --- | --- | --- |
| `v` | whole number (*int*) | must be `1` | format version |
| `phase` | text | `focus`, `break`, `idle`, `gone` (exact case) | `gone`: the page closed or no timer runs |
| `down` | boolean | only the literal `true` counts as true; anything else, or missing, is false | the clock counts down |
| `seconds` | number | 0 to 86400 inclusive; needed for `focus` and `break`, ignored otherwise | time left (down) or time run (up) |
| `monster` | text | any; cleaned (3.5) | the monster's name |
| `image` | text | a picture address; checked (3.6) | the monster's picture |

Version 1.0.13 sends `{"v":1,"phase":"gone"}` and, during a session,
`{"v":1,"phase":"focus"|"break","down":false,"seconds":<n>,"monster":"<name>","image":"<url>"|null}`. It never sends
`idle` and never `down: true`, but Holm takes both.

### 3.3 Reading, in this order

Holm listens on TCP `127.0.0.1` port **47631** only (never on another address), with a queue of 8. If the port is
taken, the listener is off until the next start or until `Focumon` is switched off and on (TLB-024). At most 8
connections are served at once; a 9th is closed at once without an answer. Each connection has **5 s** from accept
to the end of the reply; when they run out, the connection is closed (an answer may not be sent). One request per
connection; after the reply the connection is closed.

1. **Head.** Bytes are read until `0D 0A 0D 0A`. The four bytes must end within the first 8192 bytes received;
   otherwise, or if the peer closes first, the answer is 400. The head is decoded as Latin-1. Bytes after the head
   that arrived with it are the start of the body.
2. **Request line.** The head is split at `0D 0A`. The first line split at single spaces must give exactly three
   parts, and the third must start with `HTTP/1.` (vector FO-H9: `HTTP/2` gives 400).
3. **Header lines.** Each further line with a colon at position 1 or later: name = text before the first colon,
   value = text after it, both with white space (in this Latin-1 text 09-0D, 20, 85, A0) trimmed at both ends. Names are compared without regard to letter
   case; values exactly. A later line of the same name replaces an earlier one. Lines without a colon are ignored.
   `Content-Length` must be one or more ASCII digits and fit a signed 32-bit integer; else it counts as malformed.
4. **Judgement**, first failing check wins:
   1. request line bad: 400;
   2. method not exactly `POST` (case-sensitive): 405;
   3. target not exactly `/focumon` (no query): 403;
   4. `Host` not exactly `127.0.0.1:47631` or `localhost:47631` (case-sensitive): 403;
   5. `Origin` missing, or not starting with `chrome-extension://` or `moz-extension://`: 403;
   6. `X-Holm-Focumon` missing or not exactly `1`: 403;
   7. `Content-Length` missing or malformed: 400;
   8. `Content-Length` over 4096: 413.
5. **Body.** Exactly `Content-Length` bytes; further bytes are ignored. If the peer closes before all have come: 400.
6. **Status.** The body decoded as UTF-8 is read with the Focumon reader:
   1. not JSON, deeper than 4, or root not an object: 400;
   2. `v` missing, not a number, not a whole number or not 1: 400 (`1.0` is refused, vector FO5);
   3. `phase` missing or not a text: 400; `gone`: the status is *gone* (no further checks); any other value than
      `focus`, `break`, `idle`: 400;
   4. for `focus` and `break`: `seconds` missing, not a number, below 0 or above 86400: 400 (fractions are kept,
      `1e3` is 1000, `-0` is 0);
   5. `monster` and `image` of a wrong kind count as missing.
7. A status is applied; a *gone* status ends the display. Both are answered 204.

What Holm keeps from a status, with *now* the time it arrived: phase; `down`; the anchor = now + seconds when counting
down, now − seconds when counting up (for `idle`, now); the cleaned name; the checked picture address or none; the
arrival time. The clock shown is anchor − now (down) or now − anchor (up), never below 0. A status older than
**150 s** is stale and no longer shown (TLB-023).

### 3.4 Writing: the reply

Every reply is exactly these bytes, Latin-1, with an empty body, then the connection is closed:

`HTTP/1.1 <code> <reason>` CR LF `Content-Length: 0` CR LF `Cache-Control: no-store` CR LF `Connection: close`
CR LF CR LF

| Code | Reason |
| --- | --- |
| 204 | `No Content` |
| 400 | `Bad Request` |
| 403 | `Forbidden` |
| 405 | `Method Not Allowed` |
| 413 | `Payload Too Large` |

### 3.5 The monster's name

Every control character (00-1F, 7F-9F) becomes a space; the text is split at spaces (only 0020), every part is
trimmed of white space, parts that are then empty are dropped, and the parts are joined with one space. New Holm also
treats U+2028 and U+2029 like a control character (TLB-023, "cleaned of line breaks"; 2.10.1 keeps them inside a part). A result longer than 40
*units* is cut to 40 units and trimmed at the end. Missing or blank gives the empty text (TLB-023 then shows the
first letter or "Focumon"). New Holm must cut so that no lone surrogate is left: if unit 40 is the first half of a
pair, it cuts at 39.

### 3.6 The picture address

Taken only if all of this holds, else the picture is dropped and the rest of the status still counts (TLB-025):

1. not blank, at most 300 units;
2. contains none of `?`, `#`, `\`, `..`, and not `%2e` in any letter case;
3. an absolute `https` address on the default port (443 or none), without user name (an empty user part, 2.3 step 1,
   is taken); white space at both ends counts for the length of step 1 and is then ignored (2.3);
4. host `focumon.com` or ending in `.focumon.com`, any letter case;
5. normalised path (2.3) starting with `/assets/focumon/mini/` or `/assets/focumon/battle/`, any letter
   case, and ending in `.png`, `.webp` or `.gif`, any letter case.

The address requested is the normalised one (2.3).
One GET (2.1), no redirects; the answer must be 2xx and at most 512 KiB, and the final address must pass the same
checks. The picture is decoded only if no side is above 1024 pixels (TLB-025; decoding rules are `holm-media`'s). New Holm
must draw all three kinds, PNG, GIF and WebP, chosen by the file's first bytes, not by the extension; of an animated
file the first picture is enough.

### 3.7 Vectors (*computed*, 2.10.1's reading functions run unchanged; now = 2026-12-27 10:00:00 UTC)

| ID | Body | Result |
| --- | --- | --- |
| FO1 | `{"v":1,"phase":"focus","down":false,"seconds":1500,"monster":"Breeze","image":"https://www.focumon.com/assets/focumon/mini/breeze.png"}` | focus, up, anchor 09:35:00, name `Breeze`, picture kept |
| FO2 | `{"v":1,"phase":"break","down":true,"seconds":300.5,"monster":" A\u0007B ","image":"https://evil.example/x.png"}` | break, down, anchor 10:05:00.500, name `A B`, no picture |
| FO3 | `{"v":1,"phase":"idle"}` | idle, name empty |
| FO4 | `{"v":1,"phase":"gone"}` | gone, 204 |
| FO5 | `{"v":1.0,"phase":"focus","seconds":1}` | 400 |
| FO6 | `{"v":2,"phase":"focus","seconds":1}` | 400 |
| FO7 | `{"v":1,"phase":"focus"}` | 400 |
| FO8 | `{"v":1,"phase":"focus","seconds":86401}` | 400 |
| FO9 | `{"v":1,"phase":"focus","seconds":"5"}` | 400 |
| FO10 | `{"v":1,"phase":"Focus","seconds":5}` | 400 |
| FO11 | `{"v":1,"phase":"focus","seconds":5,"x":{"a":{"b":{}}}}` (4 levels) | focus, anchor 09:59:55 |
| FO12 | `{"a":{"b":{"c":{"d":{}}}}}` (5 levels) | 400 |
| FO13 | `{"v":1,"phase":"focus","seconds":1e3}` | focus, anchor 09:43:20 |
| FO14 | `{"v":1,"phase":"focus","seconds":1e400}` | 400 |
| FO15 | name of 39 × `a`, a space, `bcd` | name is the 39 `a` (cut at 40 units, trimmed) |

Picture addresses:

| ID | Address | Result |
| --- | --- | --- |
| FO-I1 | `https://www.focumon.com/assets/focumon/battle/x.GIF` | taken as is |
| FO-I2 | `https://cdn.focumon.com/assets/focumon/mini/a.webp` | taken |
| FO-I3 | `https://WWW.Focumon.com/assets/focumon/mini/Owl.PNG` | requested as `https://www.focumon.com/assets/focumon/mini/Owl.PNG` |
| FO-I4 | `.../mini/../a.png`, `.../mini/a.png?x=1`, `.../mini/%2E%2E/a.png` | dropped |
| FO-I5 | `https://www.focumon.com/assets/focumon/logo.png` | dropped (folder) |
| FO-I6 | `http://…`, `:8443`, `https://u@www.focumon.com/…`, `.jpg` | dropped |
| FO-I7 | `https://focumon.com.evil.example/assets/focumon/mini/a.png` | dropped (host) |

Heads (each line ended by CR LF; the body is not part of the check):

| ID | Head | Answer |
| --- | --- | --- |
| FO-H1 | `POST /focumon HTTP/1.1`, `Host: 127.0.0.1:47631`, `Origin: chrome-extension://abc`, `X-Holm-Focumon: 1`, `Content-Length: 20` | allowed |
| FO-H2 | as H1 with `Origin: https://www.focumon.com` | 403 |
| FO-H3 | `OPTIONS /focumon HTTP/1.1`, `Host: 127.0.0.1:47631` | 405 |
| FO-H4 | as H1 with `moz-extension://abc` and no `Content-Length` | 400 |
| FO-H5 | as H4 with `Content-Length: +5` | 400 |
| FO-H6 | as H4 with `Content-Length: 4097` | 413 |
| FO-H7 | as H4 with `Host: LOCALHOST:47631` and length 5 | 403 |
| FO-H8 | `POST /focumon?x HTTP/1.1` with otherwise good headers | 403 |
| FO-H9 | `POST /focumon HTTP/2` | 400 |
| FO-H10 | `post /focumon HTTP/1.1` | 405 |
| FO-H11 | `host:   localhost:47631  `, `origin:chrome-extension://`, `x-holm-focumon: 1`, `content-length: 05` | allowed, length 5 |

## 4. Imported designs

### 4.1 Who

A design file is a small JSON object written by a person or an AI. Old and new Holm read it at import (*Import a
design…*, DSN-007) and from the folder `designs/` in the data folder (when, 4.4). Old Holm writes the file's
text unchanged into that folder; nothing else writes it.

### 4.2 Layout

Read with the design reader (2.2: comments and a comma at the end allowed, at most 8 levels, names case-sensitive,
unknown members ignored). The root must be an object.

| Member | Kind | Allowed | When wrong | When missing |
| --- | --- | --- | --- | --- |
| `name` | text | cleaned (4.5) to at most 40 units, not blank | refused | refused |
| `description` | text | cleaned to at most 80 units; blank after cleaning gives `Imported` | `Imported` | `Imported` |
| `base` | text | one of the 25 ids below, exact spelling | unknown text refused; other kind: `classic` | `classic` |
| `layout` | text | `classic`, `instrument` | unknown text refused; other kind: as base | as base |
| `font` | text | `sans`, `mono`, `serif`, `plex`, `spectral` | as `layout` | as base |
| `fillKind` | text | `vertical`, `diagonal`, `conic` | as `layout` | as base |
| `fill` | colour text, or a list | a list: its first 8 items, each a colour text | any bad item among the first 8, or another kind, refused; an empty list: as base | as base |
| `ink`, `accent`, `panel`, `sidebar`, `edge`, `shadow` | colour text | 4.3 | refused, also `null` | as base |
| `toggle`, `card`, `cardStrong`, `hover`, `selected`, `line`, `windowEdge`, `dim`, `faint` | colour text | 4.3 | refused, also `null` | as base (may be *none*) |
| `edgeWidth` | number | clamped to 0..4 | as base | as base |
| `corners` | number | clamped to 0..30 | as base | as base |
| `coverShade` | number | clamped to 0.2..1.5 | as base | as base |
| `coverColors`, `glow`, `glass`, `caps` | boolean | | as base | as base |

`accent` is always made opaque (alpha set to FF). A built-in design has a fill kind too: `vertical` unless `look.md` gives another. A fill of one colour paints plain,
whatever the kind; a fill of two or more colours follows the kind. So two colours on the base `classic` without
`fillKind` give a vertical gradient, with evenly spread colour positions. The lengths "40" and "80" of this section and
"characters" in DSN-007 and TLB-018 are units.

Built-in ids, in this order: `classic`, `festive`, `instrument`,
`frosted`, `neon`, `paper`, `terminal`, `brutalist`, `aurora`, `liquid`, `material`, `mica`, `dotmatrix`,
`hardware`, `aero`, `retro98`, `pocket`, `album`, `blueprint`, `matcha`, `kiln`, `nocturne`, `signalbox`,
`marginnotes`, `commanddeck`. Their values are `look.md`'s; a member a file leaves out is taken from the base as it
is in the running Holm, at every start (DSN-007).

### 4.3 Colour text

`#` followed by 3, 6 or 8 hex digits, either case: the text must have exactly 4, 7 or 9 units and start with `#`.
`#RGB` gives `FF RR GG BB` with each digit doubled; `#RRGGBB` gives alpha FF; `#AARRGGBB` is taken as written.
The digits are read by .NET's hex number rule, which also takes leading and trailing white space (09-0D, 20) but no
sign and no `0x`; so `# FF` (four units) reads as `#0FF`. New Holm must read exactly this, because the same rule
reads `AccentColor` in `settings.json` (an empty or bad accent means *the design's own accent*, and a good one
replaces the accent and clears `toggle`). In all three forms the digits left after that white space are parsed as
**one number**, which is then split by the form: `#  FFFF` (seven units) is alpha FF, then `00 FF FF`.

| ID | Text | Result (*computed*) |
| --- | --- | --- |
| CO1 | `#FFF`, `#fff` | FFFFFFFF |
| CO2 | `#1E1E20` | FF1E1E20 |
| CO3 | `#CC1E1E20` | CC1E1E20 |
| CO4 | `# FF`, `#FF ` | FF00FFFF |
| CO5 | `#  F` | FF0000FF |
| CO6 | `#+FF`, `#0x1`, `#GGG`, `#12345`, `blue` | refused |

### 4.4 Reading, in this order

The reasons are shown in the user's language (DSN-007); the English texts below are the ones to translate.

1. **File** (import): a link, a missing file or a blank path: "Holm couldn't read the file."; more than 65,536 bytes:
   "The file is too big for a design (64 KB at most)."; a read error: "Holm couldn't read the file: " and the error.
2. **Text**: decoded as in 2.2 item 6.
3. **JSON**: not readable by the design reader: "This isn't valid JSON: " and a reason. 2.10.1 appends the .NET
   parser's message; new Holm appends its own short reason in English, not translated (the prefix is translated).
4. **Root** not an object: "A design is a JSON object: { \"name\": \"…\", … }." (with real quotes and the ellipsis U+2026).
5. **Name** missing, not a text, or blank after cleaning: "The design needs a \"name\"."
6. **Base** a text that is not a built-in id: "\"base\" must be one of: " and the 25 ids joined by `, `, then ".".
7. **Members**: all are read; the first one that is wrong (table 4.2, "refused") is named in this order: `fill`,
   `layout`, `fillKind`, `edge`, `ink`, `accent`, `toggle`, `panel`, `sidebar`, `card`, `cardStrong`, `hover`,
   `selected`, `line`, `windowEdge`, `dim`, `faint`, `shadow`, `font`. Text:
   "\"<member>\" isn't valid. Colours look like \"#1E1E20\" or \"#CC1E1E20\"." (also for `layout`, `font` and
   `fillKind`, as 2.10.1 writes it).
8. **Readability**, in this order: ink alpha below CC: "\"ink\" is too transparent to read."; panel alpha below 80
   (with `glass` true: below 40): "\"panel\" is too transparent to read."; any fill colour with alpha below 80:
   "\"fill\" is too transparent to read."; contrast of ink against panel below 2.5: "\"ink\" and \"panel\" are too
   alike to read." Contrast is the WCAG ratio (L1 + 0.05) / (L2 + 0.05) of the relative luminances, alpha ignored,
   each channel c/255 linearised as c/12.92 up to 0.03928, else ((c + 0.055)/1.055)^2.4, weights 0.2126, 0.7152,
   0.0722.

**Writing at import.** After all checks pass, the file's text is written unchanged (the decoded text, as UTF-8
without byte order mark) into the folder `designs/` of the data folder, a private file in a private folder
(`formats-files.md`). If that UTF-8 text is longer than 65,536 bytes (a UTF-16 file or damaged bytes can grow), new
Holm refuses with "The file is too big for a design (64 KB at most)." and writes nothing, since the next start would
skip it. The target is `designs/<id>.json`. New Holm asks first (DSN-007) if a loaded design has this id or the target
exists; on "yes" it writes into the file of the first loaded design with this id, else into the target, so that no
older file of the same id shadows the new one. A target that is a link is never written through; that and any other
failed write change nothing, and `look.md` shows "Holm couldn't save the design."

**Loading the folder** happens at start only if the saved `Design` starts with `custom-` (that exact case), and when
the Design page is first opened (`look.md`). The
folder is skipped if it is a link. Its `*.json` files (the pattern matches without regard to case on Windows and with it on Linux) are taken in the order of their names compared unit by unit
without regard to letter case (ordinal: each unit is upper-cased on its own by the invariant rule, no full case mapping). A file that is a link or larger than 65,536 bytes is
skipped; a file that is refused by 4.4 is skipped. At most 128 files are looked at and at most 64 designs loaded; a file whose id is already loaded is loaded too and
counts.
The chosen design is the first, among built-in then loaded designs, whose id equals the saved `Design` without regard
to letter case; none gives `classic`.

### 4.5 Name, description and id

Cleaning (name 40, description 80): blank gives *none*. Every unit that is a control character or of the category Cf
(format) is removed, *per unit*; units are kept until the count reaches the limit; the result is trimmed of white
space; an empty result is *none*. This is **not** `formats-basics.md` 7.3: it counts units, not characters, and it
removes U+200D too. New Holm must not keep a lone first half of a surrogate pair at the cut.

The id is `custom-` followed by the slug of the cleaned name: every unit is mapped to its small letter by the invariant
single-unit rule (of all non-ASCII units only U+212A, the Kelvin sign, lands in `a-z`, as `k`; U+0130 stays and so
becomes `-`; do not use a full lower-casing), then every
unit outside `a-z` and `0-9` replaced by `-`, then `-` trimmed from both ends; an empty slug gives `design`.

### 4.6 Vectors (*computed*, 2.10.1's reading function run unchanged)

| ID | File text | Result |
| --- | --- | --- |
| DE1 | `{"name":"Ocean Night!","base":"instrument","corners":99,"edgeWidth":-3,"unknown":1,}` | `custom-ocean-night`, instrument layout, corners 30, edge width 0, accent FFF2F2F2 |
| DE2 | `{"name":"x","accent":"blue"}` | "\"accent\" isn't valid. …" |
| DE3 | `{"name":"x","font":"Comic Sans"}` | "\"font\" isn't valid. …" |
| DE4 | `{"name":"x","base":"nope"}` | "\"base\" must be one of: classic, festive, …, commanddeck." |
| DE5 | `{"base":"paper"}`, `{"name":"  "}` | "The design needs a \"name\"." |
| DE6 | `[1,2]` | "A design is a JSON object: …" |
| DE7 | `{"name":"x","ink":"#1E1E20"}` | "\"ink\" and \"panel\" are too alike to read." |
| DE8 | `{"name":"x","ink":"#80FFFFFF"}` | "\"ink\" is too transparent to read." |
| DE9 | `{"name":"x","fill":["#7F000000"]}` | "\"fill\" is too transparent to read." |
| DE10 | `{"name":"x","panel":"#7F1E1E20"}` | "\"panel\" is too transparent to read." |
| DE11 | `{"name":"x","glass":true,"panel":"#401E1E20"}` | `custom-x`, taken |
| DE12 | `// c` LF `{"name":"x","toggle":null}` | "\"toggle\" isn't valid. …" |
| DE13 | `{"name":"x","fill":[]}` | taken, fill of classic (FF000000) |
| DE14 | `{"name":"x","fill":"#123","fillKind":7,"caps":"yes","coverShade":0}` | fill FF112233, kind `vertical`, caps false, shade 0.2 |
| DE15 | `{"name":"日本"}` | id `custom-design` |
| DE16 | name of 60 × `a` | name and slug of 40 × `a` |
| DE17 | `{"name":"x","a":{"b":{"c":{"d":{"e":{"f":{"g":{"h":1}}}}}}}}` (8 levels) | taken |
| DE18 | `{"name":"\u200FMy\u0007 Theme \uD83D\uDE00"}` | name `My Theme` U+1F600 (11 units), id `custom-my-theme` |
| DE19 | `{"name":"x","fill":["#123",5]}` | "\"fill\" isn't valid. …" |
| DE20 | `{"name":"x","layout":"Instrument"}` | "\"layout\" isn't valid. …" |
| DE21 | `{"name":"x","accent":"#80ff0000"}` | accent FFFF0000 |
| DE22 | `{"name":"x","corners":1e400}` | corners 30 |
| DE23 | text that starts with U+FEFF given as a text (not as file bytes) | "This isn't valid JSON: …" |
| DE24 | `Mÿ Désign 2!` as name | id `custom-m--d-sign-2` |
| DE25 | contrast of FFFFFFFF on FA1E1E20 | 16.6433; FF777777 on FF888888: 1.2633 |

## 5. Two-factor setup keys and codes

The store `totp.json` (`HOLMTOTP1.` sealing) is in `formats-files.md`. This section covers what comes in from
outside and the codes that go out.

### 5.1 Secret text and Base32

*Normalising a secret*: blank gives the empty text. Unit by unit: white space (`char::is_whitespace`), `-` and `=` are
dropped; every other unit is upper-cased by the .NET invariant single-unit rule and must then be one of
`ABCDEFGHIJKLMNOPQRSTUVWXYZ234567`, else the whole result is the empty text. The invariant rule maps `a-z` to `A-Z`
and, of all other BMP units, only U+017F (long s) into the alphabet (to `S`, exhaustive scan, *computed*). It does
**not** map U+0131 (dotless i) to `I` and does not expand `ß`: new Holm must not use Rust's full upper-casing there.

*Decoding*: the normalised text must have at least 8 units; output length = floor(n × 5 / 8) bytes; bits are taken
most significant first; leftover bits at the end are ignored (they need not be zero). This differs from
`formats-basics.md` 6.5. *Encoding*: the same alphabet, no padding, the last group filled with zero bits.

### 5.2 Codes (RFC 6238, out)

Counter = floor(unix seconds / period), as 8 bytes big-endian. HMAC with SHA-1, SHA-256 or SHA-512 over the counter,
key = the decoded secret. Offset = low 4 bits of the last byte; value = the 4 bytes from the offset, big-endian, top
bit cleared; code = value mod 10^digits, written with leading zeros. The next code uses counter + 1. Seconds left =
period − (unix seconds mod period). Codes are made only for entries that pass the checks of 5.3; a stored entry that
breaks one is not shown (`formats-files.md` section 8), so no default stands in for a bad value. Display: 6 digits `123 456`, 8 digits
`1234 5678`, 7 digits without a gap (TLB-016).

| ID | Key (ASCII) | Time | Algorithm, digits | Code (*computed*) |
| --- | --- | --- | --- | --- |
| TO1 | `12345678901234567890` (Base32 `GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ`) | 59 | SHA1, 8 | `94287082` |
| TO2 | the same | 1111111109 | SHA1, 8 | `07081804` |
| TO3 | the same | 59 | SHA1, 6 | `287082` |
| TO4 | `12345678901234567890123456789012` | 59 | SHA256, 8 | `46119246` |
| TO5 | `1234567890123456789012345678901234567890123456789012345678901234` | 59 | SHA512, 8 | `90693936` |
| TO6 | bytes `66`; `66 6F` | | Base32 encoding | `MY`; `MZXQ` |

### 5.3 Entry and its checks

An entry has: title, account (or none), secret (normalised), digits, period, algorithm (`SHA1`, `SHA256`, `SHA512`).
Titles and accounts are counted in units. Valid parameters: digits 6, 7 or 8; period 5..300; one of the three algorithms. Before an entry is kept, the store
also requires a secret of 8 to 256 units that decodes; it upper-cases and trims the algorithm; the title becomes the
trimmed title, else the trimmed account, else `Authenticator`, cut to 80 units; the account trimmed and cut to 120
units, blank gives none (TLB-018). New Holm cuts without leaving a lone surrogate half.

### 5.4 `otpauth://` link

1. Trimmed, it must be `otpauth://` (any case), optionally a user part ending in `@`, the host `totp` (any case, no
   trailing `.`), optionally `:` and a port 0 to 65535, then `/`, `?`, `#` or the end (*computed*, .NET 10). User part
   and port are ignored. Without `//`, or with `\` in its place, it is refused.
2. Query: the part after `?` up to `#`, split at `&`; empty parts and parts whose `=` is missing or first are
   skipped; name and value are percent-decoded (`+` stays a plus); names are compared without regard to letter case;
   a later name replaces an earlier one. A part with an empty value counts: `algorithm=` is then invalid (refused),
   `digits=` and `period=` are not parsable (6 and 30).
3. `secret` must be present, normalise to at least 8 units and decode; else refused.
4. Label = the normalised path (2.3) without its leading `/`, percent-decoded. Percent-decoding in 5.4 and 5.5: an
   escape that is not two hex digits, or whose bytes are not valid UTF-8, stays as written. `issuer` = the query value, trimmed, if not blank.
   If the label has a `:`: issuer (if none yet) = the part before the first `:` trimmed, account = the part after it
   trimmed. Else, a label that is not blank is the issuer if there is none yet, otherwise the account.
5. `digits` and `period`: parsed by .NET's integer rule (leading and trailing white space and one leading `+` or `-`
   allowed); missing or not parsable gives 6 and 30. `algorithm`: upper-cased; missing gives `SHA1`. Parameters not
   valid (5.3): refused.
6. Title = the issuer if not blank, else the account if not blank, else `Authenticator`. Account = none if blank, or
   equal without regard to letter case to the issuer or to the title (TLB-018; 2.10.1 compares with the issuer only and
   keeps an account equal to a title that was taken from it).

### 5.5 Google Authenticator export (`otpauth-migration://`)

1. Trimmed, it must parse as an absolute address; its query is read as in 5.4; `data` must be present and not blank.
2. `data`: space and `-` become `+`, `_` becomes `/`, `=` is added up to a multiple of 4, then standard Base64
   (`formats-basics.md` 6.2). Not decodable: no entries.
3. The bytes are a protocol-buffers message. Varints are little-endian groups of 7 bits, at most 10 bytes; a varint
   that runs past the end stops the reading. Top level: field 1 with wire type 2 is one entry; every other field is
   skipped by its wire type, except the part numbers below (0 varint, 1 eight bytes, 2 length-delimited, 5 four bytes; any other wire type stops the
   reading). A length past the end stops the reading. Entries read before a stop are kept.
   **Part numbers** (not read by 2.10.1; for TLB-018's "which part of how many"): top-level field 3, a varint, is the
   number of QR codes of the export, and field 4, a varint, the index of this one, counted from 0 (absent means 0).
   New Holm names a part, as index + 1 of count, only if 2 <= count <= 1000 and index < count; else it says nothing
   about parts. Field numbers: open point 9.
4. Inside an entry: field 1 (bytes) secret, 2 (text, UTF-8, damaged bytes become U+FFFD) name, 3 (text) issuer,
   4 (varint) algorithm, 5 (varint) digits, 6 (varint) type; a field with the wrong wire type is skipped; a broken
   field drops this entry only. Varint values are taken as their low 32 bits read as a signed number. Defaults:
   algorithm 1, digits 1, type 2.
5. Taken only if type is 0 or 2, algorithm 0 to 3, digits 0 to 2, and the secret has at least 1 byte and encodes to at
   least 8 Base32 units. Algorithm 2 is SHA256, 3 SHA512, else SHA1; digits 2 is 8, else 6; period always 30.
6. Title = issuer trimmed if not blank; account = name trimmed if not blank. If the account has a `:`, the part before
   it trimmed becomes the title (if none yet) and the part after it trimmed the account. Title falls back to the
   account, then `Authenticator`; the account is none if equal to the title without regard to letter case.

### 5.6 Aegis and 2FAS exports

Read with the document reader (default depth 64).

- **Aegis**: the root object has `db` as an object with `entries` as a list. Each item must be an object; `type`, if
  a text, must equal `totp` without regard to case (missing or another kind counts as TOTP); `info` must be an
  object; `info.secret` normalised must have at least 8 units; `info.digits` and `info.period` are whole numbers
  (*int*), else 6 and 30; `info.algo` text trimmed and upper-cased, blank or not a text gives `SHA1`; parameters must
  be valid (5.3). Title = `issuer` trimmed, else `name` trimmed, else `Authenticator`; account = `name` trimmed, if
  not blank and not equal to the title or to `issuer` without regard to case (TLB-018; 2.10.1 compares `name` and
  `issuer` before trimming and never with the title). When `db` is an object with
  an `entries` list, the 2FAS form is not tried.
- **2FAS**: the root object has `services` as a list. Each item an object; `secret` normalised at least 8 units;
  `otp`, if an object: `tokenType`, if a non-empty text, must be `TOTP` without regard to case, else the item is
  skipped; `digits`, `period` as above; `algorithm` as Aegis' `algo`; `account` a text. Title = `name` trimmed if not
  empty, else the account untrimmed, else `Authenticator`; account = none if blank or equal to the title without
  regard to case. (5.3 then trims both.)
- Encrypted and packed files give no entries, and new Holm says so and asks for an unencrypted export (TLB-018),
  instead of "Couldn't recognize…". Such a file is: a chosen file whose first four bytes are `50 4B 03 04` (a ZIP,
  checked before the text is decoded); a JSON root object whose `db` is a text (Aegis); or a root object whose
  `servicesEncrypted` is a non-empty text (2FAS; this member name is not read by 2.10.1, open point 9).

### 5.7 Order for a typed text or a file (up to 4,000,000 units)

1. Blank or longer: nothing.
2. Trimmed text starting with `{` or `[`: the JSON exports (5.6). Entries found: done. A JSON root that 5.6 calls
   encrypted, pasted or from a file: no entries, the *encrypted* result, stop. Not JSON or none found: go on.
3. Split at CR and LF, empty lines dropped, each line trimmed: a line starting with `otpauth-migration://` (any case)
   adds its entries (5.5); one starting with `otpauth://` (any case) adds its entry (5.4). Entries found: done.
4. The whole text normalised (5.1): 16 to 128 units that decode give one entry titled `Authenticator`, with 6
   digits, 30 s, SHA1.

A title typed on the page replaces, trimmed and if not blank, the title of a single typed or scanned entry; it does not
count for several entries or for a file (TLB-018). A chosen file is at most 4,000,000 **bytes** (TLB-018), is decoded as
in 2.2 item 6 (a bad byte does not refuse it) and then goes through steps 1 to 4.

### 5.8 Text on the clipboard (TLB-019)

Trimmed; blank or longer than 8192 units: nothing. A list of several links is not offered: a text that starts like one
of the two links below and still holds a CR or LF gives nothing. Starting with `otpauth-migration://` (any case): 5.5, offered if
it gives entries. Starting with `otpauth://totp/` (any case): 5.4. Otherwise a bare key, taken as one entry with the
title `New 2FA Code` (6 digits, 30 s, SHA1). That English text is the title that is offered, **stored** and named by
"Added …"; adding the offer does not read the text again by 5.7, so `Authenticator` does not apply. Such a key is
offered only if all hold: no CR or LF; at most 96 units; normalised 16 to 64 units; the normalised text has at least one digit
and one letter, and at least 8 different units; the trimmed text is not a GUID; and either the text has a
space and every non-empty space-separated part has exactly 4 units, or it has no small letter (category Ll, per unit).
*A GUID* is one of: 32 hex digits; the form 8-4-4-4-12 with hyphens; that form in `{}` or in `()`; or
`{0x........,0x....,0x....,{0x..,0x..,0x..,0x..,0x..,0x..,0x..,0x..}}` (hex digits of either case).

### 5.9 Vectors (*computed*, 2.10.1's reading functions run unchanged)

| ID | Input | Result |
| --- | --- | --- |
| TO10 | `otpauth://totp/Mail:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub` | `GitHub`, `alice`, `JBSWY3DPEHPK3PXP`, 6, 30, SHA1 |
| TO11 | `otpauth://totp/ACME%20Co:john@example.com?secret=jbsw-y3dp-ehpk-3pxp&digits=8&period=60&algorithm=sha256` | `ACME Co`, `john@example.com`, 8, 60, SHA256 |
| TO12 | `otpauth://totp/:bob?secret=JBSWY3DPEHPK3PXP` | title `bob`; account `bob` in 2.10.1, none in new Holm (5.4 step 6) |
| TO13 | `otpauth://totp/Solo?secret=JBSWY3DPEHPK3PXP&digits=abc` | `Solo`, no account, 6 digits |
| TO14 | `otpauth://hotp/x?…`; `secret=JBSWY3D`; `digits=9`; `period=301`; `algorithm=MD5` | refused |
| TO15 | `otpauth://totp/x?SECRET=JBSWY3DPEHPK3PXP&issuer=a+b%2Bc` | title `a+b+c`, account `x` |
| TO16 | `otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=%2B7` | 7 digits |
| TO17 | `otpauth-migration://offline?data=CjYKCkhlbGxvId6tvu8SGUV4YW1wbGU6YWxpY2VAZXhhbXBsZS5jb20aB0V4YW1wbGUgASgBMAIQAQ%3D%3D` (bytes `0A360A0A48656C6C6F21DEADBEEF12194578616D706C653A616C696365406578616D706C652E636F6D1A074578616D706C652001280130021001`) | one entry: `Example`, `alice@example.com`, `JBSWY3DPEHPK3PXP`, 6, 30, SHA1 |
| TO18 | Aegis: `{"db":{"entries":[{"type":"totp","name":"alice","issuer":"Example","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA256","digits":8,"period":30}},{"type":"hotp","name":"h","info":{"secret":"JBSWY3DPEHPK3PXP"}},{"name":"n","info":{"secret":"GEZDGNBVGY3TQOJQ","digits":6.0}}]}}` | `Example`/`alice` 8 SHA256; title `n` 6 SHA1, account `n` in 2.10.1 and none in new Holm (5.6); the HOTP item left out |
| TO19 | 2FAS: `{"services":[{"name":"GitHub","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"alice","digits":6,"period":30,"algorithm":"SHA1","tokenType":"TOTP"}},{"name":"S","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"STEAM"}},{"name":"","secret":"GEZDGNBVGY3TQOJQ","otp":{"account":" bob "}}]}` | `GitHub`/`alice`; title ` bob ` (stored as `bob`) without account; STEAM left out |
| TO20 | clipboard `JBSW Y3DP EHPK 3PXP`; `jbsw y3dp ehpk 3pxp`; `ABCDEFGH23456777` | offered as the key in capitals |
| TO21 | clipboard `jbswy3dpehpk3pxp`; `password2345abcdefg`; `AAAAAAAAAAAAAAAA2` | nothing |
| TO22 | secret `jbsw` U+00A0 `y3dp=` U+0131 U+017F | empty (refused, because of U+0131) |

## 6. Weather (Open-Meteo)

No key and no account. Only these two addresses are asked.

### 6.1 Place search

`https://geocoding-api.open-meteo.com/v1/search?count=<n>&language=en&format=json&name=<escaped trimmed text>`,
with n = 5 for suggestions and 1 for Enter (clamped to 1..10). Answer, read with the document reader:

- A body that is not JSON is a failure. A number that reads as infinity (`1e400`) counts as of the wrong kind,
  here and in 6.2.
- The root must be an object (else failure); `results` missing, not a list or empty: no place.
- Each item must be an object (else failure): `name`, `latitude` and `longitude` must be present, else the item is skipped. `name` must be a text or
  `null` (empty or `null`: skipped); `latitude` and `longitude` must be numbers; `admin1` and `country`, if present,
  must be texts or `null`. 2.10.1 fails the whole answer on any other kind; new Holm must do the same (it is one
  failure of the search, TLB-003).
- Label = name; then for `admin1` and `country` in that order: if a non-empty text, not equal to the name and the
  label does not already end with it (ordinal), `, ` and the text are added. Items whose label was already seen
  (without regard to letter case) are skipped. Order is the service's.

### 6.2 Forecast

`https://api.open-meteo.com/v1/forecast?latitude=<lat>&longitude=<lon>&current=temperature_2m,weather_code,is_day&minutely_15=precipitation&forecast_minutely_15=6&timezone=GMT`

Coordinates are written with at most 4 decimals: the number is first written with 15 significant digits, and that
decimal is rounded half away from zero (.NET 10, *computed*: 0.00015, stored below the half, gives `0.0002`); trailing
zeros and a trailing point are dropped, invariant (`.`), a negative value that rounds to zero written `-0`. A place from the system position was
already rounded to 1 decimal before it was stored (TLB-004); there 2.10.1 rounds half to even, and so does new Holm.

Answer: a body that is not JSON or not an object is a failure. `current` must be an object with `temperature_2m` (number) and `weather_code` (whole, *int*); `is_day`
missing counts as day, present it must be whole and day is `1`. An answer without `current`
is well formed and brings no reading: the last reading stays (TLB-005 drops it after 3 hours). When the next request
is due is `tools-outside.md` W4's (30 minutes with a reading in memory; 2.10.1 waits 30 minutes without one too). A missing or wrong `temperature_2m` or `weather_code`, a wrong `is_day`, or any other
wrong kind is a failure (retry in 5 minutes).
`minutely_15`, if present, must be an object. If it has both `time` and `precipitation`, both must be lists (else
failure); if one is missing there is no rain. For each index below both lengths, a
non-number amount is skipped before its time is looked at; a time that is not a text is a failure; the time `YYYY-MM-DDTHH:MM` is read as UTC (a text that does not parse is a failure);
the slot counts if start + 15 min > now and start < now + 60 min and the amount is at least 0.1 mm. The rain sum adds
the counting amounts; the minutes are those of the first counting slot: max(0, round(start − now in minutes)), with
.NET's default rounding (half to even).

Texts and the code-to-word table are TLB-001's. Degrees: rounded half away from zero, `-0` shown as `0`, then `°`.
Millimetres: a sum below 10 (tested on the number itself) with at most one decimal, from 10 without decimals, then
` mm`. The rounding is that of the coordinates: 15 significant digits first, that decimal half away from zero
(*computed*: 0.25 gives `0.3`, 2.675 gives `2.7`).

### 6.3 Vectors (*computed*)

| ID | Input | Result |
| --- | --- | --- |
| WE1 | search ` São Paulo `, 5 | `…/v1/search?count=5&language=en&format=json&name=S%C3%A3o%20Paulo` |
| WE2 | forecast 47.376887, −8.541694 | `…?latitude=47.3769&longitude=-8.5417&current=…&timezone=GMT` |
| WE3 | 47.4, 8.5 | `latitude=47.4&longitude=8.5` |
| WE4 | `{"results":[{"name":"Bern","latitude":46.94809,"longitude":7.44744,"admin1":"Bern","country":"Switzerland"},{"name":"Bern","latitude":38.0,"longitude":-99.0,"admin1":"Kansas","country":"United States"},{"name":"Bern","latitude":46.9,"longitude":7.4,"admin1":"Bern","country":"Switzerland"}]}` | `Bern, Switzerland` (46.94809, 7.44744); `Bern, Kansas, United States`; the third skipped |
| WE5 | now 10:05 UTC; `{"current":{"time":"2026-12-27T10:00","temperature_2m":18.4,"weather_code":61,"is_day":1},"minutely_15":{"time":["2026-12-27T09:45","2026-12-27T10:00","2026-12-27T10:15","2026-12-27T10:30","2026-12-27T10:45","2026-12-27T11:00"],"precipitation":[0.5,0.0,null,0.6,0.05,0.4]}}` | `18°`, Light rain, rain in 25 min, 1 mm: "Rain in 25 min · 1 mm" |
| WE6 | degrees −0.4, −0.5, 0.5, 2.5, 12.49 | `0°`, `-1°`, `1°`, `3°`, `12°` |
| WE7 | mm 0.1, 0.25, 9.96, 12.5 | `0.1`, `0.3`, `10`, `13` |

## 7. Lyrics (LRCLIB)

### 7.1 Requests

Needs a title and an artist, both not blank. First
`https://lrclib.net/api/get?track_name=<title>&artist_name=<artist>[&album_name=<album>][&duration=<s>]` with title,
artist and album trimmed and escaped; `album_name` only if the album is not blank; `duration` only if the length is
at least 5 s, as whole seconds rounded half to even. 404 means *nothing*; another non-2xx is a failure. If that gives
no lyrics, also after a failure (MED-023; 2.10.1 stops after a failure): `https://lrclib.net/api/search?track_name=<cleaned title>&artist_name=<first artist>`, where the first
artist is the part of the trimmed artist before the first `,`, `;` or `&`, trimmed. The cleaned title removes, any
letter case, every bracketed part `(` or `[` whose text *begins with the letters of* (a prefix test, not a whole word,
so `(Liverpool)` and `(Cleaning Day)` go too) `feat`, `feat.`, `ft`, `ft.`, `remaster`, `remastered`,
`live`, `deluxe`, `radio edit`, `bonus track`, `explicit`, `clean` or `version` (with the white space before it,
up to the first `)` or `]`), and everything from a ` - ` (white space, `-`, white space) followed by `remaster`,
`remastered`, `live`, `single version`, `radio edit`, `feat` or `feat.` (at least one white space on each side of
the `-`); The same prefix test holds after
` - `. Both removals are one pass from left to right over the title (at each place the first form that matches is
taken and the walk goes on behind it); the ` - ` form removes to the end of the text. Nothing may stand between the
bracket and the word: `Song ( Live)` stays. A bracket with no later `)` or `]` stays. Then trims; an empty result gives the
original title trimmed.

*Nothing found* (remembered, MED-023): 404, or a 2xx body that is JSON without usable lyrics. *Failure* (not
remembered; one more try): another status, no answer, an empty body, a body over the limit or not JSON (2.10.1
remembers the last three as nothing found).

### 7.2 Answers

- **get**: a JSON object whose `syncedLyrics` is a text that gives lyrics (7.3); anything else: none.
- **search**: a JSON list. Items that are objects with `syncedLyrics` giving lyrics are candidates. With a known length
  (at least 5 s) the distance is |`duration` − length| (length as it is, not the whole seconds of `get`) when `duration` is a number, else 0; without a known length it
  is 0. The first candidate with the smallest distance wins, and the walk stops at a distance of 1.5 or less. Taken
  only if the length is unknown or the distance is at most 12.
- A body that is not JSON: a failure (7.1).

### 7.3 LRC text

Split at LF; each line trimmed. Time stamps match `[` m `:` ss `]` or `[` m `:` ss (`.` or `:`) f `]` with m 1 to 3 digits, ss exactly 2
digits (any value, also above 59), the fraction f optional, 1 to 3 digits; only ASCII digits are used (a stamp with any other Unicode digit is still removed from the text but gives no line). The
text is the line with all stamps removed, trimmed; lines without stamps or without text are dropped. Each stamp gives
one line at m minutes + ss seconds + f (1 digit × 100 ms, 2 digits × 10 ms, 3 digits as ms). The first 2000 lines made, in the order of the text and
of the stamps in a line, are kept and the rest ignored; at
least 2, else no lyrics. Sorted by time, stable. Tags like `[ar:…]` and `[offset:…]` match no stamp and are dropped.

| ID | Input | Result (*computed*) |
| --- | --- | --- |
| LY1 | `[ar:X]`, `[offset:+100]`, `[00:12.5][01:20.00]Chorus`, `[00:05.123]First`, `[00:07]  `, `[1:02:03]x`, `[00:09.1234]y` (one per line) | 0:05.123 First; 0:12.500 Chorus; 1:02.030 x; 1:20.000 Chorus |
| LY2 | get for `Héllo (Live)`, `AC/DC & Co`, `Back in Black`, 214.5 s | `https://lrclib.net/api/get?track_name=H%C3%A9llo%20%28Live%29&artist_name=AC%2FDC%20%26%20Co&album_name=Back%20in%20Black&duration=214` |
| LY3 | get for `a`, `b`, no album, 4.9 s | `https://lrclib.net/api/get?track_name=a&artist_name=b` |
| LY4 | search for `Stay`, `The Kid LAROI, Justin Bieber` | `https://lrclib.net/api/search?track_name=Stay&artist_name=The%20Kid%20LAROI` |
| LY5 | search answer with durations 184 and 220, track 180 s | the first |
| LY6 | durations 200 and 260, track 230 s | none |
| LY7 | get answer `{"plainLyrics":"a","syncedLyrics":null}` | none |
| LY9 | titles `Song (Liverpool)`, `Song - Liverpool`; text `[00:01]a` LF `[00:02]b` | `Song`, `Song`; a at 1 s, b at 2 s (*computed* from the two rules) |
| LY8 | titles `Song (feat. X)`, `Song - Remastered 2011`, `Song [Live at Y] (Deluxe)`, `(Live)` | `Song`, `Song`, `Song`, `(Live)` |

## 8. GIFs

### 8.1 A GIF link

A link may travel in a chat message (`formats-notes.md`) only in this clean form, and is fetched only if it passes:

1. trimmed; 1 to 600 units; no control character and no white space;
2. an absolute `https` address, host a DNS name (not an IP address), default port (none written, or `:443`; this is
   what CHT-020's "with a port" leaves open), no user name;
3. host, with one trailing `.` removed, equal without regard to case to one of `media.giphy.com`,
   `media0.giphy.com` to `media4.giphy.com`, `i.giphy.com`, `media.tenor.com`, `c.tenor.com`, `media1.tenor.com`,
   `media2.tenor.com`.

The clean form is the address as .NET's `Uri.AbsoluteUri` writes it (*computed* on .NET 10): scheme and host small (a
trailing `.` of the host stays), `:443` removed, an empty path written `/`; in the path `\` becomes `/`, escapes of
unreserved characters are decoded, then `.` and `..` segments are removed (so `%2e%2e` counts as `..`); a space, `"`,
`<`, `>`, `^`, a backtick, `{`, `|`, `}` and every non-ASCII character are written as `%XX` of their UTF-8 bytes in
capitals, and a `%` not followed by two hex digits as `%25`; `[` and `]` stay; other escapes stay as written (only those
that form whole non-ASCII characters are put in capitals, 2.3 step 5); query and fragment are kept. The length of item 1 is that of the trimmed input; new Holm also
refuses a clean form over 600 units, which the receiver would refuse. A received link is checked by items 1 to 3 and
then used in this form. This is a summary of 2.3; for the query and fragment (where `\` becomes `%5C`, vector UR5) and every other
detail 2.3 applies, because it is what 2.10.1 does.

A typed or pasted text: the same checks 1 and 2; then, if the host is exactly `giphy.com` or `www.giphy.com` (any case,
no trailing `.`) and the normalised path (2.3) starts with `/gifs/` (this case): the last path segment (trailing `/` removed), after its last `-` if it has one, is the id; an id
of 5 to 39 units, each a letter or digit (per unit; in a normalised path these are ASCII), gives `https://media.giphy.com/media/<id>/giphy.gif`, else
nothing; any other host goes through check 3.

### 8.2 Fetching and checking a GIF file

GET the clean link; on 301, 302, 303, 307 or 308 with a `Location`, the next address (relative ones resolved against
the current) must pass 8.1 again; at most 3 redirects, a 4th is a failure. The final answer must be 2xx, at most
10 MiB (10,485,760 bytes; the "10 MB" of CHT-023), and start with `GIF87a` or `GIF89a`. The cache file is `gifs/` + the first 32 hex digits (capitals) of the
SHA-256 of the clean link's UTF-8 bytes + `.gif`; its content is `formats-files.md`'s (CHT-023).

Before any decoder sees the bytes, the structure is walked (little-endian 16-bit fields):

1. at least 13 bytes and the 6-byte header above; canvas width and height (bytes 6-7, 8-9) at most 1024 each;
2. a global colour table follows if bit 7 of byte 10 is set, 3 × 2^((byte 10 & 7) + 1) bytes; it must fit;
3. blocks until the end or 1000 pictures: `3B` ends cleanly; `21` is an extension: skip label and sub-blocks (a
   length byte, that many bytes, until a zero length); `2C` is a picture: left, top, width, height, flags (9 bytes);
   width and height 1..1024, left + width and top + height at most 1024; a local table if bit 7 of the flags is set;
   an LZW code size byte 1..11; the sub-blocks. The *effective* width is the canvas width, or, if that is 0, the
   largest right edge (left + width) of the good pictures and this one; the effective height likewise, each side on its
   own. The picture is good only if, with n its number counted from 1, the total of width × height over pictures 1
   to n and n × effective width × effective height both stay at most 40,000,000 (so 38 full 1024×1024 pictures, not 39). Anything else stops the walk;
4. no good picture: refused. A clean end after the last good picture with fewer than 1000 pictures: the bytes are
   used as they are, anything behind the `3B` included. Otherwise the bytes up to the end of the last good picture plus one `3B` are used.

| ID | Bytes (hex) | Result (*computed*, 2.10.1's walk run unchanged) |
| --- | --- | --- |
| GF1 | `47494638396101000100800000000000FFFFFF2C00000000010001000002024401003B` | 1×1, 1 picture, used as is |
| GF2 | GF1 without the last byte | 1 picture, 35 bytes ending in `3B` |
| GF3 | GF1 with width bytes `01 04` (1025) | refused |
| GF4 | GF1 with canvas 0×0 | 1×1 |
| GF5 | GF1 with a second identical picture block before `3B` | 2 pictures, used as is |
| GF6 | header, canvas 1×1, no table, picture 1×1 with code size 12 | refused |

Link vectors (*computed*, 2.10.1's link functions run unchanged; "checked" is items 1 to 3, "typed" a pasted text):

| ID | Kind | Input | Result |
| --- | --- | --- | --- |
| GL1 | checked | `https://MEDIA.GIPHY.COM./media/a/giphy.gif` | `https://media.giphy.com./media/a/giphy.gif` |
| GL2 | checked | `https://media.giphy.com:443/a.gif`, ` https://c.tenor.com/a.gif ` | `https://media.giphy.com/a.gif`, `https://c.tenor.com/a.gif` |
| GL3 | checked | `https://media.tenor.com/x/%2e%2e/y.gif?%ff` | `https://media.tenor.com/y.gif?%ff` |
| GL4 | checked | `:8443`, `http://`, `u@`, host `media5.giphy.com`, `media3.tenor.com` or `1.2.3.4`, a space inside | refused |
| GL5 | typed | `https://giphy.com/gifs/cat-funny-3o7TKSjRrfIPjeiVyM`, `https://WWW.GIPHY.COM/gifs/3o7TKSjRrfIPjeiVyM/` | `https://media.giphy.com/media/3o7TKSjRrfIPjeiVyM/giphy.gif` |
| GL6 | typed | `https://giphy.com./gifs/3o7TKSjRrfIPjeiVyM`, `https://giphy.com/gifs/cat-abcd`, `https://giphy.com/stickers/3o7TKSjRrfIPjeiVyM` | nothing |

### 8.3 GIPHY search

`https://api.giphy.com/v1/gifs/trending?api_key=<key>&limit=24&rating=pg-13` for an empty search,
`https://api.giphy.com/v1/gifs/search?api_key=<key>&q=<words>&limit=24&rating=pg-13` otherwise; key and trimmed
words escaped (`thumbs up!` is `thumbs%20up%21`). The key is the user's `GifSearchKey` trimmed if not blank, else
the key built into the release (never written into this repository; `ci.md`). 401 and 403 mean the key was refused
(CHT-021); another non-2xx is a failure.

Answer: `data` must be a list (else no results). For each item with an `images` member: the link to send is
`images.fixed_height.url`, else `images.downsized.url`; the preview is `images.fixed_height_small.url`, else the
link to send (each only if a text). Both must pass 8.1, else the item is skipped. Width and height come from
`images.fixed_height_small.width` and `.height`, each a number or a text holding a decimal number (white space at the
ends, a sign, a point and an exponent allowed); a finite value above 0 is used, fractions kept, and everything else gives
100.
A body that is not JSON gives no results (not an error: the picker shows an empty result and no error line). A root that is not an object gives no results; an item or an `images` that
is not an object skips the item; `fixed_height`, `downsized` or `fixed_height_small` of another kind counts as missing
(2.2 item 3), so the fallback named above applies (2.10.1 fails the whole answer for some of these).

| ID | Items of `data` | Result (*computed*, 2.10.1's reading function run unchanged) |
| --- | --- | --- |
| GS1 | `{"images":{"fixed_height":{"url":"https://media.giphy.com/a.gif"},"fixed_height_small":{"url":"https://media.giphy.com/s.gif","width":"150","height":100.5}}}` | link `…/a.gif`, preview `…/s.gif`, 150 × 100.5 |
| GS2 | `{"images":{"downsized":{"url":"https://media1.giphy.com/b.gif"},"fixed_height_small":{"width":"0","height":"x"}}}` | link and preview `…/b.gif`, 100 × 100 |
| GS3 | `{"images":{"fixed_height":{"url":"https://evil.example/c.gif"}}}`, `{"id":"none"}` | skipped |

## 9. AI tools

Everything here is read only, never written, and only after the user's *Allow* (AI-001). Folder paths and the
variables they come from are worked out once per run; whether a folder or file exists is looked at again in every
pass, so a tool installed while Holm runs appears.

### 9.1 Where

| Tool | Folder | Files |
| --- | --- | --- |
| Claude Code | `CLAUDE_CONFIG_DIR` if not empty, else `<home>/.claude` | `projects/**/*.jsonl` |
| Codex | `CODEX_HOME`, else `<home>/.codex` | `sessions/**/rollout-*.jsonl` |
| Gemini CLI | (`GEMINI_CLI_HOME`, else `<home>`)`/.gemini` | `tmp/<any>/chats/session-*.jsonl`, and `session-*.json` without a `.jsonl` of the same name |
| Antigravity | `<home>/.gemini` | `<s>/brain/<any>/.system_generated/logs/transcript.jsonl`, else `transcript_full.jsonl` there, for s = `antigravity`, `antigravity-ide`, `antigravity-cli` |
| GitHub Copilot CLI | `COPILOT_HOME`, else `<home>/.copilot` | `session-state/<any>/events.jsonl` |
| Pi | `PI_CODING_AGENT_SESSION_DIR`, else (`PI_CODING_AGENT_DIR`, else `<home>/.pi/agent`)`/sessions` | `**/*.jsonl` |

In this table and in 9.9 to 9.11 an environment variable that is empty counts as not set.

`**` is any depth. While listing, links and folders that cannot be read are skipped; the tool's own folder may be a
link, and the transcript file of Antigravity and the `events.jsonl` of Copilot are read even if they are links
(AI-002). A Claude log whose full path contains `\subagents\` or `/subagents/` (any case) is a subagent's. File name
patterns match without regard to case on Windows and with it on Linux.

### 9.2 Reading a log

As AI-002: files not written for 7 days (Claude, Codex) or 24 hours (the others) are skipped and forgotten. An
unchanged length and write time is not read. A changed file not longer than at the last read is read from the start (so is
every Antigravity file that changed), and everything counted from that file before is forgotten first (tokens, ids,
limits, step, events), so nothing counts twice. From the start and longer than 8 MiB: only the last 8 MiB, without its first
line (dropped even if the cut falls exactly on its start); for Codex the first 64 KiB are read as well, before the tail (where the two overlap, the lines are applied twice, which changes nothing), and every complete line there counts like any other (a first line
longer than 64 KiB is lost, and the folder stays unknown until another line names it). A line is the bytes up to LF, one CR before it removed; a
last line without LF waits (Antigravity: counts). A file is read in pieces, never whole, and a line longer than
8 MiB (8,388,608 bytes) is skipped up to its LF without being kept, also in appended text (2.10.1 has no such limit). Lines are UTF-8 JSON; a line that is not JSON is skipped. Each
tool below first looks for marker texts in the raw bytes and skips lines without them; every line of a Gemini CLI or
Pi log is parsed:

| Tool | Line is looked at only if it contains |
| --- | --- |
| Claude Code | `"type":"assistant"` (parsed), or `"type":"user"` (not parsed, 9.3) |
| Codex | `"token_count"`, `"session_meta"`, `"function_call"`, `"local_shell_call"` or `"custom_tool_call"` (parsed); `"task_complete"`, `"turn_aborted"`, `"task_started"`, `"user_message"` (not parsed) |
| Copilot | `"session.usage_record"` or `"user.message"` |
| Antigravity | `"PLANNER_RESPONSE"` or `"USER_INPUT"` |

**Repeated keys** (9.5 to 9.8, within one log): a later item with the same key replaces the earlier one, time
included, so the last one wins; an item with no tokens (and no prompt) is not kept and replaces nothing.

A *time* member below is a time text (2.2 item 5). A *token count* is a whole number (*long*) from 1 to 2,147,483,647,
else 0. A *Claude count* is any number, cut towards zero and held within the 64-bit range; missing, not a number or
negative gives 0.

### 9.3 Claude Code lines

- Raw line without `"type":"assistant"` but with `"type":"user"`: the turn is open again (last was user; not ended);
  if no folder is known yet, the text after the first `"cwd":"` up to its closing quote (JSON escapes decoded) is
  the folder; if that quote is not among the 1023 bytes after the opening one, there is no folder (never a cut one).
- Parsed: root `type` = `assistant` and `message` an object, else skipped. `cwd` (text, not empty) is the folder. Last
  was not user. Ended = `message.stop_reason` is a text other than `tool_use`. Each item of `message.content` (list)
  with `type` = `tool_use` and a non-empty `name` sets the step (the last one wins), from `name` and `input`.
- Usage: `message.usage` an object and `timestamp` a time: tokens = input_tokens + cache_creation_input_tokens +
  output_tokens (Claude counts; `cache_read_input_tokens` is not counted). If `message.id` (text) was seen in this
  log, that entry's tokens are replaced and its time kept; else a new entry. The id memory is emptied when it holds
  more than 512 ids. An entry with 0 tokens is still an entry and can open a window. Messages dated after *now* count in
  their windows (unlike 9.5 to 9.8, vector AI1).
- Step text: a `name` starting `mcp__` with another `__` after position 4 is cut to the part after the last `__`.
  Detail = `input.description`, else the file name of `input.file_path` (the part after the last `/` or `\`,
  trailing ones removed; `C:` alone gives empty), else `input.command` on one line cut to 40, else `input.pattern`
  the same. The first of these that is a non-empty text is
  taken, also if the detail made from it is empty. Step = name, or name `: ` detail on one line, cut to 60. *On one line*: CR LF, CR, LF, U+0085, U+2028,
  U+2029 and FF each become one space, then trimmed. *Cut to n*: longer than n units keeps n − 1 units, trimmed at
  the end, plus `…`; new Holm keeps one unit less rather than split a surrogate pair. No step: `Thinking` if the last line was the user's, else `Writing`.
- Estimate: AI-003's windows and formula; the percentage is rounded to one decimal half to even.

### 9.4 Codex lines

- Raw marker `task_complete` or `turn_aborted`: ended; `task_started` or `user_message`: not ended.
- Parsed: `payload` must be an object. Root `type` = `session_meta`: `payload.cwd` (text, not empty) is the folder.
- `payload.type` = `token_count`: if `payload.info.total_token_usage.total_tokens` is a Claude count above 0, it is the
  session's total (2.10.1 adds up the totals of all logs written in the last 5 hours; a card with limits shows no token number,
  `ai-usage.md` step 14). The limits are `payload.rate_limits`, else `payload.info.rate_limits` (an object); none: nothing
  more. Otherwise the line's `timestamp` is the report time (missing or not a time: the report has none, its
  `resets_in_seconds` give no reset, and this log's limits do not take part in *newest* until a timed report) and the set of limits is **replaced** by `primary` then
  `secondary`, each taken only if an object with `used_percent` a number (clamped 0..100). Reset: `resets_at` a whole
  number (*long*) of unix seconds; else `resets_in_seconds` a number added to the report time. A `resets_at` or a sum from `resets_in_seconds` outside
  the valid date range (years 1 to 9999) gives no reset (AI-006; 2.10.1 fails the pass). `window_minutes` a whole
  number (*int*) above 0, else unknown. Names: AI-006.
- A call (`payload.type` one of `function_call`, `local_shell_call`, `custom_tool_call`): not ended; name =
  `payload.name` text, else `shell` (local shell call) or `tool`. Command: `payload.arguments` as a text holding JSON
  (a bad text gives none), else `payload.action`; its `command` as a text, or a list whose texts are joined by one
  space; on one line. Step = name, or name `: ` command cut to 40, the whole cut to 60.
- Newest report among the logs wins; stale as AI-006 (15 minutes, or any reset passed).

### 9.5 Gemini CLI

The 8 MiB rule of 9.2 is for logs read line by line; a `.json` snapshot is never cut.

`.jsonl`: each line: the messages of root `$set.messages` (a list), then the root itself as a message. `.json`: the
whole file (only if at most 32 MiB), its events replaced by those of root `messages`. `$set.messages` adds to and replaces earlier messages by id and never removes one. A `.json` file read again replaces
everything counted from it; over 32 MiB or not JSON it is left as last counted. Gemini CLI entries are never prompts. A message counts if `type` =
`gemini`, `timestamp` is a time, `id` a text, and `tokens.total` a token count above 0; key = id.

### 9.6 Antigravity transcripts

A line counts if `created_at` is a text and a time, `status` = `DONE` and `step_index` a number. Prompt: `type` =
`USER_INPUT` and `source` = `USER_EXPLICIT`. Tokens: `type` = `PLANNER_RESPONSE` and `source` = `MODEL`: the sum of
the token counts `input_tokens`, `cache_read_tokens` and `output_tokens`, all three members of the line's root object. Key = the raw JSON text of `step_index`, `:`, the
`created_at` text.

### 9.7 GitHub Copilot CLI

Root `timestamp` a time and `id` a text. `type` = `user.message` with `data.parentAgentTaskId` missing, not a text or
empty: a prompt, key `prompt:` + (`data.messageId` text, else id). `type` = `session.usage_record`: tokens =
`data.usage.inputTokens` + `data.usage.outputTokens` (token counts), key `usage:` + (`data.usage.accounting.usageId`
text, else id). A key counts once over all Copilot logs (the copies are of one record; take the one in the log whose full path sorts first, compared unit by unit; the copies are equal, so this only
decides which log counts as a used session).

### 9.8 Pi

Root `timestamp` a time and `id` a text; key = id. `type` = `compaction` or `branch_summary`: `usage.totalTokens`.
`type` = `message`: `message.role` = `user` is a prompt; `assistant` counts `message.usage.totalTokens`.

For 9.5 to 9.8 an event counts if its time is within the last 24 hours and not in the future (AI-009).

### 9.9 Claude Code sign-in and Anthropic's usage

**Sign-in file**: in the Claude Code folder (9.1), `.credentials.json`, else `credentials.json`. Skipped if a link,
empty, over 64 KiB, unreadable or not JSON. The object is root `claudeAiOauth` if present, else the root.
A file that is missing or unusable (also without a usable token) leads to the second one; a usable but expired token
does not. `accessToken` must be a non-blank text without CR or LF (AI-004); new Holm also counts a token with any unit outside
20 to 7E as unusable, so that nothing is sent that cannot be a header; `expiresAt`, if present, is a number of unix **milliseconds**; absent means no expiry, and `null` is not a number. 2.10.1 fails the whole
pass when the root is not an object, `accessToken` is not a text or `expiresAt` is not a number; new Holm must count
the file as not signed in (AI-004). Expired = the expiry is within one minute from now. The refresh token and every
other member are never read.

**Request**: `GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer <token>`,
`anthropic-beta: oauth-2025-04-20` and the user agent of 2.1. Status handling, waits and texts: AI-005.

**Answer** (a JSON object; not JSON or not an object is a failure, the last numbers stay):

1. `limits`, a list: each item that is an object with `kind` a text, `percent` a finite number and `resets_at` a time
   text gives a limit (percent clamped 0..100); other items are left out.
   AI-005's "without a kind, percentage or reset" is about these items, which carry a kind. The two named windows of
   step 2 need no reset.
2. Then `five_hour` (id `session`, also matched by `session`, `five_hour`) and `seven_day` (id `seven_day`, also
   matched by `seven_day`, `weekly_all`, `weekly`): each, if an object with `utilization` a finite number, gives a
   limit (clamped) with the optional reset `resets_at`, unless a twin exists (items of `limits` themselves are never merged, also two equal ones; AI-005's "reported twice" is this twin rule): a limit from step 1 whose kind is one
   of the matching ids, or whose name is the same, or whose reset is within 1 s and percent within 0.5.
3. Order: `session` and `five_hour` first, the rest as found.
4. Name: `session`, `five_hour`: `Current session`; `seven_day`, `weekly_all`, `weekly`: `Weekly · all models`;
   `seven_day_opus`, `weekly_opus`: `Weekly · Opus`; `weekly_scoped`: `Weekly · model-scoped`; other kinds: `_`
   replaced by a space, then title case (*computed*, .NET 10): words are parted by the space and by punctuation except
   the apostrophe; digits do not part them; the first letter of a word is made a capital, also after leading digits,
   and its other letters small; a word wholly in capitals stays (`5h limit` gives `5H Limit`, `x2y` gives `X2y`,
   `max-plan` gives `Max-Plan`, `o'neil` gives `O'neil`, `aBC` gives `Abc`). Window: 300 minutes for `session` and `five_hour`; 10080 for kinds starting `weekly` or
   `seven_day`; else unknown.

### 9.10 GitHub Copilot quotas

**Sign-in**: folder `%LOCALAPPDATA%\github-copilot` (Windows), else (`XDG_CONFIG_HOME` if an absolute path, else
`<home>/.config`)`/github-copilot`. Files `apps.json`, then `hosts.json`; each skipped if missing, a link, empty,
over 64 KiB or not JSON. In a root object, the first member named `github.com` or starting `github.com:` whose
`oauth_token` is a text of 20 to 512 units, each an ASCII letter, digit, `_` or `-`, gives the token. None: Copilot
has no limits and no reason.

**Request**: `GET https://api.github.com/copilot_internal/user` with `Authorization: token <token>` and the headers
of 2.1. 401 and 404: "Sign-in no longer valid · sign in to Copilot in your editor"; 403 and 429: wait as AI-005;
200 without quotas: "No quotas reported for this plan".

**Answer**: reset = the first time text of `quota_reset_date_utc`, `quota_reset_date`, `limited_user_reset_date`.
`quota_snapshots`: for `premium_interactions` (`Premium requests`), `chat` (`Chat`), `completions`
(`Code completions`) in this order, an object whose `unlimited` is not `true`: used = 100 − `percent_remaining`, else
(`entitlement` − `remaining`) × 100 / `entitlement` when `entitlement` is above 0; clamped. If none: from
`monthly_quotas` and `limited_user_quotas`, for `chat` and `completions`: (all − left) × 100 / all, with `all` above 0 (`left` may be 0). All
numbers are finite numbers; window unknown.

### 9.11 Cursor

**State file**: `%APPDATA%\Cursor\User\globalStorage\state.vscdb` (Windows), else (`XDG_CONFIG_HOME` if absolute,
else `<home>/.config`)`/Cursor/User/globalStorage/state.vscdb`. Missing: Cursor is not installed (no card). A link is refused, as for a missing file (AI-018). It is an
SQLite file, opened read only (`file:` URI with `mode=ro`, never created or changed, 500 ms busy wait) with the
system's SQLite. The value is `SELECT "value" FROM "ItemTable" WHERE "key" = 'cursorAuth/accessToken' LIMIT 1`,
its bytes as UTF-8, 1 to 65,536 bytes; it must be longer than 20 units, else "Not signed in to Cursor". A database
that cannot be opened or read (locked past the wait, damaged, no such table or row, no SQLite library) gives the same
reason. The limits read before stay, as after any failure.

**Sealed value**: if the trimmed value split at `:` gives exactly three parts and the first ends in
`-safe-storage` (Cursor writes `cursor-safe-storage:v1:<Base64>`), the third part is standard Base64 of 19 to
16,384 bytes, starting with the version `v10` or `v11`:

- Windows, `v10`: AES-256-GCM without additional data, nonce = bytes 3 to 14, tag = the last 16 bytes, cipher text between. The key is in
  `Local State` (JSON, at most 1 MiB, not a link) in the folder three levels above the state file:
  `os_crypt.encrypted_key` is Base64 of `DPAPI` (5 ASCII bytes) and a blob opened with the user's DPAPI without
  extra entropy, giving 32 bytes.
- Linux, `v10`: AES-128-CBC with PKCS#7 padding over bytes 3 to the end, IV = 16 bytes `20`, key = PBKDF2-HMAC-SHA1
  of `peanuts` with salt `saltysalt`, 1 round, 16 bytes = `FD621FE5A2B402539DFA147CA9272778` (*computed*).
- Linux, `v11` (key in the system keyring): "Cursor keeps its sign-in in the system keyring · not readable yet".
- Anything else, or a failure: "Couldn't open Cursor's stored sign-in".

The opened text (or, for a value that was not sealed, the value as stored) is trimmed; one pair of surrounding `"` is removed; it must have 20 to 8192
units, exactly two `.`, and only ASCII letters, digits, `-`, `_`, `.`, else "Not signed in to Cursor" (AI-018). Its middle part, base64url with padding
added, is JSON: `sub` (text) and `exp` (whole, *long*, above 0, unix seconds, capped at 253402300799). A part that is
not Base64 or not JSON, or a member missing or of another kind, gives no such value, and that is no refusal: without
`exp` the token counts as valid and is sent (vector AI13 has both, AI14 neither). Expired
within one minute: "Sign-in expired · open Cursor once to renew it". The signature is not checked.

**Requests**:

1. `POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage`, body `{}`,
   `Content-Type: application/json; charset=utf-8`, `Authorization: Bearer <token>`, `Connect-Protocol-Version: 1`.
2. Only if 1 gave no limits and was not 429, and an account id exists: `GET https://cursor.com/api/usage-summary`
   with `Accept: application/json` and `Cookie: WorkosCursorSessionToken=<escaped account>%3A%3A<token>`. Account id =
   the part of `sub` after its last `|`, trimmed, 1 to 128 ASCII letters, digits, `_`, `-`; else the same from
   `authInfo.authId` in `<home>/.cursor/cli-config.json` (at most 256 KiB, not a link).

If 1 gave 200 without limits and 2 gave none, the status of 2 decides the reason. Reasons: AI-017.

**Answers**: times `billingCycleStart` and `billingCycleEnd` are a whole number of unix ms, a text of only ASCII
digits (ms), or a time text; ms must be above 0 and below 253402300799999. Window = end − start in minutes, rounded to
the nearest whole day (half to even) once it is a day or more, below a day to the nearest whole minute (half to
even), and a result of 0 is unknown; unknown if either is missing or end is not after start. From an object `plan`
(1: `planUsage`; 2: `individualUsage.plan`): total = `totalPercentUsed`, else the larger of `autoPercentUsed` and
`apiPercentUsed` when either exists; none: no limits from it. Limits: `Included usage` (total, paused when `enabled`
is `false`), and, only when both parts exist, `Auto and Composer` and `API models` in group `By model`; all clamped,
reset = end. Answer 2 whose plan gives no limits (no plan object, or one without percentages): `individualUsage.overall` with `limit` above 0 and `used` gives
`Included usage` = used × 100 / limit.

### 9.12 Antigravity desktop app

Folder `<home>/.gemini/antigravity/daemon`, files `hub_*.json` (not links), newest write time first, 4 s for all.
A descriptor of at most 4096 bytes, JSON object: `httpPort` and `pid` whole (*int*); the port 1..65535, the pid at
least 1, and the file name exactly `hub_<port>.json`. The process `pid` must have started before the file was
written, its program's name without extension must be `language_server` or start with `language_server_`, it must
lie in a folder `bin` inside a folder `resources` that holds `app.asar`. `csrfToken` a text of 1 to 256 units, each
21..7E. Then `POST http://127.0.0.1:<port>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary`,
body `{}`, `Content-Type: application/json; charset=utf-8`, header `x-codeium-csrf-token: <token>`. A 2xx answer of
at most 128 KiB is a report; the first descriptor that gives limits wins.

**Report** (also 9.13 with other names): the object is root `response` if it is an object, else the root; `groups` a
list; each group's `buckets` a list. A bucket counts if `remainingFraction` is a number from 0 to 1 and `bucketId` a
non-empty text not seen before. Group name: ids `gemini-weekly`, `gemini-5h` give `Gemini Models`; `3p-weekly`,
`3p-5h` give `Claude and GPT models`; else the group's `displayName` (missing or not a text: the limit is shown without a group), decided for each bucket by its own id. A bucket
refused above does not count as seen. Window: `window` = `weekly` 10080;
`five_hour`, `five-hour`, `5h` 300; else an id ending `-weekly` 10080, `-5h` 300; else unknown. Name, by the window
so found: `Weekly limit` (10080), `5-hour limit` (300), else the bucket's `displayName` (missing or not a text: the limit has no name of its own and is named
by its window as AI-006 does). Used = 100 × (1 − fraction), not rounded. Reset `resetTime` (time
text). Paused when `disabled` is `true`.

### 9.13 The program `agy`

Found as `agy.exe` in `%LOCALAPPDATA%\agy\bin` (Windows) or `agy` in `<home>/.local/bin` (Linux), then in each
absolute folder of `PATH` (surrounding `"` removed). Started with the arguments `-p`, `/usage`, `--output-format`,
`json`, in `<home>`, no window, input closed at once, error output read and thrown away. 12 s, then it and all its
children are ended. Exit code 0 and fewer than 131,072 units of output (as decoded text): the output is JSON; the report is
`command.data`, read as in 9.12 with `name`, `remaining_fraction`, `id`, `reset_time` in place of `displayName`,
`remainingFraction`, `bucketId`, `resetTime`.

### 9.14 Vectors (*computed*, 2.10.1's reading functions run unchanged)

| ID | Input | Result |
| --- | --- | --- |
| AI1 | Claude lines: 09:20 (input 100, cache creation 20, cache read 999, output 30), 10:00 (300), 16:30 (1000); now 11:00 | window from 09:00, 450 tokens, busiest 1000 |
| AI2 | Claude tool use `mcp__srv__search_docs` with command `npm test -- --watch=false --reporter dot --bail 1 --verbose` | step `search_docs: npm test -- --watch=false --reporter do…` |
| AI3 | Codex `{"timestamp":"2026-12-27T09:50:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":5000}},"rate_limits":{"primary":{"used_percent":42.0,"window_minutes":300,"resets_in_seconds":60},"secondary":{"used_percent":31,"window_minutes":10080,"resets_at":1798761600}}}}` | 42 (5-hour, reset 09:51:00), 31 (weekly) |
| AI4 | Codex call `{"payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"npm test\"]}"}, …}` | step `shell: bash -lc npm test` |
| AI5 | windows 10080, 1440, 300, 90, unknown | `weekly limit`, `daily limit`, `5-hour limit`, `90-minute limit`, `reported limit` (shown capitalised, AI-006) |
| AI6 | Anthropic `{"five_hour":{"utilization":42.5,"resets_at":"2026-12-27T14:00:00.123456+00:00"},"seven_day":{"utilization":17,"resets_at":"2027-01-01T00:00:00Z"},"seven_day_opus":{"utilization":3}}` | Current session 42.5 (300, 14:00:00.123456); Weekly · all models 17 (10080); `seven_day_opus` not read |
| AI17 | Anthropic `{"five_hour":{"utilization":5}}` | Current session 5 (300), no reset (from the reading rule, not run) |
| AI7 | Anthropic `{"limits":[{"kind":"weekly_opus","percent":120,"resets_at":"2027-01-01T00:00:00Z"},{"kind":"session","percent":10,"resets_at":"2026-12-27T14:00:00Z"},{"kind":"extra_thing","percent":5,"resets_at":"2027-01-01T00:00:00Z"},{"kind":"weekly","percent":5}],"five_hour":{"utilization":11,"resets_at":"2026-12-27T14:00:00Z"},"seven_day":{"utilization":20,"resets_at":"2027-01-02T00:00:00Z"}}` | Current session 10; Weekly · Opus 100; Extra Thing 5 (window unknown); Weekly · all models 20 |
| AI8 | Copilot `{"quota_reset_date_utc":"2027-01-01T00:00:00Z","quota_snapshots":{"premium_interactions":{"percent_remaining":62.5,"unlimited":false},"chat":{"unlimited":true},"completions":{"entitlement":2000,"remaining":500}}}` | Premium requests 37.5; Code completions 75 |
| AI9 | Copilot `{"limited_user_reset_date":"2027-01-15","monthly_quotas":{"chat":50,"completions":2000},"limited_user_quotas":{"chat":40,"completions":1990}}` | Chat 20; Code completions 0.5; reset 2027-01-15 00:00 UTC |
| AI10 | Copilot `{"github.com:Iv1.b507a08c87ecfe98":{"user":"u","oauth_token":"ghu_aaaaaaaaaaaaaaaaaaaaaaaa"}}` | token taken |
| AI11 | Cursor `{"billingCycleStart":"1766793600000","billingCycleEnd":"1769472000000","planUsage":{"totalPercentUsed":37.25,"autoPercentUsed":20,"apiPercentUsed":55,"enabled":false}}` | Included usage 37.25 paused; Auto and Composer 20; API models 55; window 44640; reset 2026-01-27 |
| AI12 | Cursor summary `{"billingCycleStart":"2026-12-01T00:00:00Z","billingCycleEnd":"2027-01-01T00:00:00Z","individualUsage":{"overall":{"used":150,"limit":500}}}` | Included usage 30, window 44640 |
| AI13 | token `eyJhbGciOiJub25lIn0.eyJzdWIiOiJhdXRoMHx1c2VyXzAxQUJDIiwiZXhwIjoxNzk4NzYxNjAwfQ.c2ln` in quotes | taken; sub `auth0\|user_01ABC`, account `user_01ABC`, expiry 2027-01-01 00:00 UTC |
| AI14 | Linux stored value `cursor-safe-storage:v1:djEwZwZsRBKU9vYxvdKI48S74MNgmQEiv/7GL8cWL+J1zWI0O+IdP9cXzyw4pu0cl2Vr` | opens to `aaaaaaaaaa.bbbbbbbbbb.cccccccccc` (made with the key above; only the Linux path) |
| AI15 | desktop report `{"response":{"groups":[{"displayName":"G","buckets":[{"bucketId":"gemini-weekly","remainingFraction":0.92,"resetTime":"2027-01-01T00:00:00Z"},{"bucketId":"gemini-5h","remainingFraction":0.77},{"bucketId":"3p-weekly","remainingFraction":0.5,"disabled":true},{"bucketId":"3p-5h","remainingFraction":0},{"bucketId":"3p-5h","remainingFraction":0.1},{"bucketId":"x","remainingFraction":1.5}]}]}}` | Gemini Models weekly 7.9999999999999964, 5-hour 23; Claude and GPT models weekly 50 paused, 5-hour 100; the repeated and the 1.5 bucket left out |
| AI16 | `agy` output `{"command":{"data":{"groups":[{"name":"Gem","buckets":[{"id":"g1","name":"Daily","window":"weekly","remaining_fraction":0.25,"reset_time":"2027-01-01T00:00:00Z"}]}]}}}` | Gem, Weekly limit, 75, 10080 |

## 10. Handy

### 10.1 Windows: seeing Handy listen

Handy shows a window of class `Tauri Window` titled `Recording` while it records or transcribes. Holm watches window
show, hide and destroy events system wide, and move events of Handy's process only. A window counts if class and title
are exactly these (compared over at most 64 units) and its process's name is `handy` without regard to case.
*Listening* = such a window exists and is visible. While it is visible and on a screen, Holm moves it to
(−32000, −32000) without changing its size, order or focus, asynchronously; it never hides it. Settings file of Handy:
`%APPDATA%\com.pais.handy\settings_store.json`; `settings.overlay_style` (a text: `none`, `minimal`, `live`) equal to
`none` means Holm cannot see it listen (TLB-014). A file that is not JSON or of another shape gives no answer.

### 10.2 Where Handy is

Windows: registry (only this user's hive, TLB-014) `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Handy`: `InstallLocation`
(surrounding white space and `"` removed) + `\handy.exe`; only if that value is empty, `DisplayIcon`: first the same
removal, then a last `,` (not the first character) followed by an integer is cut off with it and the removal is repeated;
taken if it ends in `.exe` (any case). If the path from `InstallLocation` does not exist, `DisplayIcon` is not tried. The file must exist and not be a link. Else
`%LOCALAPPDATA%\Handy\handy.exe`, the same conditions.

Linux: `HOLM_HANDY_PATH` if an absolute path to an existing file (it may be a link); else `handy` in the first
absolute folder of `PATH` (`/usr/bin` if `PATH` is unset) that has a file of that name (a link counts; the
executable bit is not looked at); else the first, in reverse ordinal name order,
`Handy*.AppImage` that is not a link in `<home>/Applications`, then `<home>/.local/bin`.

### 10.3 Starting Handy

Only if no process named `handy` runs (on both systems only this name counts, also for a Handy started from an
AppImage), and the path found again right before the start equals the one to start
(Windows: full paths without regard to case; Linux: exactly). Command line: the program with the one argument
`--start-hidden`, no shell.

### 10.4 Release and installer

Not built: by decision 21 of `docs/open-decisions.md` new Holm downloads and starts no installer. It only opens
`https://github.com/cjpais/Handy/releases/latest` in the browser.

## 11. Open points

| # | Point | Test or job that settles it |
| --- | --- | --- |
| 1 | No vector is *recorded*. The vectors of sections 3 to 10 must be replayed against the unchanged 2.10.1 functions | CI job *reference data* (`ci.md`) runs the 2.10.1 readers on every input above and compares; until then this contract is unfinished |
| 2 | Missing vectors: a Handy window session (10.1), a Windows `v10` Cursor value (needs DPAPI of a test user), a Gemini `.json` snapshot, Pi, Antigravity and Copilot transcripts (until then the made-up lines under the test table of `ai-usage.md` serve), further GIPHY answers, the log reading rules (9.2), the Handy paths (10.2). No vector here either for: Google part numbers (5.5), ZIP and encrypted exports (5.6), the GUID forms (5.8), the link and size refusals of a design file (4.4), the Focumon connection limits (3.3), GIF redirects (8.2), the Claude sign-in file and a token that cannot be a header (9.9), the Antigravity descriptor (9.12), the `agy` limits (9.13), the line length limit (9.2) | up to the Handy paths: the same job, on a Windows runner for the first two; the second list: tests of new Holm's own readers; sample files made for them, never real ones |
| 3 | That 2.10.1 really sends `Holm/1.0.0` (2.1) | a recorded request of 2.10.1 against a local test server |
| 4 | The full set of time texts .NET's invariant parse accepts (2.2 item 5) | a table of 200 forms parsed by .NET and by new Holm, compared in CI |
| 5 | Whether new Holm keeps the .NET white-space tolerance of colour texts (4.3) | none needed: it must, for `AccentColor` texts written by old Holm; a vector table in CI keeps it |
| 6 | The address normalisation of 2.3 is described from .NET's address class | a table of 100 addresses normalised by .NET and by new Holm, compared in CI |
| 7 | The extension's clock reading (TLB-026) | a look at a running Focumon session |
| 8 | Whether the services still answer in these shapes | not testable here (no live service may be contacted); the shapes are those 2.10.1 reads |
| 9 | Two names that 2.10.1 does not read: the Google export's fields 3 and 4 (5.5) and 2FAS's `servicesEncrypted` (5.6); both are taken from those apps' formats as known, not proven here | a sample export of each app made with test accounts, never real keys |
