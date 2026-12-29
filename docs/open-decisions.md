# Open decisions for the owner

Answer with numbers and letters, for example "1a, 7b, R1 yes, CAL-010 b". "Old Holm" means 2.10.1 and earlier, "new Holm" the Rust version; codes such as BEA-028 point to the chapters in `docs/features/`.

**State on 2026-12-24: nothing here waits for an answer.** The owner told the planner to decide what was open. Every decision below holds until the owner overturns it; one sentence is enough. The planner's measure: keep the look and behaviour of 2.10.1, endanger no data, need the least new code.

- **Tier 1** are the 25 large questions, each with the planner's decision. Questions 3 and 5 were answered by the owner on 2026-12-22.
- **Tier 2** are nine rules that settle most of the small questions.
- **Tier 3** is every question of every chapter with its answer. The table is made by a script from the chapters, so it cannot differ from them.

General rule of the owner (2026-12-22): the new Holm is rebuilt from scratch but looks, reads and feels like 2.10.1.

## Decided by the planner where the chapters had no default or disagreed

| IDs | Decision | Why |
| --- | --- | --- |
| NTF-028, FRD-029, BEA-022, CHT-027 | Quiet hours and *Mute pop-outs* silence what they silence today; friend requests and the file chime still come | As 2.10.1; nobody misses something that came through before |
| CAL-005, LNX-029 | Screen sharing under Wayland: the way of 2.10.1, with a warning before sharing | No new library; honest |
| DSN-032, HUB-012, OVL-020 | The hidden jelly joke stays | It exists; nothing is dropped |
| MED-015, OVL-025, WIN-015, LNX-033 | Holm takes the volume and media keys as today, also in fullscreen on Linux; the settings say how many of the seven keys it got | As 2.10.1; one honest number |
| MED-016, LNX-015, WIN-019 | Without the sound library the mixer stays and says that it is not possible | Same place as before, only the untrue sentence goes |
| LNX-027, TLB-011, TLA-023 | An incomplete Wayland picture is used, with a notice | As 2.10.1 plus one sentence |
| LNX-028, TLB-010 | Text in pictures on Linux is read in tesseract's default language | As 2.10.1, no new code. Weak point: umlauts are often wrong; Holm's language plus English is a small later step |
| TLB-017, TLA-035 | Copied codes and an added setup key are kept out of the history and wiped | A setup key makes all future codes |
| TLB-024, SRV-018 | Holm listens for the Focumon extension by default | As 2.10.1 |
| FRD-009, FRD-011, CRY-026, BEA-024 | Hidden settings for an own server, ntfy.sh and an own file relay stay, off by default | Nothing that works is dropped |
| DSN-002, OVL-043 | Design and language change after a restart, with the banner | As 2.10.1 |
| SET-022, OVL-048 | Logs are limited in size and hold no names of friends, devices or files | Users send these files in |
| UPD-020 | 3.0.0 "Grassholm" | Higher than every release; a new small island |
| `docs/architecture.md`, chapter 13 | Eight technical points: second encryption suite only prepared; updates signed with Ed25519; letters may differ at their edges; 6 to 8 s before the first sending; no web covers through a proxy on Linux; the memory limit gives way, not a feature; glibc 2.31; 3.0.0 | See there |

**Defaults that visibly differ from 2.10.1** and are not repairs, so that you can object: consent before reading AI sign-ins (question 16), Handy's page instead of its installer (21), 12 instead of 16 people in new groups (12), only "Holm" as the name nearby until one is set (BEA-008), friends see how many watch a stream but not who (CAL-010), a switch for loading GIFs (CHT-022), a call that changes over at once to the microphone or speaker you choose in Windows (WIN-045), and a stricter wait after wrong passwords (HUB-010).

## Decided at STOP 1 (2026-12-29)

The about 200 requests of the design and goldfish rounds, including the new visible texts, the proxy reach, the streak calendar, the settings question and the questions of CAL, SET, OVL and DSN raised there, are decided in `docs/decisions-stop1.md`, each with a one-line reason; wording fixes are written into the chapters. Decided, not waiting: nothing in this file waits for an answer. The five points that need the owner are listed at the end of that file.

## Tier 1: decisions that change scope, architecture or risk

### A. What belongs to the project

**1. Do the relay server, the account rules, the Focumon extension and the website stay as they are, so that only the desktop app is rewritten?**
- Why it matters: with unchanged servers, old and new Holm keep reaching each other from the first day. Rewriting the relay as well adds work and puts every current user at risk at the same time.
- a) Yes, only the desktop app; b) the relay is rewritten too, later and separately
- Default: a
- **Decided by the planner 2026-12-24:** a. Unchanged servers keep every current user reachable, and it is the least work.
- Covers: SRV-026, and the relay question in `docs/status.md`

**2. What happens to the Microsoft Store version?**
- Why it matters: Store users do not get the new Holm by themselves, and their data may lie in a different place from the portable version's. A Store release at the same time means a second package to build and test.
- a) Later, after the portable release; the old Store version stays until then; b) both together; c) no more Store version
- Second question, taking over data: d) a new Store version keeps its users' data, and the portable Holm offers to take over Store data; e) only the Store version keeps its own data; f) neither
- Default: a and d, once the place of the data has been checked on an installed Store version
- **Decided by the planner 2026-12-24:** a and d. One package at a time, and nobody loses data.
- Covers: UPD-019, SET-035, and the Store question in `docs/status.md`

**3. May the branch with the new Holm be pushed to the public repository `ademerci/Holm`?**
- Why it matters: without a push there are no automatic builds and no measurement of the old app, so the work stops after the design. The repository is public and is not your account; the planner's raw analysis notes are not meant for it.
- a) Yes, everything; b) yes, but without the folder `docs/analysis`; c) not there: use a private copy for building; d) not yet
- **Answered 2026-12-22: b.** Pushed cleaned, without `docs/analysis`. No release and no tag until the owner releases it; the branch is merged into `main` at the end, there is no separate repository.
- Covers: the push question in `docs/status.md`

**4.** (Number kept so that the others stay stable; this question is asked outside this file.)

**5. May the new Holm be built, tested and used on your laptop?**
- Why it matters: the rule so far is "only in GitHub Actions". You also said "test this version" and "always use this version locally", which can mean the folder or the running app. The running app would touch your real keys, friends and chats.
- a) Nothing on the laptop, as now; b) build and test there, but only with separate test data; c) as b, and later also run it with your real data, once the design for taking over data is accepted and a backup exists
- **Answered 2026-12-22: b.** Building and testing on the laptop is allowed. Still open: c (running it with your real data), which stays off until the design for taking over data is accepted and a backup exists
- **Seen on 2026-12-24:** this laptop has no C compiler and no Windows SDK, and two of the planned libraries need them. So for now the whole program can only be built in GitHub Actions, and only single parts here. If you want to build it here, Microsoft's C++ build tools have to be installed (several GB). Not needed before Phase 4; the planner installs nothing without your yes
- Covers: two questions in `docs/status.md`

**6. Is there anything beyond version 2.10.1 that the first new Holm must have?**
- Why it matters: the plan covers exactly what 2.10.1 does. Unfinished work in other folders (`feature/fork-*`, `fix/fork-integration`, `swarm-*`) is not in it. Neither is a phone app (Holm for Android was removed in 2.4.0; "phone" now means the browser page only). Old Holm also never had unsending, "typing…", read receipts, replies, pictures in the chat or group admins.
- a) Nothing: 2.10.1 is the scope; b) name what is wanted from the unfinished work, the phone app or the chat list
- Default: a for the chat list. No default for the unfinished work; please confirm that no phone app must be supported
- **Decided by the planner 2026-12-24:** a. The scope is 2.10.1: no phone app, nothing from the unfinished branches.
- Covers: CHT-036, and the worktree and phone questions in `docs/status.md`

### B. Living together with old Holm

**7. How old may a friend's Holm be? May support for the former server ntfy.sh (friends on Holm before 2.4.0) end?**
- Why it matters: ending it removes a server outside your control and a less private path. Friends who still run a version before 2.4.0 must update to be reached. Separately, some people whose friend identity was made before 2.4.1 have an old kind of inbox on your own relay; moving them would force all their friends to add them again.
- a) End ntfy.sh, but keep reading the old kind of inbox; b) keep ntfy.sh as a hidden switch; c) end both, those users get a new inbox
- Second question: a hidden setting lets a user run an own inbox server, which only works if all friends use the same one. d) Drop it: such users move to the relay and their friends are told; e) keep it hidden; f) offer it in the settings
- How many people still have an old inbox is not known
- **Decided by the planner 2026-12-24:** b and e. Both stay as hidden settings, off by default, as in 2.10.1: nothing that works is dropped without you. The old kind of inbox is still read.
- Covers: FRD-011, CRY-026, SRV-031, FRD-009

**8. Until when must an old Holm on the same account keep working?**
- Why it matters: as long as it must, the synced data keeps its old form, and new synced settings or a password change stay out of reach.
- a) Without an end date; b) until a date you name
- Default: a
- **Decided by the planner 2026-12-24:** a. An end date would cut off someone without need.
- Covers: ACC-020

**9. For how long must a user be able to go back to 2.10.1 by hand?**
- Why it matters: going back with all data means that the new Holm keeps the old file formats. The automatic way back in the first seconds after an update is guaranteed in every case, and so is a full backup before the first write.
- a) Always, with all current data; b) with the state from before the update, through the backup; c) only in the first seconds
- Default: a until the first new version that needs another format, then b
- **Decided by the planner 2026-12-24:** a. The old file formats stay, so nothing has to be converted.
- Covers: SET-034

**10. Which version number and island name does the first Rust release get?**
- Why it matters: the number must be higher than everything released before, or old Holm will not offer the update.
- a) 3.0.0; b) the next 2.x number
- Default: a, with a new island name that you choose
- **Decided by the planner 2026-12-24:** a, 3.0.0 "Grassholm": a small real island (Wales, next to Skomer and Skokholm), one short word, not used before.
- Covers: UPD-020

**11. May the new Holm hold messages, files and calls back for some seconds, and show that they wait?**
- Why it matters: old Holm drops what arrives too fast without telling anyone, and may then ignore the sender for a while. The relay has limits as well. Waiting costs a few seconds; not waiting risks lost messages.
- a) Yes, and show it; b) send at once and accept losses
- Two details: when more than 10 messages are written to an offline friend on old Holm, c) the 11th waits on your computer until both are online, d) it is sent and probably lost, or e) Holm refuses it and says why. After "can't watch now" or "didn't answer", f) Holm waits as after a refusal (30 s and more), or g) only 15 s, with the risk of being ignored
- Default: a, c, f
- **Decided by the planner 2026-12-24:** a, c, f. Waiting costs seconds, not waiting costs messages.
- Covers: FRD-031, BEA-026, CHT-037, SRV-027, CAL-031

**12. How large may a group chat be while friends still use old Holm?**
- Why it matters: by calculation, friends on old Holm never receive a group from about 13 members on, and lose quick additions made one after the other.
- a) At most 12 members for now; b) keep 16 and deliver large lists slowly (up to an hour; must first be proven against 2.10.1); c) keep 16, warn, and accept that old Holm does not see such groups
- Default: a for new groups until b is proven, with quick additions bundled; groups that are already larger stay as they are
- **Decided by the planner 2026-12-24:** a. A group that friends on old Holm never receive would be lost messages; existing groups stay.
- Covers: CHT-013

**13. Should the known limits of the message protection stay for now, so that old and new Holm understand each other?**
- Why it matters: messages are encrypted, but there are limits: they carry no signature that could prove their author to others, versions do not tell each other what they can do, and a stolen key opens recorded older messages. The check code for nearby devices could get a new form, too. In addition, the relay can see who writes to whom. Improvements work only between two new Holms.
- a) Keep everything for compatibility only; b) keep it in the first release and add a stronger variant between new Holms later; c) build the stronger variant now
- Default: b for announcing the version (needed for every other improvement), older messages, the nearby code and hiding the sender from the relay; a for the missing signature, which many messengers want this way
- **Decided by the planner 2026-12-24:** b, and a for the missing signature. Old and new Holm must understand each other; the first release only prepares the place for a second variant (CRY-037 to CRY-040, `docs/architecture.md` 8.6).
- Covers: CRY-037, CRY-038, CRY-039, CRY-040, SRV-029 (second question)

### C. Network

**14. Files, streams and calls over the internet need port 4001 and a server run by strangers; many company networks block it. What do we do?**
- Why it matters: your rule is "free, no own server, works in company networks". Today friends and chat keep that rule, but files, streams and calls do not. No free relay over the normal web port 443 has been chosen yet, and old Holm knows only port 4001.
- a) Keep port 4001 for as long as old Holms are in use; b) add a way over 443 between new Holms, with the old one beside it; c) say honestly when the network blocks it
- Default: c from the first version, a for compatibility, b later as its own project. One decision for files, streams and calls
- **Decided by the planner 2026-12-24:** c now, a for compatibility, b later as its own project.
- Covers: BEA-028, SRV-030, CAL-029 (first question)

**15. The Beam switch also turns off friends, chat and calls. Should it stay one switch?**
- Why it matters: someone who only wants no files also becomes unreachable without expecting it. Two switches are clearer, but add a setting.
- a) One switch whose text says so clearly, and which also closes an open phone link; b) two switches: "send files" and "friends, chat and calls"
- Default: a
- **Decided by the planner 2026-12-24:** a. One switch, as in 2.10.1, with an honest text.
- Covers: BEA-001

### D. Security and privacy

**16. May Holm read other AI tools' files and sign-ins to show your AI usage?**
- Why it matters: today this is on by default and nobody is asked. Holm reads the private session files of six tools. It also uses the stored sign-ins of Claude Code, Cursor (sent to cursor.com as its sign-in cookie) and Copilot to ask their makers for your limits, and Antigravity's internal access token to ask that app on this computer. It starts the program `agy` up to once a minute. It can show an agent's latest command, which may contain a password. Whether the makers allow this is not known, and antivirus programs may object.
- a) Keep as it is; b) ask for consent first, once per computer; c) drop it. You can answer differently for: reading session files, using sign-ins, starting `agy`, showing project and command
- Default: b for all of them; check the terms of Anthropic, Cursor and GitHub before the release; drop `agy` if it cannot be ruled out that it costs quota; keep the label "Estimate" on estimated values
- **Decided by the planner 2026-12-24:** b. The rings stay, but stored sign-ins and session files are private; one question per computer protects them. `agy` is part of the same question.
- Covers: AI-002, AI-003, AI-004, AI-005, AI-006, AI-007, AI-008, AI-009, AI-010, AI-017, AI-018, AI-019, WIN-050, and two questions in `docs/status.md`

**17. If your friend identity cannot be opened, may Holm ever replace it by itself?**
- Why it matters: a new identity means that all friends must add you again and that the old chat history cannot be read any more. Old Holm did this silently.
- a) Never: keep the old one, explain, let the user choose, make a backup first; b) as before: replace it silently
- Default: a. If the account holds the same identity, it is restored without a question. If the account holds a different one, Holm asks
- **Decided by the planner 2026-12-24:** a. Everything else risks friends and chats.
- Covers: CRY-004, FRD-001, SET-014, ACC-016

**18. The account password can neither be changed nor reset. Keep it that way?**
- Why it matters: whoever forgets it loses what is stored in the account. A change or a recovery code needs new server rules.
- a) Keep it and say so clearly; b) design a password change later (a forgotten password still cannot be reset); c) as b, plus a recovery code shown once at sign-up
- Default: a for the first release, b later
- **Decided by the planner 2026-12-24:** a for the first release. b needs new server rules.
- Covers: ACC-019

**19. Should updates be signed, so that someone who takes over the GitHub account cannot push a false update?**
- Why it matters: today a checksum is compared. A signature adds a second proof, made outside GitHub. With signing, a lost key stops all updates, so a second key must be kept safe.
- a) Checksum only, as today; b) sign releases; new Holm refuses unsigned ones
- Default: b from the first Rust release, with a second key kept offline
- **Decided by the planner 2026-12-24:** b, with a second key kept offline.
- Covers: UPD-031, CRY-033

**20. Should Holm get a certificate, so that Windows trusts the program?**
- Why it matters: Windows warns about Holm, and Smart App Control can block it completely, even right after an update. A certificate costs money and needs proof of identity. This is separate from question 19.
- a) Sign all releases; b) sign test builds too; c) stay unsigned and say so; d) send affected users to the Store version
- Chapter default: a before the first Rust release; until then say it clearly
- **Decided by the planner 2026-12-24:** c until you buy a certificate, because only you can spend the money; the release job is built so that signing can be switched on.
- Covers: WIN-053

**21. Should Holm go on downloading and starting the installer of the dictation app Handy?**
- Why it matters: Holm runs another maker's program. Opening Handy's web page leaves the download and the start to the user.
- a) Keep the download; b) only open Handy's page, as on Linux
- Default: b on both systems
- **Decided by the planner 2026-12-24:** b. The least code, the same on both systems, and Holm starts no foreign program.
- Covers: TLB-015, WIN-042

**22. Should the Focumon feature stay, and may Holm listen for its browser extension without being asked?**
- Why it matters: the extension serves one website and must be installed by hand. To hear it, Holm keeps a small door open that only this computer can reach.
- a) Keep it, listening always, as before; b) keep it, off for new installations, on when the user wants Focumon; c) drop the feature
- **Decided by the planner 2026-12-24:** a. As in 2.10.1. Only this computer can reach the door, and a switch closes it.
- Covers: SRV-017, SRV-018, TLB-024

**23. The website's privacy page describes a daily usage counter that is on by default, but the app has none. What is right?**
- Why it matters: a privacy page must be true. Either the page is wrong, or something is planned or exists somewhere that was not found.
- a) Correct the page, no counter; b) build the counter, off until the user agrees; c) build it as described, on by default
- Default: a. If the counter exists outside this repository, please say where
- **Decided by the planner 2026-12-24:** a. The page must describe what the app does.
- Covers: SRV-033, and the counter question in `docs/status.md`

### E. What the systems allow

**24. Newer Linux desktops (Wayland) do not let Holm simply read the screen. What should screen sharing do there?**
- Why it matters: today a friend sees a mostly black picture and you are not told. Doing it properly means using the desktop's own question "which screen do you want to share?", which is extra work.
- a) Use the desktop's own question from the first release; b) in the first release only say before sharing that some windows will be missing, and add a as the next Linux step; c) no sharing there, with a clear message; d) an incomplete picture without a hint, as before
- **Decided by the planner 2026-12-24:** b. It keeps the way of 2.10.1 and is honest about it; a needs a new library.
- Covers: CAL-005, LNX-029

**25. The numbers on app icons (WhatsApp and others) come from an internal Windows file that Microsoft may change at any time. Keep using it?**
- Why it matters: Holm looks at this file every 2 seconds, also to notice new messages. The official way needs the user's permission and gives no icon numbers.
- a) Keep this source; b) use only the official way; c) drop the numbers
- Default: a, with a clean "no numbers" if it breaks
- **Decided by the planner 2026-12-24:** a. No other source has the numbers.
- Covers: WIN-038

## Tier 2: policy rules

**Decided by the planner 2026-12-24:** yes to all nine, R6 with table a (as today). R1, R2 and R5 protect data; R3 and R8 restore what 2.10.1 promised; R4 and R9 save code nobody would notice; R7 is much dearer afterwards.

Answer with yes or no, or "yes, except …". An exception is a row of the same kind that the rule does *not* settle, because it holds a real choice; you find it in tier 1 or the chapter tables.

**R1. Old defects that lose data, fail silently or mislead the user are fixed; anything another Holm, the relay or a file on disk can observe stays compatible.**
- Yes means: the new Holm corrects these faults without asking you about each one, but never in a way that breaks friends on old Holm, the account or existing files.
- Settles: ACC-003, ACC-004, ACC-005, ACC-006, ACC-008, ACC-010, ACC-011, ACC-012, ACC-013, ACC-017, ACC-018, ACC-024, AI-001, AI-012, AI-013, AI-015, BEA-005, BEA-007, BEA-013, BEA-014, BEA-015, BEA-016, BEA-017, BEA-020, BEA-021, BEA-023, BEA-031, CAL-002, CAL-003, CAL-006, CAL-014, CAL-022, CAL-024, CAL-029 (question 2), CHT-003, CHT-005, CHT-006, CHT-010, CHT-011, CHT-012, CHT-014, CHT-015, CHT-016, CHT-018, CHT-021, CHT-024, CHT-038, CHT-039, CRY-008, CRY-010, CRY-022, CRY-030, DSN-011, FRD-003, FRD-005, FRD-006, FRD-008, FRD-010, FRD-013 (question 2), FRD-016, FRD-017, FRD-019, FRD-020, FRD-028, FRD-030, FRD-032, HUB-005, HUB-006 (question 2), HUB-007, HUB-011, HUB-019, HUB-020, HUB-025, HUB-027, HUB-028, LNX-001, LNX-002, LNX-007, LNX-010, LNX-012, LNX-015, LNX-019, LNX-020, LNX-021, LNX-022, LNX-023, LNX-026, LNX-027, LNX-031, LNX-035, MED-002, MED-004, MED-005, MED-008, MED-010, MED-013, MED-014, MED-016, MED-017, MED-018, MED-019, NTF-012, NTF-015, NTF-022, NTF-025, OVL-005, OVL-006, OVL-008, OVL-016, OVL-024, OVL-040, OVL-041, OVL-042, OVL-050, SET-003, SET-004, SET-007, SET-008, SET-023, SET-024, SET-032, SRV-006, TLA-003, TLA-007, TLA-009, TLA-010, TLA-011, TLA-013, TLA-014, TLA-015, TLA-016, TLA-017, TLA-018, TLA-019, TLA-021, TLA-023, TLA-024, TLA-028, TLA-029, TLB-003, TLB-005, TLB-006, TLB-009, TLB-011, TLB-016, TLB-018, TLB-022, TLB-023, TLB-027, UPD-006, UPD-007, UPD-009, UPD-010, UPD-011, UPD-012, UPD-033, UPD-038, WIN-011, WIN-012, WIN-014, WIN-017, WIN-020, WIN-024, ACC-014, AI-005 (question 2), CAL-018, DSN-008, HUB-023, LNX-014, NTF-006, SRV-019, TLA-020, TLA-031, TLB-019, UPD-022
- Exceptions: rows that also hold a choice of taste, privacy or effort; in tier 1: ACC-016, BEA-026, CAL-005, CAL-031, CHT-037, CRY-004, FRD-001, FRD-031, SET-014, SRV-027; in the chapter tables: ACC-007, BEA-018, CHT-007, DSN-003, DSN-007, DSN-024, DSN-025, FRD-002, FRD-004, FRD-025, MED-020, MED-023, MED-024, NTF-008, NTF-019, NTF-020, NTF-023, OVL-011, OVL-038, OVL-048, SET-001, TLA-026, TLB-008, TLB-010, UPD-001, WIN-037. The other `keep, fix` rows follow R2, R5, R7 or R8.

**R2. A file, key or sign-in that Holm cannot read is kept, the user is told, and nothing is saved or synced over it.**
- Yes means: "start fresh" always needs a click, and the old file is set aside first. This is the part of R1 that protects data, named separately because so many chapters ask it.
- Settles: ACC-022, CHT-009, CRY-021, CRY-032, SET-002, SET-013, LNX-032, SET-016, SET-017, SET-021, TLB-021
- Exceptions: SET-001 (the data folder is a link: a choice between two ways) in the chapter tables; question 17 (friend identity) in tier 1.

**R3. Behaviour that the changelog promised, or that existed before the move to the current app, and that is missing in 2.10.1 is restored.**
- Yes means: these come back, and the exceptions below stay out as described. No means: they all stay out. This also answers the questions in `docs/status.md` about the seven lost behaviours and the two other promises (BEA-030 and the reminder time, TLA-034).
- Settles: BEA-030, BEA-032, HUB-024, MED-021, NTF-024, MED-028, MED-029, MED-030, NTF-003, OVL-052, UPD-034, OVL-054, TLB-029
- Exceptions: in tier 1: none; in the chapter tables: AI-020, CAL-032, TLA-034. The defaults there are: AI-020 (AI button opens the installed app first) leave it for now; CAL-032 (stream entries in the right-click menu) no; TLA-034 (a reminder for today shows just the time) keep the clearer text. WIN-054 and UPD-041 (efficiency mode) follow R9; HUB-030 and OVL-051 (keyboard, screen reader) follow R7.

**R4. Dead, unreachable or doubly described code is not rebuilt.**
- Yes means: nobody notices a difference, because nothing uses it today; the exceptions below are not covered and keep their own defaults. OVL-049 and TLB-028 only lose their second description; the features stay. SET-006, WIN-055 and UPD-013 are the take-over from "WinNotch" (before 1.5.1), which has not worked since 1.13.0.
- Settles: AI-014, DSN-040, NTF-027, WIN-049, SRV-024, SRV-025, SET-006, WIN-055, UPD-013, OVL-049, TLB-028
- Exceptions: things marked `unnecessary?` that do something today; in tier 1: CHT-036, FRD-009, FRD-011, SRV-017, SRV-018; in the chapter tables: BEA-024, CAL-028, FRD-018, HUB-012, HUB-014, OVL-020, OVL-043, OVL-053, SET-028, SRV-022, WIN-041. The remedies for memory and drawing follow R9.

**R5. A change that arrives through the account never starts a program, opens a system page, asks for a permission or offers a download on another computer. The switch is on there, but waits for one click on that computer.**
- Yes means: you click once per computer for Dictation and for "All notifications". The other options were: as before (it starts by itself), or do not sync these two switches at all. Old Holms on the account go on as before.
- Settles: ACC-025, HUB-015, HUB-016, TLB-014, NTF-009
- Exceptions: none. The second question of NTF-009 (a button to Windows' Do Not Disturb settings) is not part of the rule and stands in the chapter tables.

**R6. There is one table for what quiet hours, *Mute pop-outs* and a fullscreen app hold back, and every pop-out follows it.**
- Yes means: one table instead of separate rules. What the table says is a second choice, decided as a (NTF-028): a) as today: only messages and other apps are silent; b) as today, but friend requests and friend news wait on their page, and the file question shows without its chime; c) also everything else from friends; d) everything except calls, timers and reminders.
- Settles: NTF-028, CHT-027, FRD-029 (question 1), BEA-022
- Exceptions: none. Whatever is held back is still counted or listed where the table says so.

**R7. Holm can be used by keyboard and screen reader.**
- Yes means: the Holm window completely from the start (much cheaper than afterwards); the buttons in the notch get names in the first version and keyboard control after it.
- Settles: HUB-030, OVL-051, DSN-033, DSN-034, DSN-035, DSN-004
- Exceptions: none.

**R8. Texts that are still English in every language are translated.**
- Yes means: all of Holm's languages are complete.
- Settles: OVL-044, CRY-019, CRY-027, TLA-025, TLB-001, TLB-007, UPD-002
- Exceptions: mixed rows whose other half falls under R1 (ACC-018, AI-013, CRY-030, HUB-020, TLB-023, UPD-033). Names of designs stay English, as the designs chapter has it.

**R9. Remedies made for the old app's memory use and drawing are rebuilt only if a measurement of the new app shows a need.**
- Yes means: measure 2.10.1 and the new app first, then decide. Until the limits are set, the goal is "lower than 2.10.1 in memory, size, start time and idle processor use".
- Settles: OVL-045, UPD-016, LNX-006, WIN-007, WIN-008, UPD-015, WIN-054, UPD-041, UPD-036
- Exceptions: none. The measurement of 2.10.1 exists: `docs/baseline.md`.

## Tier 3: every question of every chapter

Made by a script from the *Owner decisions* tables of the chapters. A mark such as [R1] or [question 14] names the rule or question above that also covers the row; if you answer differently there, the row follows. "(old)" and "as before" mean what 2.10.1 does.

### Account, sync, vault, Firebase (ACC) (`account.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| ACC-002 | May Holm open its window by itself 4 s after the very first start to offer an account? | (a) Yes, once, as before. (b) No window; a quiet line in the notch or on the Profile page | (a) |
| ACC-003 | The privacy text wrongly says that the AI app stays on the computer, and the website does not mention the account. Correct both? | (a) Yes, before the first public release. (b) Only the text in the app | (a) [R1] |
| ACC-004 | Should creating an account fail with a message when the key could not be stored, instead of going on? | (a) Yes. (b) As before | (a) [R1] |
| ACC-005 | If a half-deleted account has data nobody can open, may Holm start it afresh after asking? | (a) Ask, then start afresh. (b) As before: every sync fails | (a) [R1] |
| ACC-006 | Should Holm tell the user when signing out could not be completed on disk? | (a) Yes. (b) As before: silent, signed in again after a restart | (a) [R1] |
| ACC-007 | Should deleting the account ask for the password again, so that it cannot stop half-way? | (a) Password first, then delete everything, repeatable. (b) Only a confirmation as before, but repeatable. (c) As before | (a) |
| ACC-008 | Should Holm say why a saved sign-in cannot be read? | (a) Yes, and retry first. (b) As before: simply signed out | (a) [R1] |
| ACC-010 | Should "Synced" show only when everything has really arrived? | (a) Yes. (b) As before | (a) [R1] |
| ACC-011 | Fix the cases in which computers overwrite each other needlessly (unknown value, own AI program, wrong clock, an older change made offline that beats a newer one)? | (a) Yes. (b) As before | (a). Old Holms on the account keep their own faults [R1] |
| ACC-012 | Should every synced setting work at once on the other computer? | (a) Yes. (b) As before: some only after a restart | (a) [R1] |
| ACC-013 | Restart the search for devices nearby only when the name has changed? | (a) Yes. (b) As before | (a) [R1] |
| ACC-013 | First sign-in on this computer: the account's profile is completely empty, the one here is filled in. Which stays? | (a) The filled-in one, and it goes up. (b) The account's, as before: the one here is emptied | (a) [R1] |
| ACC-014 | Trophies: no pop-out for friends that only came with a sync, a friends counter that stays the same on all computers, and no more streak day from another calendar that wins for ever? | (a) Yes. (b) As before | (a) [R1] |
| ACC-015 | Fix the friends sync: clocks that disagree must not bring back a removed friend or drop one added again, computers must not rewrite each other's entries in turn, damaged entries stay in the account? | (a) Yes. (b) As before | (a). Old Holms on the account keep their own faults |
| ACC-015 | You sign out here, remove a friend on another computer, and sign in here again. Should the friend come back? | (a) Yes, as before: nobody is lost by accident. (b) No, the removal wins. (c) Ask | (a) |
| ACC-016 | If the friend code of this computer cannot be opened and the account has a different one, ask first? | (a) Ask if there are friends here. (b) As before: take the account's silently | (a) [question 17] |
| ACC-017 | Should your choice of friend code always hold, and should the friends who only knew the other code be told in both cases? | (a) Yes. (b) As before: told only after *Use the account's* | (a) [R1] |
| ACC-018 | Show the reason after a forced sign-out, name what is too large, and translate all messages? | (a) Yes. (b) As before | (a) [R1] |
| ACC-019 | The password can neither be changed nor reset. Keep it that way? | (a) Keep and say so clearly. (b) Design a password change later (needs new server rules; a forgotten password still cannot be reset). (c) As (b), plus a recovery code shown once at sign-up (needs new server rules too) | (a) for the first release, (b) later [question 18] |
| ACC-022 | Should Holm stop syncing when it could not read its own settings, so that friends are not lost everywhere? | (a) Yes. (b) As before | (a) [R2] |
| ACC-024 | Keep unapplied changes in the window when a sync arrives? | (a) Yes. (b) As before: they are lost | (a) [R1] |
| ACC-025 | **Security:** may switching something on at one computer start a program or open a system page on another? | (a) No, one click on each computer. (b) Yes, as before. (c) Do not sync these two switches at all (old Holm still would) | (a) [R5] |
| ACC-020 | Until when must an old Holm on the same account keep working? It limits what can be improved | (a) Without an end date. (b) Until a date you name; after that new sections and settings are possible | (a) [question 8] |

### AI usage (AI) (`ai-usage.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| AI-001 | Should an error in one tool leave the others working, and should the privacy texts name every tool and the switch that really stops the reading? | fix both / keep as is | Fix both [R1] |
| AI-001 (question 2) | Should the help texts beside the two switches say which tools are read, and that *AI usage rings* only hides the rings? Today they say neither. | longer texts / keep as is | Longer texts [R1] |
| AI-002 | May Holm read the session files of AI tools on this computer without asking? This is the basis of AI-003, AI-006, AI-009 and AI-010. | keep as is / ask for consent first / drop | Ask for consent first, once per computer [question 16] |
| AI-003 | May Holm read Claude Code's session files to estimate usage? The estimate is not a real limit but looks like one. | keep as is / ask for consent first / drop | Ask for consent first; keep the label "Estimate" [question 16] |
| AI-004 | May Holm read the sign-in that Claude Code stores on this computer? | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-005 | May Holm send Claude Code's sign-in to Anthropic to ask for your limits? Whether Anthropic allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check Anthropic's terms before release [question 16] [R1] |
| AI-005 (question 2) | Should the request also work in company networks whose proxy has a private address? Today it probably always says "Offline" there. | fix / keep as is | Fix, as for updates (UPD-032) [question 16] [R1] |
| AI-006 | May Holm read Codex's session files to show its limits? Nothing leaves the computer. | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-007 | May Holm use the Antigravity app's internal access token to ask that app for its quota? | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-008 | May Holm start the program `agy` in the background, up to once a minute, to read Antigravity's quota? It is not known whether this costs quota. | keep as is / ask for consent first / drop | Ask for consent first; drop it if the cost cannot be ruled out [question 16] |
| AI-009 | May Holm read the session files of Gemini CLI, Antigravity, Copilot and Pi to count tokens? | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-010 | May Holm show which project an agent works on and its latest command? A command can contain a password, and others may see the screen. | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-011 | Should the empty part of the ring follow the design instead of always being dark grey? Decided with DSN-011. | see DSN-011 | as there |
| AI-012 | Should a right click on a ring open the menu, as elsewhere on the notch, instead of the AI page? | fix / keep as is | Fix [R1] |
| AI-013 | Should the page show the date for resets that are weeks away, always say why numbers are old or missing (also for Claude and Copilot when nothing else is known about them), and be fully translated? | fix all three / keep as is | Fix all three [R1] |
| AI-014 | The old usage circle beside the notch was replaced by the rings. Leave it out? | leave out / bring back | Leave out [R4] |
| AI-015 | Should the AI button change at once when you pick another service on another computer? | fix / keep as is (after the next start) | Fix [R1] |
| AI-017 | May Holm send Cursor's sign-in to Cursor to ask for your usage? Whether Cursor allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check Cursor's terms before release [question 16] |
| AI-018 | May Holm open the encrypted sign-in Cursor stores on this computer? Antivirus programs may find this suspicious. | keep as is / ask for consent first / drop | Ask for consent first [question 16] |
| AI-019 | May Holm read the Copilot plugin's sign-in and send it to GitHub to ask for your quotas? Whether GitHub allows this is not known. | keep as is / ask for consent first / drop | Ask for consent first; check GitHub's terms before release [question 16] |
| AI-020 | Should the AI button open the installed app first, as promised in 1.1.0, and the website only without one? | restore (Windows, or both systems) / leave as is; "Choose app…" already covers it by hand | Leave as is, and decide after the first release |

### Beam: files, folders and text, nearby, relay link, phone, send later (BEA) (`beam.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| BEA-001 | The Beam switch also turns off friends, chat and calls. Should it stay one switch? | a) one switch, but its text says so clearly and it also closes a phone link; b) two switches: "send files" and "friends, chat and calls" | a [question 15] |
| BEA-005 | When a send to the own second computer is repeated, may the receiver ignore the repetition? | a) yes; b) leave, some sends may end as "declined" | a [R1] |
| BEA-007 | Should "Receive with copied code" say that Holm is busy, instead of doing nothing? | a) yes; b) leave | a [R1] |
| BEA-008 | Which name should Holm show nearby while no profile name is set? | a) just "Holm" as long as no name is set; b) nearby starts only after the user gave a name; c) the account name | a |
| BEA-011 | A friend sends while you play in fullscreen or Holm is busy: Holm says no by itself. And with Beam off the sender gets no answer and waits 40 s. Is that right? | a) keep both, but tell you afterwards that someone tried; b) also give no answer when busy: the friend waits 40 s and their Holm tries again later; c) keep as it was, without telling you | a |
| BEA-013 | Should the receiver be told when the sender cancels in the middle? | a) yes (old Holm understands it); b) leave "connection dropped" | a [R1] |
| BEA-014 | When the disk is full, say so, and measure the drive that really receives the file? | a) yes; b) leave | a [R1] |
| BEA-015 | Check every received file before offering *Open*? | a) yes; b) as before | a [R1] |
| BEA-016 | Tell the sender when files or folders were left out? | a) yes; b) leave them out silently | a [R1] |
| BEA-017 | May copied text be sent even if received text should not go to the clipboard? | a) yes; b) one switch for both | a [R1] |
| BEA-018 | Put the switch for received text on the Beam settings page too? | a) both places; b) settings only; c) menu only, as before | a |
| BEA-019 | A waiting send is deleted when the friend's Holm says no, even if the friend was only busy. Keep it? | a) keep it with *Try again*, no automatic repeat; b) repeat by itself later (may pester someone who really said no); c) delete it, as before | a |
| BEA-020 | Let a running download to the phone finish after the 10 minutes? | a) yes, up to 30 minutes; b) cut it, as before | a [R1] |
| BEA-021 | The same for uploads from the phone, and keep the phone's question when another card covers it? | a) yes; b) leave | a [R1] |
| BEA-022 | Should the chime for incoming files be silent during quiet hours? Decided with NTF-028. | see NTF-028 | Decided by the planner: as today, see NTF-028: the chime also plays during quiet hours [R6] |
| BEA-023 | Correct error messages that name the wrong cause? Decided with SET-023. | see SET-023 | as there [R1] |
| BEA-024 | An own transit relay can be set only in the settings file, and both sides need it. Keep it? | a) keep it hidden for compatibility; b) add it to the settings; c) drop it | a |
| BEA-026 | May Holm hold back a quick second send for some seconds, so that old versions do not ignore you? | a) yes, and show it; b) send at once and risk silence | a (same question as FRD-031) [question 11] |
| BEA-028 | Sending over the internet fails in many company networks, because it needs port 4001. The rule is: free, no own server, works over 443. What do we do? | a) keep port 4001 only for compatibility with old Holm; b) add a way over 443 between new apps later; c) show an honest network error | c from the first version, a for as long as old Holms are in use, b later as its own project (no free relay over 443 has been chosen yet) [question 14] |
| BEA-030 | Should the question warn about programs and unverified senders? | a) yes; b) no | a [R3] |
| BEA-031 | Delete only left-overs that are surely Holm's own, and also left-over texts? | a) yes; b) leave | a [R1] |
| BEA-032 | Bring back the Beam button in the clipboard history? | a) yes; b) no, copying it again and using the menu is enough | a [R3] |

### Screen streaming, video call, calls (CAL) (`calls.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| CAL-002 | Tell the streamer "no" when Beam is switched off while their invitation waits? | a) yes; b) let them wait until the time is up (old) | a [R1] |
| CAL-002 | Take the invitation card away when the friend has cancelled the stream? | a) yes; b) it stays up to 45 s, and *Watch* leads to a window that can't connect (old) | a [R1] |
| CAL-002 | A file arrives while a stream invitation waits for your answer. What happens? | a) the invitation stays, the file is declined like during any other card; b) the file takes the card and the invitation is lost (old) | a [R1] |
| CAL-003 | What happens with a 17th viewer? | a) say that the stream is full; b) drop them without a word (old) | a [R1] |
| CAL-004 | People who watch your screen: should they see your call window and the window of a stream you watch? | a) no, as with every Holm window; b) yes | a |
| CAL-005 | On newer Linux desktops (Wayland) Holm can't simply read the screen; friends see only some windows. What then? Also decides LNX-029. | a) ask through the system's own question from the first release on, and say so if it isn't possible; b) first release: stay with XWayland and say before sharing that only some windows will be visible, a) as the next Linux step; c) no streaming there, with a clear message; d) an incomplete picture without a hint (old) | Decided by the planner: b. It keeps the way of 2.10.1 and adds one honest sentence; a needs a new library and comes later [question 24] |
| CAL-005 | You lock the computer while live. Should viewers stay connected and see the last picture? | a) yes; b) they reconnect after 20 s and lose the stream after about two minutes (old) | a [question 24] |
| CAL-006 | Stop computing pictures while the screen doesn't change? Nobody notices except in power use. | a) yes; b) as before | a [R1] |
| CAL-009 | Should switching Beam off also end a running stream? | a) yes, with a goodbye to the viewers, also for an update and on quitting; b) no, it goes on until *Stop* (old) | a |
| CAL-009 | Finish the picture being sent before saying goodbye, so viewers surely read "stopped streaming"? | a) yes; b) as before | a |
| CAL-010 | Should all your friends see the names of those who watch your stream? | a) only that you stream, and to how many; b) the names too (old) | a |
| CAL-014 | Should calls get through while you wait for the answer to a friend request? | a) yes; b) callers read "busy" (old). Same decision as FRD-030 | a [R1] |
| CAL-015 | Should a missed call leave a trace? | a) only the card for 10 s (old); b) also a line in the chat with the unread mark; c) b also for calls that never rang | a for the first version, b later |
| CAL-016 | Two friends call each other at the same moment. What happens? | a) they are connected; b) both read "busy" (old) | a |
| CAL-018 | Keep "Reconnecting (n/3)…" readable in the call window until the call is back? | a) yes; b) the duration covers it after a second (old) | a [R1] |
| CAL-022 | Name every device that doesn't work in a call? | a) yes, also during the call; b) only the first one, at the start (old) | a [R1] |
| CAL-024 | Finish the message being sent before hanging up, so the friend surely reads "hung up"? | a) yes; b) as before | a [R1] |
| CAL-026 | Should a Holm video call show in the closed notch with its time and as "In a call" to friends, like a Discord call? | a) no, it has its own window (old); b) in the notch only; c) both | a |
| CAL-027 | Should music pause for Holm's own video calls too? | a) yes; b) only for calls in other apps (old) | a |
| CAL-028 | Keep the developer switches for a stream or call to oneself? | a) keep in developer builds; b) replace by automatic tests only | a |
| CAL-029 | Calls and streams use port 4001, which many company networks block. Change that? | The same decision as for Beam transfers (Beam chapter, BEA-028); decide once for both. A new way needs the old one beside it for friends on old versions | as decided for Beam [question 14] [R1] |
| CAL-029 | Say clearly when the relay can't be reached? | a) yes; b) "didn't answer" (old) | a [question 14] [R1] |
| CAL-031 | Should Holm hold back a call or invitation that the friend's Holm would ignore, and say how long to wait? | a) yes; b) send it and let it be lost (old) | a [question 11] |
| CAL-031 | How long does Holm wait after "can't watch now" or "didn't answer", when it can't know whether the friend refused or was only busy? | a) as after a refusal (30 s and more); b) only 15 s, with the risk that the friend's Holm ignores you | a [question 11] |
| CAL-032 | Bring back "Stream my screen to" and "Stop streaming" in the right-click menu? | a) yes; b) no, chat, *Active now* and the badge are enough | b |

### Chat, group chat, reactions, GIFs, emoji, send later (CHT) (`chat.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| CHT-003 | Send the parts of a long text one after the other, so their order is safe? It takes a moment longer. | a) yes; b) all at once (old) | a [R1] |
| CHT-005 | After a long absence, show everything that waited on the server, however much it is? | a) yes; b) only about 10 per friend (old) | a [R1] |
| CHT-006 | Make messages that were stuck at "Sending…" when Holm ended sendable again, and send a retry after more than 7 days as a new message? | a) yes, both; b) no (old) | a [R1] |
| CHT-007 | What happens when a friend writes very much at once? (Same question as FRD-025.) | a) show everything, a little later; b) drop it and silence the friend (old) | a |
| CHT-009 | If the chat history cannot be read, keep the file and tell the user instead of starting empty and overwriting it? | a) yes; b) no (old) | a [R2] |
| CHT-010 | Show when the friend did not get an edit? | a) yes, with *try again*; b) no (old) | a [R1] |
| CHT-011 | Try again when a message could not be copied to my other computers? | a) yes; b) one try (old) | a [R1] |
| CHT-012 | Keep trying to deliver a group invitation, and show who is still missing? | a) yes; b) one try, no sign (old) | a [R1] |
| CHT-013 | Friends on old Holm can't receive groups from about 13 members on, nor quick additions one after the other. What do we do? | a) allow at most 12 members for now; b) keep 16 and deliver large lists slowly in small complete lists (up to an hour, must first be proven against 2.10.1); c) keep 16, warn, and accept that old Holm doesn't see such groups | a for new groups until b is proven in a test, with quick additions bundled and spaced; groups that are already larger stay as they are [question 12] |
| CHT-014 | After my identity changed, tell me that old groups need to add me again? | a) yes; b) say nothing (old) | a [R1] |
| CHT-015 | Show in a group who did not get a message, and send it again only to them? | a) yes; b) "Sent" as soon as one person has it (old) | a [R1] |
| CHT-016 | Tell the others later if I leave a group without network? | a) yes; b) one try (old) | a [R1] |
| CHT-017 | Should my copy of a conversation go when the friend removes me? | a) no, it stays until I delete it; b) yes | a |
| CHT-018 | Show when a reaction could not be sent? | a) yes; b) no (old) | a [R1] |
| CHT-021 | Ask for a new GIPHY key in every language when the key is refused? | a) yes; b) only where the text happens to contain "key" (old) | a [R1] |
| CHT-022 | A received GIF is loaded at once, so GIPHY or Tenor sees my internet address. | a) load at once (old); b) a switch "Load GIFs by themselves", on; c) always load on click only | b |
| CHT-023 | The stored GIFs are not encrypted and stay when a chat is deleted. | a) leave it (old); b) encrypt them like the chats; c) don't encrypt, but delete them with the conversation; d) keep them in memory only and load them again each time | b |
| CHT-024 | Keep a separate unsent draft for each conversation? | a) yes; b) one box for all (old, a text can go to the wrong person) | a [R1] |
| CHT-027 | Should quiet hours and *Mute pop-outs* also silence Holm's own chat? (Decided once for all areas in NTF-028.) | a) no, as today, but say so beside the switch; b) yes, messages only count | as decided in NTF-028; a until then [R6] |
| CHT-036 | Old Holm never had unsending, "typing…", read receipts, replies, pictures in the chat or group admins (full list under *Not carried over*). Is any of it needed in the first version? | a) no; b) name what is wanted | a [question 6] |
| CHT-037 | May Holm hold messages back for some seconds so that friends on old versions lose nothing? (Same question as FRD-031.) | a) yes, and show it; b) send at once and risk that the friend never sees them | a [question 11] |
| CHT-037 | A friend on old Holm is offline and I write more than 10 messages. What happens to the 11th? | a) it waits on my computer until we are both online; b) it is sent, but the friend's old Holm will probably drop it; c) Holm refuses it and says why | a [question 11] |
| CHT-038 | Show in the members panel who doesn't have the newest list yet? | a) yes; b) no (old) | a [R1] |
| CHT-039 | Say so when copying failed? | a) yes; b) no (old) | a [R1] |
| CHT-040 | What should stand under a message? | a) "Sent", with an honest explanation; b) other words, such as "On the server"; c) also a real "Delivered", which works only between new versions | a for the first version, c later |

### Cryptography, identity, invites, share codes, PeerGuard (CRY) (`crypto.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| CRY-004 | If your identity cannot be opened, may Holm ever make a new one by itself? | (a) Never: keep the old one, explain, let the user choose, back up first. (b) As before: replace silently | (a). If the account holds the same identity, restore it without a question [question 17] |
| CRY-008 | New Holm always writes the relay into its friend code, so the first invite works. Agreed? Should the long friend code stay visible to users? | (a) Fix and keep the button. (b) Fix and hide the button; the format stays inside invites. (c) Leave as is | (a); the button itself is decided at FRD-004 [R1] |
| CRY-010 | Should *Cancel* while adding a friend really stop the request? | (a) Yes. (b) As before: only hides the card | (a) [R1] |
| CRY-019 | Translate the safety-number texts that were always English? | (a) Yes, in all languages. (b) Leave English | (a) [R8] |
| CRY-021 | Should Holm always keep a chat file it cannot use, instead of overwriting it? | (a) Yes, keep every one and tell the user. (b) As before: only some cases, one copy | (a) [R2] |
| CRY-022 | Delay a friend's surplus messages instead of losing them, and count a group's member list as one event so that large groups arrive? | (a) Yes, both. (b) As before | (a). Large groups can still fail on friends with old Holm [R1] |
| CRY-024 | A friend who sends far too much is silenced, and messages are lost without a word. Should that change? | (a) Keep it silent. (b) Same protection, but the chat says that messages of this friend were held back. (c) A burst of messages from a friend only slows them down: they show a little later | (c) for messages, as FRD-025; pestering with offers and strangers are still silenced |
| CRY-025 | A blocked friend can never be unblocked, and strangers cannot be blocked. What do you want? | (a) A list of blocked people with *Unblock*; adding a blocked person asks to unblock first. (b) As (a), plus *Block* on requests from strangers. (c) As before, blocking is final | (a) for the first version, strangers later (as FRD-023). Old entries hold only a key, so they show as a shortened key without a name |
| CRY-026 | Drop ntfy.sh? Decided with FRD-011. | see FRD-011 | as there. No friend needs a new code for it (FRD-032) [question 7] |
| CRY-027 | Translate the warnings about duplicate names? | (a) Yes. (b) Leave English | (a) [R8] |
| CRY-030 | Show the "too many attempts" text in the user's language, with the same wait in the form for changing the password? | (a) Yes. (b) As before | (a) [R1] |
| CRY-032 | Keep every unreadable authenticator file, not only the first? | (a) Yes. (b) As before | (a) [R2] |
| CRY-033 | Should releases be signed, so that a hijacked GitHub account cannot push a false update? | (a) Checksum only, as before. (b) Sign releases; new Holm refuses unsigned ones. Needs a key that is kept safe outside GitHub | (b), before the first public release of the new app [question 19] |
| CRY-037 | Messages are not signed (nobody can prove to others who wrote them). Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms | (a). Many messengers want it this way [question 13] |
| CRY-038 | Holms do not tell each other their version. Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms: new Holms announce what they can | (b), later; it is needed for any other improvement [question 13] |
| CRY-039 | Whoever steals a private key can read recorded older messages. Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms, with an established protocol | (b), later, not in the first release [question 13] |
| CRY-040 | Add a stronger variant of the 6-digit check code nearby? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms | (b), later [question 13] |

### Designs, look, custom controls, Verity, Winter (DSN) (`designs.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| DSN-001 | Four designs describe things that are not there (Retro 98: "3D edges and a blue title bar"; also Material, Mica, Dot Matrix). Change the words or the look? | (a) correct the descriptions; (b) draw what they promise | (a): no design changes its look unasked |
| DSN-002 | Must Holm restart to change design and accent? | (a) change at once, no restart; (b) restart with a button, as before | (b) for the first version, as described; (a) later if the new drawing code makes it easy |
| DSN-003 | Should the chosen design and accent travel to your other computers with the Holm account? | (a) no, each computer keeps its own; (b) yes, but an imported design exists only where it was imported | (a), and the old instrument switch no longer changes another computer |
| DSN-004 | Translate the names of the accent colours and give them to screen readers? | (a) yes; (b) leave them English | (a) [R7] |
| DSN-007 | Own designs: (1) Ask before a design with the same name is replaced? (2) Add a way to remove one? (3) Should designs based on Prism Glass, Aero and the like also get the artwork? (4) Refuse hard-to-read designs more strictly? | (1) ask / replace silently; (2) button / only by deleting the file; (3) yes / colours only; (4) stricter / as before | (1) ask; (2) no button for now; (3) colours only, or existing designs would change; (4) as before, or designs that work today would stop loading |
| DSN-008 | In designs without cover colours the volume slider was white (ink) until the first song had played, then in the accent colour. Use the accent from the start? | (a) yes; (b) as before | (a) [R1] |
| DSN-011 | Menus, tooltips and text fields in the notch are dark in every design, and the empty part of the AI usage ring is always dark grey. Should they follow the design? (Also decides AI-011.) | (a) yes, only warning and brand colours stay fixed; (b) leave them dark | (a) [R1] |
| DSN-014 | In Dot Matrix a title with an accented letter (Ü, É) loses its dots, so German and French pages look mixed. | (a) leave it; (b) draw dots for accented letters too | (a) |
| DSN-024 | "Sky colours" does nothing in 22 of the 25 designs. | (a) show the switch disabled and say why; (b) give every design a sky; (c) leave it silent | (a) |
| DSN-025 | The winter switches do nothing from January to November. | (a) show the page all year and say "in December"; (b) show the page only in December; (c) leave it | (a) |
| DSN-032 | Keep the hidden joke "jelly"? It adds special cases to all motion code. (Also decides OVL-020 and HUB-012.) | (a) keep it, as an extra built last, and show its switch while it is on; (b) drop it | Decided by the planner: (a). It exists in 2.10.1 and nothing is dropped |
| DSN-033 | Give every button in the notch a name for screen readers? | (a) yes; (b) no, as before | (a) [R7] |
| DSN-034 | Should sliders tell screen readers their name and value? | (a) yes; (b) no, as before | (a) [R7] |
| DSN-035 | Should switches tell screen readers on or off, and keep the knob visible on light colours? | (a) yes; (b) no, as before | (a) [R7] |
| DSN-040 | Five symbols in the icon font are never shown (link, a second speaker, open lock, sync, usage). | (a) leave them out; (b) keep them | (a) [R4] |

### Friends (FRD) (`friends.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| FRD-001 | The stored friend identity can't be opened on this computer. What now? | a) tell the user and ask before making a new one; b) silently make a new one (old) | a [question 17] |
| FRD-002 | Which download address goes into the invite message, and may the used code disappear from the open page? | a) `holmnotch.ch` and show a new code; b) keep the GitHub address | a |
| FRD-003 | Should someone whose request is declined while they wait read "declined"? | a) yes; b) "Sent" (old) | a [R1] |
| FRD-004 | Keep the button *Copy my long friend code*? Codes that people paste stay readable either way. | a) keep it, without the claim about Holm 1.9.5; b) remove the button | a |
| FRD-005 | May a "yes" that comes days later still make friends? | a) yes, remember requests for at least 11 days; b) no after 2 days (old) | a [R1] |
| FRD-006 | Should "added you" offers survive a restart? | a) yes; b) no (old) | a [R1] |
| FRD-008 | Should friends work behind a company proxy with a private address? | a) yes; b) no (probably the old state) | a [R1] |
| FRD-009 | Keep the hidden setting for an own inbox server? | a) drop it: such users move to the relay and their friends are told; b) keep it as a hidden setting; c) offer it in the settings | Decided by the planner: b. Its users would lose their inbox; keeping the hidden setting costs little [question 7] |
| FRD-010 | Should friends with very old cards be told when the inbox moves? | a) yes, all friends; b) only those with a new card (old) | a [R1] |
| FRD-011 | Keep the hidden switch for ntfy.sh? Also decides CRY-026 and SRV-031. | a) drop it, friends on Holm before 2.4.0 must update; b) keep it hidden | Decided by the planner: b, off by default as in 2.10.1. Nothing that works is dropped without the owner [question 7] |
| FRD-013 | Friends see that you are online even if you don't share your activity. Is that right? | a) keep it and say so beside the switch; b) add a switch "Show when I'm online"; c) activity off also hides online. With b and c, files waiting for a hidden person don't start by themselves | a [R1] |
| FRD-013 | Ask more often on *Active now*, so quiet friends don't flip to offline? | a) yes; b) every 3 min (old) | a [R1] |
| FRD-016 | Friends can only receive pictures up to 1500 bytes. What about larger ones? | a) shrink automatically and tell the user if it doesn't fit; b) leave them out silently (old) | a [R1] |
| FRD-017 | Tell the user when a wave couldn't be delivered? | a) yes; b) no (old) | a [R1] |
| FRD-018 | Keep the *Admin* and *Dev* badges? | a) keep; b) drop | a |
| FRD-019 | Stop the "I'm here" note every 4 min when there is no second computer? | a) yes; b) keep it for everyone (old) | a [R1] |
| FRD-020 | Send copies of own messages only if there can be a second computer? | a) yes; b) always (old) | a [R1] |
| FRD-022 | What happens to the conversation on the side of the person who was removed? Decided with CHT-017. | see CHT-017 | as there |
| FRD-023 | Blocking can't be undone today. Add a list of blocked people with *Unblock*? | a) yes; b) no | a |
| FRD-023 | Should strangers who keep asking be blockable, and should blocks apply on all own computers? | a) both; b) only blocking strangers; c) neither (old) | c for the first version, a later |
| FRD-025 | What happens when a friend sends very much at once? | a) show everything, a little later; b) drop it and silence the friend (old) | a |
| FRD-026 | Keep refusing the fork HolyNotch by name? | a) keep; b) drop, other foreign servers are refused anyway | a |
| FRD-028 | Should a picture belong strictly to the person's key? | a) yes; b) as before | a [R1] |
| FRD-029 | Should friend requests and friend news respect quiet hours and *Mute pop-outs*? Decided with NTF-028. | see NTF-028 | Decided by the planner: as today, see NTF-028: requests also pop out during quiet hours [R6] |
| FRD-029 | Tell the user "{name} removed you"? | a) yes (old); b) remove silently | a [R6] |
| FRD-030 | Should *Cancel* withdraw the request, and other offers get through while it waits? | a) yes, both; b) as before | a [R1] |
| FRD-031 | May Holm hold back sends for some seconds so that friends on old versions don't ignore the user? | a) yes, and show it; b) send at once and risk silence | a [question 11] |
| FRD-032 | Reach friends with old cards through the relay instead of ntfy.sh? | a) yes; b) treat them as unreachable (old) | a [R1] |

### Hub window, settings pages, achievements, activity (HUB) (`hub.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| HUB-002 | Should the Holm window open where and as large as you left it? | (a) yes, remember size and position on this computer; (b) always centred at the standard size, as before | (b), as before; (a) is a small addition if you want it |
| HUB-002 (2) | On a screen narrower than the window, make the window fit? | (a) yes; (b) leave, part of it is off the screen | (a) |
| HUB-005 | A right or middle click also flipped a switch. Correct this and the two small back-button faults? | (a) yes, left click only; (b) leave | (a) [R1] |
| HUB-006 (1) | Some pages wait for *Apply*, others act at once. One way for all? | (a) keep both, as before; (b) everything at once, no Apply; (c) everything with Apply | (a), because it changes nothing you know; (b) is simpler to use and to build [R1] |
| HUB-006 (2) | The account brings new settings while you have unapplied changes in the window. What happens to yours? | (a) they stay until you apply or discard them; (b) they are thrown away, as before | (a), nothing is lost silently [R1] |
| HUB-006 (3) | A switch changed elsewhere (start page, notch menu) looked like your own unapplied change, and Apply undid it; a switch that failed said nothing. Correct both? | (a) yes; (b) leave | (a) [R1] |
| HUB-007 | If two questions come at the same time, show them one after the other? | (a) yes; (b) the second replaces the first, as before | (a) [R1] |
| HUB-010 (1) | From the 5th wrong password on, each try has to wait longer. How far should this wait reach? | (a) also over a restart and in the "current password" fields; (b) only in the lock itself | (a), one rule for every place that asks for the password |
| HUB-010 (2) | How much should the lock cover? | (a) only a newly opened window, as before; (b) also lock an open window after a while; (c) also the notch's right-click menu | (a) |
| HUB-011 | Show the current shortcut in the help texts at once, and say so when "Start with Windows" is refused? | (a) yes; (b) leave | (a) [R1] |
| HUB-012 | Keep the hidden jelly joke? Decided with DSN-032. | see DSN-032 | as there |
| HUB-014 | 16 switches for winter effects that run one month a year. Keep them all? | (a) keep 16; (b) one switch for all; (c) a few groups | (a), so that nobody's choice is lost |
| HUB-015 | You switch on "All notifications" on one computer. May another computer open its system settings page by itself? | (a) no, only after a click there; (b) yes, as before | (a) [R5] |
| HUB-016 | You switch on Dictation on one computer. May another computer start the program Handy by itself? | (a) no, only after a click there; (b) yes, as before | (a) [R5] |
| HUB-017 | Correct the help text that says coordinates are sent "once"? Decided with TLB-006. | see TLB-006 | as there |
| HUB-019 | "Restart now" while you have unapplied changes: ask first? | (a) yes; (b) restart at once | (a) [R1] |
| HUB-020 | If Holm cannot update itself, offer a link to the download page and the reason in your language? | (a) yes; (b) leave | (a) [R1] |
| HUB-023 | Should the colour page stop saying "Copied" when copying failed? (same as TLA-021) | (a) yes; (b) leave | (a) [R1] |
| HUB-024 | What counts as "using Holm" for the 7 and 30 days in a row and for the night owl? | (a) starting Holm or opening the notch, as up to 1.12.11; (b) only starting Holm, as in 2.10.1; (c) any day on which Holm runs | (a) [R3] |
| HUB-024 (2) | A counter can already be at its goal, for example after a sync. Unlock the achievement at the next start, without a card? | (a) yes; (b) only when it counts again, as before | (a) [R3] |
| HUB-025 | Announce every achievement, update the open page, and stop saying friends see the number when sharing is off? | (a) yes; (b) leave | (a) [R1] |
| HUB-027 | Keep friends from flipping to "Offline" while their Holm runs, and ask all friends instead of 30? (decided together with FRD-013) | (a) yes; (b) leave | (a) [R1] |
| HUB-028 | Say so when a wave could not be delivered, instead of "You waved at …"? (same as FRD-017) | (a) yes; (b) leave | (a) [R1] |
| HUB-030 | Make the whole window usable by keyboard and screen reader again, as in 1.12.5? | (a) yes, from the start; (b) later; (c) only the switches, as now | (a), much cheaper at the start than afterwards [R7] |

### Media, audio, mixer, lyrics, Bluetooth devices, sleep timer (MED) (`media.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| MED-002 | If the system's current player has no title but another one plays, should Holm show the other one? | show the other / show nothing, as before | show the other [R1] |
| MED-004 | Show a player's change after about 1 s at the latest? | limit / leave | limit [R1] |
| MED-005 | Should a cover that arrives late replace the wrong old one? | replace / leave | replace [R1] |
| MED-008 | Should the equalizer always listen to the device whose volume Holm shows, and stop listening when its bars are covered? | fix / leave | fix [R1] |
| MED-010 | Some Linux players cannot jump although they say so. Make their bar fixed? | fixed bar / bar that does nothing | fixed bar [R1] |
| MED-013 | Decided with LNX-012: on Linux, keep looking for the sound service, and show the louder side? | see LNX-012 | as LNX-012 [R1] |
| MED-014 | On Linux moving the slider leaves the sound muted. Make it switch mute off, as on Windows? (The left/right balance: decided with LNX-012.) | fix / leave | fix [R1] |
| MED-015 | "Volume and media only in the notch": on Linux Holm cannot pass a single key press on. In fullscreen the volume therefore changes without a display, and media keys do nothing without a player. What should the new Holm do there? (Also decides OVL-025, WIN-015 and LNX-033.) | (a) offer it and keep the keys, as today / (b) offer it, but let go of all keys during fullscreen and of the media keys while no player is known / (c) do not offer it on Linux | Decided by the planner: (a), as in 2.10.1, and no extra key logic |
| MED-015 | If the desktop or another program keeps some of the seven keys on Linux, should the settings page say so? Before, nothing was said. | (a) say how many Holm got / (b) say which are missing / (c) stay silent | Decided by the planner: (a). One number is the smallest honest answer |
| MED-015 | While the user has hidden the notch, Holm took these keys and showed nothing. Give them back to the system for that time? | give back / keep them, as before | give back |
| MED-015 | Without an output device Holm swallowed the volume and mute keys. Pass them on to the system where that is possible (Windows)? | pass on / leave | pass on |
| MED-016 | Should the mixer say honestly when it cannot reach the sound system, and follow a change of the output device? | fix / leave | fix [R1] |
| MED-016 | On a Linux computer without the sound library the mixer can never work. Today it opens and says that no app is playing. What should the new Holm do? | (a) the tool stays and its page says that it is not possible / (b) the tool is not offered / (c) as today | Decided by the planner: (a). The tool stays where it was, only the untrue sentence goes [R1] |
| MED-017 | On Linux the notch can freeze while it asks for the output devices. Ask in the background? | background / leave | background [R1] |
| MED-017 | Decided with WIN-017: if the system refuses to switch the output, should Holm say so? | see WIN-017 | as WIN-017 [R1] |
| MED-018 | A failed Bluetooth connection shows no message today. Show it in the open notch? | show / leave silent | show [R1] |
| MED-019 | Should battery chips update while the notch is open, not only when it opens? | update / only on opening | update [R1] |
| MED-020 | Decided with NTF-023: the low-battery warning when the level jumps over 20, 10 or 5 %, and a switch for it. | see NTF-023 | as there |
| MED-021 | Decided with NTF-024: build the lines "headphones connected" and "mouse battery low" so that they work, or drop them? | see NTF-024 | as there [R3] |
| MED-023 | Say in the settings that album and length are sent to lrclib.net too, and try again after an error? | fix both / send only title and artist / leave | fix both |
| MED-023 | Two versions of a song with different lengths (single and album) shared one set of lyrics. Look them up separately? It costs one more lookup at lrclib.net per version. | separately / shared, as before | separately |
| MED-024 | The moon follows a sync at once (fix). Should its switch, today only in the right-click menu, also be on the start page? | fix only / fix and move the switch to the start page | fix only |
| MED-028 | Bring back "click on the cover or title opens the player"? | bring back / leave out | bring back [R3] |
| MED-029 | Should a second click on the Bluetooth or output button close its menu again? | yes / leave | yes [R3] |
| MED-030 | Should "Media controls" off hide the music in the closed notch too, as the changelog promises? | hide everywhere / only the open player | hide everywhere [R3] |
| MED-031 | On Linux, from which web addresses may Holm load covers? The host that is asked sees the user's IP address. | any public HTTPS host / only known music services / never | any public HTTPS host, with the limits above |

### Notifications, badges, downloads, privacy and status indicators, network page (NTF) (`notifications.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| NTF-003 | While music plays: should the red number stand left of the app logos, as the changelog promised, or right of them, as the app does it? | number first everywhere / logos first beside music | number first everywhere [R3] |
| NTF-006 | On Windows the old app counted an app's whole number again after you had looked at the app, and announced even a falling number. What should count after a look? | only what came since, a falling number says nothing / as it was | only what came since; the same number set again is one new message [R1] |
| NTF-008 | Fix the message switch (works at once after a sync, leaves no old rows, Linux reconnects)? And should "Show messages" and the switch per messenger also be on a settings page, not only in the right-click menu? | fix only / fix and add to settings / leave as it was | fix and add nothing; the menu stays the place |
| NTF-009 | Switching on "All notifications" on one computer must not open a system page on the other one: agreed? And should Holm offer a button to Windows' Do Not Disturb settings, as 1.12.0 promised? | fix only / fix and add the button | fix only; the help text already names Do Not Disturb [R5] |
| NTF-012 | Start watching downloads as soon as the Downloads folder exists, instead of staying off silently? | yes / no | yes [R1] |
| NTF-015 | Should Holm keep quiet about its own calls, and name the real app when Linux only reports a system service? | yes / no | yes; if the app cannot be found, say "An app is using the camera" [R1] |
| NTF-019 | "Tailscale · exit node" was promised but never appeared. Build it, or drop the words? | build / drop | build |
| NTF-020 | Notice the first USB stick on Linux also when its folder did not exist before? And should external hard disks also get a card on Windows (on Linux they do)? | fix only / fix and show hard disks / leave | fix only; hard disks as before |
| NTF-022 | If the disk gets full during a fullscreen app, show the warning afterwards instead of losing it? | yes / no | yes [R1] |
| NTF-023 | Warn at 20, 10 and 5 % also when the level jumps over the number? And should there be a switch for the battery pop-outs? | fix only / fix and add a switch / leave | fix only |
| NTF-024 | The lines "headphones connected" and "mouse battery low" worked until 1.12.11 and practically never appear in 2.10.1. (Also decides MED-021 and WIN-022.) Build them so that they work, or drop them? The battery chips stay either way. | build / drop | build, driven by the system's events [R3] |
| NTF-025 | Correct the network page (all rows about the same connection, no endless waiting, the hint is not copied)? | yes / no | yes [R1] |
| NTF-027 | May the unused pieces listed below be left out? | leave out / name what to keep | leave out [R4] |
| NTF-028 | What should quiet hours and mute silence: only messages and other apps, as today, or also friends' chat, friend notices, files, invitations and reminders? | as today / also everything from friends / everything except calls, timers and reminders | Decided by the planner: as today, written down in one table. No one misses something that came through in 2.10.1 [R6] |

### Overlay shell, motion, home layout, start page, hotkey, single instance (OVL) (`overlay.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| OVL-005 | Should two identical monitors be told apart in the display list? | yes / leave | Yes, old choice stays valid [R1] |
| OVL-006 | Should Escape reliably cancel moving the notch? | yes / leave | Yes [R1] |
| OVL-008 | Should the drop-target view get exactly the height it needs? | yes / leave | Yes [R1] |
| OVL-011 | After a fullscreen app, should the notch open on its start page instead of the page left open? | start page / last page | Start page |
| OVL-011 | On Linux, react to a fullscreen app at once instead of every 1.5 s? Decided with LNX-007. | see LNX-007 | as there |
| OVL-016 | On Linux, should scrolling, or clicking in another Holm window, leave the notch open? | leave open / close as today | Leave open [R1] |
| OVL-016 | On Windows, should a very short click elsewhere (under 35 ms) also close the notch? | yes / leave | Yes [R1] |
| OVL-019 | If the computer is set to "reduce motion", should Holm start without animations? | respect it / ignore as today | Respect it; the switch in Holm still wins |
| OVL-020 | Keep the hidden "Jelly" joke mode? Decided with DSN-032. | see DSN-032 | as there |
| OVL-024 | May a finished timer push away a card that still waits for your answer? | never / as today | Never; the timer shows as a short note [R1] |
| OVL-025 | Which volume and media keys Holm takes, and when it gives them back: decided with MED-015. | see MED-015 | as there |
| OVL-028 | Should a right click on a usage ring open the menu instead of the AI page? (same question as AI-012) | menu / AI page as today | Menu |
| OVL-038 | Should Holm say so when another program owns its shortcut? And should the default stay Ctrl+H, which browsers use for the history? | tell or stay silent; Ctrl+H or another default | Tell; keep Ctrl+H |
| OVL-038 | Should the shortcut do nothing while you are picking a colour from the screen? | nothing / open the notch as today | Nothing |
| OVL-040 | If the notch is hidden but the shortcut does not work, should the visible notch react to the mouse as usual? | yes / click only, as today | Yes [R1] |
| OVL-041 | If Holm cannot start because of a disk or folder problem, should it say so? | message / silent as today | Message [R1] |
| OVL-042 | If Holm (or the Store version) is already running and cannot be woken, should the second start say so? | message / silent as today | Message [R1] |
| OVL-043 | Should design and language change at once, without "Restart now"? | at once / keep the banner | Decided by the planner: Keep the banner, as in 2.10.1 (same decision as DSN-002) |
| OVL-044 | Should the texts that are still English be translated in all five languages? | all / leave | All [R8] |
| OVL-045 | Keep drawing without the graphics card, with a hidden switch for it? | keep / decide by measuring | Measure the new app, take the lighter way, drop the switch [R9] |
| OVL-048 | Should the log files have a size limit and contain no names of friends, devices or files? | yes / leave | Yes |
| OVL-049 | Web search is described twice. Keep only the entry in the tools chapter? | one entry / both | One entry (TLB-027); the feature stays [R4] |
| OVL-050 | Should the notch always close completely, whatever closed it? | yes / leave | Yes [R1] |
| OVL-051 | Should notch buttons have names for screen readers again, and also work by keyboard? | names only / names and keyboard / neither | Names in the first version, keyboard after it [R7] |
| OVL-052 | Should Holm end itself by force if it still runs 10 s after quitting? | restore / leave out | Restore [R3] |
| OVL-053 | Keep the developers' switches for a second test copy? | keep in development builds / drop | Keep in development builds only |
| OVL-054 | Should the automatic test pictures be free of your real messages and notes? | restore / leave | Restore [R3] |

### The Linux backend (LNX) (`platform-linux.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| LNX-001 | Hide what cannot work on this Linux computer, for example the volume slider without a sound library? (The mixer: decided with MED-016.) | yes / no | yes [R1] |
| LNX-001 | If there is no X server (a pure Wayland or text session), show or print why Holm cannot start? | yes / no | yes [R1] |
| LNX-002 | Get live updates back by itself after the system's message bus restarts? | yes / no | yes [R1] |
| LNX-006 | May the "give memory back" step be left out if the new app stays within its memory budget? | leave out if measured fine / keep | leave out if measured fine [R9] |
| LNX-007 | React to fullscreen and front apps at once instead of checking every 1.5 s? Also decides OVL-011. Saves about 40 of 104 wake-ups a minute. | yes / no | yes [R1] |
| LNX-008 | Under Wayland the shortcut works only while an older-style (X11) window has the keyboard. Use the desktop's own shortcut service, where it exists and the user agrees? | say so in the settings / also use the desktop's service | say so now; the desktop's service later. In any case the shortcut follows a change of keyboard layout |
| LNX-010 | Should scrolling in another window stop closing the notch? | yes / no | yes, only clicks close it [R1] |
| LNX-012 | Keep the left/right balance when Holm changes the volume (the number shown is then the louder side, not the average), never make it quieter on "louder" above 100 %, and never give up on the sound server (a new try at least every 30 s)? Also decides MED-013. | yes / no | yes [R1] |
| LNX-014 | Open the notch at once and fill in the list of outputs when the sound server has answered? | yes / no | yes (goes with MED-017) [R1] |
| LNX-015 | Bring the mixer's list back by itself when the sound server restarts while the page is open? (No sound library at all: decided with MED-016.) | yes / no | yes [R1] |
| LNX-015 | Keep the left/right balance also when one app's volume is changed? Today both sides become equal. | yes / as today | yes (like LNX-012) [R1] |
| LNX-016 | Decided with MED-002: show another player when the chosen one has no title? | see MED-002 | as MED-002 |
| LNX-017 | Decided with MED-031: from which web addresses may Holm load covers? | see MED-031 | as MED-031 |
| LNX-019 | Show Bluetooth changes at once, and say when switching the radio failed? | yes / no | yes (goes with NTF-024) [R1] |
| LNX-020 | Say so when "Start at sign-in" could not be changed? | yes / no | yes (same as SET-008) [R1] |
| LNX-021 | Give the Wi-Fi query a limit of 3 s, support networks with only IPv6, and read its answer correctly for every name and language? | yes / no | yes (goes with NTF-025) [R1] |
| LNX-022 | Notice the first USB stick after a fresh boot, recognise "still in use" in every language, and handle drive names with unusual characters? | yes / no | yes (goes with NTF-020) [R1] |
| LNX-023 | Reconnect to the notifications after a break? | yes / no | yes (goes with NTF-008) [R1] |
| LNX-025 | Many Linux apps have only an SVG icon and show no logo. Support SVG and Snap apps? Costs an extra component. | as today / also SVG and Snap | as today; add later if testers miss it |
| LNX-025 | Flatpak apps show no logo today, because their icon files are links and Holm refuses links. Follow links that stay inside the system's and Flatpak's own folders? | as today / follow those | follow those, after a check on a real Flatpak system |
| LNX-026 | Stop the camera watch from waking the computer every second, and keep the microphone dot working after a sound-server restart? Saves 60 of 104 wake-ups a minute. | yes / no | yes [R1] |
| LNX-027 | Wait up to 60 s (today 4 s) for the desktop's permission question, and cut out the right area on scaled screens, or show an error if that is not possible? Also decides TLB-011 and TLA-023. | yes / no | yes [R1] |
| LNX-027 | Under Wayland, if no way gives a complete picture and only the old one is left, in which windows may be missing: what should the colour picker and the QR scan do? Also decides TLB-011 and TLA-023. | (a) use the picture and say that windows may be missing / (b) say that it failed, no picture / (c) use it silently, as today | Decided by the planner: (a). The picture is still used as in 2.10.1, with one sentence added [R1] |
| LNX-027 | If the user refuses the desktop's question about the screen picture, stop instead of trying other tools? | stop / try the next tool, as today | stop [R1] |
| LNX-028 | In which languages should text in pictures be read? Today normally only English, so umlauts are often wrong. Also decides TLB-010. | (a) English, as today / (b) Holm's language plus English, if installed / (c) all installed (slower) | Decided by the planner: (a), as in 2.10.1 and without new code; (b) is a small later step |
| LNX-029 | Most Linux desktops now use Wayland, where a friend sees only some windows of a shared screen. What should Holm do? Decided with CAL-005. | see CAL-005 | Decided by the planner: (b), see CAL-005 [question 24] |
| LNX-031 | Say so when no program can open a link or file? | yes / no | yes [R1] |
| LNX-032 | If the key file is missing but protected data exists, stop and tell the user instead of making a new key? The format stays the same. | yes / no | yes (same as SET-013) [R2] |
| LNX-033 | "Volume and media only in the notch" on Linux: when Holm lets go of the keys, and what it says about keys it did not get: decided with MED-015. | see MED-015 | as there |
| LNX-035 | Show a message when the data folder cannot be created? | yes / no | yes (goes with SET-001) [R1] |

### Platform services and the Windows backend (WIN) (`platform-windows.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| WIN-007 | Holm asks Windows for a more precise clock during animations, which costs a little battery. Keep it? | keep / drop if animations are smooth without it | drop, after a measurement [R9] |
| WIN-008 | Old Holm handed memory back to Windows when resting, mainly to help its old runtime. Keep it? | keep / drop if the new app is small anyway | measure first, then drop [R9] |
| WIN-011 | In rare cases Holm could take the program in front for the one before it, and so treat it as a browser. Fix it? | fix / leave | fix [R1] |
| WIN-012 | Very short clicks beside the notch could be missed. Fix it? | fix / leave | fix [R1] |
| WIN-014 | A busy Holm could delay typing in all programs, because of the Caps Lock hint. Fix it? | fix / drop the hint / leave | fix; the hint stays on by default [R1] |
| WIN-015 | Give the keys back while the notch is hidden by choice, and the volume keys without an output device: decided with MED-015. | see MED-015 | as there |
| WIN-015 | The same delay with "Volume and media only in the notch". Fix it? | fix / leave | fix |
| WIN-015 | If a player quits or a fullscreen app opens while such a key is held, Windows could get only the press or only the release. Keep both together? | fix / leave | fix |
| WIN-017 | If the system refuses to switch the output device, should Holm keep the old one for everything, say so, and on Windows offer the sound settings? | say so / stay silent | say so [R1] |
| WIN-018 | Decided with MED-008: should the equalizer listen to the device whose volume Holm shows? | see MED-008 | as MED-008 |
| WIN-019 | Decided with MED-016: an honest text when the sound system cannot be reached, and following a change of the output? | see MED-016 | as MED-016 |
| WIN-020 | Decided with MED-002: show another player when the chosen one has no title? | see MED-002 | as MED-002 [R1] |
| WIN-020 | If Windows' media controls do not answer when Holm starts, no player shows until Holm is restarted. Try again by itself? | try again / leave | try again [R1] |
| WIN-022 | Decided with MED-019 (chips) and NTF-024 (lines): read Bluetooth batteries also when a device connects or its level changes? | see MED-019, NTF-024 | as there |
| WIN-024 | Windows has its own switch for Holm under "Startup apps". If Holm is off there, its own switch still shows "on" although it does not start. Read Windows' switch too? | read it and show "off" / leave | read it [R1] |
| WIN-027 | Decided with CAL-005: should viewers of a stream stay connected while the computer is locked? | see CAL-005 | as CAL-005 |
| WIN-037 | If the user takes notification access away, when should the texts disappear from Holm? | when the notch is next opened / only with the next notification, as before / at once (needs one more regular check while idle) | when the notch is next opened |
| WIN-038 | The numbers on app icons (WhatsApp and others) come from an internal Windows file that Microsoft may change at any time. Holm looks at it every 2 seconds, also to notice new messages. What should the new Holm do? (What counts as new after a look at the app: NTF-006.) | keep this source / use only the official way (needs the user's permission, gives no icon numbers, and the portable app must still ask regularly) / drop the numbers | keep it, with a clean "no numbers" if it breaks [question 25] |
| WIN-041 | Should Holm still show when the dictation app Handy listens, and move its bar away? On Windows it breaks if Handy changes its window; on Linux Holm goes by Handy using the microphone. (Also decides TLB-013.) | keep / drop | keep, off by default |
| WIN-042 | May Holm download and start Handy's installer itself? | keep the download / only open Handy's web page | only open the web page (same question as TLB-015) [question 21] |
| WIN-045 | You choose another microphone or speaker in Windows during a call. Today the call stays on the old one as long as that works. Change over at once? | change over at once / stay, as today | change over at once |
| WIN-049 | Old helper functions that nothing uses: leave them out? | leave out / keep | leave out [R4] |
| WIN-050 | May Holm open Cursor's stored sign-in key without asking? | as decided in AI-018 | as AI-018 [question 16] |
| WIN-053 | Holm is not signed. Windows warns, and Smart App Control can block it completely, also right after an update. Get a certificate for signing? | sign all releases (cost, proof of identity) / sign test builds too / stay unsigned and say so / send such users to the Store version | sign the releases before the first Rust release; until then say it clearly [question 20] |
| WIN-054 | 1.12.5 promised that a resting Holm runs in Windows' efficiency mode. It does not. Bring it back? | bring back / drop | decide after the idle measurement [R9] |
| WIN-055 | Should people who come straight from a version before 1.5.1 ("WinNotch") be taken over? | yes / no | as SET-006 [R4] |

### Services behind the desktop app (SRV) (`servers.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| SRV-026 | Do relay, account rules, Focumon extension and website stay as they are, so that only the desktop app is rewritten? | a) yes; b) the relay is rewritten too, later and separately | a [question 1] |
| SRV-027 | May Holm hold messages back for a while when the relay's limit is reached, and show that they wait? | a) yes; b) send at once and risk being cut off (old) | a [question 11] |
| SRV-027 | When the relay does not give out the user's own notes: should Holm tell the user, and try again only after a day? | a) yes; b) wait without telling; c) as before | a [question 11] |
| SRV-006 | May Holm renew its connection to the relay every two weeks, so that the inbox keeps working reliably? | a) yes, no user will notice; b) no (old) | a [R1] |
| SRV-012 | Should Holm tell the user when the relay has cut it off? | a) yes, a message on the friends page and unsent messages stay visible; b) say nothing (old) | a |
| SRV-029 | The relay's README says it sees only sealed content, but it can see who writes to whom. Correct the text? | a) yes, now; b) leave it | a [question 13] |
| SRV-029 | Should a later version hide the sender from the relay? This needs a new note format that old Holm cannot read. | a) not in the first version, then among new Holms only; b) never; c) now | a [question 13] |
| SRV-030 | Files, streams and calls depend on a stranger's server on port 4001, which company networks often block. Keep it? (Decided in the Beam chapter.) | a) keep it for the first version, with a clear message when it is blocked, and look for a free way over port 443 later; b) build another way now, with the old one as fallback | a [question 14] |
| SRV-031 | Some users may still have an inbox from before 2.4.1. How long should Holm read it? | a) keep reading it; b) move these users to a new inbox, their friends must add them again | a. How many there are is unknown [question 7] |
| SRV-031 | An old inbox that stayed empty for long is no longer opened by the relay. What should Holm do? | a) first put a note to itself there, which makes the relay open it (needs a test before); b) one try a day, so the first message can be a day late; c) as before | a; if the test fails, b [question 7] |
| SRV-031 | Stop using ntfy.sh completely? Decided with FRD-011. | see FRD-011 | as there [question 7] |
| SRV-019 | If one part of the account data becomes too large: may Holm name that part instead of showing a general error? (Decided in the account chapter, ACC-018.) | a) yes; b) general text (old) | a [R1] |
| SRV-033 | The privacy page describes a daily usage counter that is on by default, but the app has none. What is right? | a) correct the page, no counter; b) build the counter, off until the user agrees; c) build it as described, on by default | a. If the counter exists somewhere outside this repository, please say where [question 23] |
| SRV-034 | Who carries out the checks below, and when? | a) the owner, before the first test build contacts the live relay; b) skip them and accept the risk | a |
| SRV-017 | Keep the Focumon feature with its extension that must be installed by hand? The clock and the browser stores are decided with TLB-026. | a) keep it; b) drop it, with TLB-023 to TLB-026 and SRV-018 | a [question 22] |
| SRV-018 | If Focumon stays: may Holm always listen for the extension? Decided with TLB-024. | see TLB-024 | as there [question 22] |
| SRV-022 | Keep the script that builds the icon font? | a) yes, for new symbols; b) no, only the finished font | a |
| SRV-024 | Drop the script that draws the app icon? | a) yes, the finished icon stays; b) keep it | a [R4] |
| SRV-025 | May the leftover folders stay behind? | a) yes; b) keep some of them | a [R4] |

### Settings, persistence, on-disk data, guards, error codes (SET) (`settings.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| SET-001 | The Holm folder, or only `settings.json` in it, is a link to another place (some people do this to keep settings on another drive). What should Holm do? | (a) say so and save nothing; (b) use the linked folder if it belongs to the same user | (a): safe, and no longer silent |
| SET-002 | Holm cannot read its settings. May it still run? | (a) show the notch with standard settings, tell the user, save and sync nothing until it is solved; (b) show only the message | (a) [R2] |
| SET-002 | Only the list of files on the shelf is damaged. What then? | (a) leave out what cannot be read, keep a copy of the file, everything else works; (b) treat it like damaged notes: save nothing until the user decides; (c) as before: all settings at their defaults | (a): the files themselves are not touched [R2] |
| SET-003 | If saving fails again and again, should Holm say so? | (a) one message; (b) only write it to the log, as before | (a) [R1] |
| SET-004 | Should the picture test also leave authenticator codes and the Linux sign-in entry alone? | (a) yes; (b) leave as it was | (a) [R1] |
| SET-006 | Do people still matter who come straight from a version before 1.5.1, when the app was called WinNotch? | (a) no, drop it; (b) yes, take their settings over at the first start | (a) drop: nobody has been taken over since 1.13.0. Low cost if you want (b) [R4] |
| SET-007 | Holm cannot tell whether another Holm is running, for example because the disk is full. Start or quit? | (a) start and report the problem; (b) quit with a message | (a) [R1] |
| SET-007 | If Holm runs without knowing whether another one is running: may it save? Two Holms that save the same files overwrite each other. | (a) no, it saves and syncs nothing until it has the lock, and says so; (b) yes, as before (2.10.1 started and saved when it had no rights for the lock file) | (a) [R1] |
| SET-008 | "Start at sign-in" cannot be switched on (blocked by the system). | (a) switch goes back and Holm says so; (b) silent, as before | (a) [R1] |
| SET-012 | Someone forgets the password of the settings lock. | (a) Holm itself offers no way back, but its page explains one (take the lock out of `settings.json`); (b) the computer's own sign-in unlocks it; (c) no hint, as before | (a) |
| SET-013 | Linux: the key file is gone, but protected data is there. | (a) say so and make a new key only after the user agrees; (b) make a new one silently, as before | (a) [R2] |
| SET-014 | The friend identity cannot be opened. | (a) keep it, explain, and make a new one only if the user agrees; (b) replace it silently, as before | (a) [question 17] |
| SET-016 | The chat file cannot be read. | (a) keep the file, tell the user, go on with an empty list that never overwrites it; (b) as before | (a) [R2] |
| SET-017 | The same for sign-in, authenticator codes and trophies. | (a) keep, tell, never overwrite; (b) as before | (a) [R2] |
| SET-021 | Should waiting files be left alone when the settings could not be read? | (a) yes; (b) clean up as before (deletes them) | (a) [R2] |
| SET-022 | Log files grow without end and can hold friends' names and file paths. | (a) limit the size and leave names out; (b) limit the size only; (c) as before | Decided by the planner: (a). Users send these files in, so names would leave the computer (same decision as OVL-048) |
| SET-023 | Some error codes named the wrong cause, for example "the other side didn't come" (`HM-R02`) when a running transfer stood still for 30 s. Correct them? Also decides BEA-023. | (a) yes, codes keep their meaning, and the standstill becomes `HM-R03` (connection lost); (b) leave | (a) [R1] |
| SET-024 | Use one strict check for dangerous files, whatever way they arrive? | (a) yes; (b) as before | (a) [R1] |
| SET-028 | Which developer switches should the new Holm have? | (a) own data folder and lower notch only; (b) all; (c) none | (a), plus stream or call to oneself if CAL-028 is kept |
| SET-032 | Force every save onto the disk, so a power cut cannot empty a file, and remove left-over helper files? | (a) yes; (b) as before | (a) [R1] |
| SET-034 | How long must going back to 2.10.1 by hand work? | (a) always, with all current data: the new Holm keeps the old file formats; (b) with the state from before the update, through the backup; (c) only in the first seconds, by the updater | (a) until the first new version that needs another format, then (b). The first seconds are guaranteed in every case [question 9] |
| SET-035 | Users of the Microsoft Store version: will there be a new Store version, and should the portable one offer to take over Store data? | (a) both; (b) only the Store version keeps its own data; (c) neither | (a), once the place of the data was checked on an installed Store version [question 2] |

### Tools A: timer and countdown, clock, calculator, clipboard history, colour picker, reminders, shelf, notepad, today (TLA) (`tools-a.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| TLA-003 | An emoji exactly at the 4000-character limit of the note could be cut in half. Correct this? | correct / leave | Correct. [R1] |
| TLA-004 | Should a running timer go on after Holm restarts, for example after an update? | survives / is lost as today | It survives; a timer that vanishes without a word misleads. |
| TLA-007 | If a timer ends behind a fullscreen app, should its card wait until you are back? | card waits / only the sound, as today | Card waits. [R1] |
| TLA-009 | Always write times as 14:30, even where the system uses a dot? | always `:` / as the system | Always `:`. [R1] |
| TLA-010 | Should only the left mouse button open the large clock? | left only / any button | Left only; the right button opens the menu. [R1] |
| TLA-011 | Should an open large clock change at once when the settings arrive from your other computer? | at once / when reopened | At once. [R1] |
| TLA-013 | The calculator gave 65 for `50 + 2*(15%)` instead of 50.3, and 2 for `ln(e)^2` instead of 1; `!` and `%` after a function's bracket went wrong in the same way (`sqrt(16)%` gave 0.4 instead of 0.04). Correct all? | correct / leave | Correct. [R1] |
| TLA-014 | On the keypad: exact values (1 ÷ 3 × 3 = 1), −2 to the power of 2 = 4, and ± before the first digit. Correct all three? | correct / leave | Correct all three. [R1] |
| TLA-015 | On the keypad `(1+2)(3+1)` gave 4 instead of 12. Correct this? | correct / leave | Correct. [R1] |
| TLA-016 | Correct the small defects of the recording (lost thumbnail, double listening on Linux), and say so when Linux cannot record? | correct / leave | Correct. [R1] |
| TLA-017 | The page promises "Passwords never do." Holm only recognises passwords that a password manager marked. Say it honestly? | reword / leave | Reword. [R1] |
| TLA-018 | If you quit Holm within 30 s after copying a password: wipe it then? And say so if wiping failed? | wipe and say / leave it there silently | Wipe and say. [R1] |
| TLA-019 | In a rare case the copy after putting an entry back was not recorded. Correct this? | correct / leave | Correct. [R1] |
| TLA-019 | An emoji at the end of a shortened clipboard entry could be cut in half. Correct this? | correct / leave | Correct. Same as TLA-003. [R1] |
| TLA-020 | With everything else that reads the clipboard off, switching Beam on noticed copied codes only after a restart. Correct this? | correct / leave | Correct. [R1] |
| TLA-021 | Should the colour page stop saying "Copied" when copying failed? | correct / leave | Correct. [R1] |
| TLA-023 | Decided with LNX-027: how long to wait for the desktop's permission question, the right area with displays of different scaling, and what to do when no complete picture is possible. | see LNX-027 | as LNX-027 [R1] |
| TLA-024 | Should a reminder that cannot be used say why ("already passed today")? | give the reason / one general hint, as today | Give the reason. [R1] |
| TLA-025 | "today at 14:30" was English for French, Spanish, Italian and Swiss German users. Translate it? | translate / leave | Translate. [R8] |
| TLA-026 | No due reminder may be lost. How should several at once show, and what happens to one nobody answers? | one card after the other / one card with a list; stays in the list as overdue / goes after 60 s, as today | One card after the other; unanswered ones stay in the list as overdue. |
| TLA-027 | Should the idle notch also show a reminder that is overdue and unanswered? | yes / only coming ones | Yes. Follows TLA-026. |
| TLA-028 | Shelf: say truly why nothing was added, say when old items leave at 30, and treat `a.txt` and `A.txt` as two files on Linux? | correct / leave | Correct. [R1] |
| TLA-029 | Should shelf items on an unplugged USB or network drive stay on the shelf? | stay / are forgotten at start, as today | Stay. [R1] |
| TLA-031 | When dragging off the shelf: keep items on an unplugged drive, and on Linux take only `a.txt`, not `A.txt` as well? | correct / leave | Correct. Same decisions as TLA-028 and TLA-029. [R1] |
| TLA-032 | Should the reminder card on home show an overdue, unanswered reminder first? | yes / only coming ones | Yes. Follows TLA-026. |
| TLA-034 | Show a reminder due today as "14:30" instead of "today at 14:30", as the changelog once promised? | "14:30" / "today at 14:30" | "today at 14:30": it is clearer, and nobody has ever seen the other. |
| TLA-035 | Decided with TLB-017: keep copied 2FA codes and an added setup key out of the clipboard history, and wipe them? | see TLB-017 | as TLB-017 |

### Tools B: weather, screenshots and screen text, QR snip, dictation, authenticator, password wipe, Focumon, web search (TLB) (`tools-b.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| TLB-001 | The rain note was always English. Translate it? | translate / leave | Translate. [R8] |
| TLB-003 | Without internet the place suggestions just stayed empty. Should Holm say so while the user types? | say so / leave | Say so. [R1] |
| TLB-005 | The weather was refreshed about once an hour, not every 30 minutes as promised, and old weather stayed while offline. Correct it? | correct (30 min, retry after 5, nothing older than 3 hours) / keep once an hour and change the text | Correct. [R1] |
| TLB-006 | "Use approximate location" deleted the chosen city even if no location was found. Keep the city in that case? | keep the city / as before | Keep the city. [R1] |
| TLB-006 | Two texts say that rounded coordinates go to the weather service "once". In fact they go with every refresh. Correct the texts? | correct / leave | Correct: a statement about privacy must be true. [R1] |
| TLB-007 | The tooltip of the small weather was always English. Translate it? | translate / leave | Translate. [R8] |
| TLB-008 | Linux without a "Screenshots" folder: every new PNG picture was announced as a screenshot. What should happen? Also: watch the folder if it is created later? | only names that screenshot tools use / no card without that folder / as before | Only names of screenshot tools; watch the folder once it exists. |
| TLB-009 | The card promises that a copy is kept for two days, but the last copies could stay for ever. Really delete them? | delete after two days / leave and change the text | Delete after two days. [R1] |
| TLB-010 | Linux: say honestly why reading text in a picture failed, instead of always "install tesseract"? (In which languages it reads: decided with LNX-028.) | say so / leave | Say so. |
| TLB-011 | Decided with LNX-027: what if Linux allows no complete picture of the screen, and how long does Holm wait for the desktop's question? | see LNX-027 | as LNX-027 [R1] |
| TLB-012 | With several displays, which one is scanned for the QR code? | the one with the Holm window / all displays / the notch's display, as before | The one with the Holm window. |
| TLB-013 | Keep showing when Handy listens? Decided with WIN-041. | see WIN-041 | as there |
| TLB-014 | Dictation switched on at one computer starts the program Handy on your other computers too. Is that wanted? | sync the switch, but never start a program because of it / do not sync this switch any more / as before | Sync, but start nothing. Old Holm versions on other computers still start Handy as long as the switch is synced. [R5] |
| TLB-015 | Should Holm on Windows go on downloading and opening Handy's installer? | keep the download / open Handy's page, as on Linux | Open Handy's page on both systems: it is simpler and the same everywhere. [question 21] |
| TLB-016 | If the saved codes cannot be opened, the notch said "No authenticator codes yet". Show the real reason, there and when copying fails? | show the reason / leave | Show the reason. [R1] |
| TLB-017 | Copied 2FA codes stay in the clipboard history. Keep them out and wipe them after 30 s? The same for a setup key that was added? (Also decides TLA-035.) | (a) keep out and wipe both / (b) only the codes / (c) only keep the codes out, no wipe / (d) as before | Decided by the planner: (a). A setup key makes all future codes, so leaving it lying around endangers the account |
| TLB-018 | An import that did not fit completely, or was only a part, still reported success. Say exactly what is missing? | say so / leave | Say so. [R1] |
| TLB-018 | Importing or scanning a single code that Holm already has renamed the stored one. Keep the stored title, and rename only when the user typed the key by hand? | keep the stored title / rename as before | Keep the stored title. [R1] |
| TLB-019 | The offer for a copied export said only "Added N codes" when not all fitted. Say how many were left out? | say so / leave | Say so. Same as TLB-018. [R1] |
| TLB-020 | (a) Ask before a code is deleted? (b) Offer an export of the codes? Today they are lost with the computer. | (a) ask / undo for some seconds / as before; (b) no export / encrypted file with a password / plain export after a warning | (a) Ask. (b) Not in the first version; the file format stays, so it can follow later. |
| TLB-021 | Saved codes that could not be opened could be overwritten and lost. Never overwrite them, and keep every such file? | never overwrite / leave | Never overwrite. [R2] |
| TLB-022 | Wipe a copied password also when Holm is closed within the 30 s, and say so if wiping fails? | yes / leave | Yes. Same decision as TLA-018. [R1] |
| TLB-023 | Update the Focumon time once instead of twice a second (less power), and translate its tooltip? | yes / leave | Yes. [R1] |
| TLB-024 | Holm opens a local port for Focumon on every computer. How strict should the new Holm be? | as before / new installations start with it off | Decided by the planner: as before. The door is reachable only from this computer, passes on nothing, and nobody who uses Focumon loses it [question 22] |
| TLB-026 | (a) Does the Focumon page show minutes:seconds or hours:minutes? Please look at a running session. (b) Publish the extension in the browser stores? | (a) correct the extension if it is minutes:seconds / nothing to do; (b) publish / keep loading by hand | (a) Look first; keep 1.0.13 working in any case. (b) Keep loading by hand for now. |
| TLB-027 | Long searches in some languages were refused with a wrong message, and Linux failed silently. Correct both? | correct / leave | Correct. [R1] |
| TLB-028 | The browser list is part of "slim over browsers" (OVL-010), not a feature of its own. Merge it there? | merge / keep separate | Merge; the names stay. [R4] |
| TLB-029 | Bring back that a click on free space closes the screenshot card? | bring back / leave (it goes after 6 s) | Bring back. [R3] |

### Updates, release and CI, autostart, footprint (UPD) (`updates.md`)

| ID | Question | Options | Answer |
| --- | --- | --- | --- |
| UPD-001 | Should the *Updates* page say when the automatic check failed? | yes, on the page only / also a pop-out / silent as today | yes, on the page only |
| UPD-002 | Translate the remaining English text and say when GitHub limits checks? | yes / as today | yes [R8] |
| UPD-006 | If an update started from the pop-out fails, should the notch say so? | yes / only the page, as today | yes [R1] |
| UPD-007 | Tell the user that the folder cannot be written to, instead of a general error? | yes / as today | yes [R1] |
| UPD-009 | Check the version number a second time directly before installing? | yes / only at the offer | yes [R1] |
| UPD-010 | Linux: show the address if no browser opens? | yes / only log it | yes [R1] |
| UPD-011 | Windows: say so if "Start with Windows" could not be changed? | yes / silent as today | yes [R1] |
| UPD-012 | Linux: the same for "Start at sign-in"? | yes / silent as today | yes [R1] |
| UPD-013 | Still take over the sign-in entry of WinNotch (before 1.5.1)? | drop / build | drop, together with SET-006 [R4] |
| UPD-015 | Build an explicit "give memory back" step? | only if the measurement shows a need / always | only if needed [R9] |
| UPD-016 | Keep a switch to draw with the graphics card? | drop / keep | drop; decide the drawing technique in Phase 2 by measurement [R9] |
| UPD-017 | Add `THIRD-PARTY.txt` to both packages? Decided with UPD-022. | see UPD-022 | as there |
| UPD-019 | Will there be a Microsoft Store version of the Rust Holm, and when? | later, after the portable release / together / no more | later; the old Store version stays until then [question 2] |
| UPD-020 | Which version number and island name does the first Rust release get? It must be higher than everything released before it. | 3.0.0 / next 2.x number | Decided by the planner: 3.0.0 "Grassholm": a small real island, a short single word, not used before [question 10] |
| UPD-022 | Put the licences of the libraries used into both packages, as `THIRD-PARTY.txt`? Also decides UPD-017. | yes / no, only show them elsewhere | yes; tested with 2.10.1 before the first release [R1] |
| UPD-031 | Should Rust versions accept only updates signed by the maintainers? Safer if GitHub is taken over; but a lost key stops all updates. | checksum only, as today / add a signature | add a signature from the first Rust release, with a second key kept offline [question 19] |
| UPD-032 | May the new updater work through company proxies and private addresses? | yes, protected by HTTPS, host list and checksum / block as 2.9.2 to 2.10.1 do | yes |
| UPD-033 | A copy that cannot update itself: add a link to the download page and translate the reason? | yes / as today | yes [R1] |
| UPD-034 | Should Holm end itself if it hangs 10 s after quitting, as up to 1.12.11? | bring back / leave out | bring back, on both systems [R3] |
| UPD-035 | Should Holm clean up left-overs of failed updates and the libraries the old app unpacked? | update left-overs only / both / nothing | update left-overs only, never a backup |
| UPD-036 | Which limits for size, memory, start time and idle processor time? | to be set after the measurement of 2.10.1 | wait for the baseline; until then "lower than 2.10.1 in all four" [R9] |
| UPD-038 | Extend the measurement to Linux and start time and leave other Holms alone? | yes / Windows only, as today | yes [R1] |
| UPD-041 | Use the efficiency mode of Windows again, as up to 1.12.11? | bring back if measured useful / leave out | try it in the measurement, bring back only if the notch stays smooth [R9] |

## Checks only the owner can do

No reading of code can settle these, and nobody else may contact the live services. Please do checks 1 to 7 before the first test build contacts the live relay or a real account (SRV-034: the default is that you do them; the alternative is to skip them and accept the risk).

| No. | Check | Where | From |
| --- | --- | --- | --- |
| 1 | Which version of the relay is live? The last change in the repository is of 2026-12-12. | The last run of the *Relay* workflow, and Cloudflare | SRV-034, servers check 1 |
| 2 | Does the relay refuse you or a tester at the moment? Do this *before* signing in to the console, because signing in can change it. | Relay console, *Clients* | SRV-034, servers check 2 |
| 3 | How many entries does the list have in total, and are ordinary Holm users among them? | Relay console | SRV-034, servers check 3 |
| 4 | Are the relay's two optional protection settings switched on? Only yes or no, never the values. Their names are in the servers chapter, check 4. | Cloudflare | SRV-034, servers check 4 |
| 5 | Are the live Firestore rules the same as `firebase/firestore.rules` in the repository? Publish the file if they differ. | Firebase console | account check 1, servers check 5 |
| 6 | Firebase settings: password policy, protection against guessing addresses, limits, restriction of the web key. Does deleting an account work after weeks of being signed in? | Firebase console; delete one old test account | account check 2 |
| 7 | How long does Cloudflare keep a quiet connection open? Without an answer the new app asks every 30 s, like old Holm. | Cloudflare | servers check 6, SRV-006 |
| 8 | How many users still have an old-style inbox, or a Holm before 2.4.0? | The version numbers in the relay console give a hint for the second | servers check 7, SRV-031 |
| 9 | Where does `stats.holmnotch.ch` come from, and does it receive anything from the app? | Its source is not in this repository | servers check 8, SRV-033 |
| 10 | Does the clock on the Focumon page show minutes and seconds, or hours and minutes? | Look at a running session | SRV-017, TLB-026 |
| 11 | Where does an installed Store version keep its data? | A computer with the Store version | SET-035 |
| 12 | Do the terms of Anthropic, Cursor and GitHub allow Holm to use those sign-ins? Does `agy` cost quota? | The makers' terms, or their support | AI-005, AI-008, AI-017, AI-019 |

The planner also set some details that you may change:

- The backup made before the first write (SET-031) is one full copy per take-over from old Holm, not a series, and stays until the user deletes it.
- "Start fresh" always needs a click (SET-033).
- A send to a friend ends as if nobody had come if no answer arrives within 90 s after the two computers have met (BEA-004). 2.10.1 waits without a limit.
- What only the new app remembers stands in one file of its own, `holm3.json`. It never syncs, and Holm works without it (list in `docs/architecture.md`, 7.1).
- If you go back to an old Holm by hand and come again later, the next start of the new one is a take-over once more: messages that were still waiting then show "Not sent" instead of going out weeks later (SET-034).
- An account sync that was cut off in the middle is finished at the next start, but only if no other program has synced since. Otherwise Holm leaves everything as it is and syncs afresh (`docs/architecture.md`, 7.7).
