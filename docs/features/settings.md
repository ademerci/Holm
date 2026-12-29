# Settings, persistence, on-disk data, guards, error codes (SET)

Everything Holm remembers on a computer and how it protects it: switches and choices, the friend identity and friends, chats, account sign-in, authenticator codes, trophies and imported designs. For the user the promise is: *Holm remembers my setup, my friends and my chats; an update never loses them; nobody else on this computer can read my secrets; and if something goes wrong, Holm tells me and keeps my files.* This chapter also holds the rules for opening files and links safely and the error codes shown when a transfer fails.

Features: 35 (8 from the delta, the second pass or the owner). Owner decisions: 22.

Words used below. *Data folder*: the one folder with Holm's lasting data (SET-001). *Old Holm*: 2.10.1 or earlier. *Data files*: `settings.json`, `chats.json`, `account.json`, `totp.json`, `achievements.json`, `secret.key` (Linux), `designs/`, `Later/`. *Failed load*: a data file exists but cannot be read or understood. Exact formats, file by file, are in `analysis/settings.md` (*Compatibility contract*, *Persisted data and settings*) and become a specification document in Phase 2.

## Features

### SET-001 Data folder
- **Behaviour:** All lasting data is in one folder. Windows: `%APPDATA%\Holm`. Linux: `$XDG_CONFIG_HOME/Holm` if that variable is an absolute path, else `~/.config/Holm` (capital `H`). Missing folders are created, on Linux also `~/.config` itself. On Linux the folder is for the user alone (0700), and at every start its direct entries are tightened: files 0600, folders 0700.
- **Edge cases:**
  - A link is never followed when rights are changed; its target keeps its rights. Only the folder's own entries are tightened, not the contents of subfolders. Writing one private file into some other, existing folder leaves that folder's rights alone.
  - The data folder, or `settings.json` in it, is itself a link (also a dangling one): Holm does not use it, creates nothing behind it, says which path is a link and that nothing will be saved, and changes nothing behind it.
  - The folder cannot be made or used: Holm says so and names the folder. It never falls back to a folder relative to where it was started.
  - A release build ignores `HOLM_DATA` (SET-028).
- **Platform:** both. On Windows no rights are changed; the user profile protects the folder.
- **Acceptance:**
  - Given a Linux data folder with a 0644 `settings.json` and a link to another file, when Holm starts, then `settings.json` is 0600 and the link's target is unchanged.
  - Given a Linux home without `~/.config`, when Holm starts, then `~/.config/Holm` exists and the notch shows.
  - Given a data folder that is a link, when Holm starts, then the user is told, and after quitting every file behind the link is byte-identical.
  - Given a data folder that cannot be created, when Holm starts, then a message names the folder; Holm does not vanish silently.
- **Old behaviour:** With a linked data folder Holm ran on defaults at every start and saved nothing, without a word. A linked `settings.json` was read, but every save failed silently. Up to 2.10.0 it quit silently on Linux without `~/.config`, or used a folder relative to the working directory.
- **Status:** `keep, fix` (linked or unusable folder is reported)
- **Source:** `analysis/settings.md` SET-001; DLT-011; P2C C219, C370; P2T E-012, E-017; `SecurityStorageTests.Writing_a_private_file_leaves_an_existing_folder_as_its_owner_set_it`, `.Private_permissions_never_follow_a_link_to_another_file`, `.A_dangling_link_counts_as_a_link_and_is_refused_as_a_private_folder`, `.Old_files_in_the_data_folder_are_tightened_without_following_links`

### SET-002 Load settings, and what happens when that fails
- **Behaviour:** All settings are in `settings.json`, one JSON object. No file: every setting has its default (table *All settings*). Missing members take their default, unknown members do not disturb. A failed load is never treated as "no settings": Holm retries for a short while, and if it still fails, it **saves nothing, syncs nothing and creates no new identity**, leaves the file as it is, and tells the user what is wrong and which file it is. The user can try again; starting with fresh settings needs an explicit choice, and then the old file is first kept beside the new one.
- **Edge cases:**
  - Locked by another program (backup, virus scanner, cloud sync): retried. Once readable, everything is there.
  - Damaged, cut off or empty file, or `null` as the whole document: a failed load.
  - Holm may not see or open the file (missing rights): a failed load, not a first start.
  - An explicit `null` for a list counts as an empty list; for a switch, a number or a text that cannot be `null` it counts as a wrong type (see below). A byte order mark at the start is accepted.
  - Names count with their exact upper and lower case; a name in another case is an unknown member. If a member stands twice, the last one counts. Comments and trailing commas make the file damaged; a number in quotes is a wrong type. (Known from the old app's JSON library, not from its code: to be confirmed with files written and read by 2.10.1.)
  - One switch, number or choice of the wrong type: that member takes its default, all others are kept, and the original file is kept as a copy before the first save. A default that came about this way is not a change by the user and is not sent to the account as one. If friends, identity, blocked people, notes, reminders or the send queue cannot be read, the whole load counts as failed. `Shelf` holds only paths, so it does not stop the load *(proposal)*: an entry that is not a text is left out, a `Shelf` that is not a list counts as empty, and the kept copy of the file still has the old paths (TLA-031).
  - Each kept copy has its own name; an earlier copy is never overwritten.
  - Holm keeps running while it shows the message (SET-034 says why it must not exit).
- **Platform:** both.
- **Acceptance:**
  - Given `settings.json` is locked for 2 s during the start, when it is released, then friends, notes and switches are the user's own and nothing was overwritten.
  - Given `settings.json` is locked for the whole run and the user is signed in, when Holm runs 10 minutes and quits, then the file is byte-identical, nothing was sent to the account, and the user was told.
  - Given a damaged file, when Holm starts, then the user is told, the original is byte-identical, and nothing is saved until the user has chosen.
  - Given the user then chooses fresh settings, then the damaged file still exists under another name; given it happens a second time, then both damaged files exist.
  - Given a file with unknown members (such as `PhoneDeviceId`), when loaded, then all known members have their stored values.
  - Given `"Friends": null`, when loaded, then Holm starts with an empty friends list.
  - Given `"Animations": "yes"` or `"Animations": null` in an otherwise good file, when loaded, then only `Animations` is at its default; given the user is signed in, then the other computers keep their value.
- **Old behaviour:** A failed load gave the defaults without telling the user, and the stored data could be lost.
- **Status:** `keep, fix` (data loss after a failed load)
- **Source:** `analysis/settings.md` SET-002 and *Verification* (a); P2C C305; P2T F-006; CRY-004; `SecurityRemediationTests.Legacy_settings_with_unknown_fields_and_phone_tool_deserialize_cleanly`

### SET-003 Save settings
- **Behaviour:** Every change is saved by itself; there is no "Save" to remember. A save replaces the whole file in one step (SET-032). If a save fails, Holm keeps the change in memory, tries again, and tells the user if it keeps failing.
- **Edge cases:**
  - Bursts are gathered: notes 0.8 s after typing, friends' inbox bookkeeping 1.5 s, chats 0.75 s after a change. What is waiting is written when sharing stops or Holm quits.
  - A value that cannot be written (not a number, infinite) must not stop all other settings from being saved.
  - A list that changes while it is being written must not lose the save.
  - Nothing changed: nothing is written.
  - No save during a self-test (SET-004), after a failed load (SET-002) or before the backup exists (SET-031).
- **Platform:** both; the file is 0600 on Linux.
- **Acceptance:**
  - Given the disk is full, when a switch is changed and space is freed later, then the change is in the file without the user repeating it; if it stays full, then the user is told.
  - Given a note typed 1 s ago, when Holm is quit, then the note is there at the next start.
  - Given friends change on one side while a switch is flipped on the other, when both are saved, then both changes are in the file.
- **Old behaviour:** A failed save was only noted in a log that is off by default, and not repeated.
- **Status:** `keep, fix` (failed saves are repeated and reported)
- **Source:** `analysis/settings.md` SET-003; P2C C255; P2T F-007, T-017

### SET-004 A self-test changes nothing
- **Behaviour:** While Holm poses for its own test pictures (`HOLM_SELFTEST=<folder>`), it writes no settings, chats, account, authenticator entries or trophies, does not contact the account, and does not change "start at sign-in".
- **Edge cases:** The pictures use made-up data. The old self-test still read the real settings, notifications and music of the computer; what the pictures may show is OVL-046.
- **Platform:** both.
- **Acceptance:** Given a data folder with all data files, when a self-test has run, then every one of them is byte-identical and the sign-in entry is unchanged.
- **Old behaviour:** `totp.json` had no such protection, and on Linux "start at sign-in" could be changed.
- **Status:** `keep, fix` (authenticator file and Linux sign-in entry are protected too)
- **Source:** `analysis/settings.md` SET-004; P2T E-007; P2C-012 (seam, belongs to OVL-046)

### SET-005 Settings of older versions carry over
- **Behaviour:** A `settings.json` of any Holm since 1.0.0 is read. Old names keep working: `TeamsMessages` is the switch now called *Messages*, `AirDrop` is the switch now called *Beam*. `Scale`, the former shared size, fills `CollapsedScale` and `ExpandedScale` where they are missing. `InstrumentLook` = true selects the design `instrument` while `Design` is empty, otherwise `classic` runs. DSN-003 proposes that the new Holm writes the result into `Design` once at its first start, so that only `Design` counts from then on; that is decided there.
- **Edge cases:**
  - `Scale` works wherever it stands in the file, `null` counts as 1, and it is not written again.
  - `TeamsMessages` and `AirDrop` stay the names in the file, so old Holm can still read it (SET-034).
  - If `Design` is written once (DSN-003), then only after a good load (SET-002), the backup (SET-031) and the first seconds (SET-034). `InstrumentLook` keeps its stored value for old Holm.
  - The former `Verity` member is ignored on purpose: 2.1.0 to 2.2.3 saved it as on for everybody. The switch today is `ShowVerity`.
  - A tool called `phone` in the tool lists is dropped; the other tools keep their order and visibility. Members of the former phone app (such as `PhoneDeviceId`) are ignored like any unknown member; no release wrote one into this file.
- **Platform:** both.
- **Acceptance:**
  - Given `{"ExpandedScale":1.3,"Scale":1.15}` in either order, then closed is 1.15 and open 1.3, and the next save has no `Scale`.
  - Given `{"Scale":0.85}`, then both sizes are 0.85. Given `{"CollapsedScale":0.85}`, then the open size is 1.
  - Given `{"AirDrop":false}`, then Beam is off. Given `{"Verity":true}`, then Verity is off.
  - Given the tool order `beam, phone, notes, phone`, then it starts `beam, settings, notes`.
  - Given `{"InstrumentLook":true}`, then Instrument runs and the next save still has `InstrumentLook` true. Given `{"InstrumentLook":true,"Design":"neon"}`, then Neon runs.
- **Old behaviour:** `Design` was written only when the user chose or imported a design; until then the old switch was looked at again at every start.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-005; DSN-003; P2C C291; P2T S-022, S-105; `SettingsTests.Missing_sizes_default_to_normal`, `.Legacy_shared_size_migrates_to_both_sizes`, `.Explicit_sizes_override_legacy_size_regardless_of_property_order`, `.Setting_one_size_leaves_the_other_at_normal`, `.Sizes_can_change_independently_and_survive_saving_without_legacy_size`, `HomeLayoutTests.Legacy_phone_tool_in_saved_settings_is_dropped_cleanly`

### SET-006 Take-over from WinNotch (before 1.5.1)
- **Behaviour:** If there is no Holm data yet but the folder of the former name exists (`<config root>/WinNotch/settings.json`), its settings and friends are taken over at the first start, and on Windows the sign-in entry `WinNotch` is replaced by `Holm`.
- **Edge cases:** Copied, not moved: the old folder stays as it is. Up to 1.5.0 the settings and logs were all there was in it. An existing `Holm` sign-in entry is kept.
- **Platform:** both for the file; Windows for the sign-in entry.
- **Acceptance:** Given only a `WinNotch` folder with a valid file, when Holm starts for the first time, then settings and friends are there and the old folder is unchanged. Given existing Holm data, then the `WinNotch` folder is ignored.
- **Old behaviour:** Nothing has called this code since 1.13.0, so it never happens.
- **Status:** `unnecessary?` (dead since 1.13.0; matters only to people coming straight from a version before 1.5.1)
- **Source:** `analysis/settings.md` SET-006; `analysis/updates.md` UPD-013; P2C C047 and *Contradictions*; P2T F-008; P2F *Dead code*

### SET-007 One running Holm per data folder
- **Behaviour:** Only one Holm works on a data folder at a time. A second start brings up the Settings window of the running one and ends itself (OVL-042). The rule ends with the process, also after a crash.
- **Edge cases:**
  - Old and new Holm see each other: they use the same lock file `holm-app.lock` and the same wake signal, so they never write the same files at once.
  - The lock file is there but nobody holds it: Holm starts.
  - The lock cannot be taken for another reason (disk full, no rights): this is not "another Holm". Holm starts and says that the data folder has a problem (SET-001).
  - Linux, a data folder on a file system without locks (some network or FUSE folders): old Holm ran there without a lock. The new one then relies on the wake signal: if nobody answers it, Holm is alone and saves as usual.
  - The running Holm does not react to the wake signal: the second start says that Holm is already running.
  - Restart after choosing a design or language: the new process waits up to 10 s for the old one (OVL-043).
  - First start after an update by the old updater: ending at once would count as a failed update, so this start does not end within the first 6 s even if another Holm holds the lock; it writes nothing meanwhile (SET-034, UPD-027). The old updater passes no argument by which this start could be recognised.
  - Windows: a portable Holm does not run beside the Microsoft Store copy in the same session; it says so. Not checked with a developer data folder.
  - Versions up to 1.12.x do not know the lock file. If one of them is running, Holm must not write either.
- **Platform:** both; the Store check is Windows only.
- **Acceptance:**
  - Given a running Holm (old or new), when Holm is started again, then the running one opens Settings and there is still one process.
  - Given a killed Holm, when Holm is started, then it runs.
  - Given a full disk and no other Holm, when Holm is started, then the notch shows.
  - Given two different data folders, then each can have its own Holm; a slash at the end of the path makes no difference, on Windows neither do upper and lower case.
- **Old behaviour:** Every input/output error on the lock file (a full disk, a folder that cannot be made) counted as "already running", and Holm quit without a word; so did a start beside the Store copy or a Holm that did not answer. Only with missing rights for the lock file Holm started, without a lock. Versions up to 1.12.x could run beside newer ones on the same file.
- **Status:** `keep, fix` (no silent exit)
- **Source:** `analysis/settings.md` SET-007; P2T E-002, E-004, E-005, T-022; `InstanceWakeTests.Signal_wakes_running_instance_multiple_times_and_stops_after_dispose`, `.FolderTag_is_stable_and_differs_between_folders`

### SET-008 Start at sign-in
- **Behaviour:** The switch "Start with Windows" (Windows) or "Start at sign-in" (Linux) shows and changes the system's own entry. It is not in `settings.json` and not synced. Off by default.
- **Edge cases:** It counts as on only if the entry names this very program, so a moved or renamed Holm shows it as off. If the entry cannot be changed, the switch goes back and the user is told. Linux: a link in place of the entry is neither changed nor deleted; paths with line breaks are refused.
- **Platform:** both. Windows: current user's Run key; the Microsoft Store version uses its own startup task. Linux: XDG autostart entry `holm.desktop`. Details: UPD-011, UPD-012.
- **Acceptance:** Given the switch is turned on, when the user signs in again, then Holm starts once. Given it is turned off, then the entry is gone. Given an entry written by old Holm for the same program path, then the switch shows on.
- **Old behaviour:** Errors were swallowed: the switch did nothing and said nothing.
- **Status:** `keep, fix` (failure is shown)
- **Source:** `analysis/settings.md` SET-008; `analysis/updates.md` UPD-011, UPD-012; P2T F-009; `AutostartTests` (all)

### SET-009 Switches are staged until Apply
- **Behaviour:** On the switch pages of the Settings window a flipped switch is a draft. *Apply* makes all drafts real and saves them, together with the profile. Closing with drafts asks: *Keep editing*, *Discard*, *Apply and close*.
- **Edge cases:** One switch that fails does not stop the others. If the window gets the focus again without drafts, it shows the current values. Switches in the notch's menus and in the start page editor act at once.
- **Platform:** both.
- **Acceptance:** Given a flipped switch without Apply, when Discard is chosen, then the setting and the file are unchanged. Given three flipped switches of which one fails, when Apply is clicked, then the other two are saved.
- **Status:** `keep` (the window itself, and the question of one model for all pages, belong to HUB-006)
- **Source:** `analysis/settings.md` SET-009; `analysis/hub.md` HUB-006

### SET-010 Reset to defaults
- **Behaviour:** After a confirmation every switch in the window is staged at its default; *Apply* makes it real.
- **Edge cases:** Only switches are reset. Friends, identity, profile, notes, reminders, lists, sizes, position, design, start page and shortcut stay. "Start at sign-in" is staged as off.
- **Platform:** both.
- **Acceptance:** Given changed switches, friends and a note, when reset and applied, then the switches are at the defaults of the table below and friends and note are still there. Given reset without Apply, then nothing changed.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-010; `analysis/hub.md` HUB-006

### SET-011 A switch shows only where it can work
- **Behaviour:** Settings shows a switch only if this system can do what it promises. Two depend on the system: "Volume and media only in the notch" (`NotchOnlyPopups`) and "Set up weather using approximate location" (`WeatherAutoLocation`). The switch "shi lwk jelly" stays hidden until `jelly` is typed on the General page.
- **Edge cases:** Switches that need another switch or program stay visible and say so in their help text (Teams and Spotify pop-outs need all notifications; usage rings need AI usage; text from screenshots on Linux needs Tesseract). A hidden switch keeps its stored value and still syncs, so a value chosen on Windows can take effect on a Linux computer that can do it. Help texts do not name one system on both ("Replaces the system volume and media pop-ups.").
- **Platform:** Windows: both switches. Linux: media keys only with an X display (`DISPLAY` set); location always.
- **Acceptance:** Given Linux without `DISPLAY`, then the media switch is not shown; given Linux with it, then it is. Given Linux, then the location switch is shown. Given any of the six languages on Linux, then no help text of these switches names Windows.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-011; DLT-007, DLT-008, DLT-010; P2C C220

### SET-012 Settings lock
- **Behaviour:** An optional password (at least 4 characters) is asked each time the Settings window opens. Off by default. Changing it or switching the lock off needs the current password. It stays on this computer and is never synced.
- **Edge cases:** It protects the window, not the file: `settings.json` stays readable, and the page says so. Upper and lower case matter. From the 5th wrong try in a row there is a wait of 5, 10, 20, 40, 80, 160, then 300 s; the right password resets it. The wait outlasts a restart of Holm and also counts for the "current password" fields (HUB-010). A page asked for while locked opens after unlocking. Lock on without a stored password counts as off. A damaged stored password matches nothing; Holm says that it is damaged. There is no way back in for a forgotten password inside Holm; the lock's page says what helps: "Forgot it? Quit Holm and remove `SettingsLockEnabled` and `SettingsLockHash` from settings.json." (new)
- **Platform:** both.
- **Acceptance:** Given a lock set in 2.10.1, when the same password is typed in the new Holm, then it opens. Given 5 wrong tries, then the 6th is refused for 5 s. Given a signed-in second computer, when the lock is set on the first, then the second has none.
- **Old behaviour:** With a damaged stored password every try ended in "Incorrect password." or a waiting time, without an explanation.
- **Status:** `decide` (what happens when the password is forgotten or damaged)
- **Source:** `analysis/settings.md` SET-012; `analysis/hub.md` HUB-010; CRY-030; P2C C332, C362; P2T S-128, S-129; `SettingsLockTests` (all), `ClientPlatformSecurityTests.ProgressiveLockoutDelay_escalates_after_5_failures_and_caps_at_300s`

### SET-013 Secrets are sealed for this user
- **Behaviour:** The friend identity's private key, the account's sign-in and data key, and all authenticator entries are stored only in a form that nobody but this user on this computer can open. They are never written in plain text, also not when sealing fails: then the change is refused and the user is told.
- **Edge cases:**
  - Data copied from another computer or user account cannot be opened: SET-014 and SET-017.
  - Linux uses a key file `secret.key`. If it is a link, belongs to someone else, is readable by others, or has the wrong length or type, it is refused and never replaced. Rights that are too wide are repaired at the start (SET-001).
  - If `secret.key` is missing while sealed data exists, Holm makes **no** new one by itself. Only trying to open something never creates a key.
  - Several processes creating the key at once end with the same key and no left-over file.
  - Friend list, notes, reminders, invite codes and a GIPHY key of one's own are not sealed; they are readable to this user's programs.
- **Platform:** both. Windows: the system's protection for the current user. Linux: `secret.key`.
- **Acceptance:**
  - Given data sealed by 2.10.1 under the same user, when the new Holm opens it, then the content is equal, and 2.10.1 can open what the new Holm sealed.
  - Given sealed data and a missing `secret.key`, when Holm starts, then no new key file appears, the sealed data is unchanged, and the user is told.
  - Given a `secret.key` that is a link or has 31 bytes, then it is refused and unchanged.
  - Given 16 processes creating the key at once, then there is one key and no temporary file.
- **Old behaviour:** A missing `secret.key` was not reported, and sealed data could be lost.
- **Status:** `keep, fix` (no new key while sealed data exists)
- **Source:** `analysis/settings.md` SET-013; CRY-002, CRY-003; `SecurityStorageTests.The_identity_key_is_created_private_and_opens_again`, `.Unix_identity_publication_is_atomic_without_the_in_process_lock`, `.Unix_identity_refuses_symlinked_wrong_mode_and_wrong_length_keys`, `.Unix_identity_refuses_a_key_that_is_not_a_regular_file`, `.Unprotect_without_any_key_does_not_create_one`

### SET-014 An unreadable friend identity is never replaced silently
- **Behaviour:** If the stored friend identity (`FriendsKey`, `FriendsTopic`) cannot be opened, Holm keeps it, tells the user that friends and chats cannot be opened on this computer right now, and creates a new identity only after the user has agreed. The question says what a new one means: every friend must add the user again, and the old chats stay closed. The old values are kept even then.
- **Edge cases:** A passing failure is tried again, not remembered for the whole run. One of the two values missing counts as unreadable, not as "no identity". Opening the *Add a friend* page never replaces an identity. If the user is signed in, the account's identity comes first: the same one (same inbox) is restored without a question, a different one is offered (CRY-004, ACC-016). `chats.json` stays untouched while the identity is unreadable (SET-016).
- **Platform:** both.
- **Acceptance:**
  - Given an identity that cannot be opened, when *Add a friend* is opened, then the stored values are unchanged and the user is asked.
  - Given the user agrees to a new one, then the old sealed value still exists on disk.
  - Given opening fails once and works a minute later, then the old identity is used and nobody was asked to give it up.
- **Old behaviour:** An identity that could not be opened could be replaced without telling the user.
- **Status:** `keep, fix` (identity and chats lost)
- **Source:** `analysis/settings.md` SET-014; CRY-004

### SET-015 Friend settings are tidied at start
- **Behaviour:** At start Holm repairs small damage in the friends part of the settings and saves if something changed. An unsafe or local inbox server is replaced by Holm's relay. Blocked people are listed once each; a blocked entry that is no valid key goes. Friend cards without a key, doubled cards and the user's own card go. At most 32 received requests are kept (the newest); expired invites and requests go.
- **Edge cases:** Ids of handled messages without a time get the current time; surplus times are cut; empty ids and ids over 256 characters go; times of 0 or far in the future become "now"; doubled ids go, and so do ids older than 7 days and 10 minutes; the newest 20,000 are kept. Of two cards with the same key the later one stays. A card whose key is not valid is kept as it is. The tidying happens only after a good load and after the backup (SET-031).
- **Platform:** both.
- **Acceptance:** Given 3 handled ids without times, when Holm starts, then all 3 are kept with the current time and none of those messages shows again. Given a doubled friend, then one is left. Given a `FriendsServer` on this computer (`localhost`), then the relay is used.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-015; P2T S-119, S-120; FRD-012

### SET-016 The chat file is protected and never lost
- **Behaviour:** `chats.json` is encrypted with a key that comes from the friend identity. A plain file of an older version is read and encrypted on the way. Without an identity it stays plain. If the file cannot be opened or understood, it is kept, and chats from then on never overwrite it.
- **Edge cases:** Encrypted, but the identity is not available: the file stays untouched; new messages are merged in once it is. A read error: the file stays where it is and is tried again. Wrong key, damaged or invalid content: it is copied aside under a new name each time, the user is told, and Holm goes on with an empty list; the copy is never overwritten. The user is told in every case. Identity change: the chats are readable at every moment, also if Holm is killed in the middle. Missing or `null` lists count as empty. Old Holm keeps only the first 64 groups and the last 500 left groups of a file.
- **Platform:** both.
- **Acceptance:**
  - Given `chats.json` and settings from 2.10.1, when the new Holm starts, then every message, reaction, group and unread count is there.
  - Given `chats.json` is locked at the start, when a message arrives, then the old history is not overwritten and shows once the file can be read.
  - Given a file with invalid content, then the original bytes still exist after Holm has saved new messages, also when it happens twice.
  - Given Holm is killed during an identity change, then the chats can be read at the next start.
- **Old behaviour:** A chat file that could not be read was not always kept.
- **Status:** `keep, fix` (chat history lost)
- **Source:** `analysis/settings.md` SET-016; CHT-009; CRY-021; `ChatTests.Chat_store_encrypts_at_rest_and_migrates_plaintext`, `.Locked_encrypted_chat_store_protects_file_until_identity_returns`, `.Chat_store_reencrypts_on_identity_change_and_backs_up_undecryptable_files`

### SET-017 Account, authenticator and trophies files
- **Behaviour:** `account.json` keeps the sign-in and the state of the sync, `totp.json` the sealed authenticator entries, `achievements.json` counters and trophies. A failed load of any of them is treated as in SET-033: the original is kept, the user is told, nothing is overwritten.
- **Edge cases:** Account file unreadable: Holm says that it cannot read the sign-in instead of just showing "signed out". Authenticator unreadable: the page says that the codes could not be unlocked and were kept aside, and that is true every time, also the second time and after a passing read error. A single authenticator entry that is not valid is not shown, but it is not deleted either. Trophies: the file is private like the others (0600 on Linux). Counters can be larger than 32 bits. The day of the streak was written in the calendar of the user's language (such as a Buddhist year); a day Holm does not understand makes neither the file damaged nor the counters zero.
- **Platform:** both.
- **Acceptance:**
  - Given the three files from 2.10.1, when the new Holm starts, then the user is signed in and sees all codes and all trophies.
  - Given `totp.json` is locked at the start, when it is released, then the codes show without a restart and nothing was moved or overwritten.
  - Given an unreadable `totp.json` for the second time, when a code is added, then both unreadable files still exist.
  - Given one invalid entry among five, when a sixth is added, then the invalid one is still in the data.
  - Given a trophies file with a counter of 5,000,000,000 and the streak day `2569-12-21`, then all counters and trophies are there.
- **Old behaviour:** Files that could not be read were not always kept, and a sign-out showed no reason.
- **Status:** `keep, fix` (codes and trophies lost, sign-out without a reason)
- **Source:** `analysis/settings.md` SET-017; TLB-021; P2C C305, C325; P2S-014 (seam)

### SET-018 Which settings travel with the account
- **Behaviour:** A fixed list of 76 settings is the same on all computers of a Holm account; the newest change of each setting wins (column *Synced* in the table below). Everything tied to one computer stays there: display, position, sizes, paths, shelf, note, reminders, weather place, own GIPHY key and transfer relay, send queue, language, design, accent, winter effects, shortcut, settings lock, recent GIFs, blocked people. Profile and friends travel in parts of their own (ACC-013, ACC-015, ACC-016).
- **Edge cases:** In the account the switches *Messages* and *Beam* are called `Messages` and `Beam`, in the file `TeamsMessages` and `AirDrop`. A value counts as changed when its written form changes, so old and new Holm must write the same value in the same form. `Ai` = `custom` (a program on this computer) is never replaced from the account and never taken over by another computer. Old Holm still stores the word itself in the account; the new one leaves the account's entry alone (ACC-011). A value this version cannot read is ignored. Nothing is sent after a failed load (SET-002). How long an old Holm on the same account must keep working is decided with ACC-020; until then this list, its names and its written forms stay as they are.
- **Platform:** both; settings for something this system lacks travel too.
- **Acceptance:** Given equal settings on an old and a new Holm of one account, when both sync several times, then neither records a change. Given a note, a reminder and another monitor on computer A, when A and B sync, then B has none of them. Given `Ai` = `custom` on B and `gemini` newer in the account, then B keeps `custom`.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-018; ACC-011; `AccountSyncTests.Device_settings_and_private_things_never_go_to_the_account`, `.A_chosen_app_on_this_pc_is_not_replaced`, `.Two_pcs_with_a_tie_agree_on_one_value`, `HomeLayoutTests.The_start_page_goes_with_the_account`

### SET-019 Odd values never break the notch
- **Behaviour:** A stored value outside its range is made safe when it is used: sizes 0.7 to 1.5; open width 420 to 820 (0, negative or not a number: 520); bounce 0 to 1.5; position 0 to 1, else centred; unusable shortcut: `Ctrl+H`; unknown design: Classic; unknown monitor: the main display; unknown search engine: Google.
- **Edge cases:**
  - Start page: unknown names are dropped, doubled ones count once, missing ones appear, visible, at their usual place. The usual order is saved as empty lists. Hiding a tool keeps its place.
  - Shortcut: read in any order and case; `Control`, `Super`, `Meta` and `Cmd` are understood; it needs Ctrl, Alt or Win, or is one F-key alone. Keys: A to Z, 0 to 9, F1 to F12, Space. Written as Ctrl, Alt, Shift, Win, key.
- **Platform:** both.
- **Acceptance:** Given `"ExpandedWidth": 5000`, then the notch opens 820 wide; 300 gives 420, 0 gives 520. Given `"HotKeyCombo": "Shift+A"`, then `Ctrl+H` works. Given the section order `status, bogus, main, status, tools`, then it is `status, main, today, live, shelf, tools`. Given a saved tool order without `color`, then `color` stands between `ai` and `beam`.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-019; P2T S-054, S-055, S-057; `SettingsTests.Expanded_width_defaults_to_520_and_clamps_to_valid_range`, `HotKeyComboTests` (all), `HomeLayoutTests.The_usual_layout_is_saved_as_nothing`, `.A_layout_survives_saving_and_reading`, `.A_saved_order_is_made_whole`, `.A_section_a_later_version_adds_shows_at_its_usual_place`, `.Restored_color_picker_joins_a_layout_saved_without_it`, `.Older_color_picker_position_and_visibility_are_kept`

### SET-020 Short-lived files are private
- **Behaviour:** Short-lived files (folders packed as ZIP, clipboard pictures, screenshots, received text, update files, the copy of the Windows notification database, screen pictures of the color picker, sounds, with answer 21a also Handy's installer) go to a temp folder of Holm's own that other users cannot read. Windows: `%TEMP%\Holm\<purpose>`. Linux: `$XDG_RUNTIME_DIR/holm/<purpose>` if that folder is real, the user's own and closed to others; else `tmp/<purpose>` in the data folder.
- **Edge cases:** Older versions left folders directly in `%TEMP%` (`Holm-badges-…` up to 2.9.1; `WinNotch-badges-…`, `WinNotch\Updates`, `WinNotch-update-…` up to 1.5.0), the badge ones with copies of the notification database; whether old left-overs are removed is decided with UPD-035. A link in place of the folder is not used. The Linux runtime folder is emptied by the system at log-out. Screenshots stay two days, and longer while they are on the shelf.
- **Platform:** both.
- **Acceptance:** Given `XDG_RUNTIME_DIR` with mode 0755, or a link, a file, a missing path or empty text in its place, then the data folder's `tmp` is used. Given a screenshot on the shelf, when three days pass, then it is still there.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-020 and *Private temp folders*; P2T E-013; `SecurityStorageTests.A_runtime_directory_counts_only_when_it_is_a_real_directory_of_ours`

### SET-021 Files waiting for an offline friend survive a restart
- **Behaviour:** What Holm made itself for a friend who is offline (packed folders, beamed text) is kept in the data folder under `Later/<id>/` until it is sent or given up after 7 days; the queue is part of the settings (`SendQueue`). The user's own files are not copied, only remembered by path.
- **Edge cases:** Files an older version left in the temp folder are moved over once and the queue follows. Ids that are not 32 hex digits, and links, are never followed. Folders without a queue entry are deleted at start, but only after a good load of the settings.
- **Platform:** both.
- **Acceptance:** Given a queue of 2.10.1, when the new Holm starts and the friend comes online, then the files are sent. Given a queue entry with an old temp path, when Holm starts twice, then the file is in the data folder and the user's own files were not moved. Given a failed load of `settings.json`, then nothing under `Later` is deleted.
- **Old behaviour:** After a failed load the waiting files were not always kept.
- **Status:** `keep, fix` (no clean-up after a failed load)
- **Source:** `analysis/settings.md` SET-021; CHT-034, CHT-035; P2T S-102, F-002; `SecurityStorageTests.Queued_files_from_the_legacy_temp_folder_migrate_to_the_private_data_folder`, `.Migration_ignores_ids_that_are_not_ours_and_does_not_follow_links`, `.Only_guids_name_a_queue_folder`

### SET-022 Log files
- **Behaviour:** Unexpected errors always go to `error.log`. `diag.log` is written only when Holm is started with `--diag` or a file `diag.on` is in the data folder. Both are in the data folder, one line per entry with local time; nothing is sent anywhere.
- **Edge cases:** Lines from several threads never mix. A link in place of a log is not written to. If logging fails, Holm goes on. No message texts, notes, codes, passwords or keys are logged; app names can occur; names of friends and devices, file names and paths are left out (OVL-048).
- **Platform:** both; 0600 on Linux from the first byte.
- **Acceptance:** Given no `--diag` and no `diag.on`, then no `diag.log` appears. Given 8 threads writing 40 errors each, then `error.log` has 320 whole entries. Given logging is on and a chat message arrives, then its text is not in the log.
- **Old behaviour:** Neither file was ever limited in size, and names or paths were not masked.
- **Status:** `decide` (size limit; names in logs that users send in)
- **Source:** `analysis/settings.md` SET-022; OVL-048; P2C-017; P2T E-001; `SecurityStorageTests.The_diagnostic_log_takes_lines_from_many_threads_without_mixing_them`

### SET-023 Error codes
- **Behaviour:** A failed transfer, stream or call shows `Error <code> · <reason>` for 10 s, so that a report says which step failed. The codes stay the same for ever; the reason is translated.

  | Code | Meaning | Reasons shown |
  |---|---|---|
  | `HM-R01` | relay not reachable | couldn't reach the relay (…) |
  | `HM-R02` | the other side did not come | the other side didn't come to the relay in time |
  | `HM-R03` | connection lost in the middle | the connection was reset / was closed / dropped |
  | `HM-I01` | the friend's inbox did not take the message | the inbox answered <number> / couldn't reach their inbox / the server answered <number> / couldn't reach the server |
  | `HM-C01` | encryption did not match | the encrypted data didn't check out |
  | `HM-P01` | not understood | unexpected data from the other side |
  | `HM-F01` | file on this computer | the disk is full / no permission to write the file |
  | `HM-S01` | screen not readable | the screen couldn't be captured |
  | `HM-X00` | anything else | short name of the error |

- **Edge cases:** The user's own cancel shows "Cancelled", no code. The code depends on what happened, never on the wording of another message. A time-out while waiting for the partner is `HM-R02`; a time-out while connecting to the relay is `HM-R01`. No data for 30 s in the middle of a transfer: 2.10.1 shows `HM-R02`; **proposal:** `HM-R03`, because the other side had come.
- **Platform:** both, with the same code for the same cause.
- **Acceptance:** Given an inbox answer 429, then `Error HM-I01 · the inbox answered 429` shows. Given a full disk on Windows and on Linux, then `Error HM-F01 · the disk is full` shows on both. Given a failed decryption, then `HM-C01`.
- **Old behaviour:** A full disk was recognised only on Windows (on Linux most likely "the connection dropped"; read from code). Time-outs, except those reported by the network connection itself, all read as "the other side didn't come". `HM-I01` hung on the English text of an internal message.
- **Status:** `keep, fix` (misleading reasons)
- **Source:** `analysis/settings.md` SET-023; BEA-023; P2C C333; P2S T303; `ErrorCodesTests` (both)

### SET-024 Dangerous files and links are not opened
- **Behaviour:** Holm opens only what is safe with one click. A received or downloaded file that can run something (program, script, shortcut, installer, disk image, macro document, certificate, web page archive and similar; about 140 file endings) has no *Open*, only *Show in folder*. Links open only if they are secure web links, a few Windows settings pages, the messengers Holm knows (WhatsApp, Discord, Telegram, Slack) or an existing local file.
- **Edge cases:** The content counts too: a file that starts like a program (Windows, Linux, macOS, Java), a script or a desktop launcher is dangerous whatever its name says. So are links, files that cannot be read, and received files without an ending. Dots and spaces at the end of a name do not hide the ending. A path to show in its folder must be absolute, at most 4096 characters, without quotes, control characters or network paths. App ids with odd characters are refused.
- **Platform:** both; app ids and settings pages have rules per system.
- **Acceptance:** Given a received `photo.jpg` that starts with `MZ`, then it has no *Open*, whether it came by Beam, from the phone, as a download or from the shelf. Given a received file `README`, then no *Open*. Given a text `notes.txt`, then *Open* works. Given `file://`, `javascript:`, `ms-msdt:` or a network path, then nothing opens.
- **Status:** `keep, fix` (one check for all ways a file arrives, with the rules of both)
- **Source:** `analysis/settings.md` SET-024 and *Guards*; BEA-015; P2C C360; `ClientPlatformSecurityTests.IsSafeOpenTarget_allows_only_safe_schemes_and_rejects_dangerous_uris`, `.IsSafeOpenTarget_accepts_existing_local_file_and_rejects_missing_or_symlink`, `.DangerousOpenExtensions_covers_expanded_high_risk_types`, `.IsDangerousReceivedFile_blocks_extensionless_and_magic_byte_executables`, `.Windows_shell_and_dictation_enforce_uri_appid_and_install_path_guards`, `SecurityRemediationTests.IsDangerousOpenExtension_blocks_executables_and_allows_safe_files`

### SET-025 Links from others cannot reach into the home network
- **Behaviour:** Addresses that come from other people or services (GIF links, covers, servers in friend cards) are fetched only over https and only from public addresses. Updates come only from GitHub. Every answer has a size limit.
- **Edge cases:** If any of a host's addresses is private, the request is refused, and the connection goes to the address that was checked. Names without a dot and local endings (`.local`, `.lan`, `.internal` and similar) are refused. Update downloads follow at most 5 redirects, only among GitHub's own hosts (`github.com`, `api.github.com`, `githubusercontent.com` and its subdomains), never to http or to another port. An answer exactly at the limit is accepted, one byte more is an error. A declared length over the limit is refused before reading; without a declared length the bytes are counted while reading. Text lines: the CR of CRLF is stripped, empty lines are kept, the last line needs no line end, a line longer than its limit fails.
- **Platform:** both.
- **Acceptance:** Given a host with one public and one private address, then no connection is made. Given an update that redirects to a host that is not GitHub's, then it is refused; given a redirect to `objects.githubusercontent.com`, then it is followed. Given a limit of 100 bytes, then 100 bytes are read and 101 fail, also without a declared length.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-025; P2C C289, C351; P2X sentence for SET-025; CRY-026; `BoundedIoTests` (all), `SecurityRemediationTests.IsPublicIp_classifies_addresses_strictly`, `.IsPublicIp_rejects_null`, `ClientPlatformSecurityTests.UpdateService_blocks_redirects_to_untrusted_hosts_http_downgrade_and_loops`

### SET-026 Imported designs are kept
- **Behaviour:** An imported design is stored as the user's own JSON text in `designs/custom-<name>.json`; `Design` remembers the choice.
- **Edge cases:** At most 64 KB per design and 64 designs. Importing a design with the same id (`custom-<name>`) again: DSN-007 proposes a question before the earlier file is replaced; decided there. Broken files and links in the folder are left out and stay untouched. If the chosen design is missing, Classic shows, the choice is kept, and the Design page says so (DSN-003).
- **Platform:** both.
- **Acceptance:** Given a design imported in 2.10.1 and chosen, when the new Holm starts, then Holm looks the same. Given 75 files in the folder, then 64 are offered and none is deleted.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-026; DSN-002, DSN-003, DSN-007; `ClientPlatformSecurityTests.Design_LoadImported_caps_at_64_files_and_skips_symlinks`

### SET-027 Language choice
- **Behaviour:** `Language` is `system` (default), `en`, `de`, `es`, `it`, `fr` or `gsw` (Swiss German). It stays on this computer. A new choice applies after a restart (OVL-043).
- **Edge cases:** An unknown code, or a system language Holm does not have, gives English. The language is needed even for the message about a failed load (SET-002); then the system's language is used.
- **Platform:** both.
- **Acceptance:** Given `"Language":"xx"`, then Holm starts in English. Given `de` chosen in 2.10.1, then the new Holm starts in German.
- **Status:** `keep`
- **Source:** `analysis/settings.md` SET-027; OVL-044; P2T S-001; P2S *Languages*

### SET-028 Developer switches
- **Behaviour:** Only in developer builds, by environment variable: `HOLM_DATA=<folder>` uses another data folder; `HOLM_DEV_TOP=<pixels>` moves the notch down, to run beside an installed Holm; `HOLM_DEV_LAN=<address>` is used for the phone link if no network address was found; `HOLM_DEV_WEATHER=<°C>,<weather code>,<1 day or 0 night>` shows made-up weather without a request; `HOLM_DEV_STREAM=1` and `HOLM_DEV_CALL=1` stream to or call oneself (CAL-028). The old developer build also had an inspector for the window contents.
- **Edge cases:** A value that makes no sense is ignored. `HOLM_DEV_TOP` may be negative. `HOLM_GPU` (OVL-045), `HOLM_SELFTEST` (SET-004) and `HOLM_HANDY_PATH` (LNX-031) work in every build.
- **Platform:** both.
- **Acceptance:** Given a release build with all of them set, then nothing changes and the normal data folder is used. Given a developer build with `HOLM_DATA=<empty folder>` and `HOLM_DEV_TOP=300`, then it runs 300 px lower beside the installed Holm and no file in the real data folder changes.
- **Old behaviour:** A `HOLM_DEV_WEATHER` with three parts that are not numbers caused an error.
- **Status:** `unnecessary?` (not for users; `HOLM_DATA` and `HOLM_DEV_TOP` are worth keeping for development)
- **Source:** P2T-003 (E-017 to E-022); `analysis/settings.md` SET-001 and *Environment variables*

### SET-029 Tests never touch the user's real data
- **Behaviour:** Automated tests work only in a temporary data folder of their own. The user sees nothing of it.
- **Edge cases:** This holds from before the first test on, for all tests at once and also when they run in parallel. Servers on this computer are allowed as inboxes only in tests; the app itself refuses them (SET-015).
- **Platform:** both.
- **Acceptance:** Given a full test run on a computer with Holm data, when it ends, then no file in the real data folder was created or changed. Given the app outside a test, then an inbox server on `localhost` is refused.
- **Status:** `keep`
- **Source:** P2X-001; `LoopbackServerTests.The_tests_never_write_to_the_real_settings_folder`

### SET-030 Existing data is taken over without loss
- **Behaviour:** A user of old Holm installs the new one and finds everything as it was, without a question, an import or a new sign-in: settings, profile, friends and requests, blocked people, friend code, chats and groups with unread counts, account, authenticator codes, trophies, note, reminders, shelf, files waiting to be sent, imported designs, start page, start at sign-in.
- **Edge cases:**
  - Data of every version since 1.5.1 counts, not only of 2.10.1. For older data see SET-006, for the Store version SET-035.
  - Linux, up to 2.10.0 without `~/.config`: the data may lie in a folder `Holm` below the place Holm was started from. It cannot be found reliably and is not searched for.
  - Whatever cannot be taken over stays where it is, and the user is told what it is; the rest is taken over. If a file cannot be opened or read, no backup is possible: everything readable is shown, and nothing is saved until the file can be read.
  - Friends notice nothing: same friend code, same inbox, no new friend request. Messages that arrived while Holm was closed are delivered once.
  - Computers that still run old Holm on the same account keep working beside it.
  - GIFs already downloaded are only a cache and may be fetched again.
  - An old Holm that is still running on the folder: SET-007.
- **Platform:** both.
- **Acceptance:**
  - Given a complete data folder written by 2.10.1 on each system, when the new Holm starts, then every item of the list above equals what 2.10.1 showed.
  - Given that folder, then the public key, the inbox and the safety numbers of all friends are the same.
  - Given a friend with old Holm, when either writes after the take-over, then the other gets the message without adding anybody again.
  - Given a folder in which only `chats.json` is damaged, then everything else is there, the damaged file is unchanged, and the user is told.
- **Status:** `keep` (new requirement)
- **Source:** owner requirement; order of steps and formats: `analysis/settings.md` *Order for taking over an existing user*

### SET-031 A backup before the first write
- **Behaviour:** Before the new Holm writes anything into an existing data folder of old Holm, it makes a complete copy of the data files and checks it. Only then does it save for the first time. The user can find out where the copy is.
- **Edge cases:**
  - Included: all *data files* as listed at the top, plus kept copies of earlier failed loads. Not included: logs, temp files, downloaded GIFs.
  - The copy cannot be made or does not match (disk full, no rights): Holm writes nothing to the old files, tells the user and tries again later.
  - The copy is as private as the original (0600 and 0700 on Linux); what is sealed stays sealed.
  - A second start never overwrites the first backup, also when the first start was stopped in the middle; an incomplete copy is never taken for a complete one.
  - Whoever goes back to old Holm by hand and later comes to the new one again gets another complete copy beside the first, because old Holm has written meanwhile. If nothing has changed, the copy that is there counts. An old Holm that never saved `settings.json` leaves no sign of a change, so no second copy is made.
  - A new user without data gets no backup.
- **Platform:** both.
- **Acceptance:**
  - Given a data folder of 2.10.1, when the new Holm has started and saved something, then the backup holds every data file byte for byte as it was before the start.
  - Given no space for the copy, when Holm runs and quits, then all data files are byte-identical and the user was told.
  - Given Holm is killed while copying, when it starts again, then a complete backup exists before the first write.
  - Given the backup is put back into the data folder, when 2.10.1 starts, then it shows the state from before the take-over.
  - Given a take-over, then a week with 2.10.1 put back by hand, when the new Holm starts again, then a second backup holds the files of that week byte for byte before the first write, and the first backup is unchanged.
- **Status:** `keep` (new requirement)
- **Source:** owner requirement

### SET-032 Every write is all or nothing
- **Behaviour:** Every data file is replaced in one step: at any moment, also after a crash, a kill or a power cut, the file on disk is either the complete old or the complete new version.
- **Edge cases:** The new content is really on the disk before it replaces the old one. A failed write leaves the old file as it is. A link in place of the file is not written through. Half-written helper files of an interrupted write (`<name>.<12 hex digits>.tmp`, also in `designs` and `gifs`; in the Linux autostart folder, which other programs share, only `holm.desktop.<12 hex digits>.tmp`; `achievements.json.tmp`; `.secret-<16 hex digits>.tmp`), also those of old Holm, are removed at a later start and are never taken for data. The new file is private from the first byte.
- **Platform:** both.
- **Acceptance:**
  - Given a save in progress for each data file, when the process is killed at any point, then the file is complete and can be read, and after the next start no helper file is left.
  - Given a full disk, when a save fails, then the old file is byte-identical.
  - Given a power cut (simulated) right after a save, then the file is the old or the new version, never empty.
- **Old behaviour:** Replaced in one step, but never forced to the disk, so a power cut could leave an empty or older file. Helper files stayed for ever. `achievements.json` used one fixed helper name and was not made private at once.
- **Status:** `keep, fix` (power cut, left-over files)
- **Source:** owner requirement; `analysis/settings.md` SET-003 and *Files in the data folder*; P2C C255

### SET-033 On any error the original is kept
- **Behaviour:** One rule for every data file: if Holm cannot read, open or understand it, the original stays, nothing is saved over it, nothing made from the gap is sent to the account or to friends, and the user is told in plain words which part is affected (settings, chats, codes, trophies, account). The other parts go on working.
- **Edge cases:** A passing error is tried again during the run. If the user decides to start fresh with that part, the original is first set aside under a new name; copies set aside earlier are never overwritten or deleted by Holm. If it cannot be set aside, Holm does not start fresh. A newer format that this version does not know counts as "cannot understand".
- **Platform:** both.
- **Acceptance:**
  - Given each data file in turn is locked, unreadable (rights), cut off, empty or random bytes, when Holm runs for 10 minutes with use and quits, then the original bytes still exist and the user was told once per part, not at every try.
  - Given a signed-in user with an unreadable friends list or trophies file, when a sync is due, then nothing is removed or reset in the account or on the other computers.
  - Given the file becomes readable during the run, then its content is used and new changes are not lost.
- **Old behaviour:** Each file had its own rule, and each could lose data: SET-002, SET-014, SET-016, SET-017.
- **Status:** `keep` (new requirement)
- **Source:** owner requirement; `analysis/settings.md` *Verification* (a) to (c); CRY-004, CRY-021, CHT-009

### SET-034 Going back to the old version still works
- **Behaviour:** Old Holm updates itself to the new one and, if the new program ends within its first 5 s, puts the old program back and starts it. The old Holm must then find its data unchanged and readable. So during its first start the new Holm leaves all old data files as they are until it has clearly started well, and it never ends by itself in the first 6 s (UPD-027: the old updater waits 5 s, the sixth is a margin).
- **Edge cases:**
  - The old updater restores only the program, never the data folder. It looks only at whether the process is still running after 5 s; every exit counts as failure, also a proper one ("already running", a restart, a message that is closed). A crash after that is not rolled back by itself.
  - Messages from friends that arrive in those seconds are not lost: after the rollback the old Holm gets them (the note up to where the inbox was read is not moved forward in the old files).
  - Everything that changes files by itself at a first start waits until then, and until the backup exists: tidying (SET-015), moving waiting files (SET-021), encrypting plain chats (SET-016), writing `Design` if so decided (DSN-003), removing helper files (SET-032).
  - Nothing is sent in that time that the user's other computers or friends with old Holm could not read, and nothing is deleted in the account.
  - The sign-in entry and the lock file stay usable for the old Holm.
  - Later, by hand: if the user puts back 2.10.1 after days of use, the old files must still be readable for it (names, types and forms of the table below), or the backup of SET-031 must bring back the state from before. Members the old Holm does not know are lost there at its first save, so no data may depend on them. The new Holm adds just one to `settings.json`, `Holm3` with its version, for this very reason: if it is missing, an old Holm has written last, and the next start of the new one is a take-over again (SET-031).
- **Platform:** Windows for the automatic rollback (Linux only opens the release page); going back by hand on both.
- **Acceptance:**
  - Given a data folder of 2.10.1 and a new Holm that is made to end after 1, 3 and 4.9 s, when the old updater has put 2.10.1 back, then every old data file is byte-identical and 2.10.1 shows the same settings, friends, chats, codes and sign-in.
  - Given a friend wrote during those seconds, then the message shows in the restored 2.10.1.
  - Given another Holm holds the lock when the updater starts the new one, then the new process is still alive after 6 s.
- **Status:** `decide` (how long going back by hand must work without the backup)
- **Source:** owner requirement; `analysis/updates.md` conditions S2, S5 and section C, points 6 and 7

### SET-035 Data of the Microsoft Store version
- **Behaviour:** A user of the Store version keeps settings, friends and chats when the Store version becomes the new Holm. If someone moves from the Store version to the portable one, Holm finds the Store version's data and offers to take it over.
- **Edge cases:** Windows may keep the Store version's data in a place of its own (`%LOCALAPPDATA%\Packages\HolmTeam.HolmforWindows_2jmhnt2pkv2gj\LocalCache\Roaming\Holm`) instead of `%APPDATA%\Holm`, depending on whether the normal folder existed before; both places must be looked at. If both hold data, the user is asked which to use; the other is first kept as a checked backup, so nothing is mixed or lost. The Store version 2.4.2 has a plain `chats.json` (read and then encrypted, SET-016). The two versions do not run side by side (SET-007). The Store version starts at sign-in through its own startup task (SET-008) and is updated by the Store, so there is no rollback by the old updater.
- **Platform:** Windows.
- **Acceptance:** Given an installed Store version 2.4.2 with friends and chats, when it is updated to the new Holm, then both are there. Given Store data and no portable data, when the portable Holm starts for the first time, then it offers the take-over and leaves the Store data unchanged.
- **Old behaviour:** Two separate Holms without a word about it.
- **Status:** `decide` (the place is not proven; whether portable takes over from Store)
- **Source:** `analysis/settings.md` *Unknowns* (Microsoft Store users), SET-007, *chats.json*; `analysis/overlay.md` *Compatibility contract*

## All settings

Every member of `settings.json` in 2.10.1, in the order in which it is stored. Every name here must be read, and kept for going back (SET-034). *Synced*: `yes` = one of the 76 settings of SET-018; `own part` = travels in the account's profile, friends or identity part; empty = stays on this computer. `?` = may be `null`. The type `list` is a JSON array. *See*: the features that use it.

| Name in the file | Type | Default | Synced | Meaning | See |
|---|---|---|---|---|---|
| `Language` | text | `"system"` |  | UI language | OVL-044, SET-027 |
| `Animations` | bool | true | yes | motion | OVL-019, OVL-040, MED-008, AI-011, DSN-020, DSN-026, CHT-022, TLB-013 |
| `WinterSidebarHat` | bool | true |  | Santa hat on the window's icon | DSN-030 |
| `WinterFeatures` | whole number | 65519 |  | winter effects | DSN-025 |
| `WinterSleighSeen` | date? | null |  | day the sleigh was shown | DSN-028 |
| `Bounce` | bool | true | yes | springs overshoot | OVL-019 |
| `BounceLevel` | number | 1 | yes | strength: 0.5, 1 or 1.5 | OVL-019 |
| `Jelly` | bool | false |  | joke wobble | OVL-020, HUB-012, DSN-032 |
| `ShowVerity` | bool | false | yes | the pet | DSN-016 |
| `VerityInClosedNotch` | bool | false | yes | pet in the closed notch | DSN-019 |
| `VerityFedAt` | date and time? | null |  | last treat, **local** time | DSN-017, DSN-021 |
| `ReactiveEqualizer` | bool | true | yes | bars follow the sound | MED-008 |
| `MiniIdle` | bool | false | yes | small pill when idle | OVL-009 |
| `Draggable` | bool | false | yes | notch can be dragged | OVL-006 |
| `NotchPosition` | number? | null |  | place along the top edge as a fraction of the width; `null` = middle | OVL-004 |
| `HideOverBrowsers` | bool | false | yes | shrink over maximized browsers | OVL-010 |
| `MediaControls` | bool | true | yes | player, call pause, sleep | MED-001, MED-009, MED-024 |
| `CheckForUpdatesAutomatically` | bool | true | yes | update check | UPD-001 |
| `Monitor` | text? | null |  | display name or `X,Y`; null = main | OVL-005 |
| `Ai` | text? | `"claude"` | yes | `claude`, `gemini`, `chatgpt`, `custom`, null = no button | AI-015 |
| `AiPath` | text? | null |  | program for `custom` | AI-015 |
| `TeamsMessages` | bool | true | yes | message pop-outs (called *Messages* in Settings and the account) | NTF-002, NTF-008, SET-005 |
| `MutedApps` | list of text | [] | yes | messengers switched off | NTF-008 |
| `ReadToasts` | list of objects | [] |  | system messages already read, the 256 newest (Windows) | NTF-007 |
| `QuietHours` | bool | false | yes | quiet hours on | NTF-011 |
| `MutePopOuts` | bool | false |  | no pop-outs until switched off | NTF-010 |
| `QuietFrom` | text | `"22:00"` | yes | quiet hours: start | NTF-011 |
| `QuietUntil` | text | `"07:00"` | yes | quiet hours: end | NTF-011 |
| `QuietVips` | list of text | [] | yes | `app:<key>` or `who:<name>` | NTF-011 |
| `Downloads` | bool | true | yes | downloads in the notch | NTF-012 |
| `Vpn` | bool | true | yes | VPN lock | NTF-019 |
| `Privacy` | bool | true | yes | mic and camera dot | NTF-014 |
| `Calls` | bool | true | yes | call duration | CAL-026 |
| `PauseForCalls` | bool | true | yes | pause music in calls | CAL-027, MED-025 |
| `Shelf` | list of text | [] |  | paths on the shelf, oldest first | TLA-028, TLA-029 |
| `Screenshots` | bool | true | yes | screenshot pop-out | TLB-008, TLB-009 |
| `ScreenshotText` | bool | true | yes | "Copy text" | TLB-010 |
| `SleepTimer` | bool | true | yes | sleep timer button | MED-024 |
| `Notes` | bool | true | yes | notes tool | TLA-003 |
| `NoteText` | text | `""` |  | the note | TLA-003, TLA-032 |
| `Reminders` | bool | true | yes | reminders tool | TLA-024, TLA-025 |
| `ReminderList` | list of objects | [] |  | waiting reminders | TLA-025, TLA-026 |
| `Calculator` | bool | true | yes | calculator tool | TLA-013 |
| `CalculatorKeypad` | bool | false | yes | keypad layout | TLA-014 |
| `CalculatorScientific` | bool | false | yes | more keys | TLA-015 |
| `WebSearch` | bool | true | yes | search tool | TLB-027 |
| `SearchEngine` | text | `"google"` | yes | `google`, `duckduckgo`, `bing`, `ecosia`, `brave` | TLB-027 |
| `ClipboardHistory` | bool | true | yes | record clipboard (the list is never saved) | TLA-016, TLA-020 |
| `Totp` | bool | true | yes | authenticator tool | TLB-016, TLB-019 |
| `AppVolume` | bool | true | yes | mixer tool | MED-016 |
| `ClearPasswords` | bool | true | yes | clear copied passwords after 30 s | TLB-022 |
| `ColorPicker` | bool | true | yes | color picker tool | TLA-021 |
| `Focumon` | bool | true | yes | Focumon | TLB-023 |
| `HomeSections` | list of text | [] | yes | section order; empty = usual | OVL-031, SET-019 |
| `HomeHidden` | list of text | [] | yes | hidden sections | OVL-031, SET-019 |
| `HomeSwapped` | list of text | [] | yes | sections with swapped sides | OVL-031 |
| `HomeTools` | list of text | [] | yes | tool order; empty = usual | OVL-034, SET-019 |
| `HomeHiddenTools` | list of text | [] | yes | hidden tools, also the Beam button | OVL-034 |
| `CapsLock` | bool | true | yes | Caps Lock hint | NTF-017 |
| `AllNotifications` | bool | false | yes | all apps' notifications | NTF-009 |
| `TeamsPopups` | bool | true | yes | Teams among them | NTF-009 |
| `SpotifyPopups` | bool | false | yes | Spotify among them | NTF-009 |
| `ClosedNotchMessages` | bool | true | yes | badges on the closed notch | NTF-003, OVL-007 |
| `ExpandedWidth` | number | 520 |  | open width, 420 to 820 | OVL-036 |
| `NotchOnlyPopups` | bool | false | yes | takes volume and media keys | MED-015, OVL-025, DLT-007 |
| `Dictation` | bool | false | yes | Handy | TLB-013, WIN-041 |
| `HotKey` | bool | true | yes | shortcut on | OVL-038 |
| `HotKeyCombo` | text | `"Ctrl+H"` |  | the shortcut | OVL-039 |
| `HideNotch` | bool | false |  | hidden until the shortcut | OVL-040 |
| `DiskWarning` | bool | true | yes | low disk warning | NTF-022 |
| `DiskWarned` | bool | false |  | already warned | NTF-022 |
| `UsbDrives` | bool | true | yes | USB pop-out | NTF-020 |
| `Connectivity` | bool | true | yes | connection lost | NTF-018 |
| `Weather` | bool | true | yes | weather | TLB-001, TLB-005 |
| `SkyColors` | bool | true | yes | sky glow | DSN-024 |
| `InstrumentLook` | bool | false | yes | old switch for the instrument design; used while `Design` is empty (SET-005) | DSN-003 |
| `Design` | text | `""` |  | design id, `custom-…` for imported | DSN-002, DSN-003 |
| `AccentColor` | text | `""` |  | `#RRGGBB` or empty | DSN-004 |
| `AiUsage` | bool | true | yes | AI usage | AI-001 |
| `AiRings` | bool | true | yes | usage rings | AI-011, DLT-005 |
| `ClockShowSeconds` | bool | true | yes | large clock: seconds | TLA-011 |
| `ClockShowDate` | bool | true | yes | large clock: date | TLA-011 |
| `ClockShowMedia` | bool | true | yes | large clock: music | TLA-011 |
| `ClockStyle` | text | `"light"` | yes | large clock: `light`, `bold`, `mono` | TLA-011 |
| `ClockColor` | text | `"white"` | yes | large clock: `white`, `sky`, `amber`, `cyan`, `green`, `rose` | TLA-011 |
| `WeatherAutoLocation` | bool | true | yes | use location once | TLB-004 |
| `WeatherPlace` | text? | null |  | place label | TLB-003 |
| `WeatherLatitude` | number? | null |  | place of the weather | TLB-003, TLB-005 |
| `WeatherLongitude` | number? | null |  | place of the weather | TLB-003, TLB-005 |
| `AirDrop` | bool | true | yes | sharing, friends and chat (called *Beam* in Settings and the account) | BEA-001 |
| `Relay` | text? | null |  | own relay `host:port`; file only | BEA-024 |
| `AchievementPopups` | bool | true | yes | trophies pop out | HUB-025 |
| `ShareActivity` | bool | true | yes | tell friends what runs | FRD-014, HUB-026 |
| `ChatPopups` | bool | true | yes | chat pop-outs | CHT-027, CHT-028 |
| `QuickReactions` | list of text | ❤️ 😂 😮 😢 😡 👍 | yes | reaction bar in the chat | CHT-019 |
| `RecentGifs` | list of text | [] |  | GIF links used lately, newest first, at most 24 | CHT-020 |
| `GifSearchKey` | text? | null |  | own GIPHY key, **plain text** | CHT-021 |
| `Waves` | bool | true | yes | friends' waves | HUB-028 |
| `SendFolders` | bool | true | yes | folders as ZIP | BEA-016 |
| `BeamText` | bool | true | yes | beam text | BEA-017, BEA-018 |
| `SendLater` | bool | true | yes | queue for offline friends | BEA-019, CHT-034 |
| `SendQueue` | list of objects | [] |  | the queue | SET-021, CHT-034 |
| `CollapsedScale` | number | 1 |  | closed size, 0.7 to 1.5 | OVL-036 |
| `ExpandedScale` | number | 1 |  | open size, 0.7 to 1.5 | OVL-036 |
| `Scale` | number? | null |  | former shared size; read only, never written | SET-005, OVL-036 |
| `ProfileName` | text? | null | own part | null = system account name | FRD-016 |
| `ProfileStatus` | text? | null | own part | status line | FRD-016 |
| `ProfileColor` | text? | null | own part | `#RRGGBB` | FRD-016 |
| `ProfilePicture` | text? | null | own part | small JPEG, base64 | FRD-016 |
| `Friends` | list of objects | [] | own part | friend cards | FRD-012, FRD-016 |
| `FriendsTopic` | text? | null | own part | own inbox | CRY-001 |
| `FriendsKey` | text? | null | own part | sealed private key | CRY-001, CRY-002 |
| `FriendsServer` | text? | null | own part | own inbox server, travels with the identity; file only | FRD-009 |
| `FriendsSince` | whole number? | null |  | how far the inbox was read (ntfy) | FRD-008, FRD-011 |
| `FriendsRelay` | bool | false |  | inbox is on Holm's relay | FRD-010 |
| `AllowLegacyNtfy` | bool | false |  | also reach old friends over ntfy; file only | FRD-011 |
| `BlockedKeys` | list of text | [] |  | blocked public keys | CRY-025 |
| `FriendsRelaySince` | whole number? | null |  | the same for the relay | FRD-008 |
| `FriendsSeen` | list of text | [] |  | handled note ids | FRD-012, SET-015 |
| `FriendsSeenTimes` | list of whole numbers | [] |  | their times (Unix seconds), in the same order | FRD-012, SET-015 |
| `DeviceId` | text? | null |  | this computer among the account's devices; must stay unique | FRD-019 |
| `FriendInvites` | list of objects | [] |  | own invite codes | FRD-002 |
| `PendingFriendRequests` | list of objects | [] |  | sent requests | FRD-003, FRD-005 |
| `IncomingFriendRequests` | list of objects | [] |  | received requests, 32 newest | FRD-005 |
| `AccountOffered` | bool | false |  | sign-in was offered once by itself | ACC-002 |
| `AccountHidden` | bool | false |  | sign-in card closed | ACC-001 |
| `Lyrics` | bool | false | yes | synced lyrics | MED-022 |
| `SettingsLockEnabled` | bool | false |  | settings lock | HUB-010, SET-012 |
| `SettingsLockHash` | text? | null |  | lock hash | HUB-010, SET-012 |

Notes to the table:
- `WinterFeatures` is a number made of bits: 0 snowfall, 1 snow trim, 2 local weather, 3 lights, 4 unused, 5 Verity's hat, 6 paw prints, 7 snowball, 8 village, 9 New Year countdown, 10 midnight sparkle, 11 sleigh, 12 media colours, 13 frosted progress, 14 Beam ribbon, 15 timer candle. 65519 = all but bit 4.
- Tool names: `notes reminders calculator search chats totp clipboard mixer ai color beam settings`; section names: `tools main today live shelf status`. Only `tools today status` can be hidden, only `main today status` can swap sides.
- `Relay`, `FriendsServer` and `AllowLegacyNtfy` have no switch; they can only be set in the file (BEA-024, FRD-009, FRD-011).
- The fields inside `Friends`, `FriendInvites`, the two request lists, `SendQueue`, `ReminderList` and `ReadToasts` are in `analysis/settings.md`, *Objects inside settings.json*.
- Not in the file: start at sign-in (SET-008), and the clipboard history, which is never saved.

## Cross-area behaviour
- Updater → data: an update restores only the program; what the first seconds may change is SET-034 (UPD-007 and the conditions S1 to S6 in `analysis/updates.md`).
- Update start while another Holm holds the lock: waking the other one and ending at once would count as a failed update (SET-007, SET-034, UPD-007).
- Second start opens Settings: OVL-042. Restart after design or language: OVL-043.
- Settings window, Apply, Reset, lock screen: HUB-006, HUB-010, HUB-011 to HUB-018 (labels and effects of every switch).
- What a synced setting does on the other computer: ACC-012, P2T-001. One sentence there does not hold: another computer's `Ai` = `custom` is never applied, so the AI button does not disappear because of it (SET-018).
- Identity → chats: a new or adopted identity encrypts the chats again (CHT-009, ACC-016, ACC-017, SET-016).
- Failed load → account: no sync (SET-002, SET-033, ACC-009, ACC-015).
- Own-device heartbeat: with an identity the old Holm wrote the whole `settings.json` every 4 min while idle, only for its own message id (P2T-002, FRD-019); SET-003 asks for no write without a change.
- `MediaControls` off also ends the sleep timer (HUB-018) and forgets a call pause (MED-025, CAL-027).
- Any of `ClipboardHistory`, `ClearPasswords`, `Beam`, `Screenshots`, `Totp` on: the clipboard is watched; history off alone does not stop the reading (P2F seam 5, TLA-016).
- Error codes appear in the cards of Beam, streams and calls: BEA-023, CAL-005, CAL-023.
- Start at sign-in: UPD-011, UPD-012. Version number of the rewrite must be higher than 2.10.1: UPD-014, DLT-013.
- What a log may contain: OVL-048, P2C-017. What self-test pictures may show: OVL-046, P2C-012.
- Files of other programs that Holm only reads (Cursor, Copilot, Claude and others): AI area, DLT-001 to DLT-004.

## Owner decisions
| ID | Question | Options | Planner's default |
|---|---|---|---|
| SET-001 | The Holm folder, or only `settings.json` in it, is a link to another place (some people do this to keep settings on another drive). What should Holm do? | (a) say so and save nothing; (b) use the linked folder if it belongs to the same user | (a): safe, and no longer silent |
| SET-002 | Holm cannot read its settings. May it still run? | (a) show the notch with standard settings, tell the user, save and sync nothing until it is solved; (b) show only the message | (a) |
| SET-002 | Only the list of files on the shelf is damaged. What then? | (a) leave out what cannot be read, keep a copy of the file, everything else works; (b) treat it like damaged notes: save nothing until the user decides; (c) as before: all settings at their defaults | (a): the files themselves are not touched |
| SET-003 | If saving fails again and again, should Holm say so? | (a) one message; (b) only write it to the log, as before | (a) |
| SET-004 | Should the picture test also leave authenticator codes and the Linux sign-in entry alone? | (a) yes; (b) leave as it was | (a) |
| SET-006 | Do people still matter who come straight from a version before 1.5.1, when the app was called WinNotch? | (a) no, drop it; (b) yes, take their settings over at the first start | (a) drop: nobody has been taken over since 1.13.0. Low cost if you want (b) |
| SET-007 | Holm cannot tell whether another Holm is running, for example because the disk is full. Start or quit? | (a) start and report the problem; (b) quit with a message | (a) |
| SET-007 | If Holm runs without knowing whether another one is running: may it save? Two Holms that save the same files overwrite each other. | (a) no, it saves and syncs nothing until it has the lock, and says so; (b) yes, as before (2.10.1 started and saved when it had no rights for the lock file) | (a) |
| SET-008 | "Start at sign-in" cannot be switched on (blocked by the system). | (a) switch goes back and Holm says so; (b) silent, as before | (a) |
| SET-012 | Someone forgets the password of the settings lock. | (a) Holm itself offers no way back, but its page explains one (take the lock out of `settings.json`); (b) the computer's own sign-in unlocks it; (c) no hint, as before | (a) |
| SET-013 | Linux: the key file is gone, but protected data is there. | (a) say so and make a new key only after the user agrees; (b) make a new one silently, as before | (a) |
| SET-014 | The friend identity cannot be opened. | (a) keep it, explain, and make a new one only if the user agrees; (b) replace it silently, as before | (a) |
| SET-016 | The chat file cannot be read. | (a) keep the file, tell the user, go on with an empty list that never overwrites it; (b) as before | (a) |
| SET-017 | The same for sign-in, authenticator codes and trophies. | (a) keep, tell, never overwrite; (b) as before | (a) |
| SET-021 | Should waiting files be left alone when the settings could not be read? | (a) yes; (b) clean up as before (deletes them) | (a) |
| SET-022 | Log files grow without end and can hold friends' names and file paths. | (a) limit the size and leave names out; (b) limit the size only; (c) as before | Decided by the planner: (a). Users send these files in, so names would leave the computer (same decision as OVL-048) |
| SET-023 | Some error codes named the wrong cause, for example "the other side didn't come" (`HM-R02`) when a running transfer stood still for 30 s. Correct them? Also decides BEA-023. | (a) yes, codes keep their meaning, and the standstill becomes `HM-R03` (connection lost); (b) leave | (a) |
| SET-024 | Use one strict check for dangerous files, whatever way they arrive? | (a) yes; (b) as before | (a) |
| SET-028 | Which developer switches should the new Holm have? | (a) own data folder and lower notch only; (b) all; (c) none | (a), plus stream or call to oneself if CAL-028 is kept |
| SET-032 | Force every save onto the disk, so a power cut cannot empty a file, and remove left-over helper files? | (a) yes; (b) as before | (a) |
| SET-034 | How long must going back to 2.10.1 by hand work? | (a) always, with all current data: the new Holm keeps the old file formats; (b) with the state from before the update, through the backup; (c) only in the first seconds, by the updater | (a) until the first new version that needs another format, then (b). The first seconds are guaranteed in every case |
| SET-035 | Users of the Microsoft Store version: will there be a new Store version, and should the portable one offer to take over Store data? | (a) both; (b) only the Store version keeps its own data; (c) neither | (a), once the place of the data was checked on an installed Store version |

Details of the owner's requirements that the planner has set and the owner may change: the backup of SET-031 stays until the user deletes it, and it is one full copy, not a series. "Start fresh" always needs a click (SET-033).

## Not carried over
- Writing `Scale`: only read, for old files (SET-005).
- A switch for `InstrumentLook`: gone since 1.14.0; the value is still read and synced (SET-005, DSN-003).
- The former member `Verity`: ignored on purpose. It is the only member a release ever wrote that 2.10.1 no longer knows. The phone app was removed in 2.4.0.
- `settings.json.corrupt`, `chats.json.corrupt`, `achievements.json.corrupt`, `totp.json.unreadable` as the single, overwritten copy: replaced by SET-033. Existing ones are kept and backed up.
- Reading the settings three times at start: an internal detail without effect once nothing is overwritten.
- The usage counter that the website's privacy page describes, with a switch in *Calls and privacy*: it never existed in the app, and there is no setting for it (P2F-010; whether to correct the page is decided with SRV-033).
- The former single-instance signal of versions up to 1.12.x: not offered by the new Holm; only the case that such a version is running is covered (SET-007).
- The folder in which the old one-file program unpacks its libraries (`.net` in the temp or home folder): not needed any more; the old left-overs belong to UPD.
- The build value `BENCH`: only opened `HOLM_DATA`, set by no build.
- `HOLM_RELAY_URL`: used by old tests only.
