# Format contract: sealed notes

Everything friends, chat and the user's own computers say to each other goes as a **note**: one short text, sealed for one
recipient and left in that recipient's inbox on Holm's relay. This file lays down the outer text, the sealing, the JSON inside
and every kind of note with its members. Rules for text, JSON, numbers and Base64 are in `formats-basics.md` and are not
repeated; "basics 3.2" means section 3.2 there. **State:** not finished. Every vector below is *computed* (section 7); none is
*recorded* from a running 2.10.1. Section 8 names the job that records them.

Words used below:

- **Inbox name** (also *topic*): the name of a person's inbox, ASCII `A-Z a-z 0-9 _ -`, 1 to 64 characters. Holm's own inboxes
  have the form `wnf-` and 26 letters of `a-z2-7`. How the name is made is in `formats-identity`.
- **Public key text**: a P-256 public key as base64url without padding (basics 6.4) of its DER SubjectPublicKeyInfo of 91 bytes.
  The **canonical** form is exactly 122 characters and starts with `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE`. Key files and other
  key forms are in `formats-identity`.
- **Device id**: 32 hex digits, the GUID "N" form (no hyphens). Old Holm writes it in lower case. One per installation.
- **Message id**, **request id**, **group id**: the same GUID "N" form, made new with a random GUID, written in lower case.
- **Unopened**: old Holm treats the note as if it were not for it. Nothing is shown and nothing is remembered.
- **Own note**: a note sealed by the user's identity for the user's own inbox. All computers signed in to one Holm account share
  one identity and one inbox (`docs/features/friends.md`, FRD-020, FRD-021), so such a note is from another own computer.

## 1. Who reads and writes notes

| Who | What |
| --- | --- |
| Old Holm (2.10.1 and earlier) | writes and reads notes of the kinds in section 4; a kind it does not know is unopened |
| New Holm | writes exactly the form of section 5, reads everything section 6 accepts |
| Holm's relay | stores and passes on the outer text only; it cannot open a note. Its checks are in `formats-relay` |
| ntfy.sh, a user's own ntfy server | the same, for old inboxes; `formats-relay` |

The kinds came in over the versions. Where the old code says when, it is given; a version before the kind leaves it unopened.

| Kinds | First version |
| --- | --- |
| `files`, `added`, `request`, `response`, `cancel-request`, `removed`, `ping`, `here` | not found (before 1.7) |
| `wave`, `waiting` | 1.7 |
| `profile` | 1.8 |
| `chat`, `stream`; members `Y` `V` `W` `Z` | 1.9 |
| `react`; member `G` | 1.9.2 |
| `device`; members `D` `N` `H` | 2.3 |
| `video-call` | 2.9.1 |
| `group-invite`, `group-chat`, `group-react`, `group-leave`, `chat-edit`, `group-chat-edit`; members `J` `B` `E` `X` `Q` | not found |

## 2. Outer text

A note is one line of text, sent as the body of a relay message (`formats-relay`):

```
wnf1 <sender public key text> <sealed note as base64url>
```

| Part | Content |
| --- | --- |
| Prefix | the 5 characters `wnf1 ` (77 6E 66 31 20) |
| Sender key | the sender's public key text, canonical, 122 characters |
| Separator | one space (20) |
| Sealed note | base64url without padding (basics 6.4) of the bytes of section 3 |

The whole text is at most **4096 characters** (UTF-16 units; all characters here are ASCII, so also 4096 bytes).

## 3. Sealing

### 3.1 The key two people share

1. ECDH on P-256 between one person's private key and the other's public key gives the shared secret `Z`: the x coordinate of
   the shared point, 32 bytes, big-endian.
2. The note key is `SHA-256(label || Z)`, 32 bytes. The label is the 19 ASCII bytes `WinNotch friends v1`
   (57 69 6E 4E 6F 74 63 68 20 66 72 69 65 6E 64 73 20 76 31). It keeps the app's former name, because every friend's Holm uses it.
3. Both sides get the same key. For an own note, the private key and the public key are the user's own.

### 3.2 The sealed bytes

| Offset | Length | Content |
| --- | --- | --- |
| 0 | 12 | nonce, fresh random bytes for every note |
| 12 | 16 | GCM tag |
| 28 | n | ciphertext; n is the length of the plain JSON (section 4) |

The cipher is AES-256-GCM with the note key, the 12-byte nonce, a 16-byte tag, and as associated data the UTF-8 bytes of the
**recipient's** inbox name. So a note opens only in the inbox it was sealed for. For an own note that is the user's own inbox
name. The plain text is the UTF-8 JSON of section 4. The sealed note has at least 30 bytes (n at least 2).

## 4. The JSON inside

One JSON object, written with the **relaxed encoder** (basics 3.2), no spaces, **every member written in this order, null
members written as `null`**. Member names are single capital letters and are compared case-sensitively (basics 5.3).

| Name | JSON type | Meaning | Kinds that use it |
| --- | --- | --- | --- |
| `K` | text | the kind, section 4.1 | all |
| `F` | text | the sender's name: the user's name, or the computer's name in own notes (section 5, item 2) | all |
| `T` | whole number (`long`) | when the note was written, Unix time in **seconds** | all |
| `S` | text | a 16-byte share secret as standard Base64 with padding (24 characters) | `files`, `stream`, `video-call` |
| `C` | text | the sender's friend code; in own notes of a 1:1 chat, the friend's public key text | `added`, `request`, `cancel-request`; own `chat`, `react`, `chat-edit` |
| `R` | text | request id | `request`, `response`, `cancel-request` |
| `A` | boolean | the request was accepted | `response` |
| `U` | text | status line | `profile` |
| `O` | text | colour `#RRGGBB` | `profile` |
| `P` | text | picture as standard Base64 | `profile` |
| `M` | text | standard Base64 of UTF-8 text: the message, the emoji, or a group list part | `chat`, `react`, `chat-edit`, group kinds |
| `I` | text | message id | `chat`, `react`, `chat-edit`, `group-chat`, `group-react`, `group-chat-edit` |
| `Y` | text | activity kind | `ping`, `here` |
| `V` | text | activity title | `ping`, `here` |
| `W` | text | activity detail | `ping`, `here` |
| `Z` | whole number (`long`) or null | activity start, Unix time in seconds | `ping`, `here` |
| `Q` | whole number (`int`) or null | number of unlocked achievements | `ping`, `here` |
| `G` | boolean or null | `true`: the message is a GIF link | `chat`, `group-chat` |
| `X` | text | invite proof: 32 lower-case hex digits (`formats-identity`) | `request` |
| `D` | text | the sending computer's device id | own notes |
| `N` | text | the device id a file offer is for | own `files` |
| `H` | boolean or null | `true`: "and who else is there?" | `device` |
| `J` | text | replay nonce: base64url without padding of 12 random bytes (16 characters) | all |
| `B` | text | client mark, always `holm` | all |
| `E` | text | group id | group kinds |

Members a kind does not use are `null`. The text in `M` is Base64 and not JSON text because a JSON escape of an emoji takes 12
bytes; the Base64 of its UTF-8 takes about 5.

### 4.1 Kinds

The value of `K`, exactly as written here (lower case, ASCII). There are 22.

| `K` | Says | Members besides `K F T J B` |
| --- | --- | --- |
| `files` | "come to the transit relay with this secret, I have files" | `S`; own: also `D`, `N` |
| `added` | "I added you as a friend", with my code | `C` |
| `request` | "would you like to be friends?" | `C`, `R`, `X` when made with an invite code |
| `response` | "I accept or decline your request" | `R`, `A` |
| `cancel-request` | "I withdrew my request" | `C`, `R` |
| `removed` | "I removed you as a friend" | none |
| `ping` | "is your Holm running?" | `Y V W Z Q` |
| `here` | "yes, it is running", the answer to `ping` and `waiting` | `Y V W Z Q` |
| `wave` | a wave | none |
| `waiting` | "I have something for you" | none |
| `profile` | "this is me now" | `U O P`; the name is `F` |
| `chat` | a chat message | `M I`, `G` for a GIF; own: also `C D` |
| `stream` | "watch my screen": meet with this secret | `S` |
| `react` | a reaction to a 1:1 message; `M` null takes it away | `M I`; own: also `C D` |
| `device` | "this computer of yours is running" | `D`, `H` |
| `group-invite` | one part of a group's member list (4.3) | `M E`; own: also `D` |
| `group-chat` | a group message | `M I E`, `G` for a GIF; own: also `D` |
| `group-react` | a reaction in a group; `M` null takes it away | `M I E`; own: also `D` |
| `group-leave` | "I left the group" | `E`; own: also `D` |
| `chat-edit` | a new text for a 1:1 message I sent | `M I`; own: also `C D` |
| `group-chat-edit` | a new text for a group message I sent | `M I E`; own: also `D` |
| `video-call` | "I am calling you": meet with this secret | `S` |

### 4.2 Values inside members

| Value | Rule |
| --- | --- |
| Activity kind `Y` | one of `music`, `call`, `game`, `timer`, `stream` |
| Activity texts `V`, `W` | one clean line of at most 80 characters (basics 7.3) |
| Status `U` | one clean line of at most 60 characters |
| Name (`F`, also in a profile) | section 5, item 2 |
| Colour `O` | `#` and six hex digits, written in upper case |
| Picture `P` | a JPEG (starts FF D8 FF) or PNG (starts 89 50 4E 47) of 9 to 1500 bytes |
| Message text | the text after basics 7.2 with *keep line breaks* and *allow joiner*, trimmed; 1 to 1500 bytes of UTF-8; at most 40 LF |
| Reaction | one emoji, section 6.5 |
| GIF link | `https://` on one of `media.giphy.com`, `media0.giphy.com` to `media4.giphy.com`, `i.giphy.com`, `media.tenor.com`, `c.tenor.com`, `media1.tenor.com`, `media2.tenor.com`; at most 600 units (basics 7.1); it is written in the clean form of `formats-neighbours` 8.1. The 600 counts the text that is checked: what the user typed, and at the receiver the link as it came. So a sender never sends a clean form of more than 600 units as a GIF: the typed text then goes as an ordinary message (`G` `null`), split like any other (5, item 7) |
| Achievement count `Q` | 0 to 10,000 |

### 4.3 Group list part

`M` of a `group-invite` note holds the standard Base64 of the UTF-8 of this JSON. It is written with the **relaxed encoder**,
**null members left out**, members in this order:

| Name | JSON type | Content |
| --- | --- | --- |
| `id` | text | group id |
| `n` | text | the group's name |
| `c` | text | colour `#RRGGBB`; left out when the group has none |
| `v` | whole number | the group's version, 1 to 1,000,000 |
| `p` | whole number | index of this part, from 0; a part without it reads as 0 (basics 5, item 6) |
| `q` | whole number | number of parts, 1 to 16 |
| `m` | list | members of this part, each an object below |

A member object:

| Name | JSON type | Content |
| --- | --- | --- |
| `k` | text | the member's public key text, canonical |
| `n` | text | the member's name |
| `t` | text | the member's inbox name |
| `s` | text | the member's inbox server without a trailing `/`; left out only when it is `https://ntfy.sh` or the record holds none (which means the same). Holm's relay is written out |

One part is at most **1600 bytes** of UTF-8. A group has at most 16 members.

## 5. Writing

New Holm writes what 2.10.1 writes, and only that, except for: the GIF length rule of 4.2; the own notes of item 2 and the
echoes of item 9 as `docs/features/friends.md` (FRD-020) sends them, which may be later; the shortening of item 11; and the group
name of 5.1, item 1.

1. Build the object of section 4 with all 25 members in the order of the table. Members the kind does not use are `null`.
2. `F`: the user's profile name as one clean line (basics 7.3) of at most 40 grapheme clusters **and** at most 40 UTF-16
   units, cut between whole clusters, then trimmed again. Without a profile name (none, or empty after cleaning) it is the computer account's
   name (`formats-identity` 6.2 says which name that is), cleaned and cut the same way. If nothing is left after the cut, also
   when the first cluster of a profile name is over 40 units, `F` is `Friend`. In own notes (`device`, own `files`, every echo of item 9) it is the computer's name
   instead, not cleaned: the name .NET's `Environment.MachineName` gives, which is the NetBIOS computer name on Windows and
   the host name up to its first `.` on Linux. The platform backend supplies it; `holm-wire` takes it as a value.
3. `T`: the present Unix time in seconds. A `chat` or `group-chat` note takes the time of the message instead; a retry within
   7 days keeps it (`docs/features/chat.md`, CHT-006). A message more than 604,800 s old goes with the present time instead, in a
   1:1 chat also as a new message with a new `I` (`docs/design/chat.md`, step O2). The time of an echo is item 9's.
4. `J`: a fresh nonce for every note: 12 random bytes as base64url without padding. A note that a server may already hold, and that is sent again (a retry after a failure, a second post of the same offer), is built and sealed again: new `J`, new GCM nonce, `T` by item 3, the same secret or message id. The receiver drops the same bytes posted twice to one inbox as a replay (6.8).
   Two cases post the same bytes, both on purpose: a note answered with `Later` reached no server, so the sender may keep it and
   post it as it is, with its older `T` (`docs/design/friends.md`, step P1); and the second post on ntfy.sh of
   `docs/design/relay.md`, step O3, is the same note, which the receiver then takes only once.
5. `B`: `holm`. Old Holm refuses a note whose `B` is anything else (6.3).
6. `G` is `true` or `null`, never `false`. `H` is `true` or `null`, never `false`.
7. Texts are cleaned before writing: names, status and activity texts by basics 7.3 with the limits of 4.2 and item 2; a group
   name by basics 7.3 with 40 (and then by 5.1); a message by the message rule of 4.2; a reaction must pass the reaction rule of
   6.5 and what is written is the text as that rule leaves it, only trimmed, with no character removed (so tag characters stay), else no note is made (taking a reaction away writes `M` `null`). A text longer than 1500 bytes or with more than 40 LF goes as several messages
   (`docs/features/chat.md`, CHT-003; where the cuts fall is `docs/design/chat.md`, step O1, item 4). An edit is never split.
8. `S`, `P`, `M`: standard Base64 with padding (basics 6.1).
9. **Echoes.** A `chat`, `react` or `chat-edit` to a friend (not to the user's own key) has an echo: an own note with the
   same `K`, `T`, `M`, `I` and `G`, a new `J` and a new GCM nonce, `F` = the computer's name, `C` = the friend's public key
   text and `D` = this computer's device id. Each group action has an echo with the same `K`, `T`, `M`, `I`, `E` and `G`,
   `F` = the computer's name and `D`: one per action, not one per member, except that a group list has one echo per part.
   An echo's `T` is, for a message or GIF, the message's time (the new one, once step O2 of `docs/design/chat.md` has given
   it one; the present time if the message is more than 604,800 s old when the echo is sealed). For every other action
   (reaction, edit, group list, leaving) it is the time the user did it. It need not equal the `T` of the notes to the others.
   An echo posted late or again keeps this `T`, with a new `J` and nonce; this is an exception to item 3 and to 5.1, item 4.
   When an echo is sent is decided in `docs/features/friends.md`, FRD-020.
10. Serialize with the relaxed encoder (basics 3.2), seal (section 3) with a fresh random nonce, write the outer text (section 2).
11. A note whose outer text has more than 4096 characters is not sent (`seal_note` answers `TooLarge`,
    `docs/design/crypto.md`, F6). With the limits of 4.2 and item 2, a chat, reaction,
    edit, group note and group list part stay below it. Activity texts and a status are limited in grapheme clusters, not in
    bytes, so a `ping`, `here` or `profile` can pass it: new Holm then drops whole grapheme clusters from the end of `W`,
    then of `V` (in a profile: of `U`) until the note fits, without trimming again. A text left empty is written as `null`.

### 5.1 Writing a group list

1. Take the members of the stored group record (`formats-files` 6.2), in its order, with the key, name, inbox name and inbox
   server the record holds. For each, `n` is the member's name cut to at most **120 bytes** of UTF-8 between whole
   grapheme clusters (basics 7.1); the group's `n` is cut the same way to **160 bytes**.
   A member name of which nothing is left is written as an empty text (the receiver reads it as `Friend`, 6.7). A group name of
   which nothing is left (a first cluster over 160 bytes) is written as `Group`, because a receiver refuses a part without a name.
   A record gets its entries like this: whoever creates a group puts an entry of their own first (the user's name of item 2,
   own key, inbox name and inbox server) and then one per chosen friend, copied from the friends list; an added friend is
   copied the same way; entries that came in a list are kept as `docs/design/chat.md`, step I7, says. Members who are not
   friends therefore have only what the record holds. A colour `c` is written in upper case.
2. Put members into a part one by one. After adding one, if the part holds more than one member and its JSON, written with
   `p` = 16 and `q` = 16, has more than 1600 bytes of UTF-8, take that member out, close the part, and start the next part with it.
3. Write each part with its real `p` (0, 1, 2, …) and `q` (the number of parts). Every part repeats `id`, `n`, `c` and `v`.
4. Each part goes as its own `group-invite` note with `E` = the group id, to every other member. `T` is the time the note is
   sealed (item 3): parts sealed together have the same `T`; a part posted later, or again, has the later time. Parts are not
   put together by `T` (6.7).

## 6. Reading

A note opens by 6.1, 6.2, 6.3 and 6.5, in this order; 6.4 comes after that. A check of 6.1 to 6.3 or 6.5 that fails makes the
note unopened; nothing else happens and nothing is written. A group list part (6.7) is read after the note has opened and has
its own rule for failure.

### 6.1 Outer text and sealing

1. The text starts with `wnf1 ` (exact bytes) and has at most 4096 characters.
2. The rest, split at every space, has exactly two parts.
3. The second part is read as base64url (basics 6.4). So a sealed note with `=` padding opens too (vector R4). It has at least 30 bytes.
4. The first part is the sender key, read by the key text rules of `formats-identity` 3: padded forms are taken, a compressed
   point or a byte after the DER is refused. From here on the sender is its canonical text.
5. AES-256-GCM opens with the note key (3.1) and the reader's own inbox name as associated data. A wrong tag refuses the note.
6. The plain bytes are read as JSON by basics 5, as a network body (basics 2.2): a byte order mark refuses the note, and so
   does invalid UTF-8 in a text that is read (both *computed* on .NET 10). A top-level value that is not an object (`null`, a
   list, a text, a number) refuses the note. A member of the wrong type (`T` as text, `A` as a number) refuses the note
   (vector R7), also a member the kind does not use. `A`, `G` and `H` are read as `true`, `false` or `null`; new Holm writes `A`
   as `true` or `false` in a `response`. A text member the kind does not use is otherwise ignored. `T` missing gives 0, which
   fails 6.4.

### 6.2 Members read for every kind

| Member | Read as |
| --- | --- |
| `F` | basics 7.2 (no line breaks, joiner allowed), trimmed; if longer than 40 **UTF-16 units**, cut to 40 units and trimmed again; a surrogate pair split by the cut leaves U+FFFD in place of its half. Missing or `null` reads as empty. May end empty |
| `D`, `N` | kept only if a device id (32 characters, GUID "N" form, either case); otherwise as if null. Kept as written |
| `J` | kept only if 8 to 64 characters, each in 21..7E; otherwise as if null |

Device ids (`D` and `N` against the own id) and request ids (`R` against the stored one) are compared exactly, case included.

### 6.3 Refusals before the kind

In this order:

1. `B` is not null and not exactly `holm`: refused.
2. `K` is `response` and `C` is neither null nor empty: refused.
3. `K` is `device` and `Y` is `phone` in any ASCII letter case: refused.

New Holm writes none of these.

### 6.4 Time

After the note has opened (6.1 to 6.3 and 6.5), and after the check whether the sender is blocked (`docs/features/friends.md`, FRD-012, order in
`docs/architecture.md` 4.2), a note is dropped unless `now - 605,100 <= T <= now + 300` (seconds; 605,100 is 7 days plus
5 minutes). How fresh each kind must be to be acted on is in the feature chapters (FRD-012, FRD-013, CHT-006); the table in 6.6
names the numbers 2.10.1 uses.

### 6.5 Kind by kind

A note opens only if its kind's condition holds. A kind not in this table, or `K` null, is unopened. GUID "N" means 32 hex
digits in either case, after white space at both ends (`char.IsWhiteSpace`) is skipped; the id is then kept **as written**, white space
and case included, not changed. A device id (6.2) allows no white space.

| `K` | Opens when | Read as |
| --- | --- | --- |
| `files`, `stream`, `video-call` | `S` is standard Base64 (basics 6.2) of exactly 16 bytes | the secret. `S` that is not Base64 refuses the note |
| `added` | `C` holds a friend code whose key equals the sender | the code |
| `request` | as `added`, and `R` is a GUID "N" | code, `R`; `X` only if 32 lower-case hex digits, else as if null |
| `response` | `R` is a GUID "N" and `A` is not null | `R`, `A` |
| `cancel-request` | as `added`, and `R` is a GUID "N" | code, `R` |
| `removed`, `wave`, `waiting` | always | nothing more |
| `ping`, `here` | always | activity and count below |
| `profile` | always | profile below |
| `chat` | `M` gives a message (below) and `I` is a GUID "N" | text, `I`; `C` only if at most 200 units, kept as written (matched to a friend by the key it holds, in canonical form); `G` = `true` makes it a GIF if the message text passes checks 1 to 3 of `formats-neighbours` 8.1; the GIF's link is then the clean form of it (the length limit is checked on the text as it came only, not again on the clean form), else the message is plain text |
| `react` | `I` is a GUID "N", and `M` is null or gives a reaction | emoji or none; `C` as in `chat` |
| `device` | `D` is a device id | `H` = `true` is a question |
| `group-invite` | `E` is a GUID "N"; `M` has at most 2136 units, is standard Base64 (basics 6.2) and decodes to 1 to 1600 bytes | the part's text, read by 6.7 |
| `group-chat` | `E` and `I` are GUID "N" and `M` gives a message | as `chat`, with `E` |
| `group-react` | as `react`, and `E` is a GUID "N" | as `react`, with `E` |
| `group-leave` | `E` is a GUID "N" | `E` |
| `chat-edit` | as `chat` | text, `I`, `C` |
| `group-chat-edit` | as `group-chat` | text, `I`, `E` |

The friend code in `C` is found in the text by the pattern `WNF1\.[A-Za-z0-9_-]{40,2000}` (texts over 10,000 characters are not
searched) and read as in `formats-identity`.

**Message from `M`:** `M` has at most 2000 units and is standard Base64 (basics 6.2), else no message. The bytes are read
as UTF-8; invalid sequences become U+FFFD. Then the message rule of 4.2: basics 7.2 with *keep line breaks* and *allow joiner*,
trimmed; refused if empty, over 1500 bytes or over 40 LF.

**Reaction from `M`:** `M` has at most 2000 units and is standard Base64; the bytes are read as UTF-8 (invalid
sequences become U+FFFD). No character is removed (the message rule is not applied); the text is trimmed, then refused if it has 0 or more than 16 UTF-16 units, any
control, white space or unsafe format unit (basics 7.2 items 3 to 6, joiner allowed); refused unless it is exactly 1 grapheme
cluster; refused if it is one unit that is a letter (basics 7.4) or a decimal digit (general category Nd), if its first character is a letter (basics 7.4, but here a surrogate pair counts as one character: U+1D400 is a
letter, U+1F600 is not; *computed* on .NET 10), or if its first unit is
ASCII punctuation (general category P*: ``!"#%&'()*,-./:;?@[\]_{}``, not `` $+<=>^`|~ ``) and it has more than 3 units.

**Activity (`ping`, `here`):** none if `Y` is not exactly (case included) one of the five kinds or `V` is empty after basics 7.3 with 80. Otherwise
title `V` and detail `W` by basics 7.3 with 80, start `Z` (null gives 0, below 0 gives 0). `Q` is kept only if 0 to 10,000, also when the activity is none.

**Profile:** name = `F` (after 6.2) by basics 7.3 with 40, or empty; status `U` by basics 7.3 with 60; colour `O` only if `#` and
six hex digits, then upper-cased, else none; picture `P` only if at most 2000 units, standard Base64 and a picture of 4.2,
else none. A bad picture does not refuse the note. An empty name leaves the friend's name as it was.

### 6.6 Freshness used by 2.10.1

*Age* is the smaller of "now minus `T`" and the age by the relay's clock, as long as now minus `T` is at most 645 s; beyond
that, now minus `T`. A negative "now minus `T`" counts as 0. The *age by the relay's clock* (also *relay age*) is the age of
`formats-relay` 4.3, never below 0; *arrival* is now minus the relay age, the time the note reached the relay, not the time
this computer got it. The numbers belong to the friends and chat designs; they are here because a writer must know them.

| Kind | Acted on if age at most |
| --- | --- |
| `ping`, `here` | 30 s |
| `video-call` | 30 s |
| `files` | 45 s |
| `stream` | 60 s |
| `waiting` | 24 h |
| `request` | 2 days, by `T` and by the relay's clock |
| `device` (own) | 30 s |
| `chat`, `group-chat` | always; the shown time is `T` held between arrival minus 600 s and arrival; for an own echo it is the smaller of `T` and arrival |
| `wave` | 120 s |
| `response`, `cancel-request`, `added`, `removed`, `profile`, `react`, `chat-edit`, `group-invite`, `group-react`, `group-leave`, `group-chat-edit`, and every own chat or group note | no limit beyond 6.4 |

The wave limit is owned by FRD-017.

### 6.7 Reading a group list part

1. The text is the decoded bytes of `M` read as UTF-8: an invalid sequence becomes U+FFFD, and a byte order mark stays as
   U+FEFF, so item 2 refuses it. The text is not blank and has at most 1600 bytes of UTF-8.
2. It is read as JSON by basics 5 (names case-sensitive, `id` not `Id`).
3. `id` is a GUID "N", and equals the note's `E` exactly (ordinal, so the case must match).
4. `n` gives a name by basics 7.3 with 40; empty refuses.
5. `q` is 1 to 16, `p` is 0 to `q - 1`, `v` is 1 to 1,000,000. A missing one of the three counts as 0, so a part without `q` or
   `v` is refused; a `null` or a value that is not a whole number refuses the part.
6. `m` has 1 to 16 entries, counted before duplicates are dropped; a missing or `null` `m`, or an entry that is `null` or not an
   object, refuses the part. Each entry: `k` and `t` not null; `t` an inbox name; `k` a P-256 key (kept canonical); `s` null or,
   after trimming and cutting every trailing `/` (a blank `s` becomes `https://ntfy.sh`), at most 200 characters and a safe inbox server (`formats-identity`); `n` by
   basics 7.3 with 40, or `Friend` if empty. One bad entry refuses the part. A second entry with the same key is dropped.
7. `c` is kept only if a valid colour, upper-cased.

Parts of one list are put together by sender, `id` and `v`; how long they wait and how many are kept is owned by CHT-013.
Within one such list, as 2.10.1 does it:

- a part with a `p` already there takes the earlier one's place; the list keeps the time of its first part;
- a part whose `q` differs from the list's starts the list again with this part alone, and with its time;
- the list is complete when every `p` from 0 to `q - 1` is there. Name and colour are those of part 0. The members are
  those of the parts in the order of `p`; of two with the same key the first is kept, and only the first 16 are kept;
- a complete list with fewer than 2 members is ignored.

A part that fails these checks is thrown away. 2.10.1 does not put its replay id (6.8) in the stored list, except for an own
note, whose id is stored before anything else is looked at. New Holm changes nothing for such a part and answers the note as
any ignored note (`docs/design/chat.md`, step I9): from a friend, own computer or group member `Relay::Done(ticket)`, so the
id is stored; from a stranger `Relay::Drop(ticket)`, so it is not.

### 6.8 Replay id

Each opened note has a replay id, which `settings.json` keeps in the list of handled notes (`formats-files`):

- `n:` and `J` (after 6.2), when `J` is there;
- otherwise `h:` and base64url without padding of SHA-256 over the UTF-8 of `wnf1 `, the sender key part, a space and the sealed
  part, where both parts are first decoded and written again as base64url without padding.

New Holm must make the same ids, so that a note handled by old Holm is not handled again after the update.

## 7. Vectors

All *computed* on 2026-12-27 by two throwaway programs outside the repository: one in Python (`cryptography` 51.0.1) that seals
from the text of this contract, and one on .NET 10 (SDK 10.0.402) that serializes with `System.Text.Json` and the relaxed
encoder, derives the key with `ECDiffieHellman.DeriveKeyFromHash` and opens with `AesGcm`. Both agree on every value.

### 7.1 Test keys

Private scalars are SHA-256 of the ASCII label, taken modulo the P-256 order. These are test keys only.

| | Ann (sender) | Ben (recipient) |
| --- | --- | --- |
| Label | `holm test key A` | `holm test key B` |
| Scalar (hex) | `8c79571e3614178b847d0efd939967e5676aace497f675ce26eba30f73582567` | `c97fa0295d0c300484e4f8f281e5c6f7bf007e0ba817a514946c3b3d58b9ad60` |
| Public key text | `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ` | `MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ` |
| Inbox name | `wnf-w5ldl65a5wszbikvrhuwqfsoly` | `wnf-pid7whbfy3q43onp4fssuvfqbe` |

V0, note key between Ann and Ben (3.1), the same from both sides:
`4ee1635fc90b402edb72634522247aa999a066a81405f94c88192458ea699e7b`.

### 7.2 V1: a chat message from Ann to Ben

Message "Hi 👋", id `0f8fad5bd9cb469fa16570867728950e`, `T` = 1798358400 (2026-12-27T08:00:00Z), `J` = `AAECAwQFBgcICQoL`,
GCM nonce 10 11 12 … 1B. Plain JSON (relaxed encoder; `+` stays as it is):

```
{"K":"chat","F":"Ann","T":1798358400,"S":null,"C":null,"R":null,"A":null,"U":null,"O":null,"P":null,"M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e","Y":null,"V":null,"W":null,"Z":null,"Q":null,"G":null,"X":null,"D":null,"N":null,"H":null,"J":"AAECAwQFBgcICQoL","B":"holm","E":null}
```

Outer text, 554 characters:

```
wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobvLK6_8ZsSQmaYdFICru1Xz7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOUQSr7HnjXGcw0FIQEutM2nhljfNsxsXVyy5_hyCzKNmh5PZH3NlNg
```

Ben opens it to a chat message "Hi 👋" with that id and `T`. Its replay id is `n:AAECAwQFBgcICQoL`.

### 7.3 V2: the same without `J`

The same note with `J` = null (as notes of versions without `J` arrive), same nonce. Outer text, 535 characters:

```
wnf1 MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ EBESExQVFhcYGRobmRZlkcAIGn1QhSH7ltG-4z7DsqYzSys5SVTBpcrOM2X91u2pKjw9ACui7ijZho8BChdiI-F0MtOvoSdZzWzGKr31m2ZUc9ues1A2mdJ0KnS3IdZHZpdQs_0DShsOSK8wCPZD76fCXMq1YvSMjRIpsYfhTYiujEzChLnhQDznW_beHW74UHDZcrirhz4qufFcwjrcv08K0E3XCtFs62h8-Q3RED6bhQ1TUPzUT74eaULCkVbN4zx82iiSxaEO7laPI5biQA3nUG3So-gsLPLJjJhX_Yqa4EG3l2QvY2EK28IWEAdXDNNPHNezWXyWVM5ybXsfxUG2za8pAB5UvCLpalhVz1qtwPezaWkCOQgmgpiI7kTvvyFHTG6DQCqP8TnVn0xBGTk
```

It opens like V1. Its replay id is `h:OuW7UGgybuBXByO5p3bC38VHbufEy6ybAppsHzyeeuk`.

### 7.4 V3: a group list part

Group `5d8e3c1a9b2f4e6a8c7d0b1e2f3a4b5c`, name "Trip ✈" (U+2708 stays as it is in the relaxed encoder), no colour, version 1,
members Ann and Ben with server `https://relay.holmnotch.ch`. One part, 502 bytes:

```
{"id":"5d8e3c1a9b2f4e6a8c7d0b1e2f3a4b5c","n":"Trip ✈","v":1,"p":0,"q":1,"m":[{"k":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEVtxLOuqW7V9elCLImX1GvnSHoe6aeEVkvzYK6sVFqeqe-2xjwNLnXx9UnKgUUYLF4pfcFKHkHTZfTR0hjoM1tQ","n":"Ann","t":"wnf-w5ldl65a5wszbikvrhuwqfsoly","s":"https://relay.holmnotch.ch"},{"k":"MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEFsJKwAEz0F1yHLivRKOq8eXdGBNaH71PSaRAYV43nl_gSaz3ukFTRLbaX6XrIN4WDfONtGbiPM5KwYThKxiIEQ","n":"Ben","t":"wnf-pid7whbfy3q43onp4fssuvfqbe","s":"https://relay.holmnotch.ch"}]}
```

`M` of its note is the standard Base64 of these bytes (672 characters, starting `eyJpZCI6IjVkOGUzYzFh`).

### 7.5 Refusals

Each input is a note from Ann to Ben, sealed as in V1 (same nonce) around the plain JSON shown; members not shown are absent.
"Unopened" and "refused" end the same way for the reader. All results *computed* with the .NET program, which follows 6.1 to 6.5.

| ID | Input | Result |
| --- | --- | --- |
| R1 | V1 opened with Ann's inbox name as associated data | refused (tag) |
| R2 | V1 with ` x` appended | refused (three parts) |
| R3 | `{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e","B":"x"}` | refused (`B`) |
| R4 | V1 with `==` appended to the sealed part | opens like V1 |
| R5 | `{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw==","I":"0f8fad5b-d9cb-469f-a165-70867728950e"}` | unopened (`I` with hyphens) |
| R6 | the same with `"I":"0F8FAD5BD9CB469FA16570867728950E"` | opens; `I` kept in upper case |
| R7 | `{"K":"chat","F":"Ann","T":"1798358400","M":"SGkg8J+Riw==","I":"0f8fad5bd9cb469fa16570867728950e"}` | refused (`T` is text) |
| R8 | `{"K":"chat","F":"Ann","T":1798358400,"M":"SGkg8J+Riw","I":"0f8fad5bd9cb469fa16570867728950e"}` | unopened (`M` without padding) |
| R9 | `{"K":"files","F":"Ann","T":1798358400,"S":"AAECAwQFBgcICQoLDA0O"}` | unopened (secret of 15 bytes) |
| R10 | `{"K":"files","F":"Ann","T":1798358400,"S":"AAECAwQFBgcICQoLDA0ODw=="}` | opens, secret 00..0F |
| R11 | `{"k":"chat","F":"Ann","T":1798358400}` | unopened (`k` does not fill `K`) |
| R12 | `{"K":"poke","F":"Ann","T":1798358400}` | unopened (unknown kind) |

### 7.6 Vectors still missing

The job of section 8 records these. Each name is the `<case>` of its file (`docs/design/ci.md`, step V2); the V and R vectors
above use their ids as they stand. Inputs not given are those of V1 (Ann to Ben, `F`, `T`, `J`).

**One note per kind**, `K-<kind>` for the note to a friend and `O-<kind>` for the own note (`files`, `chat`, `react`, `chat-edit`
and the group kinds have both; `device` has only `K-device`, which is itself an own note). An own note is from Ann to Ann.
Members take these values, only where 4.1 gives the kind the member:

| Member | Value |
| --- | --- |
| `S` | bytes 00 to 0F |
| `C` | `K-` notes: Ann's friend code (`formats-identity`) with the server `https://relay.holmnotch.ch`; own notes: Ben's public key text |
| `R` / `X` | `11111111111111111111111111111111` / `0123456789abcdef0123456789abcdef` |
| `A`, `H` | `true` |
| `M` | the message "Hi 👋"; for `react` and `group-react` the emoji 👍; for `group-invite` the bytes of V3 |
| `I`, `E` | the message id of V1, the group id of V3 |
| `U` / `O` / `P` | `Busy` / `#FF8800` / the 9 bytes FF D8 FF E0 00 00 00 00 00 |
| `Y` / `V` / `W` / `Z` / `Q` | `music` / `Song` / `Artist` / `T` / 3 |
| `D` / `N` / `F` of own notes | 31 zeros and `1` / 31 zeros and `2` / `ANN-PC` |

**Writing** (`W`):

| ID | Input | Expected |
| --- | --- | --- |
| W1 | profile name: 39 times `a`, U+1F600, `b` | `F` is the 39 `a` |
| W2 | `here` with `Y` = `music`, `V` = `Song`, `W` = 80 clusters of `a` with 100 times U+0301 each | `W` loses whole clusters from its end until the outer text has at most 4096 characters; new Holm only, not recorded |
| W3 | the group of V3 with Ann followed by Ben's entry 11 times | the parts, as texts |
| W4 | reactions 👍; 31 FE0F 20E3; U+2764 U+FE0F; U+1F1E8 U+1F1ED; `a`; `👍👍`; `7` | the first four are written as they are, the last three make no note |

**Reading** (each must give the result of the rule named):

| ID | Input | Result |
| --- | --- | --- |
| R13 | V1 lengthened with `A` to 4097 characters | refused (6.1) |
| R14 | a sealed part of 29 bytes | refused (6.1) |
| R15 | `response` with `R`, `A` and `C` = `x` | refused (6.3) |
| R16 | `device` with `D` and `Y` = `phone` | refused (6.3) |
| R17 | `chat` with an `M` of 2001 times `A` | unopened |
| R18 | `chat` whose message has 41 LF | unopened |
| R19 | `react` with two emoji | unopened |
| R20 | a group part of 1601 bytes | unopened (6.5) |
| R21 | a group part with `q` = 17 | opens; part thrown away (6.7) |
| R22 | a `group-invite` whose `E` is the group id in upper case, the part's `id` in lower case | opens; part thrown away (6.7) |
| P1 | V2 with `==` appended to the sealed part | replay id as V2 (6.8) |

The writer's tests compare the plain JSON and the parts. Byte-for-byte outer texts (V1, V2) need the fixed nonce: they are
tests inside `holm-crypto`, on its private sealing step that takes the nonce; no public function takes one.

## 8. Open points

| Point | Test that settles it |
| --- | --- |
| No vector is *recorded* from 2.10.1 | CI job *reference data* (`ci.md`): a small program seals the cases of 7.6 with the unchanged 2.10.1 code and the test keys of 7.1 and stores the plain JSON inside (2.10.1 draws its nonce and `J` itself; the recorder puts the `J` of V1 in their place), and records what 2.10.1 does with V1, V2, R1 to R22 and P1; new Holm is compared with these |
| The sender key rules of 6.1 item 4 are not *recorded* | The same job opens V1 with the sender key padded with `=` (opens) and with a compressed key (refused) |
| The byte order mark refusal of 6.1 item 6 is *computed*, not *recorded* | The same job with `EF BB BF` before V1's JSON (refused) |
| What 2.10.1 shows for a name split by the 40-unit cut (6.2) | The same job with a 41-unit name whose unit 40 is a high surrogate: it must give U+FFFD when stored, as new Holm does |
| The version that brought the group kinds, edits, `J`, `B`, `X`, `Q` and `E` | `git log` of the old repository, or the release notes on the website; it changes nothing in the bytes |
