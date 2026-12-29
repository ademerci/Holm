# Format contract: shared rules

Every other format contract (`formats-identity`, `-notes`, `-channel`, `-files`, `-account`, `-relay`, `-transfer`,
`-streams`, `-update`, `-neighbours`) refers to this file for text, JSON, numbers, times, Base64 and text cleaning,
and does not repeat it. **State:** finished as far as a script can check. Every vector below is *computed*: made on
2026-12-27 and 2026-12-29 by a throwaway program on .NET 10 (SDK 10.0.402, Windows), the runtime 2.10.1 ships with, using the same
library calls 2.10.1 uses (not by a script written from this text). No vector is *recorded* from a running 2.10.1; section 9 names the job that will record them.

Words used below:

- **Old Holm** is 2.10.1 and every earlier version that is still running. **New Holm** is the Rust version.
- **Unit** is one UTF-16 code unit. .NET texts are sequences of units; a character beyond U+FFFF is two units
  (a surrogate pair). Several rules below work on units, not on code points. They are marked *per unit*.
- **Where the code is.** The rules of sections 2 to 7 are written once, in `holm-base` (JSON writer and reader, times,
  Base64, text cleaning, UTF-16 order); every crate that needs one calls it. There is one writer, Holm's own code in
  `holm-base`. It may implement `serde_json`'s formatter trait (`docs/architecture.md` 7.3) or put out the bytes
  itself; either way it takes each value by its kind (3.4), so Base64 of bytes and times are not escaped, and a NaN or
  infinity is an error, not `null`. How a caller states a value's kind, the member order, the names and the leaving out
  of nulls is `holm-base`'s own choice. The reader splits a document into members with their raw text, using a `serde`
  visitor (which sees every member in order, also a repeated name) over `serde_json` (feature `raw_value`), and checks
  each value by section 5 itself. A reader derived with `serde` on a record type does not follow section 5 (it refuses a repeated
  name, for one) and is not used for these formats.
- **Default encoder** and **relaxed encoder** are the two ways old Holm writes JSON (section 3; one message has a
  third form, 3.2). Each contract says, per file or message, which one it uses, whether null members are written, and how members are named.
- *Refused* means: the whole value (file, message, member, as the contract says) is not taken. What happens then is
  in the contract or design document that reads it.

## 1. Who reads and writes these rules

| Rule | Written by | Read by |
| --- | --- | --- |
| Text as UTF-8 | old and new Holm, the relay, the account service | everybody |
| Default encoder | old Holm for its local files and most messages | old and new Holm |
| Relaxed encoder | old Holm for `account.json`, the account sections and notes | old and new Holm |
| JSON reading | old Holm with the strict reader (section 5) | new Holm must accept all old Holm writes |
| Base64, base64url, Base32 | old and new Holm | old and new Holm |
| Text cleaning and length | old Holm before it shows or keeps a name or line | new Holm, same result |

## 2. Text

1. Every text on the wire and in a file is UTF-8. New Holm writes no byte order mark.
2. A file that old Holm reads as text may start with the UTF-8 byte order mark `EF BB BF`; the mark is skipped. Old Holm
   reads its JSON files as text, so this holds for every JSON file of `formats-files`. A body received over the network is
   not a file: there, a byte order mark is refused like any other byte that cannot start JSON (vector J18).
   - A JSON file is decoded by its mark: UTF-8, UTF-16 LE or BE, UTF-32 LE or BE; without a mark as UTF-8. The UTF-32
     marks are tested first: `FF FE 00 00` is UTF-32 LE, not UTF-16 LE before U+0000 (F7). A byte that is
     not valid becomes U+FFFD and the file is read on (vectors F1, F2).
     How many U+FFFD: in UTF-8 one for each longest start of a valid sequence that breaks off, and one for each other
     bad byte (what Rust's `from_utf8_lossy` does); in UTF-16 one for each unpaired surrogate unit and one for an odd last
     byte; in UTF-32 one for each unit that is a surrogate or above 10FFFF, and one for 1 to 3 bytes left at the end
     (vectors F3 to F6).
   - A network body is UTF-8 only. By default it is read from the bytes: a byte that is not valid refuses the value when
     it stands in a text or dictionary key that is read; in a member that is skipped (rule 5.5), or in its name, it is
     ignored; outside a string it is a syntax error like any other byte (vectors J33 to J35). `serde_json` cannot split
     such a body. The reader therefore hands it a copy in which each bad byte is `?`, notes the positions, and refuses a
     read text or dictionary key that covers one of them. A member's raw text that the reader hands out is cut from the
     original bytes, each bad sequence as U+FFFD, never with the `?`.
   - Exception: where old Holm turns the bytes into a text before it parses them, every bad sequence becomes U+FFFD and
     the text is read as usual. The contract says where (`formats-relay` 4.2, `formats-neighbours` 2.2).
   - The plain content of a sealed file is not read as a file. That of `chats.json` is turned into a text first, as in the
     exception above; a byte order mark in it is not skipped and refuses it. That of `totp.json` is read as a network body.
3. New Holm never produces a lone surrogate; a raw text it keeps unchanged (end of section 5) is written as it stands,
   also with such an escape in a skipped value or an unknown member (J26, J30). Old Holm writes a lone surrogate unit as `\uFFFD` in both encoders (vector E14).
   New Holm holds U+FFFD itself in such a place and writes it by the rules of section 3: `\uFFFD` under the default
   encoder, the raw character under the relaxed one (E18). The value read back is the same; only the bytes differ from
   old Holm's, and no setting value that is compared as raw text (section 5) holds such a half.
4. **Order of texts** (wherever a contract says "sorted"): compare unit by unit, by number. A character beyond U+FFFF
   therefore sorts before U+E000..U+FFFF, because its first unit is D800..DBFF. Rust's `str` order compares bytes of
   UTF-8, which gives a different order for exactly these characters; new Holm must compare the UTF-16 units
   (`encode_utf16`).
   - Vector O1 (*computed*): `"\u{F000}", "😀", "a", "B", "é"` sorted gives `B a é 😀 \u{F000}`.
5. **Upper case** of a hex colour or Base32 text is ASCII upper case only (`A`..`Z`); these texts hold no other letters
   when they are valid.

## 3. Writing JSON

Both encoders write compact JSON: no spaces, no line breaks, members in the order the contract lists them, a list as
`[a,b]`. The entries of a dictionary keep the order in which they were read, new ones follow at the end, unless the
contract names an order; a reader must not depend on it. A member name or dictionary key is a text and is escaped like one. Escapes in texts use the six short forms
`\b \f \n \r \t \\` where they apply (the relaxed encoder also `\"`), and otherwise `\u` with **four capital hex
digits** (`\u003C`, never `\u003c`). The slash `/` is never escaped. A character beyond U+FFFF that must be escaped is
written as two escapes of its surrogate units (U+1F600 is `\uD83D\uDE00`).

### 3.1 Default encoder

Only these code points stay as they are, all others are escaped:

```
20-21  23-25  28-2A  2C-3B  3D  3F-5B  5D-5F  61-7E
```

So `"` is `\u0022`, `&` `'` `+` `<` `>` and the backtick are `\u0026 \u0027 \u002B \u003C \u003E \u0060`, `\` is `\\`,
the five controls with short forms use them, every other control and every code point from 7F upward is `\u` escaped.

### 3.2 Relaxed encoder

Everything stays as it is, except:

- 00-1F (short forms where they exist, else `\u`), `"` as `\"`, `\` as `\\`;
- every code point beyond U+FFFF, always, as two escapes;
- every BMP code point in this list (hex, ranges include both ends; measured with .NET 10, section 9 says how to make it
  again):

```
0000-001F 0022 005C 007F-00A0 0378-0379 0380-0383 038B 038D 03A2 0530 0557-0558 058B-058C 0590 05C8-05CF
05EB-05EE 05F5-05FF 070E 074B-074C 07B2-07BF 07FB-07FC 082E-082F 083F 085C-085D 085F 086B-086F 088F 0892-0896
0984 098D-098E 0991-0992 09A9 09B1 09B3-09B5 09BA-09BB 09C5-09C6 09C9-09CA 09CF-09D6 09D8-09DB 09DE 09E4-09E5
09FF-0A00 0A04 0A0B-0A0E 0A11-0A12 0A29 0A31 0A34 0A37 0A3A-0A3B 0A3D 0A43-0A46 0A49-0A4A 0A4E-0A50 0A52-0A58
0A5D 0A5F-0A65 0A77-0A80 0A84 0A8E 0A92 0AA9 0AB1 0AB4 0ABA-0ABB 0AC6 0ACA 0ACE-0ACF 0AD1-0ADF 0AE4-0AE5
0AF2-0AF8 0B00 0B04 0B0D-0B0E 0B11-0B12 0B29 0B31 0B34 0B3A-0B3B 0B45-0B46 0B49-0B4A 0B4E-0B54 0B58-0B5B 0B5E
0B64-0B65 0B78-0B81 0B84 0B8B-0B8D 0B91 0B96-0B98 0B9B 0B9D 0BA0-0BA2 0BA5-0BA7 0BAB-0BAD 0BBA-0BBD 0BC3-0BC5
0BC9 0BCE-0BCF 0BD1-0BD6 0BD8-0BE5 0BFB-0BFF 0C0D 0C11 0C29 0C3A-0C3B 0C45 0C49 0C4E-0C54 0C57 0C5B-0C5C
0C5E-0C5F 0C64-0C65 0C70-0C76 0C8D 0C91 0CA9 0CB4 0CBA-0CBB 0CC5 0CC9 0CCE-0CD4 0CD7-0CDC 0CDF 0CE4-0CE5 0CF0
0CF4-0CFF 0D0D 0D11 0D45 0D49 0D50-0D53 0D64-0D65 0D80 0D84 0D97-0D99 0DB2 0DBC 0DBE-0DBF 0DC7-0DC9 0DCB-0DCE
0DD5 0DD7 0DE0-0DE5 0DF0-0DF1 0DF5-0E00 0E3B-0E3E 0E5C-0E80 0E83 0E85 0E8B 0EA4 0EA6 0EBE-0EBF 0EC5 0EC7 0ECF
0EDA-0EDB 0EE0-0EFF 0F48 0F6D-0F70 0F98 0FBD 0FCD 0FDB-0FFF 10C6 10C8-10CC 10CE-10CF 1249 124E-124F 1257 1259
125E-125F 1289 128E-128F 12B1 12B6-12B7 12BF 12C1 12C6-12C7 12D7 1311 1316-1317 135B-135C 137D-137F 139A-139F
13F6-13F7 13FE-13FF 1680 169D-169F 16F9-16FF 1716-171E 1737-173F 1754-175F 176D 1771 1774-177F 17DE-17DF
17EA-17EF 17FA-17FF 181A-181F 1879-187F 18AB-18AF 18F6-18FF 191F 192C-192F 193C-193F 1941-1943 196E-196F
1975-197F 19AC-19AF 19CA-19CF 19DB-19DD 1A1C-1A1D 1A5F 1A7D-1A7E 1A8A-1A8F 1A9A-1A9F 1AAE-1AAF 1ACF-1AFF 1B4D
1BF4-1BFB 1C38-1C3A 1C4A-1C4C 1C8B-1C8F 1CBB-1CBC 1CC8-1CCF 1CFB-1CFF 1F16-1F17 1F1E-1F1F 1F46-1F47 1F4E-1F4F
1F58 1F5A 1F5C 1F5E 1F7E-1F7F 1FB5 1FC5 1FD4-1FD5 1FDC 1FF0-1FF1 1FF5 1FFF-200A 2028-2029 202F 205F 2065
2072-2073 208F 209D-209F 20C1-20CF 20F1-20FF 218C-218F 242A-243F 244B-245F 2B74-2B75 2B96 2CF4-2CF8 2D26
2D28-2D2C 2D2E-2D2F 2D68-2D6E 2D71-2D7E 2D97-2D9F 2DA7 2DAF 2DB7 2DBF 2DC7 2DCF 2DD7 2DDF 2E5E-2E7F 2E9A
2EF4-2EFF 2FD6-2FEF 3000 3040 3097-3098 3100-3104 3130 318F 31E6-31EE 321F A48D-A48F A4C7-A4CF A62C-A63F
A6F8-A6FF A7CE-A7CF A7D2 A7D4 A7DD-A7F1 A82D-A82F A83A-A83F A878-A87F A8C6-A8CD A8DA-A8DF A954-A95E A97D-A97F
A9CE A9DA-A9DD A9FF AA37-AA3F AA4E-AA4F AA5A-AA5B AAC3-AADA AAF7-AB00 AB07-AB08 AB0F-AB10 AB17-AB1F AB27 AB2F
AB6C-AB6F ABEE-ABEF ABFA-ABFF D7A4-D7AF D7C7-D7CA D7FC-F8FF FA6E-FA6F FADA-FAFF FB07-FB12 FB18-FB1C FB37 FB3D
FB3F FB42 FB45 FBC3-FBD2 FD90-FD91 FDC8-FDCE FDD0-FDEF FE1A-FE1F FE53 FE67 FE6C-FE6F FE75 FEFD-FF00 FFBF-FFC1
FFC8-FFC9 FFD0-FFD1 FFD8-FFD9 FFDD-FFDF FFE7 FFEF-FFF8 FFFE-FFFF
```

In words: controls, `"`, `\`, 7F-A0, every space other than 20 (1680, 2000-200A, 202F, 205F, 3000), 2028 and 2029,
private use (E000-F8FF), code points .NET 10 does not assign, the specials FFF0-FFF8, FEFF and FFFE-FFFF. The
list is the contract; the words are only a help. New Holm must carry the list as a table, not compute it from a Unicode
library, because a newer Unicode version would change it.

One message needs a third form (`formats-transfer` 4.3 says when): the default encoder, except that every character
from U+0080 up is written as its UTF-8 bytes, never escaped. The same writer in `holm-base` offers it.

### 3.3 Numbers

1. Whole numbers (C# `int`, `long`, enums written as numbers): plain decimal, `-` for negative, no `+`, no leading zeros,
   no `.0`. Range of `int` is -2147483648..2147483647, of `long` -9223372036854775808..9223372036854775807.
2. A `double` is written in the shortest form that reads back to the same value ("round trip"):
   - whole values without `.0`: `0`, `1`, `10000000000000000`;
   - negative zero stays `-0`;
   - an exponent is used when the value is at least `1E+17` or below `0.0001` (absolute value, not zero). The exponent
     is written `E`, a sign, and at least two digits: `1E+17`, `1.2345678901234568E+17`, `9E-05`, `1.5E-07`,
     `1.7976931348623157E+308`;
   - otherwise plain decimal: `0.1`, `0.0001`, `0.30000000000000004`.
3. A `float` follows the same rules with its own shortest digits and an exponent from `1E+09` upward and below `0.0001`:
   `100000000`, `1E+09`, `0.1`, `9E-05`, `-0`.
4. NaN and the infinities are never written; old Holm fails to write them. New Holm must not produce them. A value read
   as infinity (5, item 9) does not reach the writer: an unchanged member keeps its raw text, and the contract or design
   says which value is used instead (`storage.md` S3 step 8). If one reaches the writer all the same, the writer returns
   an error and nothing of that file or message is written (a settings file: `storage.md` S5 first replaces the value).

Rust's own float printing gives other forms (`1e17`, `9e-5`); new Holm needs a writer that produces exactly the
forms above. The shortest digits are those of Ryū or Grisu with round trip; only the layout (where the point and the
exponent go) differs.

### 3.4 Other value kinds

| Kind | Written as | Vector (*computed*) |
| --- | --- | --- |
| Text | `"…"` with the escapes of its encoder | E-vectors below |
| Boolean | `true`, `false` | |
| Null | `null`, or the member left out, as the contract says | |
| Bytes | standard Base64 with padding (section 6.1) in a JSON string; no bytes is `""`. Not escaped: `+` stays under both encoders | `[FB FF BF]` is `"+/+/"` |
| Enum | its number, unless the contract says "enums as text" | enum value 1 is `1` |
| Guid | lower case, 8-4-4-4-12 with hyphens | `"0f8fad5b-d9cb-469f-a165-70867728950e"` |
| Time | section 4. Not escaped: `+` stays under both encoders | |

This holds for values of these kinds only. A member of kind *text* that happens to hold Base64 or a time is escaped like
any text, so under the default encoder its `+` is `\u002B`.

### 3.5 Writing vectors (*computed*)

| ID | Value (code points) | Default | Relaxed |
| --- | --- | --- | --- |
| E1 | `"` | `"\u0022"` | `"\""` |
| E2 | `\` | `"\\"` | `"\\"` |
| E3 | `/` | `"/"` | `"/"` |
| E4 | 08 0C 0A 0D 09 | `"\b\f\n\r\t"` | `"\b\f\n\r\t"` |
| E5 | 01 | `"\u0001"` | `"\u0001"` |
| E6 | 7F | `"\u007F"` | `"\u007F"` |
| E7 | `<>&'+` and backtick | `"\u003C\u003E\u0026\u0027\u002B\u0060"` | ``"<>&'+`"`` |
| E8 | é (E9) | `"\u00E9"` | `"é"` |
| E9 | 😀 (1F600) | `"\uD83D\uDE00"` | `"\uD83D\uDE00"` |
| E10 | 2028 | `"\u2028"` | `"\u2028"` |
| E11 | FEFF | `"\uFEFF"` | `"\uFEFF"` |
| E12 | E000 | `"\uE000"` | `"\uE000"` |
| E13 | ❤ (2764) | `"\u2764"` | `"❤"` |
| E14 | lone unit D800 (old Holm only; new Holm cannot hold it, its case is E18) | `"\uFFFD"` | `"\uFFFD"` |
| E15 | A0 and 3000 | `"\u00A0"`, `"\u3000"` | `"\u00A0"`, `"\u3000"` |
| E16 | a record with members A = "a", L = null, N = 1, D = 2.5, E = enum 1 | `{"A":"a","L":null,"N":1,"D":2.5,"E":1}` | same |
| E17 | the same, names in camel case, null left out | `{"a":"a","n":1,"d":2.5,"e":1}` | same |
| E18 | U+FFFD | `"\uFFFD"` | the character U+FFFD itself, `EF BF BD` |
| E19 | `double` NaN, +infinity, -infinity; `float` NaN | refused (the writer returns an error) | the same |

## 4. Times

Times appear in two forms. Each contract says which form and which unit a member has.

1. **Unix time as a whole number** in seconds or in milliseconds since 1970-01-01T00:00:00Z, written as a JSON number
   (`long`). Old Holm uses both units in different places; the contract names the unit of every member.
2. **Time as text**, ISO 8601: `yyyy-MM-ddTHH:mm:ss`, then a point and 1 to 7 fraction digits only if the fraction is not
   zero (trailing zeros cut), then the zone:
   - a UTC time (C# `DateTime` of kind UTC) ends in `Z`;
   - a `DateTimeOffset` ends in its offset `+hh:mm` or `-hh:mm`, also `+00:00` for UTC;
   - a local `DateTime` ends in the computer's offset at that time;
   - an unspecified `DateTime` has no zone.

| ID | Value | Written (*computed*) |
| --- | --- | --- |
| T1 | 2026-12-27 08:05:03 UTC, `DateTime` | `"2026-12-27T08:05:03Z"` |
| T2 | T1 plus 1,234,500 ticks of 100 ns | `"2026-12-27T08:05:03.12345Z"` |
| T3 | T1, unspecified | `"2026-12-27T08:05:03"` |
| T4 | T1 as `DateTimeOffset` | `"2026-12-27T08:05:03+00:00"` |
| T5 | T4 plus 1 tick | `"2026-12-27T08:05:03.0000001+00:00"` |
| T6 | 08:05:03 at offset +01:00 | `"2026-12-27T08:05:03+01:00"` |

The finest unit is 100 ns (one tick). A time read from text is a value of `holm-base` holding the clock time in whole
ticks and its zone: UTC; an offset in minutes (`DateTimeOffset`); local, with this computer's offset at that instant
(`DateTime`); or none. Finer digits are cut, never rounded. A value writes the clock time and zone it holds, in the form
of item 2. So a text in that form writes back unchanged when it is read into the type that writes it (`Z` or no zone into
`DateTime`, an offset into `DateTimeOffset`, this computer's own offset into a local `DateTime`); reading converts the
others (R9, R10, R12). The program's clock `Wall` (`events-and-effects.md`) is milliseconds as a signed 64-bit number;
turning a time into `Wall` rounds down, towards the past. The computer's offset comes from the platform layer as a function `offset_at(Wall) -> minutes` that is handed to the
functions of `holm-base`; they make no system call. An offset with seconds (zone histories before about 1900) is cut
to whole minutes, towards zero, by the platform layer; what 2.10.1 does with such a time was not measured.

**The offset of a clock time `L`** (needed when a text without a zone becomes an instant, or a clock time without a zone
is used as local time; not for a text that carries an offset): take
`a = offset_at(L − 1 day)` and `b = offset_at(L + 1 day)`, `L` read as if it were UTC. An offset `o` of the two fits if
`offset_at(L − o) = o`. If exactly one offset fits, it is the answer. If none fits (the hour a clock change skips) or two
do (the repeated hour), the answer is the smaller one, the standard time (vector R7).

**Reading a time text** (a JSON string; `null` is refused unless the member may be null):

1. Either `yyyy-MM-dd` alone (midnight, no zone), or `yyyy-MM-ddTHH:mm`, then optionally `:ss`, then (only after `:ss`)
   optionally a point and 0 to 16 digits, of which the first 7 count and the rest are cut; then optionally a zone:
   `Z`, `+hh`, `+hh:mm`, `-hh` or `-hh:mm`, at most 14:00, minutes below 60. `T` and `Z` are capitals. Every field has
   exactly the digits shown, the date and clock time must exist (no hour 24, no second 60, year from 0001), there is no
   other character before or after, and for a text with a zone the time converted to UTC must stay inside years 0001 to
   9999. Both rules on the zone hold for both target types. A text without a zone read into a `DateTimeOffset` must stay
   inside those years with the computer's offset; into a `DateTime` it has no such limit. Anything else is refused.
2. Into a `DateTimeOffset`: the offset as written, `Z` is `+00:00`, no zone means the computer's offset at that time.
3. Into a `DateTime`: `Z` gives a UTC time; an offset (also `+00:00` and `-00:00`) gives the same instant as a local time
   of this computer: the clock time is the instant plus `offset_at(instant)`, and that offset is kept, so in the repeated
   hour it may be the larger one. A clock time that would fall after `9999-12-31T23:59:59.9999999` becomes exactly that
   (R14); one before `0001-01-01T00:00:00` becomes exactly that (not computed: it needs a computer west of UTC). No zone gives an unspecified time with the clock time as written. A member a contract calls *local time* is used as local
   time in the last two cases.

| ID | Text | Read (*computed*, computer in Europe/Zurich, +01:00 in January) |
| --- | --- | --- |
| R1 | `2027-01-15`, into `DateTime` | 2027-01-15 00:00:00, unspecified |
| R2 | `2027-01-15T08:05`, into `DateTimeOffset` | 2027-01-15T08:05:00+01:00 |
| R3 | `2027-01-15T08:05:03.123456789Z` | ticks `1234567`, UTC |
| R4 | `2027-01-15T08:05:03+14:00`, into `DateTime` | 2027-01-14 19:05:03, local |
| R5 | `...T08:05:03+0100`, `...t08:05:03Z`, `...T08:05:03z`, `2027-01-15 08:05:03`, `2027-01-15Z`, `...T08:05:03,5Z` | refused |
| R6 | `2027-01-15T24:00:00`, `2027-01-15T08:05:60`, `2027-02-29`, `0000-01-15`, `2027-01-15T08:05:00+14:01`, `0001-01-01T00:00:00+01:00`, `9999-12-31T23:59:59-01:00`, into either type; `0001-01-01T00:00:00` into `DateTimeOffset` | refused (`0001-01-01T00:00:00` into `DateTime` is taken) |
| R7 | `2027-03-28T02:30:00` and `2027-10-31T02:30:00`, into `DateTimeOffset` | both `+01:00` |
| R8 | `2027-01-15T08:05:03.99999999Z`, into `DateTime` | written back as `2027-01-15T08:05:03.9999999Z` |
| R9 | `2027-01-15T08:05:03+05:00`, into `DateTime` | written back as `2027-01-15T04:05:03+01:00` |
| R10 | `2027-01-15T08:05:03Z`, into `DateTimeOffset` | written back as `2027-01-15T08:05:03+00:00` |
| R11 | `2027-10-31T02:30:00+02:00` and `2027-10-31T02:30:00+01:00`, into `DateTime` | each written back unchanged |
| R12 | `2027-03-28T02:30:00+01:00`, into `DateTime` | written back as `2027-03-28T03:30:00+02:00` |
| R13 | `2027-01-15T08:05:03.1234567890123456Z` (16 fraction digits); the same with 17 digits; `2027-01-15T08:05:03+01:60` | ticks `1234567`, UTC; refused; refused |
| R14 | `9999-12-31T23:59:59+00:00`, into `DateTime`, then into `DateTimeOffset` | written back as `9999-12-31T23:59:59.9999999+01:00`; unchanged |

## 5. Reading JSON

These are the rules of old Holm's strict reader. New Holm must accept everything that old Holm writes, and where a
contract says a value must be refused, refuse it as below. The checks below run while the document is read, before
any member is used. A member the record does not have is *skipped*: only its JSON syntax and depth are checked.

1. One JSON value, then only white space (20, 09, 0A, 0D). Anything after it is refused (J19). At most 64 objects and
   arrays may stand inside one another, the outermost counted; 65 is refused (J32). Where a record is read, a root that
   is a list, number, text or boolean is refused. A root `null` is not refused: the reader answers "no record", and the
   contract or design says what that means.
2. No comments, no comma at the end of a list or object, no single quotes, no leading zeros (J13, J14, J22, J23), no
   unescaped control character (00-1F) inside a string, also in a skipped one (J42). The
   only exceptions are the readers a contract marks as *lenient*: `formats-neighbours` uses a lenient reader for
   imported designs (comments and a trailing comma allowed, depth at most 8) and for the Focumon extension (depth at
   most 4, no comments, no trailing comma). Those two follow this section only for the syntax; how they take members is in
   `formats-neighbours` 2.2.
3. Member names are compared **case-sensitively** and exactly; a member called `a` does not fill `A` (J7).
4. When a name appears twice, the **last** one wins (J1). Every appearance of a known name is checked, also one that is
   replaced later: one that would be refused alone refuses (J24). A file saved again holds a repeated name once: the last
   value, at the place of the first. A member name with a lone surrogate escape is refused
   in every object that is read, at any depth, also for an unknown member (J25, J29); inside a skipped value, names and
   texts with a lone surrogate are accepted (J26, J30). Dictionary keys follow the same rules as names: case-sensitive,
   the last one wins, every value is checked (J31), and a lone surrogate or bad UTF-8 in a key refuses.
5. Unknown members are ignored (J2).
6. A member that is missing keeps its default, as the contract states it.
7. `null` for a text, a list, a dictionary, a record (C# class), bytes or a member declared *or null* gives null, not the default
   (J6, J15). `null` for a whole number, a boolean, a `double`, a `float`, an enum, a Guid, a time or a value record
   (C# struct) is refused unless declared *or null* (J16). Inside a list the same rules hold for each element: `null` is
   an element of a list of texts and refused in a list of whole numbers (J27).
8. A whole number member takes only a JSON number without fraction and exponent that fits its range. `1.0`, `1e2`,
   `"1"`, `2147483648` for an `int` are refused (J3, J4, J5, J8). `-0` gives 0 (J21).
9. A `double` or `float` member takes any JSON number, not a text (J9). A number too large for its type becomes
   infinity (J10); the contract says where that must be refused afterwards.
10. A text member takes only a JSON string; a number is refused (J17). An escape that leaves a lone surrogate is
    refused (J20).
11. An enum written as a number takes any whole number (as in item 8: no fraction, no exponent, J43) that fits a signed
    32-bit integer, also one that names no value (J12); written as text
    (`"Two"`), it is refused unless the contract says "enums as text" (J11). Where it does, the reader takes the name in
    any ASCII case, a number, and a number inside a string (an optional `+` or `-` and decimal digits, leading zeros
    allowed); around a name or a number in a string, white space (7.3, item 2) is ignored (J28). A number in either form
    must fit a signed 32-bit integer. Any other text is refused, also a comma list of names, which old Holm never writes.
    Old Holm writes the exact name, or the number for a value without a name.
12. A bytes member takes standard Base64 with correct padding; white space inside the JSON string is skipped; bits after
    the last whole byte must be zero (section 6.1, vectors B12 to B15). Base64url is refused.
13. The reader reports every refused member of the record it reads, not only the first, each by its name in that record;
    a fault deeper inside counts for the member that holds it. A fault of the document itself (items 1 and 2, a lone
    surrogate in a member name) is reported apart and refuses the whole value. For a refused member old Holm refuses the
    whole value. What new Holm does (only that member takes its default, copy aside, failed load) is in the contract,
    `docs/architecture.md` 7.3 and `storage.md` S3; which members of `settings.json` make a load fail is the list of
    `storage.md` S3 step 6, which is the longer one and holds. Where they say nothing, the whole value is refused.
14. A boolean member takes only `true` or `false`; a list member only an array; a record or dictionary member only an
   object. `null` follows rule 7. Any other kind is refused (J36). A Guid member takes only a JSON string in the form
   8-4-4-4-12 with hyphens, hex digits of either case, nothing around it (J37). (A contract that calls a *text* member a
   GUID "N" checks it itself.)

Vectors (*computed*), read into a record `{ A: text?, L: list of int?, N: int, D: double, E: enum {One = 0, Two = 1} }`:

| ID | Input | Result |
| --- | --- | --- |
| J1 | `{"A":"x","A":"y"}` | A = "y" |
| J2 | `{"Z":5,"A":"x"}` | A = "x" |
| J3 | `{"N":1.0}` | refused |
| J4 | `{"N":1e2}` | refused |
| J5 | `{"N":"1"}` | refused |
| J6 | `{"A":null}` | A = null |
| J7 | `{"a":"x"}` | A = null (default) |
| J8 | `{"N":2147483648}` | refused |
| J9 | `{"D":"1.5"}` | refused |
| J10 | `{"D":1E400}` | D = infinity |
| J11 | `{"E":"Two"}` | refused |
| J12 | `{"E":7}` | E = 7 |
| J13 | `{"A":"x",}` | refused |
| J14 | `{/*c*/"A":"x"}` | refused |
| J15 | `{"L":null}` | L = null |
| J16 | `{"N":null}` | refused |
| J17 | `{"A":1}` | refused |
| J18 | bytes `EF BB BF 7B 7D` given as a network body | refused |
| J19 | `{"a":"x"} x` | refused; `{"a":"x"}` followed by CR LF and a space is taken |
| J20 | `{"A":"\ud800"}` | refused |
| J21 | `{"N":-0}` | N = 0 |
| J22 | `{"N":01}` | refused |
| J23 | `{"A":'x'}` | refused |
| J24 | `{"N":"1","N":2}` and `{"N":null,"N":1}` | refused |
| J25 | `{"\ud800":1}` | refused |
| J26 | `{"Z":"\ud800","N":1}` | N = 1 |
| J27 | `{"L":[null]}` | refused |
| J28 | `{"E":" two "}`, `{"E":"1"}`, `{"E":" +01 "}`, read with enums as text | E = 1 |
| J29 | member `S` is a record `{ X: int }`: `{"S":{"\ud800":1}}` | refused |
| J30 | `{"Z":{"\ud800":1},"N":1}` | N = 1 |
| J31 | member `M` is a dictionary of int: `{"M":{"a":1,"a":2,"A":3}}`, then `{"M":{"a":"x","a":2}}` and `{"M":{"a":null}}` | `a` = 2, `A` = 3; refused; refused |
| J32 | `{"Z":` + 63 `[` + 63 `]` + `}`, then the same with 64 | taken (64 levels); refused |
| J33 | network body `{"Z":"?","N":1}` and `{"?":1,"N":1}`, `?` standing for the byte FF | N = 1 |
| J34 | network body `{"A":"?"}`, the same byte | refused |
| J35 | network body `{"N":1}?`, the same byte | refused |
| J36 | member `B` is a boolean: `{"B":"true"}`, `{"B":1}`, `{"L":5}`, `{"S":[]}` | refused |
| J37 | member `G` is a Guid: upper-case hyphen form; the 32-digit form, `{…}`, a blank before it | taken; refused |
| J38 | `[]`, `5`, `"x"`, `true` where a record is read; `null` | refused; no record |
| J39 | `{"M":null}` | M = null |
| J40 | read with enums as text: `{"E":"-1"}`; `{"E":"2147483648"}`, `{"E":""}` | E = -1; refused |
| J41 | member `M` is a dictionary of int: `{"M":{"\ud800":1}}`; network body `{"M":{"?":1}}`, `?` standing for the byte FF | refused |
| J42 | `{"A":"?"}` and `{"Z":"?"}`, `?` standing for the byte 01 or 09 | refused |
| J43 | `{"E":1.0}`, `{"E":1e0}`; `{"E":-0}` | refused; E = 0 |
| F1 | file: `{"A":"`, byte FF, `"}` | A = U+FFFD |
| F2 | file in UTF-16 LE with its mark: `{"A":"é"}` | A = "é" |
| F3 | bytes `E2 82 61` as a file | U+FFFD, `a` |
| F4 | bytes `ED A0 80` as a file | three U+FFFD |
| F5 | UTF-16 LE: `FF FE 00 D8 61 00`, then `FF FE 61 00 62` | U+FFFD `a`; `a` U+FFFD |
| F6 | UTF-32 LE: `FF FE 00 00 00 D8 00 00` | U+FFFD |
| F7 | bytes `FF FE 00 00 35 00 00 00` as a file | the text `5` |

**Raw text matters.** Some readers compare the text of a value, not only the value. Old Holm compares the raw text of
each entry of `State.SettingsValues` in `account.json` with the text it would write itself; a different escape or number
form counts as a change by the user and overwrites the account. So new Holm writes every entry there in exactly the
relaxed form of section 3, also one it read in another form; an entry under a name it does not know keeps its raw text
(`formats-account` section 7 lays both down). Every other
unchanged member of a file keeps its text as read (`docs/architecture.md` 7.3).

## 6. Base64, base64url and Base32

### 6.1 Standard Base64 (written)

RFC 4648 section 4: alphabet `A-Z a-z 0-9 + /`, padding with `=` to a multiple of four characters, no line breaks. No
bytes is the empty text.

### 6.2 Reading standard Base64 outside JSON (a key file, a sealed file, a text in a field that holds Base64)

1. Blank (20), tab (09), CR (0D) and LF (0A) are skipped anywhere.
2. What is left must be a multiple of four characters, with `=` only as the last one or two; anything else is refused.
3. Every other character is refused, `-` and `_` among them.
4. Bits after the last whole byte may be anything and are dropped (B7, B9). New Holm must accept this, because old Holm
   accepts it; it must never write it.
5. The empty text gives no bytes.

### 6.3 Reading Base64 inside a JSON bytes member

As 6.2, but bits after the last whole byte must be zero (B15), and missing padding is refused (B13).

### 6.4 Base64url

1. **Writing:** standard Base64 of 6.1, then every `=` at the end removed, `+` replaced by `-`, `/` by `_`.
2. **Reading:** replace `-` by `+` and `_` by `/`, then add `=` until the length is a multiple of four, then read as in 6.2.
   So base64url without padding, with padding, and standard Base64 all give the same bytes (U1 to U4, U8). The length
   that decides how many `=` are added counts every character, white space too; this algorithm alone decides (U6, U7,
   U10, U11). So `AQI=` followed by one LF is refused (it becomes `AQI=` LF `===`). A text without white space whose length
   leaves a remainder of 1 after division by four is refused (U5). Loose last bits are accepted (U9).

### 6.5 Base32

RFC 4648 section 6 alphabet `ABCDEFGHIJKLMNOPQRSTUVWXYZ234567`, written in capitals, most significant bit first, no
padding; a last group of fewer than five bits is filled with zero bits on the right. How each Base32 text is read
(spaces, hyphens, lower case, lengths) differs per use and is in its own contract: the Beam code in `formats-channel`,
setup keys in `formats-neighbours` and `formats-files`.

### 6.6 Vectors (*computed*)

| ID | Input | Read as | Result |
| --- | --- | --- | --- |
| B1 | `+/+/` | 6.2 | FB FF BF |
| B2 | `AQI=` | 6.2 | 01 02 |
| B3 | `AQI` | 6.2 | refused |
| B4 | `AQI==` | 6.2 | refused |
| B5 | `A Q`, tab, `I`, CR LF, `=` | 6.2 | 01 02 |
| B6 | `-_-_` | 6.2 | refused |
| B7 | `AQJ=` | 6.2 | 01 02 |
| B8 | `AQ==` | 6.2 | 01 |
| B9 | `AR==` | 6.2 | 01 |
| B10 | empty | 6.2 | no bytes |
| B11 | `====`, `A===`, `AQI=AQI=` | 6.2 | refused |
| B12 | `"AQI="` | 6.3 | 01 02 |
| B13 | `"AQI"` | 6.3 | refused |
| B14 | `"A QI="` | 6.3 | 01 02 |
| B15 | `"AR=="` | 6.3 | refused |
| B16 | `"-_-_"` | 6.3 | refused |
| U1 | `AQI` | 6.4 | 01 02 |
| U2 | `AQI=` | 6.4 | 01 02 |
| U3 | `-_-_` | 6.4 | FB FF BF |
| U4 | `+/+/` | 6.4 | FB FF BF |
| U5 | `A` | 6.4 | refused |
| U6 | `AQ I` | 6.4 | refused |
| U7 | ` AQI` and `AQ`, LF, `I` | 6.4 | refused |
| U8 | `AQ` and `AQ==` | 6.4 | 01 |
| U9 | `AR` | 6.4 | 01 |
| U10 | `AQI=`, LF | 6.4 | refused |
| U11 | `AQI=` and four LF | 6.4 | 01 02 |
| W1 | bytes 01 02 | write 6.1 / 6.4 | `AQI=` / `AQI` |
| W2 | bytes FB FF BF | write 6.1 / 6.4 | `+/+/` / `-_-_` |

## 7. Text cleaning and length

### 7.1 Length

The length of a text is the number of **extended grapheme clusters** of Unicode text segmentation (UAX #29), what a
reader sees as one character. A limit "at most n characters" in a chapter, and in a contract on *one clean line* (7.3),
counts this way, unless it says "units" or "bytes". Every other limit "n characters" in a format contract (on an outer
text, Base64, a code, key, address, id or link, which are only measured) counts units, as old Holm does. Where a chapter
says "characters" and the contract of the same value counts units or bytes, the contract holds. In Rust this is `unicode-segmentation`'s `graphemes(true)`; measured equal to .NET on 57,267 of
57,267 texts (`docs/status.md`). The job of section 9 also records, for every scalar value, the length of `a` followed
by it and of it followed by `a`; a test of `holm-base` compares. A difference is handled as for the letters (7.4).

| ID | Text (code points) | Length (*computed*) |
| --- | --- | --- |
| L1 | family: 1F468 200D 1F469 200D 1F467 | 1 |
| L2 | two flags: 1F1E8 1F1ED 1F1E9 1F1EA | 2 |
| L3 | 65 301 (e with combining accent) | 1 |
| L4 | 61 0D 0A 62 | 3 |

### 7.2 Removing unsafe characters

Applied *per unit*, left to right, before a name, status, chat line or file name is shown or kept (the contract says
where and with which options). It removes:

1. a unit DB40 followed by a low surrogate, together with that low surrogate. This removes U+E0000..U+E03FF, the tag
   characters and the variation selectors supplement;
2. every control character (C0 00-1F, 7F, C1 80-9F), except LF when the option *keep line breaks* is on; with that
   option, every CR LF is first replaced by LF, and a CR alone is then removed;
3. the direction marks 200E, 200F, 061C, 202A-202E, 2066-2069;
4. 200B, 200C, 00AD, 034F, 180E, 2028, 2029, FEFF, 2060-2064, FFF9-FFFB;
5. 200D, unless the option *allow joiner* is on (it is on by default, so emoji made of several parts stay whole);
6. every other BMP unit of the general category Cf (format). With .NET 10 these are, beyond those of rules 3 to 5:
   0600-0605, 06DD, 070F, 0890-0891, 08E2, 206A-206F. New Holm carries this list, not a library lookup.

A character beyond U+FFFF outside the tag block is never removed by rule 6, because its units are surrogates, not Cf:
U+1D173 stays (vector C8). New Holm must reproduce this exactly, not remove all Cf code points.

### 7.3 One clean line

*One clean line of at most n characters*, used by the contracts for names, statuses and similar fields:

1. Remove unsafe characters (7.2, line breaks not kept, joiner allowed).
2. Trim white space at both ends. White space is .NET's `char.IsWhiteSpace`, which equals Rust's `char::is_whitespace`
   (measured equal); it includes A0, 3000 and 85, not 200B.
3. If the length (7.1) is more than n, keep the first n grapheme clusters and trim again.
4. An empty result is null (no value), not an empty text.

| ID | Input (code points) | n | Result (*computed*) |
| --- | --- | --- | --- |
| C1 | 20 20 `Hi` 202E `there` 0A 20 | 32 | `Hithere` |
| C2 | `a` 200D `b` 200B `c` | 32 | `a` 200D `bc` |
| C3 | 1F468 200D 1F469 200D 1F467 `x` | 1 | 1F468 200D 1F469 200D 1F467 |
| C4 | `ab cd` | 3 | `ab` |
| C5 | 07 A0 | 5 | null |
| C6 | `x` E0041 `y` E0100 `z` | 9 | `xyz` |
| C7 | `a` 0600 `b` | 9 | `ab` |
| C8 | 1D173 `q` | 9 | 1D173 `q` |
| C9 | `a` 0D 0A `b` 0D `c` 0A, rule 7.2 only, *keep line breaks* | | `a` 0A `bc` 0A |

### 7.4 Letters and other classes

Where a contract says *letter*, it means the general categories Lu, Ll, Lt, Lm and Lo (Unicode 16.0, as .NET 10; new
Holm takes them from `unicode-general-category`; the job of section 9 records the category of all 65,536 units, and a
test of `holm-base` compares the crate with that record, so a crate update that changes a unit fails and is not taken;
where the version pinned in `crates.md` already differs, `holm-base` carries those units in its own table) of the character (*per unit* in
old Holm, so a character beyond U+FFFF is never a letter there unless the contract says otherwise). Rust's
`char::is_alphabetic` is wider (it also takes Nl and Other_Alphabetic, including some emoji) and must not be used for it.
*Control* means 00-1F and 7F-9F, the same in .NET and Rust.

## 8. Fixed forms used by several contracts

1. **Private key** (P-256): PKCS#8 DER, always exactly 138 bytes, the same on Windows and Linux. New Holm writes exactly
   this form. The key layout and its text forms are in `formats-identity`.
2. **Integers in binary layouts** have no shared byte order; each contract states the byte order of every field. Not found:
   a rule that holds for all binary layouts.

## 9. Open points

| Point | Test that settles it |
| --- | --- |
| All vectors are *computed* with the .NET 10 library, not *recorded* from 2.10.1 | CI job *reference data* (`ci.md`) runs 2.10.1's serializer options and text functions on the inputs of every vector here (O, E, T, R, J, F, B, U, W, L, C) with the runner's time zone set to Europe/Zurich and compares; until then this document counts as unfinished for step 3 of the onboarding |
| The relaxed list depends on the Unicode tables of the .NET runtime that 2.10.1 carries | The same job serializes every BMP code point with the relaxed encoder on the shipped runtime and compares with section 3.2 |
| The Cf list of 7.2 and the letters of 7.4 match the shipped runtime | The same job lists the category of every BMP unit |
| The lengths of 7.1 match the shipped runtime beyond L1 to L4 | The same job lists, for every scalar value `c`, the lengths of `a`+`c` and `c`+`a` |
| Float forms beyond the examples in 3.3 | A table of 10,000 random doubles and floats written by .NET and by new Holm, compared in CI |

**How the job records a result** (file types as in `ci.md` V.2). A written value is the bytes as made. An accepted JSON
read is the record that was read, serialized by 2.10.1 with the default encoder, nulls written, members in the order of
the record (only the members the vector's record has); no record is `null`. A time that was read is recorded as it writes
back (section 4). A `double` read as infinity is the text `infinity` or `-infinity`. Decoded bytes are `bin`. Any other
result (a text, a length, a sorted list one per line) is `txt`; no value is `txt` holding `null`. A vector with several
inputs has one case per input, `<id>-1`, `<id>-2`, in the order written.
