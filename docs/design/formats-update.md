# Format contract: what an old updater accepts

This contract lays down the release that an installed old Holm (1.5.1 to 2.10.1) finds, downloads, checks and
installs: the GitHub release, the answer GitHub gives about it, the Windows package, the program inside, and how
that program has to behave in its first seconds. Shared rules (JSON reading, Base64, texts) are in
`formats-basics.md`. **State: not finished.** The layout vectors in section 5 are *computed*; the vector of a
complete package with a real program (section 5.4) is *missing* and is made by the CI job of UPD-030 (`ci.md`).
The signature that new Holm adds for its own updater (UPD-031) is not part of this contract; it is laid down
in `update.md` E.7.

Words: *old updater* is the update code of Holm 1.5.1 to 2.10.1. *Release job* is the CI job that publishes a
release (`ci.md`). `X.Y.Z` is the version of the new release, three whole numbers without leading zeros.

## 1. Who reads and writes it

| Part | Written by | Read by |
| --- | --- | --- |
| GitHub release with tag, flags and files (2.1) | the release job, through GitHub | every old updater on Windows and Linux; new Holm's own updater |
| GitHub's answer about the latest release (2.2) | GitHub | the same |
| Windows package `Holm-X.Y.Z-win-x64.zip` (2.4) | the release job | the old updater on Windows only; old Holm on Linux only demands that it exists (2.2) |
| `Holm.exe` inside the package (2.5) | the build | the old updater (header and version checks), then Windows |
| Behaviour of the new program in its first seconds (2.6) | new Holm | the old updater's helper, which watches the process |
| Helper files beside the program and in the temp folder (2.7) | the old updater | new Holm, which may tidy them (UPD-035) |
| Linux archive `Holm-X.Y.Z-linux-x64.tar.gz` (2.8) | the release job | people; no updater reads it |

The rules of 2.1 to 2.5 are the same in 1.5.1, 2.9.1 and 2.10.1: the same limits, the same tag pattern, the same
digest pattern and the same archive rules are in all three tags (checked with `git show` on `v1.5.1`, `v1.12.11`,
`v2.9.1`, `v2.10.1`). Differences between versions are named where they occur (2.3).

The release must satisfy **all** old updaters at once. Where they differ, this contract states the narrower rule.

## 2. Layout

### 2.1 The GitHub release

| Item | Value |
| --- | --- |
| Repository | `ademerci/Holm`, exactly; the old updater has this name built in |
| Kind | a published release: not a draft, not a prerelease, marked *Latest* |
| Tag | `vX.Y.Z`, ASCII; `X.Y.Z` strictly higher than 2.10.1 and than every earlier release (UPD-009, UPD-020) |
| Windows package | exactly one file named `Holm-X.Y.Z-win-x64.zip` (the tag without the `v`) |
| Its size | 1 to 268,435,456 bytes (256 MiB) |
| Its digest | GitHub fills in `sha256:<64 hex>` after the upload; the release job does not write it |
| Its address | `https://github.com/ademerci/Holm/releases/download/<tag>/Holm-<v>-win-x64.zip`, byte for byte: `<tag>` is `tag_name` exactly as written, `<v>` is `<tag>` without a leading `v` (a release of ours always has `<tag>` = `vX.Y.Z`) |
| Other files | allowed; the old updater looks only at the file with the name above |

The tag pattern the old updater accepts is the regular expression `\Av?[0-9]+\.[0-9]+\.[0-9]+(?:\.[0-9]+)?\z`
(ASCII digits only, `\z` is the very end, no line break allowed), and each part must fit a signed 32-bit integer.
Three parts are completed with `.0`; versions compare part by part as four numbers. Everything else (suffixes,
two parts, capital `V`, spaces) means "no update", not an error.

### 2.2 GitHub's answer about the latest release

Request: `GET https://api.github.com/repos/ademerci/Holm/releases/latest` with the headers

| Header | Value |
| --- | --- |
| `User-Agent` | `Holm-Updater/1.0` |
| `Accept` | `application/vnd.github+json` |
| `X-GitHub-Api-Version` | `2022-11-28` |

The answer body is one JSON object of at most 1,048,576 bytes (release notes included), received within 30 s,
counted from the first request over all redirects to the last byte of the body.
The old updater reads it with a document reader, not with the typed reader of `formats-basics.md` section 5: a member
of the wrong JSON kind counts as missing, and the last of two equal names wins. Members it reads (all other members
are ignored):

| Member | JSON kind | Use |
| --- | --- | --- |
| `draft` | boolean | only the literal `true` means draft |
| `prerelease` | boolean | only the literal `true` means prerelease |
| `tag_name` | string | the tag of 2.1 |
| `assets` | array of objects | the files of the release |
| `assets[].name` | string | compared ordinally (case-sensitive) with `Holm-X.Y.Z-win-x64.zip`, where `X.Y.Z` is `tag_name` without its leading `v` |
| `assets[].state` | string | must be exactly `uploaded` |
| `assets[].size` | number | whole number fitting 64 bits, 1 to 268,435,456 |
| `assets[].digest` | string | `\Asha256:([0-9a-fA-F]{64})\z`; the hex is compared after lower-casing |
| `assets[].browser_download_url` | string | compared ordinally with the address of 2.1 |

Status codes: 404 means "no release, no update". 403 and 429 mean "GitHub is limiting update checks". Any other
code outside 200 to 299 is an error. Redirects (301, 302, 303, 307, 308) are covered in 2.3.

### 2.3 The download and the redirects

Request: `GET` of the address of 2.1 with `User-Agent: Holm-Updater/1.0`; 2.10.1 adds the two other headers of 2.2
only when the host is `api.github.com`, 2.9.1 adds them always. The body is the package.

- If the answer has a `Content-Length`, it must equal `size` of 2.2.
- Exactly `size` bytes must arrive; more are refused at once, fewer at the end.
- The SHA-256 of the bytes must equal the digest of 2.2.
- The whole download has 15 minutes. No resume.

Redirects, 2.9.2 to 2.10.1 (2.9.2 has no tag of its own; its code is in 2.10.0): at most 5, each target absolute or resolved against the current address, `https`, the
default port, no user part, a DNS name (not an IP address) equal to `api.github.com`, `github.com`,
`githubusercontent.com` or ending in `.githubusercontent.com` (case ignored, one trailing dot ignored). These
versions also connect only to public IP addresses (UPD-032; new Holm does not take over this address rule). Up to 2.9.1 the runtime follows redirects by itself.
None of this is in the hands of the release; it is listed so that a test double (UPD-030) answers in a form both
accept: for 2.10.1 one redirect to a `githubusercontent.com` address, for 2.9.1 none.

### 2.4 The Windows package

A ZIP file as read by the .NET `ZipArchive` (central directory; ZIP64 is readable). Entries:

| Rule | Value |
| --- | --- |
| Number of entries | 1 to 20, `Holm.exe` included |
| Entry name | not empty, no `/`, `\` or `:`, not `.` or `..`; so no folders and no folder entries |
| Link | refused if bits 16 to 31 of the external attributes, masked with `0xF000`, equal `0xA000` (a Unix link) |
| `Holm.exe` | exactly once, this spelling (ordinal); stated uncompressed size 1 to 536,870,912 bytes. "Stated" is the size in the central directory (its ZIP64 extra field where used) |
| Other entries | name exactly `LICENSE` (ordinal), or ending in `.txt`, `.md` or `.pdb` (the ending in any case); stated uncompressed size at most 16,777,216 bytes |
| Content of `Holm.exe` | when unpacked, exactly its stated size, and at most 536,870,912 bytes |
| Compression | Stored (method 0) or Deflate (method 8) in a release; the old reader also opens Deflate64 (method 9); no encryption. New Holm's own reader is stricter (section 4) |

The ending is the text from the last `.` of the name. Every name and ending these rules ask for or forbid is ASCII:
new Holm applies them to the name's bytes as stored (no code page), comparing endings with ASCII case folding; bytes
from `0x80` up match nothing and are not by themselves a fault. Only `Holm.exe` is checked for appearing once: a second `LICENSE` or other allowed name is accepted by the old updater; the release job writes every name once. Any entry that breaks a rule refuses the whole package. Other
entries are never unpacked; only `Holm.exe` is copied, everything else is thrown away (UPD-026).

### 2.5 `Holm.exe`

A Portable Executable read with the .NET `PEReader` and `FileVersionInfo`. The layout is Microsoft's public PE and
version-resource format. Where a reader of our own needs positions: the 32-bit number at file offset `0x3C` points to
`PE\0\0`; from there `Machine` is at +4, `Characteristics` at +22, the optional header starts at +24 with magic `0x20B`
(PE32+), and in it `Subsystem` is at +68 and data directory 2 (resources) at +128. The version resource is type 16; it
holds `VS_VERSION_INFO` with `VS_FIXEDFILEINFO` (signature `0xFEEF04BD`, then `dwFileVersionMS` at +8 and
`dwFileVersionLS` at +12), then `StringFileInfo` with one string table per language block, every entry aligned to 4 bytes.
A release has exactly one version resource in one language; new Holm's own reader refuses a file with more than one, or
one whose `VS_FIXEDFILEINFO` does not begin with `0xFEEF04BD`.

The other positions a reader of our own needs (all numbers little-endian; `p` is the position of `PE\0\0`):

- `NumberOfSections` (16 bits) at `p`+6, `SizeOfOptionalHeader` (16 bits) at `p`+20. The section table starts at
  `p`+24+`SizeOfOptionalHeader`, 40 bytes per section: `VirtualSize` +8, `VirtualAddress` +12, `SizeOfRawData` +16,
  `PointerToRawData` +20 (32 bits each). The number of data directories is at +108 of the optional header.
- An address `a` in memory is in the section with `VirtualAddress` <= `a` < `VirtualAddress` + `SizeOfRawData`; its
  file position is `PointerToRawData` + `a` - `VirtualAddress`.
- Data directory 2 gives address and size of the resource tree. A directory is a 16-byte header (number of named
  entries at +12, of numbered entries at +14, 16 bits each) followed by 8-byte entries: name or number, then offset.
  An offset with bit 31 set points to a further directory, otherwise to a data entry; both count (without bit 31) from
  the start of the tree. A data entry is 16 bytes: address in memory, size, code page, reserved. Level 1 is the type (16),
  level 2 the name, level 3 the language.
- The version resource is made of records: length of the record, length of its value, kind (1 text, 0 binary), each
  16 bits; a UTF-16 key ending in U+0000; padding; the value; padding; child records up to the record's length. Every
  value and child starts at a multiple of 4 bytes from the start of the resource.
- The root record has the key `VS_VERSION_INFO`, `VS_FIXEDFILEINFO` (52 bytes) as its value, and the children
  `StringFileInfo` and `VarFileInfo`. The children of `StringFileInfo` are string tables, keyed by eight hex digits
  (compared ignoring ASCII case); their children are the strings, key = the name. A string's text ends at its first
  U+0000 or at the end of its record; the stated value length is not trusted. Nothing is trimmed: `ProductName` is
  compared as it stands, `FileVersion` needs at least one character.

| Field | Required value |
| --- | --- |
| COFF `Machine` | `0x8664` (AMD64) |
| COFF `Characteristics` | bit `0x2000` (DLL) clear |
| Optional header `Subsystem` | `2` (Windows GUI); a console program (`3`) is refused (UPD-023) |
| `VS_FIXEDFILEINFO` file version | `dwFileVersionMS = X << 16 \| Y`, `dwFileVersionLS = Z << 16 \| 0`, so `X.Y.Z.0`; each part at most 65535 (UPD-024). In general the number is the four parsed parts of the tag (2.1), so a four-part tag (never published by us) needs its fourth part here, not 0 |
| `ProductName` string | exactly `Holm`, compared ordinally (case-sensitive) by the downloader (UPD-025) |
| `FileVersion` string | not empty, in the same string block as `ProductName` |

How the old updater finds the strings: .NET first tries the block named by `\VarFileInfo\Translation` (language and
code page as eight hex digits), then `040904B0`, `040904E4` and `04090000`, and takes the first block whose
`FileVersion` is not empty. A `ProductName` in a block without `FileVersion` therefore reads as empty and is refused
like a missing one (UPD-025). This order is the runtime's and is not measured here; open point 1 settles it.

The program also has to start alone (UPD-026): no DLL beside it, no `vcruntime140.dll`, no request for
administrator rights in its manifest, any file name and folder, Windows 10 version 2004 and later on every x64
processor such a computer has (so no processor feature beyond the x86-64 baseline is required).

### 2.6 The first seconds after the swap

Before the old Holm ends, it waits at most 30 s for the helper to copy and check the new file (UPD-029). Then the old
updater's helper (Windows PowerShell 5.1) does this, in this order:

1. Waits at most 90 s for the old process to end (same process id and start time).
2. Checks the SHA-256 of the old program and of the new copy, then replaces the program with the new copy, keeping
   a backup, retrying for 10 s while the file is locked.
3. Checks that the program now has the new SHA-256.
4. Starts the program: no arguments, working folder = the program's folder, not through the shell, with the "no console window" flag (which has no effect on a GUI program).
5. Waits 5 s. If **that** process has ended by then, for any reason and with any exit code, it puts the backup
   back, starts the old program, deletes the failed new program and shows a message titled `Holm update` (unless errors
   are hidden for that update).
6. Otherwise deletes the backup.

While it copies (before the old Holm ends), the helper compares the file version once more with `X.Y.Z.0`, using the
four numbers of `VS_FIXEDFILEINFO`, not the `FileVersion` text (UPD-024).

When the swap does not happen or is undone:

| Case | Installed program | Old Holm | `Holm update` message |
| --- | --- | --- | --- |
| Helper reports an error, or is not ready within 30 s | untouched | keeps running (it creates `cancel`) and shows the error itself | no |
| Old process still there after 90 s | untouched | keeps running (the helper only writes its `error.txt`) | no |
| A hash of step 2 differs after the old process ended, or the file is still locked after 10 s, or the replace fails otherwise | untouched | started again if the program file still has its old SHA-256, else not | yes |
| Step 3 or 4 fails, or step 5 | backup put back | started again | yes |
| Putting the backup back fails | the new program | not started; the message names the backup, which is kept | yes |

"Yes" is still subject to errors not being hidden. The failed new program is deleted after the backup is back; it stays as
`.winnotch-failed-<id>.exe` only if that deletion fails (the helper does not retry).

So new Holm, started without arguments, keeps the very first process alive for at least 6 s (UPD-027; only Windows shutting
down or signing out may end it sooner; the other exceptions of `update.md`, *At least 6 s alive*, concern runs the old
updater never starts) and changes no old data file in that time (UPD-028, `docs/architecture.md` 4.4).

### 2.7 Names the old updater leaves behind

`<id>` is 32 lower-case hex digits. Beside the program: `.winnotch-write-<id>` (write probe),
`.winnotch-update-<id>.tmp` (new copy), `.winnotch-previous-<id>.exe` (backup), `.winnotch-failed-<id>.exe`
(failed new program). In the temp folder: `Holm-update-<id>\<id2>\Holm.exe` (download; two different ids) and the helper's work folder
under the private `Updates` folder (`install.ps1`, `ready`, `cancel`, `error.txt`). Which of these new Holm removes,
and never a backup, is UPD-035 and `update.md`.

### 2.8 The Linux archive

`Holm-X.Y.Z-linux-x64.tar.gz`: a gzip tar of `Holm`, `LICENSE`, `README.txt`, `THIRD-PARTY.txt` (UPD-022) at the top, written as
`./Holm` and so on with a `./` folder entry. Modes: `Holm` and `./` 0755, the other files 0644. README with LF line ends
and no final line break (its text is in `ci.md`, *Licence files*; the archive is made as `crates.md` says). Entry order, owner, time stamps and tar variant are free, as long as
`tar -xzf` reads it. No updater reads it; old
Holm on Linux only announces the release (after the checks of 2.2, so the Windows package must exist) and opens
`https://github.com/ademerci/Holm/releases/tag/vX.Y.Z`. The other rules of a release for both systems are in `ci.md`.

## 3. Writing

What the release job and the build produce for the old updater. The release also carries `Holm.exe`, the Linux archive
(2.8) and the signature asset (item 6); the old updater ignores them.

1. Tag `vX.Y.Z`: lower-case `v`, three parts, no leading zeros, no suffix. Never four parts (the asset name would
   then carry four parts too).
2. A non-prerelease release marked *Latest*, published from a draft only after the package is uploaded and the draft has
   been read back: one asset of the exact name, state `uploaded`, a `digest` equal to the SHA-256 of the file built, size in
   range, whole answer at most 1,048,576 bytes. After publishing, the job reads `releases/latest`, checks the size of
   that answer again (it now holds the signature asset too) and compares `browser_download_url` with the address of 2.1
   (UPD-021). While there is no 200 answer with this tag (another tag, any other status, no answer), the job asks again
   every 30 s for at most 10 minutes (*proposal*), then fails and says so.
3. The package: entries in this order `Holm.exe`, `LICENSE`, `README.txt`, `THIRD-PARTY.txt` (the planner's default for
   UPD-022, `docs/open-decisions.md`; vector Z3); ASCII names, each once; no folder entries; Deflate or Stored; CRC and
   sizes in the local header (no data descriptor); no ZIP64 (nothing is that large); no encryption; external attributes
   without Unix link bits. Time stamps are free.
4. `LICENSE` is the repository's licence file; `THIRD-PARTY.txt` is generated as `ci.md`, *Licence files*, says.
   `README.txt` has CR LF line ends and no final line break:
   `Holm X.Y.Z for Windows x64` CR LF CR LF `Run Holm.exe. No installation required.` CR LF
   `See https://github.com/ademerci/Holm for details.`
5. `Holm.exe`: AMD64, GUI subsystem, not a DLL, statically linked C runtime, one version resource with
   `VS_FIXEDFILEINFO` `X.Y.Z.0`, one string block `040904B0` with `ProductName` = `Holm` and `FileVersion` =
   `X.Y.Z.0`, and `\VarFileInfo\Translation` = `0x0409, 0x04B0`. Old updaters only need the `FileVersion` text to be
   non-empty (2.5); the dotted form is our convention.
6. The signature file of UPD-031 is a separate asset of the release, never an entry of the package. Every release has it:
   without a valid one new Holm does not install the release (`update.md` A.6 and E.7).

## 4. Reading

The order in which the old updater checks, and what a refusal means. New Holm's own updater applies at least the same
checks in the same order (`update.md`), except the public-address rule of 2.3 (UPD-032); the signature comes on top.

Where new Holm's own reader is stricter or has to choose:

- JSON: UTF-8 without a byte-order mark, no comments, no trailing commas; `size` is a plain whole number (no decimal point,
  no exponent). At most 64 objects and arrays inside one another, the outermost counted. Anything its reader cannot
  parse, deeper nesting included, is the error of step 3.
- JSON text: one byte that is not valid UTF-8, anywhere in the body, is the error of step 3. A lone surrogate escape is
  ignored in a string that is not read and is an error in one that is (`tag_name`, `name`, `state`, `digest`,
  `browser_download_url`).
- JSON members are read as the old updater reads them (2.2): a member of the wrong kind counts as missing, the last of
  two equal names wins, unknown members are ignored.
- Both downloads carry one header of 2.2 only, `User-Agent: Holm-Updater/1.0`.
- ZIP: any compression method other than 0 and 8, an encrypted entry (any entry) and a wrong CRC of `Holm.exe` refuse the
  package. The release writes none of these; whether the old reader refuses them is not relied on. Method and encryption
  are judged per entry in step 6, after that entry's rules of 2.4; the CRC is judged in step 8.
- ZIP: every central-directory record is one entry, also when two have the same name. A library that merges equal names
  cannot be used for the count of step 5 or the "exactly once" of 2.4: `holm-update` walks the records of the central
  directory itself.
- Program: the optional header's magic must be `0x20B` (step 9, with the header checks).
- Program strings: only the block `040904B0` is read, at download as in `update.md` C.7. Every release of ours has it (3).
- Program bounds: every offset and length is checked against the file, or the enclosing structure, before it is used. The
  resource tree has three levels (type, name, language); a deeper one is refused. The version resource is at most 65,535
  bytes, and nothing larger is allocated for it.

**Check** (on both systems, every 2 hours and by hand):

1. Every address must pass the redirect rule of 2.3 (2.9.2 and later); else error.
2. Status 404: no update. 403 or 429: error "limiting". Other non-2xx: error.
3. Body larger than 1,048,576 bytes: error, read stops at the limit. Not JSON, or not an object: error.
4. `draft` or `prerelease` is `true`: no update.
5. `tag_name` missing, not a string, not the pattern of 2.1, a part beyond 32 bits, or not higher than the running
   version: no update.
6. `assets` missing or not an array: error.
7. Not exactly one object in `assets` with the `name` of 2.2: error.
8. `state` not `uploaded`, `size` missing, not a whole 64-bit number, below 1 or above 268,435,456: error.
9. `digest` not the pattern: error.
10. `browser_download_url` not exactly the address of 2.1: error.
11. Otherwise: an update to `X.Y.Z` is offered.

**Download and unpack** (Windows only, after the user's click). The old updater first checks the values it kept from the check again (tag and version as in step 5, size as in 8, digest
form as in 9, address as in 10), without a new request to GitHub. Then:

1. Redirect rule; non-2xx: error.
2. `Content-Length` present and not `size`: error.
3. More than `size` bytes: error at once; fewer at the end: error.
4. SHA-256 differs: error.
5. More than 20 entries: error.
6. Entry by entry, in central-directory order, the rules of 2.4: the first broken rule is the error.
7. No `Holm.exe`: error.
8. `Holm.exe` unpacked beyond 536,870,912 bytes, or not exactly its stated size: error.
9. PE checks of 2.5 (machine, DLL bit, subsystem): error. Then file version and `ProductName`: error.

On any error the operation folder is deleted and the installed program is untouched (UPD-006).

**Install** (Windows only): version strictly higher than the running one; the new file and the running program are
not the same path, not links, the folder is not a link and is writable; file version equals the offer's version, four parts (2.5; `X.Y.Z.0` for our releases). Then 2.6.

## 5. Vectors

All *computed* on 2026-12-27 by a throwaway Python program from the rules of this text (outside the repository).

### 5.1 Tags, with 2.10.1 running

| ID | `tag_name` | Result | Package name looked for |
| --- | --- | --- | --- |
| T1 | `v3.0.0` | offered | `Holm-3.0.0-win-x64.zip` |
| T2 | `3.0.0` | offered | `Holm-3.0.0-win-x64.zip` |
| T3 | `v2.10.1.1` | offered | `Holm-2.10.1.1-win-x64.zip` |
| T4 | `v2.10.1` | no update | |
| T5 | `v2.10.1.0` | no update | |
| T6 | `v2.9.9` | no update | |
| T7 | `v3.0.0-rust` | no update | |
| T8 | `v3.0.0+preview` | no update | |
| T9 | `v3.0` | no update | |
| T10 | `V3.0.0` | no update | |
| T11 | `vv3.0.0` | no update | |
| T12 | `v3.0.0` followed by LF | no update | |
| T13 | `v2147483648.0.0` | no update | |
| T14 | `latest` | no update | |

For T2 the address is `.../releases/download/3.0.0/Holm-3.0.0-win-x64.zip`. A package for T3 needs file version
`2.10.1.1` (2.5). "Offered" is the old updater's result. New Holm gives the same results when the answer also holds a
signature asset as in 5.2, with its name and address made for that row's tag (T2: `Holm-3.0.0-win-x64.zip.sig` under
`/3.0.0/`; T3: `Holm-2.10.1.1-win-x64.zip.sig` under `/v2.10.1.1/`); without it, every "offered" becomes `Unsigned`.

### 5.2 Answer about the latest release (accepted)

```json
{"tag_name":"v3.0.0","draft":false,"prerelease":false,"body":"...","assets":[
 {"name":"Holm-3.0.0-win-x64.zip","state":"uploaded","size":304,
  "digest":"sha256:97b56b569908cec0ab9516a886294a57668128c6d5b9f24dfe7a4941ad88821d",
  "browser_download_url":"https://github.com/ademerci/Holm/releases/download/v3.0.0/Holm-3.0.0-win-x64.zip"},
 {"name":"Holm-3.0.0-linux-x64.tar.gz","state":"uploaded","size":1,"digest":null,"browser_download_url":"x"}]}
```

Result for the old updater: update to 3.0.0, size 304, digest as given (the package of 5.3). New Holm judges this answer,
which has no signature asset, as `Unsigned` (`update.md` A.6, test U1). With this third asset added, new Holm offers the
update too:

```json
{"name":"Holm-3.0.0-win-x64.zip.sig","state":"uploaded","size":100,"digest":null,
 "browser_download_url":"https://github.com/ademerci/Holm/releases/download/v3.0.0/Holm-3.0.0-win-x64.zip.sig"}
```

Each change below gives the result named. For new Holm the answer also holds the signature asset above, so that
"offered" means offered; without it, it is `Unsigned`.

| ID | Change | Result |
| --- | --- | --- |
| R1 | `"prerelease":true` | no update |
| R2 | `"draft":"true"` (a string) | offered (only the literal `true` counts) |
| R3 | a second asset with the same `name` | error |
| R4 | `name` `holm-3.0.0-win-x64.zip` | error (no match) |
| R5 | `"state":"new"` | error |
| R6 | `"size":0`, or `268435457`, or `304.0` | error |
| R7 | `digest` with 63 hex digits, or `"SHA256:…"`, or missing | error |
| R8 | `browser_download_url` with `/v3.0.0/` replaced by `/3.0.0/` | error |
| R9 | body of 1,048,577 bytes | error |
| R10 | status 404 | no update |
| R11 | `assets` removed | error |
| R12 | status 403 | error "limiting" |
| R13 | status 429 | error "limiting" |
| R14 | status 500 | error |
| R15 | a byte-order mark before the `{` | new Holm: error; old: not relied on |
| R16 | a comma after the last member | error |
| R17 | an added member holding 64 arrays inside one another (65 levels with the root) | error |
| R18 | `"draft":true,"draft":false` | offered |

R15 to R18 follow from the rules of this text and were not computed.

Redirects (2.3, new Holm's tests; they follow from the rules and were not computed). Start: the address of 2.1 for
`v3.0.0`; each answer is a 302 with the `Location` given, and after the last one a 200.

| ID | `Location` | Result |
| --- | --- | --- |
| H1 | 5 in a row, each `https://objects.githubusercontent.com/x` | followed |
| H2 | 6 in a row | error |
| H3 | `/x` (relative) | followed |
| H4 | `https://Objects.GitHubUserContent.COM.:443/x` | followed |
| H5 | `http://objects.githubusercontent.com/x` | error |
| H6 | `https://objects.githubusercontent.com:8443/x` | error |
| H7 | `https://a@github.com/x` | error |
| H8 | `https://192.0.2.1/x` | error |
| H9 | `https://evilgithubusercontent.com/x` | error |
| H10 | `https://githubusercontent.com.example/x` | error |
| H11 | none (a 302 without the header) | error |

### 5.3 Package layout (Z1)

Stored ZIP of 304 bytes, SHA-256 `97b56b569908cec0ab9516a886294a57668128c6d5b9f24dfe7a4941ad88821d`, entries
`Holm.exe` (`MZ`), `LICENSE` (`L`), `README.txt` (`R`), time 2026-12-27 00:00, external attributes `0x20`:

```
504b030414000000000000009b5d5d9bb08f020000000200000008000000486f6c6d2e6578654d5a504b0304140000000000
00009b5d36e268ad0100000001000000070000004c4943454e53454c504b030414000000000000009b5d55df675701000000
010000000a000000524541444d452e74787452504b0102140014000000000000009b5d5d9bb08f0200000002000000080000
000000000000002000000000000000486f6c6d2e657865504b0102140014000000000000009b5d36e268ad01000000010000
000700000000000000000020000000280000004c4943454e5345504b0102140014000000000000009b5d55df675701000000
010000000a000000000000000000200000004e000000524541444d452e747874504b05060000000003000300a30000007700
00000000
```

It passes the archive rules of 2.4 and fails the PE check of 2.5 (its `Holm.exe` is two bytes): a test of the archive
rules alone.

Archive rules, base `Holm.exe`, `LICENSE`, `README.txt`, plus:

| ID | Added entry | Result |
| --- | --- | --- |
| Z2 | nothing | accepted |
| Z3 | `THIRD-PARTY.txt` | accepted |
| Z4 | `NOTES.MD` | accepted |
| Z5 | `big.txt` of 16,777,216 bytes | accepted |
| Z6 | `NOTICE` (empty) | refused |
| Z7 | `LICENSE-MIT` | refused |
| Z8 | `License` | refused |
| Z9 | `holm.exe` | refused |
| Z10 | `a.dll` | refused |
| Z11 | `docs/` (folder entry) | refused |
| Z12 | a second `Holm.exe` | refused |
| Z13 | `big.txt` of 16,777,217 bytes | refused |
| Z14 | `x.txt` with external attributes `0xA1FF0000` | refused |
| Z15 | 18 files `f0.txt` … `f17.txt` (21 entries) | refused |
| Z16 | only `LICENSE`, no `Holm.exe` | refused |
| Z17 | `Holm.exe` with stated size 0 | refused |
| Z18 | an entry named `a\b.txt` | refused |
| Z19 | an entry named `C:x.txt` | refused |
| Z20 | an entry named `.` | refused |
| Z21 | an entry named `..` | refused |
| Z22 | an entry with an empty name | refused |
| Z23 | `Holm.exe` of 536,870,913 bytes (zeros, Deflate) | refused |
| Z24 | `Holm.exe` with a stated size one more than its content | refused |
| Z25 | `x.txt` with general-purpose bit 0 (encrypted) set | new Holm: refused; old: not relied on |
| Z26 | `x.txt` with compression method 12 | new Holm: refused; old: not relied on |
| Z27 | `Holm.exe` with a wrong CRC in both headers | new Holm: refused; old: not relied on |

The Z, D and P packages are built by the test that uses them, not committed: the harness of 5.4 for the old code, the unit
tests of `update.md` U2 for new Holm. Base and added files are Stored (Z23: Deflate); `LICENSE` and `README.txt` hold
what Z1 holds; an added file holds one byte unless the row gives a size. From Z2 on, `Holm.exe` (unless the row changes
it) is a program that passes 2.5 with file version 3.0.0.0, so that "accepted" means accepted to the end: in the harness
the empty program (5.4) built with that version, in the unit tests a small PE file that the test builds in memory from
the positions of 2.5 (it runs on both systems and is never started). Only Z1 keeps the two-byte `MZ`. A field the ZIP
library cannot set (Z14, Z24, Z25, Z26, Z27) is patched into the bytes.

Download and program, each one change to an accepted package; all refused unless the row says otherwise:

| ID | Change |
| --- | --- |
| D1 | `Content-Length` is `size` + 1 |
| D2 | no `Content-Length`, the last byte missing |
| D3 | no `Content-Length`, one byte too many |
| D4 | one byte of the package changed (SHA-256 differs) |
| P1 | `Holm.exe` with `Machine` `0x014C` |
| P2 | `Holm.exe` with the DLL bit set |
| P3 | `Holm.exe` with `Subsystem` 3 |
| P4 | `Holm.exe` with optional-header magic `0x10B` (new Holm: refused; old: not relied on) |
| P5 | `Holm.exe` with two version resources (new Holm: refused; old: not relied on) |
| P6 | `Holm.exe` whose `VS_FIXEDFILEINFO` signature is `0` (new Holm: refused; old: not relied on) |
| P7 | `Holm.exe` whose language entry points to a fourth directory level (new Holm: refused; old: not relied on) |
| P8 | `Holm.exe` whose version resource is stated as 65,536 bytes (new Holm: refused; old: not relied on) |
| P9 | `Holm.exe` whose resource data address lies in no section (new Holm: refused; old: not relied on) |

One install case, for new Holm's tests: I1, the program's folder is a junction: refused, nothing in it is changed.

### 5.4 Complete package (*missing*)

A package of the build in hand (the test build on every push, the release build in the release job) whose `Holm.exe`
passes 2.5, installed by the unchanged code of 2.9.1 and 2.10.1; and the seven bad packages of UPD-030, each with one
fault: six that are refused, and one (ends after 1 s) that is a valid package, is installed and then undone. New Holm's
reader judges them the same way: six refused, the last accepted. "Empty program" is a small Rust GUI program in `tools/fakes/versions/` (its own workspace, `crates.md`) that
stays alive 30 s, with the version resource of item 5 of section 3 for the release's version:

| Variant | How it is made |
| --- | --- |
| `ProductName` `holm` | empty program with that string |
| no `FileVersion` text | empty program without the string |
| console subsystem | empty program linked as a console program |
| extra DLL | the real package plus an entry `a.dll` |
| `LICENSE-MIT` | the real package plus that entry |
| file version not equal to the tag | empty program with `X.Y.(Z+1).0` |
| ends after 1 s | empty program that exits with code 0 after 1 s (installs, then the old file is restored) |

Made by the CI job of UPD-030 (`ci.md`) on every run and not committed. *Recorded* here means: what the old code does with
them is observed, not computed.

**How the old code is driven** (Windows runner, once per tag):

1. Check out the tag (`v2.9.1`, `v2.10.1`) into its own folder. The update code is in the one library project whose
   code declares `namespace WinNotch.Updates` (`net10.0`); it is built unchanged.
2. A small .NET console program in `tools/old-updater/` (`net10.0`) references that project. Its `AssemblyName` is the
   entry ending in `.Tests` in that project file's `InternalsVisibleTo` list, so the library lets the harness see its
   internal types and no old source is edited. What it calls, the same in both tags:

   ```
   record UpdateRelease(Version Version, string Tag, Uri ReleaseUrl, Uri DownloadUrl, long Size, string Sha256)
   class  UpdateService(HttpClient? client)
            Task<UpdateRelease?> CheckAsync(Version currentVersion, CancellationToken ct = default)
            Task<string> DownloadAsync(UpdateRelease release, string stagingDirectory,
                                       IProgress<int>? progress = null, CancellationToken ct = default)
   static class UpdateInstaller
            InstallPlan CreatePlan(string target, string stagedExecutable, Version expectedVersion, Process parent,
                                   string workDirectory, bool showErrors = true)
            Process StartHelper(UpdateInstaller.InstallPlan plan)
            Task WaitUntilReadyAsync(UpdateInstaller.InstallPlan plan, Process helper, CancellationToken ct)
   ```
3. The update service takes an HTTP client in its constructor. The harness hands it one whose message handler answers
   from memory: the JSON of 2.2 for the request of 2.2, and the package bytes for the address of 2.1. For 2.10.1 the
   handler first answers that address with a 302 to a `githubusercontent.com` address; for 2.9.1 it does not. In the
   install runs of step 4 the answer also holds the signature asset of 5.2 (any bytes behind it; the old updater never
   asks for them). No socket,
   proxy or certificate is involved, and the built-in GitHub addresses stay as they are.
4. It calls, in this order: `CheckAsync(<the old tag's version, the running one: 2.9.1 or 2.10.1>)`; `DownloadAsync(release, <temp>\Holm-update-<new 32 hex>)`;
   on the installer, `CreatePlan(<target>, <returned path>, release.Version, <own process>, <new empty work folder>,
   showErrors: false)`, `StartHelper(plan)` and `WaitUntilReadyAsync`. Then it exits, so the helper's wait ends.
   `<target>` is a file named `My Holm.exe` in a folder whose name has a space and an apostrophe. For the run that must
   succeed it is a copy of the released 2.10.1 `Holm.exe` (the release asset of `v2.10.1`, fetched before the network is
   cut; UPD-029), for both tags. Its SHA-256 is written once into `tools/old-updater/` from the digest GitHub lists for
   that asset, never taken at run time, and compared before use; it is replaced, never started. For the refused variants
   and the program that ends after 1 s it is the empty program, so that putting back starts no real Holm. The work folder may be any new empty folder. UPD-030's two data
   states (no data folder, and a made-up 2.10.1 one) are set up in the data folder of `formats-files.md` on the throwaway
   runner; the job runs with the network cut (`ci.md`, N).
5. The job then observes files and processes from outside (`update.md` U30). A refused variant fails in `DownloadAsync`;
   the program that ends after 1 s is put back by the helper.
6. The same program runs the vectors of 5.1 to 5.3 against both tags, running version 2.10.1: T and R vectors with
   `CheckAsync` alone; Z, D and P vectors with `CheckAsync` and `DownloadAsync`, the answer of 5.2 carrying the size and
   digest of that package (for D4, of the unchanged one), `Holm.exe` being the empty program unless the vector says
   otherwise. Results marked "not relied on" are printed, not judged. How the old code answers: "no update" is a `null`
   from `CheckAsync`; "offered" is a release object; "error" and "refused" are any exception; "limiting" is an
   `HttpRequestException` whose message contains `limiting update checks` (other status errors throw the same type with
   another message).

This does not run the old program's own HTTP stack (redirects followed by the runtime, public addresses only) or its
closing; the updates by hand of section 6 cover those.

## 6. Open points

| Point | Test that settles it |
| --- | --- |
| The order of version-resource blocks in 2.5 comes from the .NET runtime, not from a measurement | 5.4 with three programs, read by 2.10.1: strings only in `040904B0` (expected: accepted); only in `040904E4` (accepted); `ProductName` without `FileVersion`, both in block `040904B0` otherwise (refused). Each program has the file version of 3.5, `FileVersion` and `ProductName` as there unless left out, and a `Translation` naming its own block (`0x0409` with `0x04B0` or `0x04E4`). Another result for the second or third corrects 2.5 and changes nothing in 3; a refused first one stops the release |
| Updaters 1.5.1 to 2.9.1 are represented by 2.9.1 only | UPD-030 runs 2.9.1; before the first Rust release one install by hand from a real 1.12.11 and one from a real 2.10.1 (UPD-030) |
| The signature asset (decided in `update.md` E.7) does not disturb the old updater | The vector of 5.4 with the signature asset present |
| The ZIP written by the Rust release tooling (item 3 of section 3) is read by old Holm | 5.4 built with that tooling and read by 2.9.1 and 2.10.1 |
