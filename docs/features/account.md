# Account, sync, vault, Firebase (ACC)

A Holm account is optional. Whoever signs in with an email address and a password on several computers has the same settings, profile, trophies, friends and friend code on all of them. Everything is encrypted on the computer before it is sent; the account service (Google Firebase) stores sealed data it cannot read. Without an account Holm does everything else the same. The account card is on the *Profile* page of the Holm window.

Features: 25 (6 from the second pass and the verification sections). Owner decisions: 25 (23 questions, 2 checks).

Words used here: a **section** is one of the five sealed parts of an account: `identity`, `friends`, `profile`, `settings`, `achievements`. The **vault** is the account's random data key, sealed with a key made from the password. A **stamp** is the time of a change, noted when the change is made, not when it is sent. "Old Holm" is any version up to 2.10.1, which can be signed in to the same account on another computer.

## Features

### ACC-001 Account card
- **Behaviour:** The card stands under the profile editor on the *Profile* page and has four forms: signed out (the form, title "Your Holm, on every computer"), folded to one line ("Holm account: keep your settings and friends on every computer." with *Sign in…*), signed in (email, state, *Sync now*, *Sign out*, *Delete account…*, and what the account keeps), and "The Holm account isn't part of this build.". The cross on the form folds the card, also after a restart (`AccountHidden`, default `false`); *Sign in…* unfolds it.
- **Edge cases:** The offer at the first start (ACC-002) always shows the whole form; its cross means *Not now* and closes the window without folding the card. A build without the account service's details, a self-test and an automated test never contact the service. Closing the window stops a sign-in that is still running.
- **Platform:** both.
- **Acceptance:**
  - Given a signed-out user, when they press the cross, then only the one line shows, also after a restart; when they press *Sign in…*, then the form is back.
  - Given a build without the service's details, then the card says so and no request is made.
- **Status:** `keep`
- **Source:** `analysis/account.md ACC-001`; P2C C239; P2S T002 to T004, T010; P2T S-126, E-028

### ACC-002 Offer at the first start
- **Behaviour:** Once, 4 s after the first start, the Holm window opens by itself on the *Profile* page with the form and *Not now*. `AccountOffered` (default `false`) is set just before; the offer never comes back by itself.
- **Edge cases:** Not shown when the user is signed in, when the build has no account service, or when the settings could not be loaded (SET-002). A user of old Holm has already had the offer and does not get it again.
- **Platform:** both.
- **Acceptance:**
  - Given a fresh start, when 4 s have passed, then the offer opens; after a restart it does not.
  - Given settings from 2.10.1 with `AccountOffered` = `true`, then no window opens.
- **Status:** `decide` (may Holm open a window by itself at the first start?)
- **Source:** `analysis/account.md ACC-002`; P2C C235; P2S T004; P2T S-125

### ACC-003 Privacy statement and consent
- **Behaviour:** Below the form: five short lines about what the account keeps, and *Read all* / *Show less* for the full statement. The box "I have read what the account keeps (below) and agree" is needed for creating an account and for signing in. The statement is true and complete: which data goes into the account, what the service can see (email address, sign-in secret, IP address, when the user syncs, size of the sealed parts), what stays here, where the data is stored, and that a forgotten password cannot be reset.
- **Edge cases:** Box not ticked: "Tick the box once you've read what the account keeps." The statement names the synced settings that say something about the user: muted apps, the people allowed through quiet hours, and which AI app is chosen (a program picked by hand stays here).
- **Platform:** both.
- **Acceptance:**
  - Given the box is not ticked, when *Create account* or *Sign in* is pressed, then the message shows and no request is sent.
  - Given the list of synced settings (ACC-011), when it is compared with the statement, then nothing listed as "stays on this computer" is synced.
  - Given the website's privacy page, then it describes the account too.
- **Old behaviour:** The statement said that "your AI app" stays on this computer, but the choice (`Ai`) is synced. The website's privacy page does not mention the account or Firebase.
- **Status:** `keep, fix` (a wrong sentence in the statement; the website's page is silent)
- **Source:** `analysis/account.md ACC-003` and *Network endpoints* (*Privacy texts*); P2S T001, T006, T010; P2C C236

### ACC-004 Create an account
- **Behaviour:** Email, password, password again, consent, *Create account*. Holm makes two keys from the password: one signs in at the service, the other opens the vault and never leaves the computer. The password itself is never sent. Holm creates the account, stores the vault, puts this computer's data into the account and shows the email and "Synced …".
- **Edge cases:**
  - Checked in this order before anything is sent: email with `@` and at least 5 characters ("Type your email address."), password of at least 10 characters ("The password needs at least 10 characters."), both passwords equal ("The two passwords aren't the same."), consent (ACC-003). While it runs the buttons are off and "Creating your account…" shows.
  - Email in use: "There is already a Holm account with this email. Sign in instead."
  - Connection lost after the account was made but before the vault was stored: signing in later completes it (ACC-005).
  - The vault counts as stored only when the service has confirmed it. If not, Holm reads the account again and uses the vault that is there; it never goes on with a key the account does not hold.
  - An error of any kind, also when this computer cannot protect the keys, ends in a message on the form.
  - The email is brought into one form before anything is made from it, exactly as old Holm does it: spaces around it are removed, letters with accents are composed (Unicode NFC), then every letter is put into lower case one by one: `İ` stays `İ`, and a capital sigma becomes `σ` also at the end of a word. This form goes into the keys and to the service. Any other rule gives other keys and nobody could sign in (CRY-031).
  - The password is composed the same way (NFC) and otherwise used as typed; spaces around it count. The 10 characters are counted as old Holm counts them: UTF-16 units of the typed text, so most emoji count as two.
- **Platform:** both.
- **Acceptance:**
  - Given a new email, when an account is created, then the account holds a vault and the sections (`identity` only if this computer has one), and the password appears in no request.
  - Given the service refuses to store the vault, when an account is created, then no section is written, the user reads why, and is not shown as signed in.
  - Given an account created by the new Holm, when 2.10.1 signs in to it, then all sections open.
  - Given the emails ` Lena@Example.com `, one with `İ`, one with a capital sigma at the end of a word and one with a decomposed `é`, then old and new Holm make the same two keys and send the same address.
- **Old behaviour:** The answer to storing the vault was ignored, so Holm could go on with a key nobody else can get. Errors outside the service's own were not caught by the form.
- **Status:** `keep, fix` (ignored result of the vault write; uncaught errors)
- **Source:** `analysis/account.md ACC-004`, contract *Key derivation*; CRY-031; P2S T005, T007; `AccountOnlineTests.Two_pcs_share_settings_profile_achievements_friends_and_identity`, `AccountVaultTests.Firebase_gets_a_sign_in_secret_not_the_password`

### ACC-005 Sign in on another computer
- **Behaviour:** Email, password, consent, *Sign in*. Holm opens the vault and brings account and computer together: the account's settings and profile win over this computer's at this first sync, friends and trophies are united.
- **Edge cases:**
  - Upper case and spaces around the email do not matter. The email and password rules are those of ACC-004, letter for letter. A password with umlauts works however the system composes them. The minimum of 10 characters applies here too, counted the same way, so every password old Holm accepted is accepted here.
  - Wrong email or password: "The email or the password is wrong.", nothing is stored. The vault cannot be opened: "The account's data can't be opened with this password."
  - Account without a vault (interrupted creation): Holm makes one. If two computers do this at the same time, the first wins and the second takes the stored one. The service may answer the second either with "changed meanwhile" or with "refused"; both lead to reading again.
  - Account without a vault but with sections (interrupted deletion, ACC-007): nobody can open these sections by signing in. Holm says so and asks before it starts the account afresh.
  - What was changed here while signed out loses against the account's settings and profile.
  - The keys made from the password are wiped from memory as soon as they are no longer needed.
- **Platform:** both.
- **Acceptance:**
  - Given an account made by 2.10.1, when the new Holm signs in with the same email and password, with composed and with decomposed umlauts, then all five sections open.
  - Given an account made by 2.10.1 with the password `😀😀😀😀😀` (10 units), when the new Holm signs in, then it is accepted.
  - Given a wrong password, then the message shows and no sign-in is saved.
  - Given two computers that sign in at once to an account without a vault, when both have synced, then both open every section.
- **Old behaviour:** As in ACC-004 the result of storing the vault was ignored; the losing computer went on with its own key. An account with sections but no vault got a new vault, and every sync then failed.
- **Status:** `keep, fix` (ignored result of the vault write; leftovers of a deletion)
- **Source:** `analysis/account.md ACC-005`, contract; CRY-031; P2S T005, T007; P2X additions (ACC-005: keys wiped); `AccountVaultTests` (all), `AccountOnlineTests.After_a_restart_it_stays_signed_in_and_without_internet_it_says_so`, `ClientPlatformSecurityTests.AccountKeys_Dispose_zeroes_VaultKey_and_FirebaseClient_validates_paths`

### ACC-006 Sign out
- **Behaviour:** After "Sign out?" ("Sync stops here. Local and account data stay saved.") Holm stops syncing, forgets the keys and deletes `account.json`. Settings, friends, friend code and trophies stay on this computer, the account's data stays in the account.
- **Edge cases:** A sync that is running writes nothing more to the account and changes nothing more on this computer, and "Syncing…" does not stay. The service is not told, so other computers stay signed in. If `account.json` cannot be deleted, the user is told and Holm does not come back signed in after a restart. It remembers which file that was: a later sign-in, also one made with an old Holm, is not touched. The friend code taken from the account stays; signing in to a different account takes it there if that account has none, otherwise ACC-016 decides. The memory of the last sync goes with `account.json`, so the next sign-in is a first sync (ACC-005, ACC-015).
- **Platform:** both.
- **Acceptance:**
  - Given a signed-in computer, when the user signs out, then `account.json` is gone, settings and friends are unchanged and no more requests are made.
  - Given a sync in progress, when the user signs out, then no further section is written.
  - Given a sync that has read the account but not yet applied it, when the user signs out, then no setting, friend or profile changes here afterwards.
  - Given `account.json` is locked by another program, when the user signs out, then after a restart the user is signed out.
- **Old behaviour:** A failed deletion of the file was only logged; the next start was signed in again. A sync that had already read the account still applied it here after the sign-out.
- **Status:** `keep, fix` (sign-out that silently does not last)
- **Source:** `analysis/account.md ACC-006`; P2C C306; P2S T009; old code `Holm.Core/Account/AccountService.cs:213-225`

### ACC-007 Delete the account
- **Behaviour:** After "Delete your Holm account?" ("Permanently deletes the account. Each device keeps its local data.") Holm deletes all sections, the vault and the sign-in itself, then signs out here. The data on this computer stays.
- **Edge cases:**
  - **Proposal, not old behaviour (see *Owner decisions*):** Holm asks for the password, signs in afresh to make sure that the service will accept the deletion, and only then deletes anything. Everything below holds with or without it.
  - Parts that are already gone count as deleted.
  - Interrupted half-way: the user reads "Couldn't delete the account" with the reason. Holm remembers that a deletion is under way (in `holm3.json`, so also after a restart): it uploads nothing, and *Delete account…* can be repeated until everything is gone. Signing out, or signing in again, ends this state; it counts only for this one account.
  - Other computers: a sync first checks that the account still has its vault. Without one it writes nothing, and says that the account no longer exists. An old Holm on another computer does not check this and can put sections back for up to an hour; nobody can read them. After an interrupted deletion ACC-005 deals with them. After a complete one they belong to an account number that no longer exists: a new account with the same address does not see them, and only the operator of the service can remove them.
- **Platform:** both.
- **Acceptance:**
  - Given an account, when it is deleted, then no document of it is left (no old Holm signed in elsewhere), signing in gives "The email or the password is wrong." and `account.json` is gone.
  - Given the connection drops after the vault was deleted, when this computer's sync is due, then nothing is uploaded; when the user repeats the deletion, then it completes.
  - Given two computers with the new Holm, when A deletes the account and B syncs within the hour, then B writes nothing.
- **Old behaviour:** If the last step failed, the vault was gone but the next sync uploaded the sections again, unreadable for everyone who signs in later. A second computer could do the same after a complete deletion. Errors other than the service's own showed nothing. Only a confirmation was asked, no password.
- **Status:** `keep, fix` (failed or raced deletion leaves unreadable sections)
- **Source:** `analysis/account.md ACC-007` and *Unknowns* (deleting with an old session); P2C C238; P2S T009, T011; `AccountOnlineTests.Two_pcs_share_settings_profile_achievements_friends_and_identity`

### ACC-008 Staying signed in
- **Behaviour:** After a restart the user is still signed in without typing the password. The sign-in and the data key are in `account.json`, sealed for this user of this computer.
- **Edge cases:**
  - The `account.json` of old Holm is taken over: no new sign-in, no question, and equal values do not count as changes (ACC-020).
  - The file cannot be read (locked, damaged): Holm retries, keeps the file and says that it cannot read the sign-in (SET-017).
  - Copied from another computer: "The account's data couldn't be opened. Sign out and in again."
  - If the service answers for a different account than the saved one, this counts as signed out.
  - If the service hands out a new sign-in token, it is stored at once, so that a restart and the old version (SET-034) stay signed in.
  - If `account.json` cannot be written, the user is told; Holm does not go on as if the sign-in or the state of the sync were saved.
  - A change old Holm had not sent yet when it was replaced counts as a change made here and goes up.
  - Email, account id and the last synced values are readable in the file; only the sign-in and the data key are sealed.
- **Platform:** both. Windows: protected by Windows for the current user. Linux: sealed with the user's own key file `secret.key`.
- **Acceptance:**
  - Given `account.json` from 2.10.1, when the new Holm starts, then the user is signed in and one sync succeeds.
  - Given 2.10.1 was closed 2 s after `ClockStyle` changed, when the new Holm starts with its files, then the change reaches the account, and no other stamp changes.
  - Given the file is locked for 2 s at the start, when it is released, then the user is signed in.
- **Old behaviour:** Any read error, also a passing one, meant "signed out" for that run without a reason. A failed write was only logged.
- **Status:** `keep, fix` (signed out without a reason)
- **Source:** `analysis/account.md ACC-008`, contract *Local secrets*; SET-017; CRY-032; `AccountOnlineTests.After_a_restart_it_stays_signed_in_and_without_internet_it_says_so`

### ACC-009 Automatic sync and "Sync now"
- **Behaviour:** Holm syncs 5 s after the start, right after signing in, every hour, 8 s after the last change to something the account keeps, and on *Sync now*. The card shows "Syncing…", the problem in red, "Synced 5 Jan, 14:30" (local time) or "Not synced yet".
- **Edge cases:** One sync at a time; a second waits and then runs. Saves of things the account does not keep start none. What a sync itself changes here starts none. After an error the next try is the next change, the next hour or the button; as long as something is unsent, any save of the settings also starts one. Each change starts the 8 s anew. A change made while a sync runs is not missed: another sync follows. A change made less than 8 s before Holm quits goes up after the next start. A new name, status, colour or picture received from a friend is such a change too, because the friends list keeps it.
- **Platform:** both.
- **Acceptance:**
  - Given a signed-in, synced Holm, when only `FriendsSince` is saved, then no sync starts within 11 s; when `ClockStyle` changes, then exactly one sync follows within 12 s.
  - Given ten changes within 5 s, then one sync follows.
  - Given a setting changes while a slow sync is writing, then a second sync sends it without another action.
  - Given a setting changes and Holm is closed 2 s later, when it starts again, then the change goes up with its first sync.
- **Status:** `keep`
- **Source:** `analysis/account.md ACC-009`; P2T T-016 and section 6 (the "every 45 s" of the analysis is an outdated comment: the regular unrelated save is the 4 min heartbeat of FRD-019); P2S T008; `AccountOnlineTests.Only_changes_to_what_the_account_keeps_start_a_sync_and_a_friend_code_clash_is_asked_once`

### ACC-010 Several computers at the same time
- **Behaviour:** A section is written only if nobody else has changed it since it was read. Otherwise Holm reads, merges and writes again, up to 4 times in a row. "Synced" shows only when everything has really arrived.
- **Edge cases:** All five are read first, then written one after another in the order identity, friends, profile, settings, achievements, so a break can leave some new and some old; repeating is harmless. A section the account does not have yet is filled from this computer. What a sync has applied here is never taken for a change by the user, also when the sync breaks off or Holm ends before the sections are written: the values and the memory of the last sync are stored so that they cannot disagree after a restart. After four collisions Holm does not say "Synced"; it tries again by itself after the usual 8 s.
- **Platform:** both.
- **Acceptance:**
  - Given two computers that each change a different setting and sync at the same time 20 times, when each has synced once more, then both have both last values and the same counters.
  - Given four collisions in a row, then the time of the last sync does not move and another try follows without the user.
  - Given Holm is killed after it applied the account's settings and friends but before it wrote its sections, when it starts again, then none of them gets a new stamp, no friend counts as added or removed, and a change made elsewhere in between wins.
- **Old behaviour:** Four collisions in a row counted as a successful sync. The memory of the sync was saved only at its end: after a break and a restart, values and friends that had come from the account were stamped as new changes of this computer and could beat newer ones, or bring back or remove a friend.
- **Status:** `keep, fix` (failure shown as success)
- **Source:** `analysis/account.md ACC-010`; `AccountOnlineTests.Two_pcs_changing_and_syncing_at_once_end_up_the_same`

### ACC-011 Settings sync
- **Behaviour:** 76 settings are the same on all computers of the account (the *Synced* column in `settings.md`, SET-018). For each setting on its own the newest change wins, by the time it was made, also if this computer was offline or Holm was restarted before it could be sent. At a computer's first sync the account wins.
- **Edge cases:**
  - Names: the account uses `Messages` and `Beam`; `settings.json` calls the same two switches `TeamsMessages` and `AirDrop`. All others have one name.
  - Stamps are Unix milliseconds of the changing computer's clock. A change made here always gets a later stamp than the one it replaces, so a computer whose clock is wrong cannot win for ever.
  - Equal stamps: all computers choose the same value, by the rule old Holm uses: if both were never changed (0), the account's; otherwise the one whose JSON text, as old Holm writes it, is larger in UTF-16 order.
  - A value this version cannot read is not used here and stays untouched in the account.
  - A setting keeps the kind of value it has in 2.10.1 (switch, number, text, list). Old Holm would keep its own value for another kind and write it over the new one with the new stamp.
  - `Ai` = `custom` (a program on this computer) is never replaced from the account, never taken over, and does not touch the account's entry.
  - Odd received values are made safe when used (SET-019).
- **Platform:** both. Settings for something this system lacks travel too.
- **Acceptance:**
  - Given account `ClockStyle` = `mono`, when a computer with defaults joins, then it has `mono`; when it then changes to `bold`, then the first computer gets `bold`.
  - Given `Messages` is switched off on Linux with old Holm, when Windows with the new Holm syncs, then `TeamsMessages` is `false` in its file.
  - Given `Ai` = `custom` on A and `gemini` on B, when both sync five times, then both keep theirs and the section is not rewritten.
  - Given the account holds a stamp from next year, when the user changes that setting here, then the change reaches the other computers.
  - Given two new Holms, A offline changes `ClockStyle` at 10:00, B changes it at 11:00 and syncs, when A is online again at 12:00, then both have B's value.
  - Given two different values with the same stamp, then old and new Holm end with the same one.
- **Old behaviour:** An unreadable value kept the local one but took the account's stamp, so it overwrote the account. Two computers of which one had `custom` rewrote the section at every sync. A computer whose clock ran ahead kept winning. A change got the time of the sync that noticed it, so an older change made offline beat a newer one; old Holms on the account still do this.
- **Status:** `keep, fix` (overwritten unknown values, endless rewriting, wrong clocks)
- **Source:** `analysis/account.md ACC-011`, contract *Synced setting names* and *Merge rules*; SET-018; `AccountSyncTests.A_new_pc_takes_the_accounts_settings_then_newer_changes_win`, `.Two_pcs_with_a_tie_agree_on_one_value`, `.A_chosen_app_on_this_pc_is_not_replaced`

### ACC-012 Synced settings take effect at once
- **Behaviour:** A setting that arrives from the account acts on this computer as if it had been switched here, without a restart: every one of the 76, not only those with a switch in the window. Exceptions for actions that need a person are in ACC-025.
- **Edge cases:**
  - One setting that fails does not stop the others.
  - `Messages`, `Weather`, `CheckForUpdatesAutomatically` switched on: reading of notifications, the forecast and the update timer start now. Switched off: they stop completely, including their timers.
  - `Ai`, `SleepTimer`, `ClockShowSeconds`, `ClockShowDate`, `ClockShowMedia`, `ClockStyle`, `ClockColor`: button, moon and an open large clock are redrawn at once.
  - `Reminders`: due reminders are checked at once. Bounce and the start page are applied after every merge.
  - Since 2.10.1 `NotchOnlyPopups` and `WeatherAutoLocation` also work on Linux, so a value chosen on Windows takes effect there: Holm takes over the volume and media keys, or looks up an approximate place if none is saved.
- **Platform:** both.
- **Acceptance:**
  - Given two signed-in computers, when `Messages`, `Weather` or `CheckForUpdatesAutomatically` is switched on at A, then after the sync B reads notifications, shows the forecast or checks for updates without a restart.
  - Given the large clock is open on B, when `ClockStyle` changes at A, then B's clock changes after the sync.
  - Given `NotchOnlyPopups` is switched on under Windows, when the Linux computer (X11) syncs, then the volume keys show only Holm's own pop-out there.
- **Old behaviour:** Settings without a switch in the window were only stored; several started after a restart or were drawn wrong until then.
- **Status:** `keep, fix` (synced switches that started only after a restart)
- **Source:** `analysis/account.md ACC-012`; P2T-001, P2T F-010; DLT-007, DLT-010 (delta table *Account sync*); P2F table *Described by at least one area*

### ACC-013 Profile sync
- **Behaviour:** Name, status, colour and picture travel together; the newest edit wins as a whole. A profile that comes from the account is passed on to friends, and people nearby see the new name.
- **Edge cases:** First sync here: the account's profile wins, even over a filled-in one. **Proposal, not old behaviour:** if the account's profile is completely empty, the filled-in one here stays and goes up, so that nothing is lost. Equal times: all computers choose the same profile, by old Holm's rule (both 0: the account's; otherwise the one with the larger fingerprint). Time and wrong clocks: as in ACC-011. Received text is cleaned (name 40, status 60 characters, an emoji counts as one), the colour must be `#RRGGBB`, the picture must be PNG, JPEG, WebP or GIF, at most 512 px per side and 64 KiB; a bad picture is not used here, the rest is taken; what was left out is not removed from the account for that reason. Discovery nearby restarts only if the name really changed.
- **Platform:** both.
- **Acceptance:**
  - Given a newer profile with an invalid picture in the account, when Holm syncs, then the name is taken and there is no picture.
  - Given two different profiles with the same time, then old and new Holm end with the same one.
  - Given a new status on A, when B syncs, then B has it and friends see it.
  - Given a profile from the account with the same name, then computers nearby do not see this one disappear and come back.
- **Old behaviour:** Discovery nearby restarted with every profile from the account, also with the same name. An account with an empty profile emptied a filled-in one at the first sync. The cleaned profile was written back, so a picture refused by one computer was gone from the account.
- **Status:** `keep, fix` (needless restart of nearby discovery)
- **Source:** `analysis/account.md ACC-013`; P2F seam 6; `AccountSyncTests.The_newer_profile_wins_and_a_new_pc_takes_the_accounts`, `ClientPlatformSecurityTests.AccountSync_validates_profile_picture_friend_key_and_server_url`

### ACC-014 Trophies sync
- **Behaviour:** For each counter the higher value counts, for each trophy the earlier time, and the later day of the streak. Trophies from another computer arrive without a pop-out, also those that follow from friends the sync brings.
- **Edge cases:** Counters are not added up: 5 songs here and 7 there give 7. Counters and trophies this version does not know are kept. The counter of friends does not go down when a friend is removed, and that alone starts no sync. The streak day is written as `yyyy-MM-dd` in the usual (Gregorian) calendar; old Holm under some languages wrote another calendar (SET-017). A received day that is not a date or lies after tomorrow is not used here and stays in the account. The times of trophies are Unix **seconds**, unlike all stamps of the account (milliseconds).
- **Platform:** both.
- **Acceptance:** Given songs 40 and 70, trophy times 500 and 300, streak days 2026-11-16 and 2026-11-17, when both computers have synced, then both have 70, 300 and 2026-11-17, and no card popped out. Given a trophy earned today by the new Holm, then old Holm shows today's date for it. Given a new computer without friends, when it signs in to an account with 5 friends, then no trophy card pops out. Given the streak day `2569-12-21` in the account, then the streak here goes on with today's date and the section is not rewritten at every sync.
- **Old behaviour:** Friends that came with a sync counted as if they had been added here, so "Better together" or "Squad" could pop out on the new computer. The counter of friends was set to the present number and raised again by the next sync. A day in another calendar won for ever.
- **Status:** `keep, fix` (pop-outs and counter after a sync; streak day in another calendar)
- **Source:** `analysis/account.md ACC-014`; HUB-025; `AccountSyncTests.Achievements_keep_the_most_progress_and_the_first_unlock`

### ACC-015 Friends list sync
- **Behaviour:** All computers have all friends. A friend removed on one computer goes on all; a friend added again later comes back on all. The latest action counts, by the time it was made.
- **Edge cases:**
  - Adding always gets a later time than the removal it follows, and the reverse, whatever the clocks say (ACC-011). Added and removed at the same time: removed. The order here stays, new friends go last.
  - For a friend who is already here only a missing picture, status or colour is filled in; name and inbox come from the friend directly. What this computer learned from the friend goes up. A mere difference between the account's entry and the one here starts no writing, otherwise two computers would replace each other's entry in turn.
  - Entries with a bad key or inbox name are skipped, unsafe servers and pictures are left out, an empty name becomes "Friend". That alone does not make Holm write the section.
  - A removal is remembered for 365 days.
  - After signing out and in again all friends of this computer count as newly added, so a friend removed elsewhere in between comes back.
  - Not synced: the verified mark, the block list, chats.
- **Platform:** both.
- **Acceptance:**
  - Given A (Lena, Max) and B (Sam), when both sync, then both have all three; when A removes Max, then B loses Max; when B adds Max again, then A has Max.
  - Given a friend entry with a damaged key in the account, then the other friends still arrive.
  - Given a friend was removed on a computer whose clock is a day ahead, when the user adds the friend again on another one, then the friend stays on both.
- **Old behaviour:** With clocks that disagreed, a friend added again disappeared at once, or a removed one came back. Two computers that knew different details of one friend rewrote the section in turn at every sync. Damaged entries were deleted from the account.
- **Status:** `decide` (a friend removed elsewhere while this computer was signed out)
- **Source:** `analysis/account.md ACC-015`; FRD-021; `AccountSyncTests.Friends_from_both_pcs_are_kept_and_a_removal_reaches_the_other`, `.A_friends_picture_from_the_other_pc_fills_in`, `ClientPlatformSecurityTests.AccountSync_validates_profile_picture_friend_key_and_server_url`

### ACC-016 One friend code on every computer
- **Behaviour:** All computers of an account use one friend code and one inbox. Checked in this order: the account has none: this computer's goes up; both are the same: nothing; this computer has none: it takes the account's; this computer's was the account's at the last sync: it takes the account's new one; this computer has no friends: it takes the account's; otherwise the user is asked (ACC-017).
- **Edge cases:**
  - An identity here that **cannot be opened** is not the same as none (CRY-004). If the account holds the same one (same inbox name), it is restored without a question. If it is a different one and this computer has friends, the user is asked.
  - Taking an identity: a damaged one is refused and nothing changes here. Incoming friend requests are cleared, missed notes are fetched (up to 7 days from Holm's relay, 12 hours from ntfy), notes already handled do not show again.
  - An unsafe, blocked or local inbox server is replaced by Holm's relay. Local means `localhost` in any spelling, 127.x.x.x and `[::1]`. If only the account's copy names a local server, it is corrected.
  - Another change of the inbox server alone does not reach the account.
  - "The account's at the last sync" means that the service has confirmed it. If two computers put up their codes at the same time, the second one is asked (if it has friends), like any computer with a different code.
  - The account has none and the one here cannot be opened: nothing goes up (CRY-004).
- **Platform:** both.
- **Acceptance:**
  - Given a computer without friends, when it signs in, then its friend code equals the other computer's.
  - Given the friend code changed on A, when B syncs, then B has the new one without a question.
  - Given an identity that cannot be opened and the same one in the account, when Holm syncs, then the friend code is as before.
  - Given two computers with friends and different codes that sync at the same moment to an account without a code, then one code goes up and the other computer asks.
- **Old behaviour:** An identity that could not be opened counted as none, so the account's replaced it without a word, even with friends here. A code counted as the account's before it was stored there, so the loser of a race took the other one without a question and without telling its friends.
- **Status:** `keep, fix` (unreadable identity replaced silently)
- **Source:** `analysis/account.md ACC-016`; CRY-004, CRY-005; P2T N-007; P2X-001 and P2X additions (ACC-016: loopback); `AccountSyncTests.The_friends_identity_is_asked_about_only_when_both_pcs_have_friends_of_their_own`, `.Identity_fingerprint_names_inbox_and_public_key`, `LoopbackServerTests.Only_inboxes_on_this_computer_count_as_a_tests`, `BridgeBlockTests.Saved_and_adopted_blocked_fork_inbox_servers_reset_to_holm_relay`

### ACC-017 "Which friend code?"
- **Behaviour:** If account and computer have different friend codes and this computer has friends, the Holm window opens with the question "Which friend code?": *Keep this computer's* or *Use the account's*. The chosen code then holds on all computers, and friends who only knew the other one are told, so that they can add the user back.
- **Edge cases:**
  - Asked once per run, not at every sync; after a restart again. Until it is answered the friends list does not sync, everything else does. Closing the window is not an answer; the account card then shows that the question is open and brings it back.
  - The answer holds until it has reached the account. A lost connection in between does not turn it round.
  - An old Holm on another computer follows the new code without a question.
- **Platform:** both.
- **Acceptance:**
  - Given different codes and friends here, when Holm syncs three times, then the question came once and the settings were synced.
  - Given the window is closed without an answer, then the account card shows the open question, and it can be answered there.
  - Given *Use the account's*, then code and inbox are the account's, and the friend known only here stays and reaches the other computer.
  - Given *Keep this computer's* and the connection drops before it is sent, when it is back, then this computer's code is in the account.
  - Given *Keep this computer's*, then a friend whom only the account knew gets the "added you" note with the kept code.
- **Old behaviour:** After *Keep this computer's*, a failed upload, or another computer writing at the same moment, made the next sync take the account's code after all, without a question. Friends who only knew the account's code were not told, so their notes went to an inbox nobody read. After *Use the account's* they were told only if this computer had never synced a code before. A window closed without an answer left the friends unsynced until the next start, without a word.
- **Status:** `keep, fix` (choice silently reversed; friends lost without a word)
- **Source:** `analysis/account.md ACC-017`; P2C C237; P2S T072; old code `Holm.Core/Account/AccountService.cs:370-396` with `Holm.Core/Account/AccountSync.cs:529`; `AccountOnlineTests.Only_changes_to_what_the_account_keeps_start_a_sync_and_a_friend_code_clash_is_asked_once`

### ACC-018 Errors and offline
- **Behaviour:** Without a connection the user stays signed in, Holm works as usual, and the card says "Couldn't reach the Holm account service. Check the internet connection."; changes go up later. Every problem has a sentence that tells what is wrong and what to do.
- **Edge cases:**
  - The service ends the sign-in (expired, account deleted or switched off): Holm signs out here, keeps all local data, and the signed-out card **shows the reason**. Signing in again is then a first sync: what was not sent before loses (ACC-005), as after ACC-006.
  - A section is too large for the account (`identity` 4096, `achievements` 65536, `settings` and `profile` 131072, `friends` 524288 characters, sealed): Holm notices before sending and names the part. The other parts still sync.
  - The service refuses the sign-in token although Holm thinks it is still valid (the clock was changed): Holm renews it once and tries again before it shows an error.
  - A section this version cannot read: the message says so; it is not overwritten, and the other sections still sync.
  - Too many tries: "Too many tries. Wait a few minutes and try again." An unknown error shows its code.
  - A company network with a proxy at a private address works.
  - All messages are translated, "Syncing…" and "Email" too.
- **Platform:** both.
- **Acceptance:**
  - Given no internet, when Holm syncs, then the user is still signed in and the message mentions the internet connection.
  - Given the account was switched off, when Holm syncs, then the signed-out card says "This Holm account has been switched off."
  - Given a friends list over the limit, when Holm syncs, then the message names the friends list, and a changed setting still arrives.
  - Given the computer's clock is set back by two hours during the run, when Holm syncs, then the sync succeeds.
  - Given Holm in German, then every message of this card is German.
- **Old behaviour:** After a forced sign-out no reason showed. A section that was too large gave "The Holm account service refused this. Sign in again.", which does not help, and the parts after it were not sent either. A token refused because of a changed clock gave the same message. One unreadable section stopped the whole sync, sometimes with a raw technical text. All service messages and "Syncing…" were English in every language. A private proxy address was probably blocked (read from the code, not tested).
- **Status:** `keep, fix` (missing and misleading reasons, English only)
- **Source:** `analysis/account.md ACC-018`, *Error code* table, *Unknowns* (company proxies); P2S T008, T313, T314 and *In no catalogue*

### ACC-019 No password reset, no password change, email only
- **Behaviour:** An account has an email and a password, nothing else. There is no password reset, no change of password or email, no confirmation of the email address and no sign-in with Google, Apple or GitHub. Holm says before the sign-up that a forgotten password cannot be reset and the account's data is then lost; each computer keeps its own.
- **Edge cases:** Today's server rules do not allow a stored vault to be replaced. So the password cannot be changed; the account has to be deleted and made again. If the password is forgotten, only a computer that is still signed in can delete the account, and the address stays taken until that is done.
- **Platform:** both.
- **Acceptance:** Given a forgotten password, when the user looks for a reset, then the card says that there is none and why, and what still works (a computer that is signed in keeps syncing).
- **Status:** `decide` (keep, or design a way to change the password later)
- **Source:** `analysis/account.md ACC-019`; P2C C236; SRV-019; P2S T001, T006

### ACC-020 Syncing with an old Holm causes no false changes
- **Behaviour:** Old and new Holm can share an account for as long as the user likes (an end date is the owner's decision; it holds for SET-018 too). Syncing equal data never looks like a change, and never overwrites newer data. Old Holm compares the written JSON text of each value, not the value, so the new Holm writes the same text for the same value.
- **Edge cases:**
  - Whole numbers without `.0`: `BounceLevel` 1 is `1`, not `1.0`. Old Holm would take `1.0` for a change made there and give it a new stamp, which can beat a real change from a third computer.
  - Emoji as escaped pairs with upper-case hex (`\uD83D\uDE00`), as in the default `QuickReactions`; ä, ❤ and `<`, `>`, `&`, `'`, `+` as they are. The exact set comes from the fixtures.
  - Field names, their order, no spaces, `null` written out. `null` only where old Holm expects it (for the settings: only `Ai`), never for a list or table: old Holm would fail.
  - When reading, the new Holm compares values, not text, ignores order, and writes a section only if something in it really changed. It keeps the account's order.
  - An existing `account.json` holds values in old Holm's text; they are compared as values too.
  - A missing stamp counts as 0, a missing name as "the account does not have it".
- **Platform:** both; the fixtures are made on both.
- **Acceptance:**
  - Given reference fixtures of all five sections written by the old code (test data with emoji, umlauts, whole and broken numbers, empty lists, all 76 settings), when the new Holm reads and writes them, then the bytes are identical.
  - Given equal settings in an old and a new Holm on one account, when both sync five times, then no stamp changes, the settings section is not written, and the new Holm writes none at all (an old Holm whose friends or counters are in another order still rewrites those).
  - Given the new Holm changed a setting, when old Holm syncs twice, then it has the value and did not stamp it anew.
- **Status:** `decide` (until when an old Holm on the account must keep working)
- **Source:** `analysis/account.md` *Byte-level traps*; `analysis/settings.md` and `analysis/chat.md`, `## Verification` (literal comparison, escapes, fixture list); SET-018; CRY-036

### ACC-021 The account keeps five sections and 76 settings, nothing new
- **Behaviour:** The account's format is fixed. A setting that is new in the Rust Holm is not synced and stays on its computer; Holm does not pretend otherwise.
- **Edge cases:** An additional name in the settings section is removed by an old Holm at its next sync, and the new one would put it back, without end. A sixth section, a second field or a larger one is refused by the server. New synced data therefore needs new server rules and a section of its own, and is possible only after that. Settings that exist but do not sync today (`Language`, `Design`, `AccentColor`, `HotKeyCombo`, `MutePopOuts`, the winter effects) stay local for the same reason. `InstrumentLook` has no switch any more but keeps travelling, because old Holm expects it. The one exception are new counters and trophies: old Holm keeps names it does not know in that section (ACC-014), so these can travel.
- **Platform:** both.
- **Acceptance:**
  - Given any state of the new Holm, when it writes the settings section, then it contains exactly the 76 names.
  - Given a setting that only the new Holm has, when old and new Holm sync five times, then the section is not rewritten and the setting stays on its computer.
- **Status:** `keep`
- **Source:** `analysis/account.md` *Byte-level traps* 3 and *Server rules*; SRV-019; P2T S-076; P2C *"Instrument look" switch*

### ACC-022 Never sync after a failed load
- **Behaviour:** If Holm could not read the settings or the friends of this computer, it does not sync until they are read or the user has chosen to start afresh. Empty data is never taken for "the user removed everything".
- **Edge cases:** The card says why there is no sync. After a chosen fresh start this computer joins the account like a new one: the account wins, nothing is reported as removed. *Sync now* does not get round this. If only one setting was unreadable and took its default (SET-002), the sync goes on, but the default is not sent as a change.
- **Platform:** both.
- **Acceptance:**
  - Given a signed-in computer with 5 friends and a damaged `settings.json`, when Holm runs for 10 minutes, then nothing was sent and the other computers still have all 5 friends.
  - Given the user then starts afresh, when Holm syncs, then the 5 friends and the profile are back from the account.
- **Old behaviour:** The sync went on after a failed load.
- **Status:** `keep, fix` (loss of friends on all computers)
- **Source:** `analysis/settings.md SET-002` and `## Verification` (*Added*); SET-018; SET-033

### ACC-023 What never goes into the account
- **Behaviour:** These stay on the computer: **the 2FA secrets of the authenticator** (only the switch `Totp` for the tool travels), notes, reminders, shelf, chats, files, clipboard history, send queue, the AI app's path, the weather place, own GIPHY key and transfer relay, display, position and sizes, the settings lock, the block list and the verified marks, and the computer's own device id.
- **Edge cases:** The list is a promise of the privacy statement (ACC-003). The private friends key does travel, sealed like everything else. No log line contains a password, key or sealed text.
- **Platform:** both.
- **Acceptance:**
  - Given an authenticator entry, a note, a reminder, a shelf file and a weather place on A, when A and B sync, then B has none of them and no opened section contains them.
  - Given a 2FA entry, when all sections are opened with the test account's key, then neither its secret nor its title is in them.
- **Status:** `keep`
- **Source:** `analysis/account.md` contract *Synced setting names*; P2C C236, C332; P2S T010; `AccountSyncTests.Device_settings_and_private_things_never_go_to_the_account`, `SettingsLockTests.Settings_lock_stays_local_to_this_computer`

### ACC-024 A sync does not disturb the open Holm window
- **Behaviour:** When settings or a profile arrive from the account while the Holm window is open, the page shows the new values, and everything the user has changed but not yet applied stays.
- **Edge cases:** If the same switch was changed here (not applied) and elsewhere, the draft stays; applying it is the newer change and wins. Text being typed in the profile or the sign-in form is not lost.
- **Platform:** both.
- **Acceptance:** Given *Animations* was switched but not applied, when a sync brings a new `ClockStyle`, then the draft is still there and *Apply* works. Given a half-typed status in the profile editor, when a profile arrives, then the typed text stays.
- **Old behaviour:** The window was refreshed as a whole at every sync, also when nothing had arrived, and unapplied changes were gone without a word.
- **Status:** `keep, fix` (lost edits)
- **Source:** P2F table *Described by at least one area* (settings sync); HUB-006

### ACC-025 A sync starts no program and asks for nothing
- **Behaviour:** **Proposal, not old behaviour (see *Owner decisions*):** A switch that comes from the account never starts another program, opens a system page, asks for a permission or offers a download on a computer nobody may be sitting at. The switch is on, but says that this computer still needs a click; that click does the rest.
- **Edge cases:**
  - `Dictation`: Handy is neither started nor offered here until the user has confirmed on this computer, also not after a restart. Once confirmed here, it starts as usual (TLB-014).
  - `AllNotifications`: if access is already granted, notifications show at once. If not, neither the question nor the Windows settings page opens by itself.
  - The confirmation belongs to this computer and is not synced.
  - Switching these off elsewhere takes effect here at once.
- **Platform:** both; the notification settings page is Windows only.
- **Acceptance:**
  - Given `Dictation` is switched on at A and Handy is installed on B, when B syncs and is restarted, then Handy was not started by Holm on B; when the user confirms on B, then it starts.
  - Given `AllNotifications` is switched on at A and access is refused on B, when B syncs, then no page opens on B.
- **Old behaviour:** A synced change ran what a click runs.
- **Status:** `decide` (security: may a change on one computer start a program on another?)
- **Source:** P2T-001, P2T F-010; TLB-014, TLB-015, NTF-009

## Cross-area behaviour

- **Profile page:** the account card stands under the profile editor; it is not an entry of its own in the sidebar → HUB-021. Its questions are cards in the window → HUB-007.
- **Settings:** which settings travel, and their names in the file → SET-018. Failed load → SET-002, SET-033. `account.json` itself → SET-017. Going back to the old version → SET-034.
- **Formats:** key derivation, vault and sections → CRY-031; sealing on this computer → CRY-032; proof against old Holm → CRY-036.
- **Friends:** taking over identity and friends → FRD-021; removing a friend removes them from the account's list on all computers → FRD-022; a block does not travel, only the removal does → FRD-023.
- **Own computers:** computers of one account find each other through the shared inbox, not through Firebase → FRD-019; their chats are copied that way too → FRD-020.
- **Chats:** a new or taken identity encrypts the chats anew → CHT-009; groups that list the old key stop working → CHT-014.
- **Unreadable identity:** the account can bring it back → CRY-004.
- **Profile from the account:** goes to friends (FRD-016) and to people nearby (BEA-008). The account allows a picture of 64 KiB, friends receive only small ones → FRD-016.
- **Trophies:** arrive quietly; a broken streak can come back from the account → HUB-025.
- **Synced switches with an effect:** weather and place (TLB-004, TLB-005), notifications (NTF-008, NTF-009), updates (UPD-001), dictation (TLB-014), volume and media keys on Linux (DLT-007), start page (OVL-034), reminders (TLA-026), AI usage and AI button (AI-001, AI-015).
- **Server:** the rules that check owner, field names and sizes → SRV-019.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| ACC-002 | May Holm open its window by itself 4 s after the very first start to offer an account? | (a) Yes, once, as before. (b) No window; a quiet line in the notch or on the Profile page | (a) |
| ACC-003 | The privacy text wrongly says that the AI app stays on the computer, and the website does not mention the account. Correct both? | (a) Yes, before the first public release. (b) Only the text in the app | (a) |
| ACC-004 | Should creating an account fail with a message when the key could not be stored, instead of going on? | (a) Yes. (b) As before | (a) |
| ACC-005 | If a half-deleted account has data nobody can open, may Holm start it afresh after asking? | (a) Ask, then start afresh. (b) As before: every sync fails | (a) |
| ACC-006 | Should Holm tell the user when signing out could not be completed on disk? | (a) Yes. (b) As before: silent, signed in again after a restart | (a) |
| ACC-007 | Should deleting the account ask for the password again, so that it cannot stop half-way? | (a) Password first, then delete everything, repeatable. (b) Only a confirmation as before, but repeatable. (c) As before | (a) |
| ACC-008 | Should Holm say why a saved sign-in cannot be read? | (a) Yes, and retry first. (b) As before: simply signed out | (a) |
| ACC-010 | Should "Synced" show only when everything has really arrived? | (a) Yes. (b) As before | (a) |
| ACC-011 | Fix the cases in which computers overwrite each other needlessly (unknown value, own AI program, wrong clock, an older change made offline that beats a newer one)? | (a) Yes. (b) As before | (a). Old Holms on the account keep their own faults |
| ACC-012 | Should every synced setting work at once on the other computer? | (a) Yes. (b) As before: some only after a restart | (a) |
| ACC-013 | Restart the search for devices nearby only when the name has changed? | (a) Yes. (b) As before | (a) |
| ACC-013 | First sign-in on this computer: the account's profile is completely empty, the one here is filled in. Which stays? | (a) The filled-in one, and it goes up. (b) The account's, as before: the one here is emptied | (a) |
| ACC-014 | Trophies: no pop-out for friends that only came with a sync, a friends counter that stays the same on all computers, and no more streak day from another calendar that wins for ever? | (a) Yes. (b) As before | (a) |
| ACC-015 | Fix the friends sync: clocks that disagree must not bring back a removed friend or drop one added again, computers must not rewrite each other's entries in turn, damaged entries stay in the account? | (a) Yes. (b) As before | (a). Old Holms on the account keep their own faults |
| ACC-015 | You sign out here, remove a friend on another computer, and sign in here again. Should the friend come back? | (a) Yes, as before: nobody is lost by accident. (b) No, the removal wins. (c) Ask | (a) |
| ACC-016 | If the friend code of this computer cannot be opened and the account has a different one, ask first? | (a) Ask if there are friends here. (b) As before: take the account's silently | (a) |
| ACC-017 | Should your choice of friend code always hold, and should the friends who only knew the other code be told in both cases? | (a) Yes. (b) As before: told only after *Use the account's* | (a) |
| ACC-018 | Show the reason after a forced sign-out, name what is too large, and translate all messages? | (a) Yes. (b) As before | (a) |
| ACC-019 | The password can neither be changed nor reset. Keep it that way? | (a) Keep and say so clearly. (b) Design a password change later (needs new server rules; a forgotten password still cannot be reset). (c) As (b), plus a recovery code shown once at sign-up (needs new server rules too) | (a) for the first release, (b) later |
| ACC-022 | Should Holm stop syncing when it could not read its own settings, so that friends are not lost everywhere? | (a) Yes. (b) As before | (a) |
| ACC-024 | Keep unapplied changes in the window when a sync arrives? | (a) Yes. (b) As before: they are lost | (a) |
| ACC-025 | **Security:** may switching something on at one computer start a program or open a system page on another? | (a) No, one click on each computer. (b) Yes, as before. (c) Do not sync these two switches at all (old Holm still would) | (a) |
| ACC-020 | Until when must an old Holm on the same account keep working? It limits what can be improved | (a) Without an end date. (b) Until a date you name; after that new sections and settings are possible | (a) |
| Check 1 | **Only you can check this:** are the live Firestore rules in the Firebase console the same as `firebase/firestore.rules` in the repository? No code or workflow shows it | Compare in the console; publish the file if they differ | Do it before the first test with a real account |
| Check 2 | **Only you can check this:** Firebase console settings: password policy, protection against guessing addresses, limits, restriction of the web key; and does deleting an account work after weeks of being signed in? | Look in the console; delete one old test account | Together with check 1 |

## Not carried over

- **A stored time of the last identity change** in `account.json` (`IdentityStamp`): written, never used for a decision. The field is still written so that the old version can read the file (SET-034).
- **Comments in the old code** that call the stamps "seconds" and speak of a save "every 45 s": wrong; stamps are milliseconds (only trophy times are seconds).
- **Rewriting a section because its order differs:** old Holms with friends or counters in another order rewrote it at every sync. The new one compares values (ACC-020).
- **A separate account page:** the account was never an entry of its own in the sidebar, although old comments say so.
- **A conversion of accounts from early versions (the account came with 1.17.0):** the old app has none. Whether an early version stored anything differently is unknown; ACC-018 covers a section that cannot be read.
