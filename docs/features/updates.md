# Updates, release and CI, autostart, footprint (UPD)

Holm looks at GitHub for a newer version, says so in the notch and on its *Updates* page, and installs it when the user clicks (Windows) or opens the download page (Linux). This chapter also covers what a release must look like so that the **old** Holm on people's computers can install the new one, starting at sign-in, how little an idle Holm may cost, and how both systems are built, tested, measured and released.

Features: 41 (4 from the delta or the second pass). Owner decisions: 23.

The four are UPD-033, 034, 040 and 041. 18 more were added for owner requirements and known gaps: UPD-020 to 032 and 035 to 039.

"Old updater" means the one inside every installed Holm 1.5.1 to 2.10.1. It cannot be changed any more, so UPD-020 to UPD-030 are conditions, not wishes. "Helper" means the small hidden program the old updater starts to swap the file after Holm has closed. The exact byte rules (R1 to R10, Z1 to Z7, E1 to E4, S1 to S6) are in `analysis/updates.md`, *Compatibility contract*, and become a specification in Phase 2.

## Features

**A. What the user sees**

### UPD-001 Automatic update check
- **Behaviour:** Holm asks GitHub for the latest release 20 s after the start and then every 2 hours. Only the check is automatic; nothing is ever downloaded or installed without a click. The switch is "Check for updates automatically" (`CheckForUpdatesAutomatically`, default `true`, synced with the account).
- **Edge cases:**
  - Turning the switch off stops the checks at once; turning it on checks again after 20 s.
  - No check starts while another check or an installation runs, or while Holm is closing.
  - A failed automatic check never pops up. The *Updates* page says that the last check failed; a release found earlier stays on offer.
  - The request carries no user id, no sign-in and not the installed version.
- **Platform:** both.
- **Acceptance:**
  - Given the defaults, when Holm has run for 20 s, then exactly one request for the latest release goes out, and the next one 2 h later.
  - Given the switch is off, then no request goes out.
  - Given no network, when the automatic check fails, then no pop-out shows, and the *Updates* page says that the check failed.
- **Old behaviour:** A failed automatic check left no trace at all unless the diagnostic log was on, so a computer that can never reach GitHub looked up to date.
- **Status:** `keep, fix` (a failed automatic check can be seen on the page)
- **Source:** `analysis/updates.md` UPD-001 and section D; `analysis/servers.md` SRV-021, *Verification* (e); P2C C043; P2T S-018, T-005; P2F *Step 4* (seams); `SettingsTests.Automatic_update_preference_defaults_on_and_round_trips`

### UPD-002 The Updates page and the manual check
- **Behaviour:** *Settings › Updates* shows "Holm x.y.z", the switch of UPD-001 (tooltip "Checks at startup and every two hours. You choose when to install."), a status line and the button "Check for updates" ("Checking…" while it runs). If there is a newer version, a second button appears: "Update to x.y.z and restart" on Windows, "Get x.y.z" on Linux.
- **Edge cases:**
  - Status texts: "Checking GitHub for a new release…", "Version x.y.z is ready to download", "You're up to date · x.y.z", "Couldn't check for updates. Please try again."
  - The manual check works with automatic checks off. Both buttons are disabled while checking or installing.
  - GitHub limits the number of requests: the page says so and asks to try later; it never says "up to date".
- **Platform:** both.
- **Acceptance:**
  - Given the newest version, when the button is clicked, then "You're up to date · x.y.z" shows.
  - Given no network, then the error text shows and the button works again.
  - Given GitHub answers 403 or 429, then the text says that GitHub is limiting checks.
  - Given German, then every text on the page is German.
- **Old behaviour:** "Checking GitHub for a new release…" was always English, and the limit was reported with the general error text.
- **Status:** `keep, fix` (translation; the limit is named)
- **Source:** `analysis/updates.md` UPD-002; `analysis/hub.md` HUB-020; P2C C042, C084; P2S T237, T238 and *Languages*; `UpdateServiceTests.Rate_limiting_is_reported_instead_of_claiming_up_to_date` (history)

### UPD-003 What counts as an update
- **Behaviour:** Only the latest stable release in `ademerci/Holm` with a higher version number than the running one is offered. There is no choice of channels and no list of skipped versions.
- **Edge cases:**
  - Drafts, prereleases, no release at all, and tags that are not plain numbers (`v1.5`, `latest`, `v1.5.0-beta.1`, `v1.5.0+preview`, numbers too large) mean "no update", not an error. `v1.4.0.0` equals `1.4.0`.
  - A newer release whose Windows package is missing, doubled, incomplete, without a checksum or at an unexpected address is an error, not an offer. This also holds on Linux, so a release without a valid Windows package is not announced there either.
  - Redirects are followed at most 5 times and only over HTTPS to GitHub's own hosts. The answer may have at most 1 MiB.
- **Platform:** both.
- **Acceptance:**
  - Given 2.10.1 is running, when the latest release is `v2.10.1` or lower, then nothing is offered; when it is higher and complete, then it is offered.
  - Given a redirect to another host, to `http` or to another port, then the check fails and nothing is downloaded.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-003, contract B and D; P2C C225, C361; `ClientPlatformSecurityTests.UpdateService_blocks_redirects_to_untrusted_hosts_http_downgrade_and_loops`; `UpdateServiceTests.Ignores_current_older_and_nonstable_tags`, `.Ignores_drafts_and_prereleases`, `.No_published_release_is_not_an_error`, `.Refuses_a_release_without_a_full_SHA256_digest`, `.Refuses_asset_URLs_outside_the_exact_repository_release`, `.Refuses_invalid_download_sizes`, `.Refuses_unbounded_release_metadata` (history)

### UPD-004 "Holm x.y.z is available" pop-out
- **Behaviour:** After a check that knows a newer version, the closed notch pops out for 8 s: "Holm x.y.z is available" with "Click to update and restart Holm" (Windows) or "Click to get it" (Linux). A click starts the update.
- **Edge cases:**
  - Once per version and run of Holm.
  - Not shown while the notch is hidden (fullscreen app or by choice), under the pointer, busy, sharing, showing a card or another pop-out, or installing. It is then tried again after the next check, so up to 2 hours later.
  - If another message takes over the pop-out, a click no longer starts the update.
  - Quiet hours and *Mute pop-outs* do not stop it.
- **Platform:** both.
- **Acceptance:** Given an idle notch and a newer release, when the check ends, then the pop-out shows for 8 s and does not come back for that version in this run. Given a fullscreen app, then it does not show, but UPD-005 still counts it.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-004; P2C C117; P2S T239, I045; P2F quiet-hours table

### UPD-005 Update row and badge
- **Behaviour:** An available update counts as one notification: a blue round download icon in the closed notch and beside the music, and a row "Holm x.y.z is available" in the open notch. A click on the row closes the notch and starts the update. The row can be dismissed.
- **Edge cases:**
  - Dismissing holds for that version until Holm restarts; the *Updates* page still offers it. Starting an installation ends the dismissal.
  - The badge counts even when `ClosedNotchMessages` is off.
  - In the instrument layout the closed notch shows only the count, except while an update is being installed.
  - During the installation the row cannot be clicked and shows the progress text.
- **Platform:** both.
- **Acceptance:** Given a dismissed update, when Holm checks again in the same run, then row and badge stay away; after a restart they are back.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-005; P2C C117; P2S T239, I045; P2F *Step 4* (seams)

### UPD-006 Download with progress
- **Behaviour:** After the user's click Holm downloads the update and shows "Downloading update… N%" and a green ring around the update icon. The download is used only if its size and SHA-256 checksum match what GitHub publishes for it, and its content passes the rules of UPD-022 to UPD-025.
- **Edge cases:**
  - Not while something is going on: "Finish or dismiss the current activity, then try again." Checked again after the download: "Finish or dismiss the current activity, then try updating again."
  - Sharing stops for the time of the update and starts again if it fails.
  - Time limit 15 minutes; no resume, no automatic retry. Any failure removes the partial download.
  - After a failure: "Update couldn't finish. Your current version is unchanged; try again." The message shows in the notch for 8 s and on the *Updates* page, no matter whether the update was started from the pop-out, the row or the page.
- **Platform:** Windows. (Linux: UPD-010.)
- **Acceptance:**
  - Given a download with one changed byte, when it ends, then the update fails, the temporary folder is gone and the installed program is byte-identical.
  - Given a download that is shorter or longer than announced, then the same.
  - Given the update was started from the pop-out and fails, then the notch says so.
  - Given a running file transfer, when the user clicks *Update*, then nothing is downloaded and the reason shows.
- **Old behaviour:** After a click on the pop-out, a failure or a refusal showed only on the *Updates* page; the notch said nothing. Only a click on the row led to a message in the notch.
- **Status:** `keep, fix` (a failure is always told where the user clicked)
- **Source:** `analysis/updates.md` UPD-006; P2C C241, C361; P2S T240; P2F *Step 4* (seams); `UpdateServiceTests.Tampering_fails_checksum_validation_and_removes_partial_download`, `.Truncated_and_oversized_streams_are_rejected_without_ContentLength`, `.Cancellation_leaves_no_partial_update`, `.Stages_only_the_verified_executable_and_leaves_existing_files_untouched` (history)

### UPD-007 Replace the program and restart
- **Behaviour:** After the download Holm says "Preparing to restart…", closes, its program file is replaced by the new one at the same place and under the same name, and the new version starts. Settings and data stay. Holm closes only after the new file has been copied beside the old one and checked; until then it simply keeps running if something goes wrong.
- **Edge cases:**
  - Paths with spaces, apostrophes, `&` and `[ ]` work. The user's own file name (`My Holm.exe`) is kept.
  - Checked before anything is replaced, and again after Holm has closed: checksums of the old and the new file, and that neither the program, the new file nor the folder is a link. The version number of the new file is checked too.
  - Refused before anything is written: the running program itself given as the update; a file whose version is not the announced one; a linked program or folder.
  - If a file with the name of the temporary, backup or failed copy already exists beside the program, the update stops and that file is neither overwritten nor deleted.
  - If the process number of the old Holm meanwhile belongs to another program, nothing is replaced.
  - Folder without write permission: "Holm cannot update this folder. Move the app to a folder you can write to, then try again." shows to the user. Holm never asks for administrator rights.
  - Cancelled (Holm is quit by the user while preparing): the old program stays. Once Holm has begun to end itself for the update, a *Quit* no longer stops it.
  - The old Holm does not end within 90 s: the update is given up and the old file stays. If the file is briefly locked, replacing is retried for 10 s.
  - Clean-up deletes only files and folders of the exact names listed in UPD-035 and, inside the download folder `<temp>/Holm-update-<id>/<id>/` (both ids 32 hex digits, directly below the temp folder), `Holm.exe`, `download.zip` and `download.sig`; folders only when empty; never a backup and never a link. Any other path is left alone.
- **Platform:** Windows x64.
- **Acceptance:**
  - Given a valid newer release and a writable folder, when the user updates, then the same path holds the new program, it runs, and no temporary or backup file of the update is left.
  - Given an existing file with the name of the backup copy, when the update runs, then it stops and that file is byte-identical.
  - Given a download in another folder than the one above, when the update ends, then that folder is untouched.
  - Given a folder without write permission, then the reason shows and Holm keeps running.
- **Old behaviour:** The reason "cannot update this folder" was only logged; the user saw the general failure text.
- **Status:** `keep, fix` (the user is told the reason). How the swap is done (the old app uses a Windows PowerShell script) is free; the guarantees above are not.
- **Source:** `analysis/updates.md` UPD-007; P2C C042, C225, C361; P2S T240, T320; P2X rows for UPD-007; `UpdateInstallerTests` (all), above all `.The_running_file_cannot_be_used_as_its_own_update`, `.An_existing_pending_file_is_never_overwritten_or_deleted`, `.Cleanup_only_owns_the_generated_download_layout`, `.A_reused_process_id_does_not_allow_replacement`, `.A_changed_download_is_rejected_without_touching_the_app`; `ClientPlatformSecurityTests.UpdateInstaller_HelperScript_enforces_reparse_point_checks_before_replace`

### UPD-008 Going back when the new version does not start
- **Behaviour:** If the new program cannot be started or ends within 5 s, the old program is put back and started, and a message titled "Holm update" says why and "The previous version was restored."
- **Edge cases:**
  - Something fails after Holm has closed but before the swap: the old program is started again.
  - Putting back fails: the message names the place of the backup, and the backup is not deleted.
  - Only the program is put back, not the data (UPD-028).
  - After the 5 s the backup is deleted: a crash later is not undone.
- **Platform:** Windows.
- **Acceptance:** Given a new version that ends at once, when the update runs, then the old program is back with the same checksum, it runs, the message shows, and no backup or failed copy is left. Given the old Holm does not end in time, then its file is untouched.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-008; P2C C042; `UpdateInstallerTests.An_update_that_cannot_start_restores_the_original_file`, `.Waiting_for_the_app_to_exit_is_bounded_and_preserves_it`

### UPD-009 Never back to an older version
- **Behaviour:** Holm installs only a version that is strictly higher than the running one. A broken release is repaired by the next higher number, never by changing or withdrawing files.
- **Edge cases:** Checked at the offer and once more directly before installing.
- **Platform:** both (the offer); Windows (the installation).
- **Acceptance:** Given version x is running, when the latest release is x or lower, then nothing is offered. Given a verified download with version x or lower is handed to the installation, then it is refused.
- **Status:** `keep, fix` (the second check works)
- **Source:** `analysis/updates.md` UPD-009 and *Verification*

### UPD-010 Linux: get the update from the release page
- **Behaviour:** On Linux the button, the row and the pop-out open the page of the new release in the browser (tooltip "Opens the release page to download it."). Holm downloads and replaces nothing.
- **Edge cases:** If no browser can be opened, Holm says so and shows the address.
- **Platform:** Linux.
- **Acceptance:** Given Linux and a newer release, when the user clicks any of the three, then `https://github.com/ademerci/Holm/releases/tag/<tag>` opens and the installed file is unchanged. Given no browser, then the address shows.
- **Old behaviour:** A browser that did not open was only logged.
- **Status:** `keep, fix` (failure is shown)
- **Source:** `analysis/updates.md` UPD-010; P2C C218; P2S T237, T239, I045

### UPD-011 Start with Windows
- **Behaviour:** The switch "Start with Windows" (General, off by default) writes or removes the entry `Holm` in the current user's Run key: the full path of the program in double quotes, without arguments. It shows what the system has, is not in `settings.json` and is not synced.
- **Edge cases:**
  - "On" means that the entry names this very program (upper or lower case does not matter). A moved program shows "off".
  - An update keeps the path, so an entry made by old Holm stays valid.
  - If the entry cannot be written, the switch goes back and the user is told.
  - It cannot be changed during a self-test.
- **Platform:** Windows. The Store version uses its own startup task (UPD-019).
- **Acceptance:** Given the switch is turned on, then the entry is the quoted path of the program; turned off, then the entry is gone. Given an entry written by 2.10.1 and an update to the new Holm, then the switch shows "on" and the new Holm starts at the next sign-in.
- **Old behaviour:** Errors were swallowed; the switch did nothing and said nothing.
- **Status:** `keep, fix` (failure is shown)
- **Source:** `analysis/updates.md` UPD-011, contract F; `analysis/platform-windows.md` WIN-024; P2T F-009; same switch as SET-008

### UPD-012 Start at sign-in (Linux)
- **Behaviour:** The switch "Start at sign-in" (General, off by default) writes or removes `holm.desktop` in `$XDG_CONFIG_HOME/autostart`, else `~/.config/autostart`. The missing folder is created. The exact text is in contract F.
- **Edge cases:**
  - "On" means that the file starts exactly this program; a moved program shows "off".
  - Special characters in the path are escaped; a path with a line break is refused.
  - A link in place of the file is neither written nor deleted.
  - The file is for the user alone (0600) and is written completely or not at all. Turning off twice is fine.
  - If it cannot be written, the switch goes back and the user is told.
- **Platform:** Linux desktops that read XDG autostart entries.
- **Acceptance:** Given the program `/opt/100% safe/Holm`, when the switch is turned on, then the file has the line `Exec="/opt/100%% safe/Holm"` and the switch reads "on"; turned off, then the file is gone. Given an entry written by 2.10.1 for the same path, then the switch reads "on".
- **Old behaviour:** Errors were swallowed, and the switch could be changed during a self-test.
- **Status:** `keep, fix` (failure is shown; not changeable in a self-test)
- **Source:** `analysis/updates.md` UPD-012, contract F; `analysis/platform-linux.md` LNX-020; P2S T327; P2T E-012, F-009; `AutostartTests` (both); `ClientPlatformSecurityTests.LinuxAutostartPlatform_escapes_percent_codes_and_rejects_newlines`

### UPD-013 Taking over the WinNotch sign-in entry
- **Behaviour:** Holm was called WinNotch before 1.5.1. If the sign-in entry `WinNotch` still exists at the first start, it is replaced by `Holm`, so that the old program does not start as well. Settings: SET-006.
- **Edge cases:** An existing `Holm` entry is kept as it is.
- **Platform:** Windows.
- **Acceptance:** Given only a `WinNotch` entry, when Holm starts for the first time, then only a `Holm` entry remains.
- **Old behaviour:** The code has not been called since 1.13.0, so nothing happens.
- **Status:** `unnecessary?` (dead; only for people who come by hand from a version before 1.5.1)
- **Source:** `analysis/updates.md` UPD-013; SET-006; P2C C047 and *Contradictions*; P2T F-008; P2F *Dead code*

### UPD-014 Version and island name
- **Behaviour:** The Holm window shows `<x.y.z> • <island>`. There is one version number for both systems and one island name per series `x.y`; patches keep the name (2.10.x is "Skomer").
- **Edge cases:** Without an island only the version shows. The same number is compared by the updater and stands in the program file (UPD-024).
- **Platform:** both.
- **Acceptance:** Given version 3.0.0 with island X, then the label reads "3.0.0 • X" and the file version of the Windows program is 3.0.0.0.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-014; HUB-003; DLT-013; P2T E-025, E-026

### UPD-019 Microsoft Store version
- **Behaviour:** The Store version does not check for or install updates; its page says "Updates are managed by Microsoft Store." It starts at sign-in through the package's own startup task. The portable Holm does not run beside a running Store version in the same session: it says so and ends.
- **Edge cases:** A portable Holm that was just started by the old updater must not end within 5 s even then (UPD-027).
- **Platform:** Windows.
- **Acceptance:** Given the Store version, then no request for updates goes out. Given the Store version runs, when the portable Holm is started, then the user is told and it ends, but not before 6 s after its start (UPD-027).
- **Old behaviour:** The portable Holm ended at once without a word. The Store version lives on a branch of its own.
- **Status:** `decide` (is there a Store version of the Rust Holm?)
- **Source:** `analysis/updates.md` UPD-019; `analysis/settings.md` SET-007; SET-035; repo rules, *Store release*

**B. What the old updater demands of the new release**

Owner requirement: the updater inside an installed Holm 1.5.1 to 2.10.1 must be able to install the Rust version. Every condition below is necessary, except what is marked as a proposal; if one is missed, the old Holm says "no update" or an error, or goes back to the old version. Nothing of this depends on the program being written in .NET: the old updater looks only at the points listed here.

### UPD-020 Published where old Holm looks, with a higher number
- **Behaviour:** The Rust version is published as a normal release in the repository `ademerci/Holm`, marked as latest, with a tag `vX.Y.Z` higher than 2.10.1 and higher than anything released until then.
- **Edge cases:**
  - Another repository, a renamed owner or repository, a draft, a prerelease or a tag with a suffix (`v3.0.0-rust`) is not found.
  - A moved or renamed repository breaks updates for all old versions for good (UPD-021).
  - 1.5.1 to 2.10.1 can update. 1.0.0 to 1.4.0 have no updater, and 1.5.0 looks for files under the old name WinNotch: these users must download by hand.
  - The user must click *Update*; old Holms are not replaced by themselves.
- **Platform:** both (Linux: old Holm announces the release and opens its page).
- **Acceptance:** Given the old code of 2.9.1 and 2.10.1 and the release as published, when they check as version 2.10.1, then they offer it; when they check as the new version, then they do not. Given the tag has a suffix, then they do not offer it.
- **Status:** `decide` (version number and island name of the first Rust release)
- **Source:** owner requirement; `analysis/updates.md` R1, R2, R4 to R6, contract A; `analysis/servers.md` SRV-021, *Verification* (e); DLT-013

### UPD-021 Exactly one Windows package with GitHub's checksum
- **Behaviour:** The release holds exactly one file named `Holm-X.Y.Z-win-x64.zip` (this spelling, the number as in the tag without `v`), completely uploaded, of 1 byte to 256 MiB, for which GitHub shows a SHA-256 checksum, at the normal download address of this release.
- **Edge cases:**
  - GitHub fills in the checksum itself; the old updater has no other source for it. The release job therefore reads name, state, size and checksum from its own draft before publishing.
  - The address must be exactly `https://github.com/ademerci/Holm/releases/download/vX.Y.Z/Holm-X.Y.Z-win-x64.zip`. A draft may still show another address (GitHub's behaviour, not checked here), so the job reads it again right after publishing. If it is wrong then, only a next higher version repairs it (UPD-009).
  - GitHub's whole answer about the release, notes included, may have at most 1,048,576 bytes (1 MiB) and must arrive within 30 s.
  - Exactly the announced number of bytes must arrive, within 15 minutes (the package of 2.10.1 has 69 MiB).
  - The updaters of 2.9.2 to 2.10.1 accept up to 5 redirects, each to `api.github.com`, `github.com` or `githubusercontent.com` with its subdomains, over HTTPS on the normal port. The release cannot influence that; GitHub's redirects do.
  - Other files on the release do not disturb the old updater.
  - Old Holm on Linux demands the Windows package too before it announces a release.
- **Platform:** both.
- **Acceptance:** Given the draft of a release, when the release job reads it back, then there is one file with this name, state `uploaded`, a checksum equal to that of the file built, a size from 1 to 268,435,456 bytes, and the whole answer is at most 1,048,576 bytes; otherwise nothing is published. Given the published release, when the job reads it as the latest release, then the address of the file is exactly the one above; otherwise the job fails and says so. Given the file is missing or doubled, has no checksum or another address, then the old code reports an error.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` R3, R7 to R10, Z1; SRV-021

### UPD-022 A flat package with only the allowed files
- **Behaviour:** The package is a normal ZIP without folders. It holds exactly one `Holm.exe` and beside it only `LICENSE` or files ending in `.txt`, `.md` or `.pdb`. Content as today: `Holm.exe`, `LICENSE`, `README.txt`. Proposal: also the licences of the libraries used, as `THIRD-PARTY.txt`; the rule allows it, but no release has had a fourth file so far.
- **Edge cases:**
  - Refused as a whole: a DLL, a second program, an icon or JSON file, any folder entry, a link, and any other name without an extension (`NOTICE`, `COPYING`, `LICENSE-MIT`, `LICENSE-APACHE`).
  - Upper and lower case count for `Holm.exe` and `LICENSE` (`holm.exe` and `License` are refused), not for the endings. A name with `/`, `\` or `:` is refused.
  - At most 20 files, `Holm.exe` included. Unpacked, `Holm.exe` has 1 byte to 512 MiB (536,870,912 bytes) and exactly the size the package states; each other file at most 16 MiB (16,777,216 bytes).
  - Compression only Deflate or none.
- **Platform:** Windows package.
- **Acceptance:** Given the finished package, when the old code of 2.9.1 and 2.10.1 unpacks it, then it returns the program. Given the same package plus an empty `NOTICE`, a DLL, a folder entry, a second `Holm.exe`, a `.txt` file of 16,777,217 bytes, or so many `.txt` files that it holds 21, then it refuses it.
- **Status:** `decide` (`THIRD-PARTY.txt`; the rule itself stays)
- **Source:** owner requirement; `analysis/updates.md` Z2 to Z7, *Verification* (f); SRV-021; `UpdateServiceTests.Archive_paths_cannot_escape_staging`, `.Multi_file_applications_are_not_mistaken_for_standalone_updates`, `.Duplicate_executables_are_rejected`, `.Oversized_expanded_executable_is_rejected_before_extraction` (history)

### UPD-023 A Windows x64 program without a console
- **Behaviour:** `Holm.exe` is a 64-bit (x64) Windows program with a graphical interface. No console window appears at the start.
- **Edge cases:** A Rust program is a console program unless the build says otherwise; the old updater refuses that. An ARM64 or 32-bit program is refused too.
- **Platform:** Windows.
- **Acceptance:** Given the finished `Holm.exe`, when its header is read, then the machine is AMD64, the subsystem is Windows GUI and it is not a DLL. Given a console build, then the old code refuses it.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` E1, section C 1; `UpdateServiceTests.Refuses_framework_dependent_or_wrong_architecture_assets` (history)

### UPD-024 The number inside the program equals the tag
- **Behaviour:** The numeric file version of `Holm.exe` is `X.Y.Z.0` for the tag `vX.Y.Z`.
- **Edge cases:** Rust writes no version information by itself. The numeric field counts, not the text beside it. Each part is at most 65535.
- **Platform:** Windows.
- **Acceptance:** Given the tag `v3.0.0`, when the file version is read, then it is 3, 0, 0, 0. Given a program with another number, then the old code refuses it.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` E2; `UpdateServiceTests.Valid_checksum_does_not_allow_a_mismatched_executable_version` (history); `UpdateInstallerTests.A_version_mismatch_is_rejected_before_handoff`

### UPD-025 The product name is "Holm"
- **Behaviour:** The version information of `Holm.exe` has the product name exactly `Holm`, and in the same language block a file version text that is not empty.
- **Edge cases:**
  - `holm` is refused; build tools tend to take the package name.
  - Without the file version text, the old updater reads the product name as empty and refuses.
  - Safe form: one block for US English, Unicode (`040904B0`), and a translation entry that names it.
  - The releases 1.13.0 and 1.14.0 forgot the product name, and no installed Holm could update to them.
- **Platform:** Windows.
- **Acceptance:** Given the finished `Holm.exe`, when Windows PowerShell 5.1 reads its version information, then the product name is `Holm` (upper and lower case compared) and the file version is not empty. Given a build with `holm`, or without the file version text, then the old code refuses it.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` E3, E4, contract A; P2C C225

### UPD-026 One file that needs nothing beside it
- **Behaviour:** `Holm.exe` works alone: icons, fonts, sounds and libraries are inside. Nothing has to be installed first. It works under any file name and in any folder and does not ask for administrator rights.
- **Edge cases:**
  - The old updater copies only `Holm.exe`; other files of the package are thrown away.
  - If the program needed Microsoft's C++ runtime, it would not start on a computer without it, and the old version would come back.
  - A program that demands administrator rights cannot be started by the old updater.
  - It must start on every Windows the old Holm runs on, from Windows 10 version 2004 (WIN-052), and on every x64 processor such a computer has. If it does not start there, the old version comes back.
- **Platform:** Windows. On Linux too the release is one program file; which system libraries it may expect is decided with the Linux chapter.
- **Acceptance:** Given an empty folder with only the program, renamed to `My Holm.exe`, when it is started on a Windows without the C++ runtime, then the notch shows with all icons. Given the list of libraries the program loads at the start, then `vcruntime140.dll` is not in it. Given its manifest, then it runs with the user's own rights.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` S3, S4, section C 3 to 5; SRV-021

### UPD-027 Starts without arguments and stays
- **Behaviour:** The old updater starts the new program without arguments, with the program's own folder as working folder, and waits 5 s. The very process that was started must still be running then. So Holm never ends by itself or on the user's wish earlier than 6 s after its start. (The 5 s are the old updater's; the sixth is a proposed margin, because its wait begins a moment after the start.)
- **Edge cases:**
  - Every ending counts as failure, also an orderly one with code 0: starting itself anew, handing over to another process, moving data and restarting, a message the user closes, "Holm is already running".
  - Exceptions: Windows shuts down or the user signs out, and the self-test (OVL-046).
  - Another Holm took the lock in between (the user double-clicked): the new process wakes that one, waits, and ends only after the 6 s.
  - The user quits within the first seconds: the notch goes at once, the process ends after the 6 s.
  - The Store version is running: UPD-019.
  - The start comes without the argument `--restart`; the lock is free by then, because the old Holm has ended.
- **Platform:** Windows; the same rule does no harm on Linux.
- **Acceptance:**
  - Given an empty data folder, and given one made by 2.10.1, when the program is started without arguments, then the same process is still running after 6 s.
  - Given another Holm holds the lock, then the new process lives at least 6 s, ends, and one Holm remains.
  - Given a test program that ends with code 0 after 1 s, when the old updater installs it, then the old file is back.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` S1, S2, section C 6 and 7; SRV-021; SET-007, SET-034

### UPD-028 The first start changes no data for good
- **Behaviour:** If the old version is put back, only the program is put back. Therefore the new Holm changes nothing in its first seconds that the old one could not read: all old data files stay as they are until the new version has clearly started well. What this means for each file is SET-034.
- **Edge cases:**
  - "Clearly started well" is never earlier than the 6 s of UPD-027. Quitting before that must not change the old files either.
  - The old version that comes back can be any from 1.5.1 on, not only 2.10.1, and must find its own files unchanged.
  - Later crashes are not undone by the updater, but the old files or their backup must still be there (SET-031, SET-034).
- **Platform:** Windows (automatic); both when going back by hand.
- **Acceptance:** Given a made-up data folder of 2.10.1 and a new Holm that is forced to end after 4 s, when the old updater has put the old program back, then every file that existed before is byte-identical and 2.10.1 starts with it.
- **Status:** `keep` (the open question, for how long, is asked in SET-034)
- **Source:** owner requirement; `analysis/updates.md` S5; SET-034

### UPD-029 Small enough for the old helper
- **Behaviour:** The old Holm waits at most 30 s until the helper has started, checked the old and the new program, copied the new one and checked the copy. The new program must be small enough for that, also on a slow disk.
- **Edge cases:** Too slow means: the update is given up and the old Holm keeps running. A program much smaller than the 177 MiB of 2.10.1 can only make this better; the old program's own size stays part of the work.
- **Platform:** Windows.
- **Acceptance:** Given the CI test of UPD-030, when the helper prepares the swap from the real 2.10.1 `Holm.exe` to the new one, then it is ready in under 15 s. (Half of the limit is a proposal, not a measured value.)
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` S6

### UPD-030 Proof with the real old updater
- **Behaviour:** Before every release, and on every pull request, CI lets the unchanged old updater code install the finished package. A release that fails this is not published.
- **Edge cases:**
  - Two old versions are tested for all others: 2.10.1, and 2.9.1, whose rules go back to 1.5.1. A fake gives GitHub's answers, with the package's real size and checksum, so that the tested updater does not reach GitHub. In the test of 2.10.1 this fake redirects the download to a `githubusercontent.com` address first; for 2.9.1 it must not. UPD-029 needs the real program of 2.10.1: it is fetched before the test, and its checksum is compared.
  - Tested twice: with an empty data folder and with a made-up one of 2.10.1.
  - The test must be able to fail. These packages must be refused: product name `holm`; no file version text; console program; an extra DLL; `LICENSE-MIT`; wrong tag. A program that ends with code 0 after 1 s must lead back to the old file.
  - Not provable in CI: Smart App Control and SmartScreen (the program is not signed, WIN-053), company proxies, GitHub's real answer (covered by the checks of UPD-021), and the hand-over from a real installed old Holm that closes itself (covered by the two updates by hand).
  - The mark "downloaded from the internet" on the user's old program file passes to the new one. SmartScreen may therefore ask when the user later starts it by hand.
  - Conditions on the user's computer that no release can change: 64-bit Windows; the installed Holm is the published single file and its name ends in `.exe`; Windows PowerShell 5.1 is there and may run scripts; the program is not a link and its folder is writable without administrator rights; no transfer or other activity is running; the old Holm ends within 90 s; the user clicks *Update*. For 2.9.2 to 2.10.1 also: the folder is not a link, and GitHub is reached at public addresses (UPD-032).
- **Platform:** Windows.
- **Acceptance:**
  - Given the finished package and an installed program `My Holm.exe` in a folder with spaces and an apostrophe, when each of the two old updaters runs, then the file has the new checksum, runs from that path for more than 5 s, no error file exists, and neither a `.winnotch-*` file beside the program nor the `Holm-update-*` folder in the temp folder is left.
  - Given each of the bad packages above, then the old updater refuses it or restores the old file.
  - Before the first Rust release: one update by hand from a real 2.10.1 and one from a real 1.12.11 on a test computer succeed.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` *Verification*, *CI test that proves it*; `UpdateInstallerTests` (all)

**C. The new updater: open points**

### UPD-031 Signed updates
- **Behaviour:** From one Rust version to the next, Holm installs an update only with a valid signature of the maintainers, in addition to GitHub's checksum (question 19 in `docs/open-decisions.md`, decided by the planner; `docs/architecture.md` 8.7). The checksum protects against a damaged download, not against someone who takes over the GitHub account or the release job.
- **Edge cases:**
  - Old Holms look only at the checksum, so signing does not lock anyone out.
  - The signature must not be a file of an unknown kind inside the package (UPD-022); a separate file on the release does not disturb the old updater.
  - A lost key would mean that no installed version accepts an update any more. So every version knows two public keys, and the second private key is kept offline.
- **Platform:** Windows installs and checks. On Linux the signature could be offered for checking by hand.
- **Acceptance:** Given a missing or wrong signature, then the update is not installed and the user is told why. Given a signature made with the second key, then it is installed. Given a wrong checksum with a valid signature, then it is not installed. Given an old Holm, then it installs the signed release as any other.
- **Old behaviour:** No signature is checked. The changelog of 2.9.2 reads as if it were; only the installer of the dictation app Handy is checked that way.
- **Status:** `decide` (decided by the planner: signed from the first Rust release on; same question as CRY-033)
- **Source:** `analysis/updates.md` section C 8, *Verification* (e); CRY-033; P2C C361, *Contradictions*, *Removed or lost*; P2F *Dead code*; `ClientPlatformSecurityTests.UpdateService_VerifyDetachedSignature_accepts_valid_p256_and_rejects_tampering_or_other_curves`

### UPD-032 Updates in company networks
- **Behaviour:** The new updater works through the proxy set in the system, also when the proxy or the address given for GitHub is a private one. What protects the user is HTTPS with a valid certificate for GitHub's hosts, the list of allowed hosts and the checksum.
- **Edge cases:**
  - 2.9.2 to 2.10.1 refuse any connection to an address that is not public. That also hits a proxy on the computer itself, IPv6-only networks that translate addresses (NAT64), and a name with several addresses of which one is not public. Users in such a network cannot update to the Rust version from inside Holm; no release can change that. They must download it once by hand, and the release notes and the website should say so. Up to 2.9.1 there is no such rule.
  - If GitHub cannot be reached, UPD-001 and UPD-002 say so.
- **Platform:** both.
- **Acceptance:** Given a proxy at a private address that passes GitHub on, when the new Holm checks and updates, then both work. Given a server that answers for GitHub without a valid certificate, then the check fails.
- **Old behaviour:** Blocked since 2.9.2, without a visible reason.
- **Status:** `decide` (allow private addresses for the updater)
- **Source:** `analysis/updates.md` contract A, *Network endpoints*, *Verification*; same problem in AI-005

### UPD-033 A copy that cannot update itself says so
- **Behaviour:** If this copy of Holm cannot replace itself (for example a developer build), a newer version is still found and shown, but the update button is disabled. The reason is its tooltip and stands below the status line, with a link to the release page.
- **Edge cases:** A click on the pop-out or the row in this case shows the reason in the notch (UPD-006). The reasons are translated. On Linux the button is never disabled for this reason. Texts of the old app: "Automatic updates are available for the Windows x64 version.", "Run the published Holm executable to install updates automatically.", "Windows PowerShell is unavailable. Download the update from the release page." The last one is needed only if the new updater still uses PowerShell.
- **Platform:** Windows.
- **Acceptance:** Given a developer build and a newer release, when *Updates* is opened, then the button is disabled, the reason shows and the link opens the release page.
- **Old behaviour:** No link, although a text sends the user to that page; English only.
- **Status:** `keep, fix` (link, translation)
- **Source:** P2S-015, T319; `analysis/updates.md` section D; `UpdateInstallerTests.Development_build_cannot_replace_its_apphost`

### UPD-034 Holm really ends
- **Behaviour:** When Holm quits, restarts or closes for an update and its process is still alive 10 s later, it writes that to `error.log` and ends itself.
- **Edge cases:** Data still being saved is finished first or stays intact (files are written completely or not at all). The 10 s lie well within the 90 s the updater waits. Without this, a hanging Holm makes every update fail; that happened with 1.5.1.
- **Platform:** both.
- **Acceptance:** Given something keeps the process alive, when *Quit* is clicked, then the process is gone after about 10 s, `error.log` says why and all data files can be read.
- **Old behaviour:** Present up to 1.12.11 (Windows), lost in the move to the current app.
- **Status:** `restore?` (promised in 1.5.4)
- **Source:** P2C-002, C060; `analysis/updates.md` *Unknowns* (clean exit); P2F *Dead code*; `ExitWatchdogTests` (tag v1.12.11)

### UPD-035 Left-overs of earlier updates and of the old app
- **Behaviour:** Once the new Holm has started well, it removes what a failed or interrupted update left behind: its own temporary download and work folders and unfinished copies beside the program.
- **Edge cases:**
  - Only names of the exact form the updater makes are touched, only regular files and never links.
  - Nothing that an update still in progress uses is touched: the old updater keeps working for more than 5 s after it has started the new Holm.
  - The old updater's names, `<id>` being 32 hex digits: beside the program `.winnotch-write-<id>`, `.winnotch-update-<id>.tmp`, `.winnotch-failed-<id>.exe` and the backup `.winnotch-previous-<id>.exe`; in the temp folder `Holm-update-<id>` and `Holm\Updates\<id>`. Versions up to 1.5.0 used `WinNotch-update-<id>` and `WinNotch\Updates\<id>` there.
  - Versions up to 2.9.1 could also leave copies of the notification database directly in the temp folder: `Holm-badges-<process number>-<id>`, up to 1.5.0 `WinNotch-badges-<process number>-<id>` (SET-020).
  - A backup of the previous program is never removed silently: it may be the only working copy (UPD-008).
  - The old .NET app also unpacked libraries into a folder `.net` in the temp folder (Windows) or the home folder (Linux). It is of no use after the change, but other .NET programs may use the same parent folder.
- **Platform:** Windows for updates; both for the unpacked libraries.
- **Acceptance:** Given left-over files of an interrupted update and a foreign file with a similar name, when Holm has run for a minute, then the left-overs are gone, and the foreign file and any backup are untouched.
- **Old behaviour:** Nothing is ever cleaned up at a later start.
- **Status:** `decide` (clean up or leave)
- **Source:** `analysis/updates.md` UPD-008 (edge cases); `analysis/settings.md` (note on the unpacked libraries)

**D. Footprint**

### UPD-015 Handing memory back when idle
- **Behaviour:** When the notch has come to rest, Holm gives memory it no longer needs back to the system: 6 s after the start, after closing the notch, after the music stops and after the first update check, and 5 s after the Holm window closes. Goal: an idle Holm is as small after use as before.
- **Edge cases:** Not while the pointer is on the notch or the Holm window is open.
- **Platform:** both.
- **Acceptance:** Given the Holm window with a chat full of GIFs was open and closed, when a minute has passed, then private memory (Windows) or PSS (Linux) is within the idle limit of UPD-036.
- **Old behaviour:** Mostly an answer to the memory habits of .NET. On Windows it lowered the number shown as working set, not the memory really held.
- **Status:** `unnecessary?` (as an explicit step; the goal stays. Measure in Rust first.)
- **Source:** `analysis/updates.md` UPD-015; HUB-008; P2C C056, C174; P2T T-009, T-010 and *Memory hand-back*

### UPD-016 Drawing without the graphics card
- **Behaviour:** Holm draws on the processor, because using the graphics card cost the old app about 290 MB more memory when idle. The environment variable `HOLM_GPU=1` switched the graphics card on.
- **Edge cases:** Any other value means processor.
- **Platform:** both.
- **Acceptance:** Given the chosen way of drawing, when Holm is idle, then the limits of UPD-036 hold.
- **Status:** `unnecessary?` (the switch is only a fallback; the finding matters for the choice of the drawing technique in Phase 2)
- **Source:** `analysis/updates.md` UPD-016; `docs/baseline.md`

### UPD-036 Smaller and faster than the old Holm
- **Behaviour:** The Rust Holm is measurably smaller and faster than 2.10.1 in program size, memory when idle, start time and processor time when idle, on Windows and on Linux.
- **Edge cases:**
  - **The limits are not set yet.** Only the file sizes of 2.10.1 are measured: `Holm.exe` 185,603,711 bytes, Windows package 72,545,184, Linux package 52,641,309. Memory, start time and idle processor time of the current app were never measured in CI. The measurement comes first (UPD-038, `docs/baseline.md`, *Missing*); then absolute limits per system go into `docs/architecture.md`.
  - The numbers 42, 50 or 60 MB in old changelogs come from other versions and methods and are not a baseline.
  - For the processor budget: the old app's own timers wake it about 74 times a minute on Windows and 104 on Linux on a fresh install (added up from the code, not measured), 95 % of it by the two fastest. A turning AI ring outweighs them all.
  - The program is not packed (UPX or similar): that cost the old app 148 instead of 42 MB of memory.
- **Platform:** both, each with its own limits.
- **Acceptance:** Given 2.10.1 and the new build measured by the same script on the same kind of runner, then the new one is lower in program size, idle private memory (Linux: PSS), median start time and idle processor time. Given the limits are set, when a build exceeds one, then CI fails and names it.
- **Status:** `decide` (the limits, after the baseline measurement)
- **Source:** owner requirement; `docs/baseline.md`; `analysis/updates.md` *Build and footprint settings*; P2T *All background activity of an idle Holm*, E-029

### UPD-038 Measuring the footprint
- **Behaviour:** One script measures any given Holm build, old or new, on Windows and Linux: file size, start time (from process start until the notch is first drawn, median of at least 10 alternating runs), private memory and working set or RSS and PSS after 25 s, processor time over 60 s idle, and threads.
- **Edge cases:** It uses an empty data folder of its own and ends only the process it started. A first uncounted run fills the disk cache. Nothing plays, the pointer is away. The published 2.10.1 ignores `HOLM_DATA` (only developer builds read it, SET-001), so there the runner's own empty profile is used: never run this on a computer with a real Holm.
- **Platform:** both.
- **Acceptance:** Given the 2.10.1 release and a new build, when the workflow runs, then its summary shows one table with both for each system. Given a computer on which another Holm runs, then the script stops and does not end that Holm.
- **Old behaviour:** Windows only, no start time, no limit that could fail, and it ended every running Holm.
- **Status:** `keep, fix` (both systems, start time, does not touch other Holms)
- **Source:** owner requirement; `docs/baseline.md` *Missing*; `analysis/updates.md` *How footprint is measured* and *CI workflows*; `analysis/servers.md` SRV-024

### UPD-041 Efficiency mode of Windows
- **Behaviour:** Once the notch is up, Holm tells Windows that it is a background program that may run in the energy-saving mode ("efficiency mode"), so that it does not slow down a game or drain the battery.
- **Edge cases:** Only after the start, so that the start is not slowed down. Whether animations, calls and streams stay smooth with it must be tried.
- **Platform:** Windows.
- **Acceptance:** Given Holm has started, when the Task Manager is opened, then Holm shows efficiency mode, and opening the notch is as smooth as without it.
- **Old behaviour:** Present up to 1.12.11; in the current app the code is there but nothing calls it.
- **Status:** `restore?` (promised in 1.12.5)
- **Source:** P2C C205, *Contradictions*, *Removed or lost*; WIN-049; P2F *Dead code*

**E. Building, testing and releasing**

### UPD-017 A release is for Windows and Linux together
- **Behaviour:** A release is started by hand with version and island name. It publishes `vX.Y.Z` as the latest release, titled `Holm X.Y.Z — <island>`, with `Holm.exe`, `Holm-X.Y.Z-win-x64.zip` and `Holm-X.Y.Z-linux-x64.tar.gz` (`Holm`, `LICENSE`, `README.txt`), and then has the website updated. **Proposal:** both packages also hold `THIRD-PARTY.txt`; old Holm accepts it in the Windows package (UPD-022) and never opens the Linux one (UPD-010).
- **Edge cases:**
  - Nothing is published if: the version is not `x.y.z` or has leading zeros; version or island differ from the project; the release notes are missing; the tag exists; a test or a gate (UPD-021 to UPD-025, UPD-030) fails; a file of one system is missing; the key for GIF search is not set.
  - The release notes hold the download table, the requirements and the note that the program is not signed. The changelog has a dated entry `## X.Y.Z – YYYY-MM-DD`.
  - The separate `Holm.exe` is needed: the website takes only releases that have it.
  - Published files are never changed or removed (UPD-009).
  - The names `Holm.exe` and `Holm` are only for releases (UPD-039).
- **Platform:** both; never one alone.
- **Acceptance:** Given the build of one system fails, then nothing is published. Given a published release, then it has exactly these three files (plus a signature file if UPD-031 is chosen), is marked latest, and the website offers it.
- **Status:** `decide` (`THIRD-PARTY.txt`, with UPD-022; the rest stays)
- **Source:** `analysis/updates.md` UPD-017, contract E, *CI workflows* and *Naming*; SRV-020, SRV-021; DLT-013; repo rules, *GitHub release*; `UpdateServiceTests.Release_workflow_publishes_the_assets_the_updater_and_website_look_for` (history)

### UPD-018 Prereleases for testers
- **Behaviour:** Testers get a prerelease `dev-vX.Y.Z.N` with both test builds. It is started by writing `X.Y.Z.N` into a version file on the `dev` branch.
- **Edge cases:** No Holm, old or new, ever offers it. Nothing is published if the tag exists or one system's build is missing.
- **Platform:** both.
- **Acceptance:** Given a new prerelease, when any Holm checks for updates, then nothing is offered.
- **Status:** `keep`
- **Source:** `analysis/updates.md` UPD-018; repo rules, *Dev prerelease*

### UPD-037 Every change is built and tested on both systems
- **Behaviour:** On every push and pull request CI builds Holm for Windows and Linux and runs: format check, linter (clippy) without a single warning, all tests, an audit of the libraries used for known security holes and licences, the picture test (UPD-040), the check with the old updater (UPD-030) and the measurements (UPD-038). A change counts as done only when all of it is green on both systems.
- **Edge cases:**
  - Neither system is ever taken out. A feature one system cannot offer is hidden there; the build is not split.
  - Tests never touch real Holm data and never contact the live relay, the account service or other foreign servers. Tests that need hardware, the internet or a person are marked and stay out of CI.
  - The audit also runs on a schedule, because new holes become known without a change in the code.
  - Actions of other people are pinned to an exact version, jobs have only the rights they need, and secrets are not available to pull requests from outside.
- **Platform:** both.
- **Acceptance:** Given a change that breaks only the Linux build, or adds one linter warning, or a library with a known hole, when CI runs, then it is red and the change cannot be merged.
- **Old behaviour:** Builds, tests and pictures on both systems; no format check, linter gate, audit or automatic measurement.
- **Status:** `keep` (extended by the owner requirement)
- **Source:** owner requirement; `analysis/updates.md` *CI workflows*; P2X-001 (SET-029); repo rules, *Always Windows and Linux*

### UPD-039 Test builds have their own names
- **Behaviour:** Builds for testing are called `Holm-<version>-test-build.<n>.exe` (Windows) and `Holm-<version>-test-build.<n>-linux-x64` (Linux), `n` rising. CI makes both and keeps them for 7 days.
- **Edge cases:** Version and product name inside the test build are the same as in a release (UPD-024, UPD-025) and are checked. For development a test build can use its own data folder and sit below an installed Holm (SET-028).
- **Platform:** both.
- **Acceptance:** Given a green CI run, then both files with the same `n` can be downloaded, and none is called `Holm.exe` or `Holm`.
- **Status:** `keep`
- **Source:** owner requirement; repo rules, *Versions*; `analysis/updates.md` *Naming*; P2T-003

### UPD-040 Picture test on both systems
- **Behaviour:** CI starts the real app on Windows and Linux, lets it pose with made-up content, takes pictures, runs checks and lays the pictures of both systems over each other: the notch must look the same. What the app does in this mode is OVL-046; here is what CI demands.
- **Edge cases:**
  - Compared are `closed.png` and `open.png`. It fails if a picture is missing, the sizes differ, or more than 1 % of the points differ by 24 or more of 255 in one colour or in transparency. The differences are kept as pictures for 7 days.
  - Linux runs on a virtual screen of 1920 × 1080. A run that hangs is ended after 3 minutes and counts as failed.
  - Checks the first description of the self-test missed; each must fail the run or be an ordinary test:
    - Verity, simulated for 20 s, overlaps no other control after the first 3 s, with and without music.
    - Winter: decorations stand still with animations off; a Focumon session has its candle; on 1 January at 00:00:03 there is sparkle and no snow; the Christmas Eve sleigh runs once and not again at the second opening; a transfer has the ribbon as progress bar.
    - Winter page: one switch per effect, all on at first; snow, lights, trim, sidebar hat and Verity's hat switch independently; the notch follows; closing the window stops its decoration.
    - Notifications: yesterday's message counts but does not pop out at the start; a message marked read stays read after a restart; a new message with an old id pops out; the saved read marks hold neither sender nor text.
  - The pictures show nothing private, also on a computer with real messages (OVL-046).
- **Platform:** both.
- **Acceptance:**
  - Given both systems' pictures are equal, then the comparison passes. Given the open notch is 10 px wider on one system, or a picture is missing, then it fails.
  - Given any of the listed behaviours is broken, when CI runs, then it is red and names the check.
- **Status:** `keep`
- **Source:** owner requirement; `analysis/updates.md` *Self-test pictures*; `analysis/overlay.md` OVL-046; SRV-023; P2F-006; P2C-012 and C207 (seam); P2T E-007 to E-009

## Cross-area behaviour

- Old updater and data: what the first seconds may change is decided in SET-034; how old data is taken over in SET-031. UPD-028 only states the condition.
- Single instance: waking the other Holm and ending at once would undo an update (SET-007, OVL-042, UPD-027).
- Restart after choosing a design uses `--restart` and waits up to 10 s for the lock (SET-007, OVL-043); the updater does not use it.
- An update counts in the unread number and has a row among the messages (NTF-003, NTF-004, UPD-005).
- Quiet hours and mute do not stop the update pop-out; one table for all pop-outs is in the notifications chapter (UPD-004).
- A running transfer, card or shared view blocks an update; an update stops sharing until it ends or fails (BEA-001, UPD-006).
- The sign-in switch is one row of the settings page (SET-008, HUB); its system entry is described here and in WIN-024 and LNX-020.
- The *Updates* page is a page of the Holm window (HUB-020), the version label stands in its sidebar (HUB-003).
- Closing the Holm window frees memory (HUB-008, UPD-015).
- Signed updates are one question in two chapters: CRY-033 and UPD-031.
- The address rule that blocks company proxies also hits other requests of the old app (AI-005, UPD-032).
- The website and its release list depend on the file names (SRV-020, UPD-017). Relay and website workflows belong to SRV.
- The Store version's data: SET-035; its updates: UPD-019.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| UPD-001 | Should the *Updates* page say when the automatic check failed? | yes, on the page only / also a pop-out / silent as today | yes, on the page only |
| UPD-002 | Translate the remaining English text and say when GitHub limits checks? | yes / as today | yes |
| UPD-006 | If an update started from the pop-out fails, should the notch say so? | yes / only the page, as today | yes |
| UPD-007 | Tell the user that the folder cannot be written to, instead of a general error? | yes / as today | yes |
| UPD-009 | Check the version number a second time directly before installing? | yes / only at the offer | yes |
| UPD-010 | Linux: show the address if no browser opens? | yes / only log it | yes |
| UPD-011 | Windows: say so if "Start with Windows" could not be changed? | yes / silent as today | yes |
| UPD-012 | Linux: the same for "Start at sign-in"? | yes / silent as today | yes |
| UPD-013 | Still take over the sign-in entry of WinNotch (before 1.5.1)? | drop / build | drop, together with SET-006 |
| UPD-015 | Build an explicit "give memory back" step? | only if the measurement shows a need / always | only if needed |
| UPD-016 | Keep a switch to draw with the graphics card? | drop / keep | drop; decide the drawing technique in Phase 2 by measurement |
| UPD-017 | Add `THIRD-PARTY.txt` to both packages? Decided with UPD-022. | see UPD-022 | as there |
| UPD-019 | Will there be a Microsoft Store version of the Rust Holm, and when? | later, after the portable release / together / no more | later; the old Store version stays until then |
| UPD-020 | Which version number and island name does the first Rust release get? It must be higher than everything released before it. | 3.0.0 / next 2.x number | Decided by the planner: 3.0.0 "Grassholm": a small real island, a short single word, not used before |
| UPD-022 | Put the licences of the libraries used into both packages, as `THIRD-PARTY.txt`? Also decides UPD-017. | yes / no, only show them elsewhere | yes; tested with 2.10.1 before the first release |
| UPD-031 | Should Rust versions accept only updates signed by the maintainers? Safer if GitHub is taken over; but a lost key stops all updates. | checksum only, as today / add a signature | add a signature from the first Rust release, with a second key kept offline |
| UPD-032 | May the new updater work through company proxies and private addresses? | yes, protected by HTTPS, host list and checksum / block as 2.9.2 to 2.10.1 do | yes |
| UPD-033 | A copy that cannot update itself: add a link to the download page and translate the reason? | yes / as today | yes |
| UPD-034 | Should Holm end itself if it hangs 10 s after quitting, as up to 1.12.11? | bring back / leave out | bring back, on both systems |
| UPD-035 | Should Holm clean up left-overs of failed updates and the libraries the old app unpacked? | update left-overs only / both / nothing | update left-overs only, never a backup |
| UPD-036 | Which limits for size, memory, start time and idle processor time? | to be set after the measurement of 2.10.1 | wait for the baseline; until then "lower than 2.10.1 in all four" |
| UPD-038 | Extend the measurement to Linux and start time and leave other Holms alone? | yes / Windows only, as today | yes |
| UPD-041 | Use the efficiency mode of Windows again, as up to 1.12.11? | bring back if measured useful / leave out | try it in the measurement, bring back only if the notch stays smooth |

## Not carried over

- The switches of the .NET build (compression, garbage collector, precompiled code): without meaning in Rust. The lessons are in UPD-036.
- The PowerShell script as the way to swap the file: not required for updates between Rust versions; its guarantees are UPD-007 and UPD-008.
- The unused signature check for updates in the old app: replaced by the question UPD-031.
- Unused Windows helpers (forced exit, efficiency mode, working-set trim, others): the behaviour is UPD-034, UPD-041 and UPD-015; the leftovers themselves are WIN-049.
- The script that draws the app icon: the finished icon is reused.
- "Updates" entry with an icon in the right-click menu (1.6.1): replaced by the *Updates* page long ago.
- Checking every 6 hours (1.5.1 to 1.5.6): replaced by every 2 hours.
- Updates for 1.0.0 to 1.5.0 from inside the app: impossible, see UPD-020.
- Optional second build variant in the footprint workflow: it compared .NET build switches.
