# Decisions before STOP 1

Made on 2026-12-29 by the planner, on the owner's order to decide open questions internally. About 200 change requests of the design and goldfish rounds were merged (a later round replaces an earlier one) into the rows below. Order of choice: no user data lost; works with 2.10.1; behaves as 2.10.1; fewest parts. Wording fixes are already written into `docs/features/`; every row holds until the owner overturns it.

## Chapter wording (applied in `docs/features/`)

| Decision | Choice | Reason |
| --- | --- | --- |
| CHT-006 retry after 7 days in a group | Keeps its identity; only the note to missing members takes the present time | Other members already have it |
| CHT-037 heard from, waiting limit | A non-friend member counts as heard from on any direct note; at most 250 waiting messages per conversation | Nobody can be asked; 300 kept messages must not push waiting ones out |
| CHT-011, CHT-020 | Only sent messages are copied; a written `:443` is taken | As 2.10.1 |
| CRY-036 vectors | Point at the vector table of `design/crypto.md` (*Tests*) | The old list is not in `docs/` |
| CRY-004 | Ask only when this computer has friends; only *Try again* when nothing can be saved | Same as CRY-005, ACC-016 |
| CRY-024 log line | No name and no key | Keys are never logged (architecture 9.3) |
| OVL-004 | Stored fraction is the centre across the display, clamped | As 2.10.1; stored values keep their place |
| OVL-041, SET-007 | A running 1.12.x is detected; the new Holm says so and ends | 1.12 has no wake signal |
| OVL-052 | Forced end at the latest 10 s after Quit, not before 6 s after the start | Matches UPD-027 |
| OVL-047 | A pixel differs at 24 or more | As the other checks and 2.10.1 |
| OVL-016, OVL-017, OVL-030, OVL-018, OVL-024, OVL-028, OVL-038 | Mouse hook with 35 ms fallback; no finer timer unless measured; Focumon once a second; fade-in only; own transfer shows over fullscreen; no Verity room with a timer; hidden notch does not close on leave | As the designs, which follow 2.10.1 or R9 |
| OVL-045 `HOLM_GPU` | Not built unless measured | R9; only the processor painter exists |
| OVL-051 Tab and Enter | After the first version | R7 |
| UPD-007 clean-up | Only the exact names of UPD-035 and the download folder's three files; empty folders only | Never deletes a backup or a link |
| UPD-007 Quit during the hand-over | No longer stops it | It cannot be stopped half-way safely |
| UPD-022 | Encrypted entries are refused by new Holm only | The old updater is not relied on |
| HUB-020 | A failed check, manual or automatic, shows on the page, never pops up | UPD-001 |
| HUB-017, BEA-018 | Beam has 5 switches, with `BeamText` | Decided BEA-018 a |
| HUB-014, DSN-025 | Second line "Winter effects show in December."; sparkle only the first 10 s | Matches DSN-028 |
| DSN-011 menu, Lights | Classic menu colour stated as its own; no lights on 36 px or less | Wording |
| SRV-032 | Redirects: GitHub (5) and GIF pictures (3) | As 2.10.1 |
| SRV-006, SRV-009, SRV-011, SRV-031 | "kept note"; relay-refused offers end with their error; "personal inbox"; 2.4.2 | Matches relay contract |
| SET-016 | A damaged chat file is copied aside, the user told, an empty list used; the copy is never overwritten | R2 |
| SET-030, SET-031, SET-035 | Unreadable file: show, save nothing; no second backup without a change; Store vs portable data: ask, keep the other as checked backup | No data lost |
| BEA-002, BEA-010, BEA-012, BEA-026, BEA-028 | LAN asked at every opening; receiver retries in the wait; 4 from loopback; sends one after another; retry only before a transfer message | As 2.10.1 and one secret per connection |
| MED-001, MED-014, MED-016, LNX-015 | Missing cover uses the design ink; volume follows change events; loudest channel, balance kept | DSN-011, fewer wake-ups, settled LNX-015 |
| LNX-031, LNX-004 | `https` links up to 8192; name the X extension, not the library | TLB-027; new Holm loads no X library |
| WIN-038, WIN-048, TLB-008 | Folder event plus a look once a minute; a screenshots folder made later is watched | Measured; TLB-008 "keep, fix" |
| TLA-002, TLA-026, clipboard table, TLB-017 | Windows keys go back after a click elsewhere; an overdue reminder stays listed; checks run when the text is read (120 ms); a setup key leaves the history, the clipboard is cleared unless changed | As 2.10.1 / the design |
| FRD-030 | A blocked person's code is skipped; an invite of one closes the card | No unblock on the card in 2.10.1 |
| AI-001, AI-005, AI-011, AI-013 | Listed with only a reason when installed; `limits` rule as 2.10.1; rings for the first two listed; installed Antigravity without activity gets no card | As 2.10.1 |
| CAL-011 | Size limits name the request for receipts | As the contract |

## New questions

| Decision | Choice | Reason |
| --- | --- | --- |
| New visible texts (account, chat, crypto, relay, storage, tools, transfer, update, hub, notifications, media) | Take the English proposals of the design documents; whoever adds a text writes all six languages | R1/R8; no 2.10.1 wording exists |
| SET-002/003 settings question | Card plus list on the General page, "Use the file" preselected | No change is lost silently |
| SET-003 safety copy keeps failing | Changes of that run are lost at Quit, nothing is sent | Never write over files without a backup |
| SET-007 Linux without file locks | Saves as usual if nobody answers the wake signal | Otherwise it would never save |
| SET-012 settings unreadable | Window opens without the lock | The password is in the unreadable file; nothing is saved anyway (R2) |
| SET-017 streak day calendar | Gregorian; a non-Gregorian streak restarts once | Achievements stay; no calendar library |
| Own inbox server spellings | Strict rule; no IDN | Fewest parts; `xn--` form works |
| Proxies | HTTP `CONNECT` only; covers, Focumon pictures, own inbox and ntfy.sh refused behind a proxy | The address check of CRY-026 is never weakened |
| Displays with the same name | Stored as `X,Y`; 2.10.1 then uses the primary once | No data lost |
| Shortcut taken at start | 6 s peek once per run | OVL-038 says Holm tells the user |
| OVL-001 against architecture 5.7 | OVL-001 holds; a Windows window that follows the picture only if measured | As 2.10.1; R9 |
| DSN-005 glass on Linux | No blur; accepted difference | No new parts; most desktops never gave it |
| DSN-007 | Buttons *Replace* / *Cancel*; a 65th design is not refused | As 2.10.1 |
| Verity let go with Animations off | Lands at once on the nearest free floor | No flight to show |
| WIN-024 Windows start-up switch off | Say "Holm could not change the start at sign-in: it is switched off in the system's settings." | R1: no silent failure |
| MED-017, MED-018, MED-002 | One status-row line for 5 s; Bluetooth waits 10 s; stopped ranks like paused | As 2.10.1 where it exists |
| CAL-016 busy | Card 3 s later | Crossing calls still connect |
| Friend removed during a stream or call | It ends at once | Nothing goes to a non-friend |
| Stream started while another card holds the slot | No extra Cancel | Fewest parts; it times out |
| Quit with unapplied switches or unsent typing | Lost without a question | As 2.10.1 |
| Message box off | *Edit*, *React* and retry hidden | Nothing can be sent |
| Tools A4, C3 | Clipboard features off while settings are unreadable; failed wipe shows a card; quitting within 120 ms of a password copy is an accepted limit | R2; no silent failure |
| Lost `secret.key` with codes only (Linux) | Only through "Make a new identity", worded without friends | No new button |
| Web key in the account contract | Stays as a command and checksum | Public, but no need to print it |
| Seven random self-test pictures | Compared by eye once, then against the accepted new ones | No machine comparison possible |

## Needs the owner after all

1. Privacy texts: the corrected in-app statement (ACC-003) and an account paragraph on the website's privacy page, before any public release (legal).
2. Translations: who reads new German, Spanish, Italian, French and Swiss German texts as a speaker before a release.
3. Hand checks of the prototype and the first look at the seven random self-test pictures: who does them, on which machines (Windows 10/11, GNOME and KDE on X11 and Wayland, 120 Hz, Narrator, Orca).
4. Release signing as a hand step in every release, and who holds the key.
5. One private question about calls and streams on several own computers, sent outside the repository.
