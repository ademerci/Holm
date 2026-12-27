# Notifications, badges, downloads, privacy and status indicators, network page (NTF)

This area tells the user what is happening on the computer without a window: new messages and unread counts of six messengers, on request the notifications of every app, running and finished downloads, who uses the microphone or camera, Caps Lock, lost internet, VPN, USB drives, a nearly full disk and the battery. It also holds the "Wi-Fi" page of the Holm window with connection details and a speed test. Holm only observes: it never marks, removes or changes anything in the system or in another app.

Features: 28 (1 from the delta or the second pass). Owner decisions: 14.

Words used below:

- **Line**: one line that comes out of the closed notch (icon, text, value), 3 s unless stated otherwise (OVL-022). There is one slot: a newer line or message replaces the older one. If the notch is open, hidden for a fullscreen app or hidden by choice, the line is dropped, not kept for later.
- **Card**: icon, title, second line, up to three buttons (OVL-024). While the pointer rests on it, its time to disappear starts over.
- **Messenger**: one of the six apps of NTF-001.
- Which view wins when several want to show is defined in OVL-007.

## Features

### NTF-001 Messenger recognition
- **Behaviour:** Six apps count as messengers, in this fixed order: WhatsApp, Discord, Outlook, Telegram, Signal, Slack. A notification belongs to a messenger if its app id contains one of the messenger's id parts, or if it comes from another app (a browser) and its last line names one of the messenger's web addresses. The first column is also the key in `MutedApps` and `ReadToasts`.

| Key | App id contains | Program in front, without `.exe` | Web address | Colour | Link that opens it |
| --- | --- | --- | --- | --- | --- |
| `whatsapp` | `whatsapp` | `whatsapp`, `whatsapp.root` | `web.whatsapp.com` | `#25D366` | `whatsapp:` |
| `discord` | `discord` | `discord`, `discordptb`, `discordcanary` | `discord.com` | `#5865F2` | `discord:` |
| `outlook` | `outlook`, `windowslive.mail` | `olk`, `outlook`, `hxoutlook` | `outlook.office.com`, `outlook.office365.com`, `outlook.live.com`, `outlook.cloud.microsoft` | `#0F6CBD` | none |
| `telegram` | `telegram` | `telegram` | `web.telegram.org` | `#2AABEE` | `tg:` |
| `signal` | `whispersystems`, `signal-desktop` | `signal` | none | `#3A76F0` | none |
| `slack` | `slack` | `slack` | `app.slack.com` | `#E01E5A` | `slack:` |

- **Edge cases:**
  - Microsoft Teams is deliberately not a messenger, also not on the web: it never changes the unread count (NTF-009 can show its pop-outs).
  - Matching ignores upper and lower case; the first match wins. The app's display name is used only if the app id is empty.
  - An unsafe id matches nothing: over 256 characters, leading `-`, `..`, control characters, or any of `/ \ = " ' ; | & $` and the backtick.
  - The web address counts only in the last line, only if that line has at most 60 characters and there is another line before it. `discord.com` in a longer line, or in one before the last, does not make it a Discord message. The address line itself is not shown.
  - The program in front is recognised by its exact name first (`olk` is Outlook, `folk` is not), then by the id parts.
- **Platform:** both, same table. On Linux the browser's address line can be anywhere in the text; it is treated as the last line.
- **Acceptance:**
  - Given a notification from app id `5319275A.WhatsAppDesktop_…!App`, when it arrives, then it counts for WhatsApp.
  - Given a browser notification whose last line is `web.whatsapp.com`, when it arrives, then it counts for WhatsApp and that line is not shown.
  - Given a notification from Teams or from `teams.microsoft.com`, when it arrives, then no unread count changes.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-001`; `MessengersTests.Knows_the_messengers_by_their_app_id`, `.Ignores_other_apps`, `.Falls_back_to_the_display_name_without_an_app_id`, `.Knows_which_app_is_in_front`, `.Recognises_the_web_apps_in_a_browser`, `.Other_web_notifications_are_ignored`; `ClientPlatformSecurityTests.Messengers_ForApp_rejects_injection_payloads`

### NTF-002 New message pops out
- **Behaviour:** A new message from a messenger shows the app's logo, the sender (first line) and the text (second line) in the closed notch for 5 s, 350 × 54. Further lines are ignored, runs of blanks and line breaks become one blank. Setting `Messages` (default `true`, stored in `settings.json` as `TeamsMessages`, see NTF-008).
- **Edge cases:**
  - A notification without any text shows the app's name as title and no second line. A mail shows sender and subject.
  - If several arrive at once, only the newest pops out; all are counted.
  - The same notification id with changed content is a new message.
  - No pop-out during quiet hours (NTF-011), when muted (NTF-010), or when the notch is open, hidden or covered by a fullscreen app; the message is still counted.
  - If the messenger is in front, the message is read at once: no pop-out, no count (NTF-005).
  - Messages from before Holm started count but do not pop out (NTF-007).
- **Platform:** both. Windows needs the user's consent to notification access (NTF-008). Linux needs none, but sees only notifications sent while Holm runs, and never learns that a notification was closed. Notifications that apps send through the desktop portal are not seen on Linux.
- **Acceptance:**
  - Given Holm runs and Slack is not in front, when Slack notifies, then sender and text show for 5 s and the unread count rises by 1.
  - Given three new messages are found in one look, when they are shown, then only the newest pops out and the count rises by 3.
  - Given a Discord notification without text, when it arrives, then the pop-out says "Discord" and has no second line.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-002`; `analysis/platform-linux.md LNX-023`; `P2X` (sentence for NTF-002); `MessengersTests.Reads_sender_and_first_line`, `.A_mail_shows_sender_and_subject`, `.A_notification_without_text_shows_the_app_name`

### NTF-003 Unread count in the closed notch
- **Behaviour:** With unread messages and nothing more important to show, the closed notch shows a red pill (`#FF453A`, 16 px high, white text of 11 px) with the total at the left edge, followed by the logos of the apps, the app with the newest message first. While music plays, count and logos (18 px instead of 20 px) sit at the right of the player, before the timer and the equalizer; there too the count comes before the logos. Setting `ClosedNotchMessages` (default `true`): off hides count and logos in the closed notch; the open notch still lists the messages.
- **Edge cases:**
  - Above 99 the pill says `99+`.
  - An available Holm update adds 1 to the count and its own logo after the others (first, with a progress ring, while it installs), and shows even with `ClosedNotchMessages` off (UPD-005).
  - The count is the lowest view before idle: a timer, Focumon, a call, a download or playing music takes its place; only the player carries it along.
  - Designs with the instrument layout show the count without logos. Size 170 × 30 in the classic layout, 110 × 30 in the instrument layout. Beside music the player grows with the logos (MED-001).
  - With `HideOverBrowsers` on, a maximized browser makes the notch a slim bar; then the count is not visible (OVL-010).
- **Platform:** both.
- **Acceptance:**
  - Given 2 unread WhatsApp and 1 unread Slack messages and nothing playing, when the notch is closed, then it shows `3` and to its right both logos.
  - Given the same while music plays, then the count stands left of the logos beside the player.
  - Given 100 unread, then it shows `99+`.
  - Given `ClosedNotchMessages` is off and no update waits, then the closed notch shows no count and the open notch still lists the rows.
- **Old behaviour:** beside music the logos came first, then the count, although the 1.18.0 changelog promises the count always at the left.
- **Status:** restore? (the count's place beside music)
- **Source:** `analysis/notifications.md NTF-003`; `P2C-025`; `MessengersTests.Teams_pops_out_and_Spotify_stays_muted_by_default` (default of `ClosedNotchMessages`)

### NTF-004 Message rows in the open notch
- **Behaviour:** The open notch lists one row per messenger with unread messages, newest first: logo, sender, latest text, and the count in the app's colour (tooltip "Open <app>"). A click marks the app's messages as read, closes the notch and opens the app. While the pointer is over a row, an X (tooltip "Dismiss notification") takes the place of the count; it marks that app's messages as read without opening it. "Clear all" (icon U+E894, tooltip "Clear message notifications") does this for every row. The notch stays open after X and "Clear all".
- **Edge cases:**
  - Opening tries in this order: `https://<web address>` if the message came from a browser; the app by its id; the app's link scheme (`whatsapp:`, `discord:`, `tg:`, `slack:`; Outlook and Signal have none). If nothing works, a line says "Can't open <app>" (U+E783).
  - If only the number of messages is known (NTF-006), the row shows the app's name and "1 unread message" or "{0} unread messages". If there are messages with text too, the row shows the newest of those.
  - The count per app also says `99+` above 99.
  - "Clear all" leaves the row of a Holm update; that row has its own X (UPD-005).
  - Nothing is removed from the system's notification centre.
  - A message whose notification expires or is closed in the system stays unread in Holm until it is read there or in the app.
- **Platform:** both. The app is started by its Windows app id, on Linux by its desktop entry.
- **Acceptance:**
  - Given unread Discord messages, when the row is clicked, then Discord opens and its row and count are gone.
  - Given two rows, when the X of the first is clicked, then only the first row goes and no app opens.
  - Given any rows, when "Clear all" is clicked, then no rows remain and the system's notifications are unchanged.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-004`

### NTF-005 Read when the app is looked at
- **Behaviour:** When a messenger's window comes to the front, its messages count as read and its row and count disappear.
- **Edge cases:**
  - It counts only if the window is on the display where the notch is.
  - A messenger in a browser tab is not recognised as being in front.
  - Holm looks when the front window changes and every 1.5 s, whatever the settings.
  - After that the number on the app's icon counts from where it stood (NTF-006).
- **Platform:** both. Linux recognises only X11 and XWayland windows; program names cut to 15 characters (`telegram-deskto`) must still match.
- **Acceptance:** Given 2 unread Slack messages, when Slack is brought to the front on the notch's display, then the count is 0 within 1.5 s.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-005`; `BadgeCounterTests.Looking_at_the_app_clears_it_until_the_next_one`

### NTF-006 Counts from taskbar and launcher badges
- **Behaviour:** If a messenger shows a number on its taskbar icon (Windows) or launcher icon (Linux), Holm uses it, also when the app sends no notification. If the number rises, Holm waits 1.5 s for a notification that says more; without one, a pop-out with the app's name as title says "1 unread message" or "{0} unread messages". After the user looked at the app, only what came since counts: seen at 2, then 3, is one unread message.
- **Edge cases:**
  - The first number seen counts as unread but does not pop out.
  - A number that falls is never announced. It lowers the count only as far as the messages with text allow: those stay until they are read. 0 or a badge that vanishes marks the app's messages read.
  - If the number falls after the user looked at the app, the "already seen" number falls with it. Seen at 3, then 2, then 3 again: one unread message, and it counts as new.
  - A badge that is only a symbol (a dot) is ignored; the last number stays.
  - If the badge is higher than the messages with text, the difference is one extra entry without text. Its line names all that is unread by the badge, not only the difference: badge 5 and two messages with text read "5 unread messages".
  - A muted messenger's badge is ignored (NTF-008).
  - Windows: the same number set again counts as a new message, because some apps count chats, not messages. After the user looked at the app that is one unread message. Linux gives no sign of this, so an equal number never pops out.
- **Platform:** Windows reads a private copy of the system's own, undocumented notification database (seen within about 3 s), without needing notification access. Linux reads the launcher signal many apps send: numbers 0 to 9999, at most 256 apps; a number set before Holm started appears only with its next change.
- **Acceptance:**
  - Given WhatsApp was not looked at, when its badge goes from 2 to 3 and no notification follows within 1.5 s, then a pop-out with the title "WhatsApp" says "3 unread messages".
  - Given it goes to 0, then the WhatsApp row disappears.
  - Given Holm starts on Windows with a badge of 5, then the count is 5 and nothing pops out.
  - Given the badge was seen at 3, when it goes to 2 and back to 3, then nothing pops out at 2, and at 3 one message is unread and counts as new.
- **Old behaviour:** Linux worked like this. On Windows, from the code and not observed, every change of a badge made its whole number unread again: seen at 2, then 3, gave 3 unread messages, and seen at 3, then 2 (one read in the app), popped out "2 unread messages". The old tests cover only the way without this.
- **Status:** decide (what counts as new on Windows after a look)
- **Source:** `analysis/notifications.md NTF-006`; `analysis/platform-windows.md WIN-038`; `analysis/platform-linux.md LNX-024`; `P2X` (sentence for NTF-006); `BadgeCounterTests` (all)

### NTF-007 Older messages and read marks across a restart
- **Behaviour:** Notifications already in the system when Holm starts watching count as unread and are listed, but do not pop out; only those from the start on do. Messages that were read in Holm stay read after a restart, although Windows still keeps their notifications.
- **Edge cases:**
  - The newest 256 read marks are kept (`ReadToasts` in `settings.json`). They hold the notification's id, app and time, never the sender or text, and are not synced.
  - If the system reuses an id for a new message, that message is new and pops out.
- **Platform:** Windows. Linux keeps no old notifications: after a restart there are neither old messages nor read marks, so messages unread before the restart are no longer listed.
- **Acceptance:**
  - Given three unread WhatsApp notifications in Windows, when Holm starts, then the count is 3 and nothing pops out.
  - Given a WhatsApp notification dismissed in Holm but still in the Windows notification centre, when Holm restarts, then it is not unread.
  - Given `settings.json` after dismissing a message, then neither its sender nor its text is in the file.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-007`; `P2C-018`; `P2F-006` (notification checks of the visual self-test, to be ported as ordinary tests)

### NTF-008 Messages on or off, mute per messenger, access hint
- **Behaviour:** Right-click › Customize › Messages has "Show messages", a check mark per messenger, and a hint when Holm cannot read notifications. Settings: `Messages` (default `true`) and `MutedApps` (default empty; keys `whatsapp`, `discord`, `outlook`, `telegram`, `signal`, `slack`). An unchecked messenger is ignored completely: no pop-out, row or count.
- **Edge cases:**
  - While "Show messages" is off, the check marks per messenger cannot be clicked and the hint does not show.
  - **Two names for one setting:** in `settings.json` it is stored as `TeamsMessages`; in account sync it is called `Messages`. Both names must stay as they are.
  - Windows asks for access at the first start. If access is missing, Holm checks again, without asking, each time the notch opens, so access granted later works without a restart. Only with "Show messages" on; with `AllNotifications` alone it takes a restart, or switching it off and on (WIN-037).
  - Switching "Show messages" on while access is refused opens the system's settings page for it.
  - If access is withdrawn while Holm runs, texts are missing but the badge counts of NTF-006 go on.
  - Switching "Show messages" off clears all rows and counts at once, also while `AllNotifications` stays on.
  - A change that arrives by account sync takes effect at once, without a restart, and opens no system page.
- **Platform:** both. Hint on Windows when refused: "Allow notification access…", which opens `ms-settings:privacy-notifications`; when Windows does not offer it: "Windows doesn't share notification text here – app badge counts only". On Linux when the session bus refuses: "Session D-Bus monitoring is unavailable – app badge counts only". The last two cannot be clicked.
- **Acceptance:**
  - Given Discord is unchecked, when Discord notifies, then there is no pop-out, row or count.
  - Given Windows refuses access, when the menu opens, then it shows the hint, and badge counts still appear.
  - Given `Messages` is switched on on another signed-in computer, when the sync arrives, then new messages show here without a restart.
  - Given unread rows and `AllNotifications` on, when "Show messages" is switched off, then rows and count are gone.
  - Given Linux and the session bus connection breaks, when it is available again, then new messages show again without a restart.
- **Old behaviour:** after a sync the setting worked only from the next start; with `AllNotifications` on, rows and count stayed on screen after switching messages off; on Linux a broken connection was never restored and nothing said so. Both settings could be changed only in the right-click menu, not on a settings page.
- **Status:** keep, fix (takes effect after a sync; no leftover rows; Linux reconnects)
- **Source:** `analysis/notifications.md NTF-008`; `analysis/platform-linux.md LNX-023`; `P2T-001`; `QuietHoursTests.Settings_from_before_quiet_hours_still_load`; leftover rows: old code `Holm.App/NotchWindow.Messages.cs:192-200, 520-528`

### NTF-009 Notifications of all apps
- **Behaviour:** With `AllNotifications` (default `false`, "All notifications in the notch") the notifications of all other apps pop out too, for 5 s: the app's own icon (28 px; without one a chat sign on `#5B5FC7`), the first line as the title, the rest joined with " · ". Two switches exclude noisy apps: `TeamsPopups` (default `true`) and `SpotifyPopups` (default `false`, so that track changes do not pop out). Both only matter while `AllNotifications` is on. Teams is an app id with `MSTeams`, `MicrosoftTeams` or `squirrel.Teams` in it, or just `Teams` or `Microsoft Teams`; Spotify is one with `Spotify` in it (upper and lower case do not count).
- **Edge cases:**
  - Switching it on starts reading notifications and asks for access; if access is refused, the system's settings page for it opens. This happens only on the computer where the user switched it, never through account sync.
  - The system still shows its own banner. The switch's help says "Use Do Not Disturb to hide duplicate system banners."
  - The text is cut at 200 characters plus "…". Without any text the app's name is the title.
  - These notifications never count as unread and leave no row. They pop out even if their app is in front.
  - Of several at once only the newest pops out. Quiet hours and mute apply; a chosen person (NTF-011) is looked for in the title.
  - Only notifications that arrive after Holm began to read them pop out. One that is replaced under the same id does not pop out again.
  - Teams in a browser is not recognised as Teams, so `TeamsPopups` does not hold it back.
  - Messengers are not "other apps": with `Messages` off or the messenger unchecked, their notifications do not pop out here either.
  - Switched off with `Messages` off too, Holm stops reading notifications.
- **Platform:** both; Linux without a system page to open.
- **Acceptance:**
  - Given it is on, when a calendar app notifies, then it pops out and the unread count stays the same.
  - Given `SpotifyPopups` is off, when the track changes, then nothing pops out.
  - Given access is refused, when the user applies the switch, then the system's settings page opens; given access is granted, then nothing opens.
  - Given it is switched on on another signed-in computer, when the sync arrives, then no system page and no question appears here.
- **Old behaviour:** a synced change also asked for access and opened the settings page on a computer nobody was using. The 1.12.0 changelog promised an offer to open Windows' own notification settings (for Do Not Disturb); the app only names it in the help text.
- **Status:** keep, fix (no system page through sync)
- **Source:** `analysis/notifications.md NTF-009`; `P2C-009`; `P2T-001`; `MessengersTests.Knows_Teams_so_it_can_be_muted`, `.Knows_Spotify_so_it_can_be_muted`, `.Teams_pops_out_and_Spotify_stays_muted_by_default`

### NTF-010 Mute pop-outs
- **Behaviour:** One switch, in the right-click menu and on the settings page "Pop-outs" ("Unread counts stay visible."), silences all pop-outs of messages and of other apps' notifications until it is switched back. `MutePopOuts` (default `false`). The open notch says "Pop-outs muted · right-click to switch back on".
- **Edge cases:**
  - It is stronger than the exceptions of the quiet hours: chosen people and apps are muted too.
  - Unread counts and rows go on.
  - It does not touch other pop-outs: USB, disk, battery, internet, downloads and everything from friends still show (table in *Cross-area behaviour*, question in NTF-028).
  - It applies to this computer only and is not synced.
  - Menu and settings page always show the same state.
- **Platform:** both.
- **Acceptance:**
  - Given it is on, when a chosen person writes, then nothing pops out and the count rises.
  - Given it is on, when a USB stick is plugged in, then its card still shows.
  - Given it is switched in the menu while the settings page is open, then the switch there follows.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-010`; `P2F` Step 4 (table)

### NTF-011 Quiet hours and exceptions
- **Behaviour:** Between two times of day messages and other apps' notifications do not pop out, except from chosen apps and people; they still count. Settings: `QuietHours` (default `false`), `QuietFrom` `"22:00"`, `QuietUntil` `"07:00"`, `QuietVips` (default empty). Right-click › Customize › Quiet hours offers: on/off, From 20:00, 21:00, 22:00, 23:00 or 00:00, Until 05:00 to 09:00 by the hour, and "Still pop out:" with the six messengers, up to 8 senders of messages that are unread now, and everyone chosen before. The open notch says "Quiet until {0}", or "Quiet until {0} · VIPs still pop out" if there are exceptions; if pop-outs are muted too, only that note shows (NTF-010).
- **Edge cases:**
  - The start time belongs to the quiet hours, the end time does not. The range may pass midnight. Equal times mean never quiet.
  - Times are read as `h:mm` or `hh:mm`, blanks around them allowed (`7:30`, ` 00:00 `). `24:00`, `22`, words, empty and missing values are no time. If either time cannot be read, nothing is silenced.
  - Exceptions are stored as `app:<key>` and `who:<name>`, for example `app:whatsapp`, `who:Lena`. An app must match exactly, in any case.
  - A person matches as whole words anywhere in the title, in any case and any alphabet: `Lena` matches "Lena Hoffmann" and "Family: Lena", not "Magdalena".
  - The name is literal text, never a pattern: `who:Team (Berlin)` matches that name. `who:` or `app:` without a name, and entries without one of the two prefixes, match nothing.
  - Recent people are listed newest first, each once whatever the case, with the newest spelling.
  - Quiet hours also silence the ring tone of a friend's call (CAL-013). They silence nothing else (NTF-028).
- **Platform:** both. The computer's local time counts.
- **Acceptance:**
  - Given 22:00 to 07:00 and `who:Lena`, when "Lena Meier" writes at 23:30, then it pops out; when "Helena" writes, then it does not, but the count rises.
  - Given 22:00 to 07:00, when a message arrives at 22:00, then it is silent; when one arrives at 07:00, then it pops out.
  - Given `QuietFrom` is "late", when a message arrives at 23:00, then it pops out.
  - Given a settings file from before quiet hours, when it is loaded, then they are off, 22:00 to 07:00, without exceptions, and `MutedApps` is kept.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-011`; `P2X` (two sentences for NTF-011: time formats, literal names); `QuietHoursTests` (all)

### NTF-012 Running download
- **Behaviour:** When a browser saves a file into the Downloads folder, the closed notch shows its name, size so far and speed ("12.4 MB · 3 MB/s"): for 4 s even over playing music, afterwards whenever no music plays. The open notch has a row with the same text. Several at once: "{0} downloads" with the sums. Closed size 330 × 34. Setting `Downloads` (default `true`).
- **Edge cases:**
  - Recognised by the browser's temporary file directly in the Downloads folder: names ending in `.crdownload`, `.part`, `.partial`, `.opdownload`, `.download`, in any case. Subfolders and other target folders are not watched.
  - The total size is unknown, so there is no percentage or remaining time.
  - Temporary files that were there at the start are leftovers and are ignored; so are ordinary files.
  - The browser's placeholder is recognised by its shape, not by the English word: a name without a dot whose last word is only digits (`Unconfirmed 123456`, `Nicht bestätigt 987`). It shows as "Downloading…" until the real name is known. `report 2024.pdf` is a real name.
  - The speed is smoothed (60 % old, 40 % new, twice a second) and shown from 1024 B/s. If the file stops growing, the speed runs down and disappears; name and size stay as long as the temporary file exists, and nothing says that the download is stuck.
  - Sizes: B without, KB and MB with up to one, GB with up to two decimals. The decimal sign follows the system's language.
  - If the Downloads folder does not exist yet, watching begins as soon as it does.
- **Platform:** both. Folder: the one set in Windows, else `Downloads` in the user's folder; on Linux the one set in `user-dirs.dirs`, else `~/Downloads`.
- **Acceptance:**
  - Given `video.mp4.crdownload` appears and grows, then the notch shows `video.mp4`, the size and the speed.
  - Given a leftover `.part` file, when Holm starts, then nothing shows.
  - Given a download at 3 MB/s, when the file stops growing, then the speed falls with each look and is gone after about 10 s.
  - Given the Downloads folder is missing at the start, when it is created and a download begins, then the download shows.
- **Old behaviour:** without the folder at the start, the feature stayed off without a message until a restart or until the setting was switched.
- **Status:** keep, fix (Downloads folder missing at the start)
- **Source:** `analysis/notifications.md NTF-012`; `P2X` (two sentences for NTF-012: placeholder, stalled speed); `DownloadWatcherTests.Names_the_download`, `.Follows_a_Chrome_download_to_the_end`, `.Leftovers_from_before_are_ignored_and_other_files_too`, `.Measures_the_speed`; `LinuxShellTests.Downloads_folder_comes_from_user_dirs`

### NTF-013 Download finished
- **Behaviour:** A finished download shows a card "Downloaded" with a green check mark, name and size and the buttons Open and Show (in the folder), for 6 s.
- **Edge cases:**
  - Finished means: the temporary file was renamed to its final name; or it was deleted and, 1 s later, the final file exists, is not empty and was changed no earlier than 2 s before the download began (browsers that copy instead of rename).
  - Otherwise the download was cancelled and vanishes without a message.
  - Risky files get "Show" and "OK", never "Open": programs, scripts, installers, disk images, Office files with macros, links, files without an extension, and files whose content is a program whatever their name (SET-024).
  - If another card is showing, it stays, and only a line "Downloaded <name>" comes out.
  - Every finished download triggers a check of the disk space 10 s later (NTF-022).
- **Platform:** both.
- **Acceptance:**
  - Given `photo.jpg` finishes, then the card offers Open and Show.
  - Given `setup.exe` finishes, then the card has no Open button.
  - Given a download is cancelled in the browser, then no card shows and the row disappears.
  - Given a browser writes the final file as a copy and deletes the temporary one, then the download counts as finished, not cancelled.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-013`; `DownloadWatcherTests.Follows_a_Chrome_download_to_the_end`, `.Follows_a_Firefox_download_to_the_end`, `.A_cancelled_download_is_reported_as_such`, `.A_browser_that_copies_instead_of_renaming_still_finishes`

### NTF-014 Microphone and camera dots
- **Behaviour:** While any app records, every view of the closed notch shows a dot of 7 px at the right: orange `#FF9F0A` for the microphone, green `#30D158` for the camera. If both are in use, both show side by side, orange first, 4 px apart. Setting `Privacy` (default `true`, "Microphone and camera dot").
- **Edge cases:**
  - One dot stands for all apps using that sensor.
  - In the open notch the rows of NTF-016 take over.
  - While a dot shows, the notch does not shrink to the slim bar.
  - There is no indicator for location.
  - Switching `Privacy` off does not stop call detection (CAL-026), which uses the same information.
  - If a program crashed while recording, its dot goes within about 5 s; a Windows Store app's leftover entry expires after 12 h.
- **Platform:** both. Linux sees only the user's own programs, and leaves out volume-control programs that merely measure the level.
- **Acceptance:**
  - Given an app opens the camera, then a green dot shows; when it stops, then the dot goes.
  - Given a video call uses both, when the notch is closed, then an orange and to its right a green dot show.
  - Given `Privacy` is off, when an app records, then no dot shows.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-014`; `analysis/platform-windows.md WIN-033 to WIN-035`; `analysis/platform-linux.md LNX-026`; `P2C-024`

### NTF-015 "App is using the microphone"
- **Behaviour:** When an app starts recording, a line says "{app} is using the microphone" (U+E720) or "… the camera" (U+E714). It needs `Privacy`.
- **Edge cases:**
  - It is said each time an app starts recording again.
  - If several start at once, only one is named, a camera before a microphone.
  - Not said: for apps already recording when Holm starts or when `Privacy` is switched on; for the microphone of a call shown by CAL-026; for Handy while `Dictation` is on (TLB-013); for Holm's own calls.
  - The name must be the app the user knows, not a system service in between.
- **Platform:** both. Windows takes the name from a short list of known apps, else from the program's description (at most 30 characters), else its file name. Linux shows the program's process name.
- **Acceptance:**
  - Given Holm runs, when OBS opens the camera, then the line shows once and the dot stays; when OBS closes and opens the camera again, then the line shows again.
  - Given a call between two Holm users on Windows or Linux, when it begins, then no line says that Holm uses the microphone.
  - Given an app on Linux uses the camera through PipeWire, then the line does not name PipeWire as the app.
- **Old behaviour:** from the code, on Windows Holm announced itself in its own calls (on Linux it leaves itself out), and on Linux a camera used through PipeWire was reported under the service's name. Neither was observed in a run.
- **Status:** keep, fix (Holm's own calls; PipeWire's name instead of the app's)
- **Source:** `analysis/notifications.md NTF-015`; `analysis/calls.md CAL-026`; `analysis/platform-linux.md LNX-026`

### NTF-016 Who records, and mute for every app
- **Behaviour:** The open notch has one row per sensor in use: the names of the apps, "· microphone · for 12 min", and for the microphone a button Mute or Unmute (Unmute is red) that mutes it for every app (tooltips "Mute the microphone for every app", "The microphone is muted for every app").
- **Edge cases:**
  - Under one minute it says "just now", from 60 minutes on "for {0} h {1} min". Several apps share one row with the longest time.
  - The microphone of a call that has its own row (CAL-026) is not listed a second time.
  - The button is missing if the system does not allow muting.
- **Platform:** both. Windows mutes the default microphone and the default one for calls together. Linux mutes the default source, and the time counts from when Holm first saw the recording.
- **Acceptance:**
  - Given an app records, when Mute is clicked, then the system's microphone is muted and the button says Unmute.
  - Given Windows has different default microphones for calls and recording, when Mute is clicked, then both are silent.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-016`; `analysis/platform-windows.md WIN-036`

### NTF-017 Caps Lock hint
- **Behaviour:** Pressing Caps Lock shows "Caps Lock on" with "ABC" in orange for 2 s, or "Caps Lock off" with a dimmed "abc" for 1.5 s. Setting `CapsLock` (default `true`).
- **Edge cases:** One hint per press, however long the key is held. None at the start. Other lock keys cause nothing.
- **Platform:** both. Linux needs an X display (X11 or XWayland); whether it works while a native Wayland window has the keyboard is not known.
- **Acceptance:**
  - Given Caps Lock is off, when it is pressed, then "Caps Lock on" shows for 2 s.
  - Given the key is held down, then only one hint shows.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-017`; `analysis/platform-linux.md LNX-009`; `CapsLockTests.Counts_a_press_once_however_long_it_is_held`, `.Settings_from_before_the_caps_lock_hint_still_load`

### NTF-018 Internet lost and back
- **Behaviour:** When the internet has been gone for 2 s, a line says "No internet" with a red icon for 5 s (U+EB63). When it returns, "Back online" with a green icon and "after 3 min" shows for 4 s (U+E774). The texts keep the normal text colour. Setting `Connectivity` (default `true`, "Internet connection lost").
- **Edge cases:**
  - Holm contacts no server to find out and polls nothing; it trusts the system's verdict.
  - An interruption under 2 s is never mentioned. Each outage is told once. "Back online" follows only an outage that was told.
  - Nothing is said while the computer sleeps and for 45 s after waking. An outage that was running when it went to sleep, or that begins in those 45 s, is not told later either. Starting without internet says nothing.
  - If the line could not be shown (notch open or hidden), the outage counts as told and "Back online" still comes.
  - The duration is cut, not rounded: at least "1 s", then "40 s", "3 min" (185 s), "1 h", "1 h 5 min".
- **Platform:** both. A network without internet, such as a hotel login page, counts as offline. Linux without NetworkManager only knows whether any network is up.
- **Acceptance:**
  - Given online, when the connection drops for 1 s, then nothing shows.
  - Given online, when it drops for 3 minutes, then "No internet" and later "Back online · after 3 min" show, once each.
  - Given the laptop wakes, when the network takes 30 s to return, then nothing shows.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-018`; `analysis/platform-windows.md WIN-030`; `analysis/platform-linux.md LNX-021`; `P2X` (sentence for NTF-018); `OutageTests` (all)

### NTF-019 VPN indicator
- **Behaviour:** While a VPN is connected, the idle closed notch shows a small lock (U+E72E), and the open notch a green lock beside the batteries whose tooltip says "VPN connected: {name}". A line says "VPN connected" with a green lock and the name, or "VPN disconnected" with a plain one. Setting `Vpn` (default `true`).
- **Edge cases:**
  - Recognised by words in the network adapter's name or description, in lower case. The first word that fits names the VPN: `nordlynx`, `nordvpn` NordVPN; `protonvpn`, `proton vpn` Proton VPN; `mullvad` Mullvad; `expressvpn` ExpressVPN; `surfshark` Surfshark; `cyberghost` CyberGhost; `windscribe` Windscribe; `private internet access` PIA; `cloudflare warp` Cloudflare WARP; `anyconnect` Cisco AnyConnect; `cisco` Cisco VPN; `pangp`, `globalprotect` GlobalProtect; `forticlient`, `fortinet` FortiClient; `pulse secure` Pulse Secure; `ivanti` Ivanti; `sonicwall` SonicWall; `check point` Check Point; `zscaler` Zscaler; `wireguard` WireGuard; `openvpn`, `tap-windows` OpenVPN; `wintun`, `vpn` VPN.
  - Never a VPN, whatever else the text says: `hyper-v`, `vethernet`, `virtualbox`, `vmware`, `loopback`, `teredo`, `isatap`, `6to4`, `ip-https`, `bluetooth`, `wsl`, `docker`, `npcap`, `kernel debug`.
  - Adapters that are not up are ignored: an installed but unconnected VPN is no VPN.
  - A VPN connection made in Windows itself shows the name the user gave it. An unknown tunnel is just "VPN"; then line and tooltip show no name.
  - Tailscale (`tailscale` in the text) counts only while it has an address in its own network, `100.64.0.0/10` or `fd7a:115c:a1e0::/48`. If all traffic goes through another computer of that network, the name is "Tailscale · exit node". A full VPN wins over Tailscale that only reaches its own network.
  - A VPN already connected at the start, or when the setting is switched on, gets the lock but no line. Changes are announced about 1.5 s after the network has settled.
- **Platform:** both. Linux also goes by the interface name: `wg…` is WireGuard, `ppp…` is a VPN, `tun…` and `utun…` are a VPN if they have an IPv4 address.
- **Acceptance:**
  - Given the WireGuard adapter comes up, then within about 2 s "VPN connected" with "WireGuard" shows and the lock appears.
  - Given only a Hyper-V adapter or an unconnected VPN adapter exists, then there is no lock.
  - Given Tailscale is connected and uses an exit node, then the name is "Tailscale · exit node"; without an exit node it is "Tailscale".
  - Given NordVPN and Tailscale are both up, and Tailscale uses no exit node, then the name is "NordVPN".
- **Old behaviour:** "Tailscale · exit node" (promised in 1.12.0) could never appear, because the app never found out where the traffic goes; it always said "Tailscale".
- **Status:** keep, fix (name the exit node)
- **Source:** `analysis/notifications.md NTF-019`; `P2C` (dead code: Tailscale exit node); `P2S` T147, T253; `P2X` (sentence for NTF-019); `VpnWatcherTests` (all), `VpnUnixTests.Tunnels_with_an_IPv4_address_are_VPNs`; lock without a visible name: old code `Holm.App/NotchWindow.Devices.cs:99-105`

### NTF-020 USB drive plugged in
- **Behaviour:** Plugging in a USB stick or memory card shows a card with its name and "29.8 GB · 12 GB free" and the buttons Open and Eject, for 8 s (U+E88E). While it is plugged in, the open notch has a row for it with the same buttons. Setting `UsbDrives` (default `true`).
- **Edge cases:**
  - A drive already present at the start gets a row, no card.
  - If another card or the share view is showing, there is only the row.
  - If the drive is pulled out, card and row disappear.
  - A full drive shows only its size; an unknown size shows "Removable drive"; a drive without a name is "USB drive". Under 1 GB the size is in MB; from 100 GB on it has no decimals, below at most one.
- **Platform:** both. Windows shows only drives that Windows itself calls removable, so most external hard disks do not appear; the name is "Label (E:)". Linux shows whatever the desktop mounts for the user under `/run/media/<user>` or `/media/<user>`, also if that folder is created only with the first drive.
- **Acceptance:**
  - Given a stick is plugged in, then the card shows name and free space, and Open opens it in the file manager.
  - Given it is pulled out, then card and row vanish.
  - Given Linux and `/run/media/<user>` does not exist when Holm starts, when the first stick is plugged in, then its card shows.
- **Old behaviour:** Linux watched the two folders only if they existed at the start, so the first stick after a boot could go unnoticed.
- **Status:** keep, fix (first drive on Linux)
- **Source:** `analysis/notifications.md NTF-020`; `analysis/platform-linux.md LNX-022`; `analysis/platform-windows.md WIN-032`; `RemovableDriveTests.A_folder_is_a_drive_once_it_is_a_mount_point`

### NTF-021 Eject a USB drive
- **Behaviour:** Eject shows "Ejecting <name>…", then "Safe to remove" with the name for 5 s, or "Can't eject <name>" with the reason for 8 s.
- **Edge cases:**
  - Only a drive that is still removable may be ejected; an internal disk never.
  - "Ejecting…" stays until the result is known.
  - "Safe to remove" stays when the drive then disappears.
  - If the drive was unmounted but could not be switched off (Linux), the message says so.
  - A tool that does not answer is given up after 20 s with a message (Linux).
- **Platform:** both. Windows tries three times, half a second apart, then "It's still in use – close what's open on it"; other reasons are "Not a removable drive", "Can't find the drive", "Can't find the device" and "It didn't let go". Linux: "An app still uses it", "It's no longer mounted", "It didn't let go", "Invalid drive path", "<tool> timed out", "<tool> isn't installed", "The drive was unmounted. Power off failed. …", or the first line of the system tool's answer.
- **Acceptance:**
  - Given a file on the stick is open, when Eject is clicked, then "Can't eject" shows with a reason and the row stays.
  - Given nothing is open, when Eject is clicked, then "Safe to remove" shows and the row goes.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-021`; `analysis/platform-windows.md WIN-032`; `analysis/platform-linux.md LNX-022`; `RemovableDriveTests.A_drive_command_times_out_while_its_output_streams_are_open`; `ClientPlatformSecurityTests.LinuxRemovableDrivesPlatform_requires_dev_prefix_for_block_devices`

### NTF-022 Disk almost full
- **Behaviour:** When the system drive runs low, a card says "Your drive is almost full" with "8.4 GB free · 6 %" and the buttons "Clean up" and OK, for 20 s (U+EDA2). Setting `DiskWarning` (default `true`, "Low disk space warning").
- **Edge cases:**
  - Low means under 10 % or under 10 GB free (1 GB = 1024³ bytes). A drive of unknown size is never low.
  - It warns once, also across restarts (`DiskWarned` in `settings.json`, not synced), and again only after at least 12 % **and** 12 GB were free in between. A system drive too small for 12 GB therefore warns only once ever.
  - The size has one decimal below 10 GB and is cut to whole GB from 10 GB on; the percentage is cut too, never rounded up. 23.9 of 256 GB reads `23 GB free · 9 %`, 0.2 of 128 GB `0.2 GB free · 0 %`. The decimal sign is always a point.
  - Checked 10 s after the start, 10 s after each finished download, 10 s after waking, and every hour. While another card shows, or while the notch is hidden, the warning waits; it counts as given only once it was shown.
- **Platform:** both. "Clean up" opens `ms-settings:storagesense` on Windows; on Linux the first installed of baobab, filelight and qdirstat, else the home folder.
- **Acceptance:**
  - Given 9 GB of 500 GB free, then the card shows once, also after a restart.
  - Given it recovers to 13 GB of 500 GB (under 12 %), when it falls again, then no second warning shows; given it recovers to 13 % and at least 12 GB, then the next low warns again.
  - Given a fullscreen app runs when the drive gets low, when the app is closed, then the warning shows.
- **Old behaviour:** during a fullscreen app the warning was used up without being seen.
- **Status:** keep, fix (warning lost during a fullscreen app)
- **Source:** `analysis/notifications.md NTF-022`; `P2F` Step 4 (table: "shown unseen, used up"); `P2X` (two sentences for NTF-022: text format, unknown size); `DiskSpaceTests` (all)

### NTF-023 Charging and low battery
- **Behaviour:** Plugging in the charger shows "Charging" with the percentage in green and a battery. On battery, "Low battery" shows with the percentage in red when the level reaches or passes 20, 10 and 5 %. There is no setting for either.
- **Edge cases:**
  - Each of the three levels warns once on the way down, also if a reading jumps over it. If one reading passes several levels, one line shows.
  - Nothing at the start, on unplugging, or when the battery becomes full. Plugging in at 100 % does show "Charging 100%". A computer without a battery shows nothing.
  - The level is read when the system reports a change, every minute, and when the notch opens.
- **Platform:** both. On Linux several batteries count as their average, and the battery of a mouse or keyboard is never the computer's (LNX-018).
- **Acceptance:**
  - Given 21 % on battery, when the next reading is 20 %, then "Low battery 20%" shows once.
  - Given 21 % on battery, when the next reading is 19 %, then "Low battery 19%" shows once.
  - Given the charger is plugged in, then "Charging" shows with the percentage.
- **Old behaviour:** the warning came only if a reading was exactly 20, 10 or 5 %; a jump from 21 to 19 % gave none.
- **Status:** keep, fix (levels that are jumped over)
- **Source:** `analysis/notifications.md NTF-023`; the same behaviour is `analysis/media.md MED-020`; `P2S` T146

### NTF-024 Battery chips and Bluetooth device battery
- **Behaviour:** The open notch shows a chip with the computer's battery and one for each connected Bluetooth device that reports a level: icon, name (cut at 100 px), battery, percent. The computer's chip has no name. When a device connects, a line shows its name and level; when a device's battery falls to 15 % or less, the line shows the percentage in red.
- **Edge cases:**
  - The battery picture is green with a bolt while the computer is plugged in and red at 20 % or less.
  - A device that is reported twice shows without error. If the chips do not fit in one line, they wrap and the notch grows.
  - Devices already connected at the start cause no line.
- **Platform:** both. Where the levels and icons come from: WIN-022, LNX-019.
- **Acceptance:**
  - Given headphones at 80 % are connected, when the notch opens, then a chip shows their level.
  - Given the notch is closed, when headphones connect, then a line shows their name and level.
  - Given a connected mouse at 16 %, when it falls to 15 % while the notch is closed, then a red line shows once.
- **Old behaviour:** Bluetooth was read only at the start and whenever the notch opened, and lines are dropped while it is open; so the two lines practically never appeared.
- **Status:** decide (build the two lines properly, or drop them; the chips stay)
- **Source:** `analysis/notifications.md NTF-024`; the same behaviour is `analysis/media.md MED-019, MED-021`

### NTF-025 Network page: connection details
- **Behaviour:** The page "Wi-Fi" of the Holm window (also right-click › "Wi-Fi and speed test…") lists what the computer knows about its connection: Connection (Wi-Fi or Ethernet), Network (the Wi-Fi's name), Signal ("4 of 5 bars"), Link speed, IPv4 address, IPv6 address, Gateway, DNS servers, DHCP ("On" or "Off (fixed address)"), DNS suffix, MAC address, Adapter. A click on a value copies it, and the row's name says "Copied" for 1.5 s ("Click a value to copy it."; tooltip "Click to copy").
- **Edge cases:**
  - One IPv4 and one IPv6 address show: never a link-local one, a temporary privacy address only if there is no other. Several gateways or DNS servers are joined with ", ". The MAC address reads `A4-5E-60-12-AB-CD`, the link speed "866 Mbps" or "1 Gbps".
  - A row without a known value is left out. Nothing is sent anywhere to find the details.
  - All rows describe the same connection: the one that reaches the internet.
  - The page refreshes 1 s after an address change. Without a network it says "Not connected to a network."
  - If the clipboard is busy, nothing is copied and "Copied" does not show.
  - The hint for a hidden Wi-Fi name is not a value and cannot be copied.
  - If the system's answer takes too long, the page shows what it has instead of waiting for ever.
- **Platform:** both. Windows can hide the Wi-Fi's name: "Name hidden by Windows (location is off)". Linux has no DHCP row; Wi-Fi details need `nmcli`.
- **Acceptance:**
  - Given Wi-Fi is connected, when the page opens, then name, bars and IPv4 address show; when the IPv4 address is clicked, then it is on the clipboard.
  - Given a Linux computer with two active adapters, when the page opens, then address and link rows belong to the same adapter.
  - Given `nmcli` does not answer, when the page opens on Linux, then the other rows still show.
- **Old behaviour:** on Linux with several adapters the address rows could describe another adapter than the link rows; a hanging `nmcli` kept the page empty; a connection with only IPv6 had no link rows there. A click copied the hint text as if it were the name.
- **Status:** keep, fix (rows of one adapter, no endless waiting, hint not copied)
- **Source:** `analysis/notifications.md NTF-025`; `analysis/hub.md HUB-022`; `analysis/platform-linux.md LNX-021`; `analysis/platform-windows.md WIN-031`; `P2S` T071, T304

### NTF-026 Speed test
- **Behaviour:** On the "Wi-Fi" page, Start measures ping, then download, then upload against Cloudflare, about 15 s in all, with the value changing live ("Measuring ping…", "Measuring download…", "Measuring upload…"). At the end the download is the big number, beside ping, download and upload, and a line says "Via Cloudflare (ZRH) · public IP …". During the upload the big number is the upload. Before the first test the values are "–" and it says "Tests ping and speed in about 15 seconds." and "Cloudflare speed test. Uses up to 600 MB." While it runs, the button is Stop; afterwards it is Again (or Start if no test was completed).
- **Edge cases:**
  - It runs only on the user's click; never by itself. Leaving the page stops it.
  - Each of download and upload takes 7 s or ends early at 300 MB. The first 1.5 s do not count, because connections speed up first. Each runs over four connections at once, download in pieces of 25 MB, upload in pieces of 8 MB.
  - The ping is the median of 8 answers; a ping without an answer for 5 s ends the test.
  - A part fails only if no data came through at all: "The test server couldn't be reached. Check the connection and try again." Stop shows "Stopped." In both cases the values of the last completed test come back.
  - Speeds have no decimals from 100 Mbps, one from 10, two below. The ping has one decimal below 10 ms.
  - Results are not stored.
- **Platform:** both. Whether it works behind a company proxy is not known.
- **Acceptance:**
  - Given internet, when Start is clicked, then ping, download and upload show within about 20 s.
  - Given a running test, when Stop is clicked or another page is opened, then the traffic ends.
  - Given no internet, when Start is clicked, then the error text shows.
- **Status:** keep
- **Source:** `analysis/notifications.md NTF-026` and its sections *Limits and constants* and *Network endpoints*; `analysis/hub.md HUB-022`; `P2S` T069, T070; no old test covers it

### NTF-027 Leftover code
- **Behaviour:** None that a user or another device can observe. The number is kept so that references stay valid; the pieces are listed under *Not carried over*.
- **Edge cases:** none
- **Platform:** both
- **Acceptance:** Given the new app, when its features are compared with this chapter, then nothing is missing because of these pieces.
- **Status:** unnecessary? (no part of the old app used it)
- **Source:** `analysis/notifications.md NTF-027`; `P2F` (dead code); `P2X` (tests of the unused text reader: `LinuxNotificationsTests.A_notify_call_gives_its_app_text_and_desktop_entry`, `.The_call_is_complete_at_its_timeout_not_before`)

### NTF-028 One rule for what silence stops
- **Behaviour:** Quiet hours, *Mute pop-outs* and a fullscreen app each hold back certain pop-outs. The table in *Cross-area behaviour* says which. The new app keeps this in one place, so that every pop-out of every area is covered and a new one cannot be forgotten.
- **Edge cases:** Silence never deletes information: what is held back still counts or is still listed where the table says so. The mute switch is stronger than quiet hours and has no exceptions.
- **Platform:** both.
- **Acceptance:**
  - Given each kind of pop-out in the table, when it occurs in quiet hours, when muted, and during a fullscreen app, then it behaves as its row says.
- **Old behaviour:** only messages, other apps' notifications and the call's ring tone asked for quiet hours. Everything from friends (chat, requests, "{0} removed you"), files and reminders also came at night and when muted, and nothing told the user so.
- **Status:** decide (what else should be silent)
- **Source:** `P2F` Step 4 (seam 2 and "One table for all"); `P2F-002`

## Cross-area behaviour

What each kind of silence stops, as the old app 2.10.1 does it (basis for NTF-028; the rows for the disk and for timer and reminder state the corrected behaviour of NTF-022, TLA-007 and TLA-026):

| Pop-out | Quiet hours | *Mute pop-outs* | Fullscreen app or hidden notch | Feature |
| --- | --- | --- | --- | --- |
| Messages of the messengers | stopped, except chosen apps and people | stopped | dropped, still counted | NTF-002, 006, 010, 011 |
| Notifications of other apps | stopped, except chosen people | stopped | dropped, not counted anywhere | NTF-009, 010, 011 |
| Friends' chat | shows | shows | dropped, counted | CHT-027 |
| Friend requests and events | shows | shows | dropped; a request stays on its page | FRD (P2F-002) |
| File offer | shows, with sound | shows, with sound | declined automatically | BEA-011, BEA-022 |
| Stream invitation | shows | shows | declined automatically | CAL-002 |
| Call from a friend | shows, **no** ring tone | shows and rings | answered "no answer" | CAL-013, CAL-014 |
| Timer and reminder | shows and sounds | shows and sounds | sounds at once, the card waits until it can be seen (old app: the card ran out unseen after 30 s or 60 s, and the reminder was gone) | TLA-007, TLA-026 |
| Disk warning | shows | shows | waits until it can be seen (old app: used up unseen) | NTF-022 |
| Download finished, USB drive plugged in or ejected | shows | shows | the card runs out unseen; it shows only if the notch returns within its time | NTF-013, 020, 021 |
| Volume pop-out, offers for something just copied (2FA setup key, friend's code), "Call ended", sleep timer | shows | shows | not shown; an offer is not made later | MED-013, MED-024, TLB-019, FRD-030, CAL-026 |
| Update pop-out | shows | shows | waits, and is tried again at the next check; the update counts meanwhile | UPD-004 |
| Waves, achievements, screenshots, microphone and camera, Caps Lock, internet, VPN, battery, Bluetooth, dictation | shows | shows | line dropped or card not shown | NTF-015, 017 to 019, 023, 024; HUB-025, HUB-028, TLB-008 |

Other seams:

- Notices about friendships ("wants to be your friend", "removed you", "is now your friend") ignore quiet hours and mute: friends chapter (P2F-002), question in NTF-028.
- An available Holm update counts in the unread number and has a row among the messages: NTF-003, NTF-004, UPD-005.
- A call in another app takes over its microphone: no line, no privacy row of its own: NTF-015, NTF-016, CAL-026. `Privacy` off leaves call detection running.
- Handy's microphone is not announced while `Dictation` is on: NTF-015, TLB-013.
- A dot for microphone or camera keeps the notch from shrinking to the slim bar: NTF-014, OVL-009, OVL-010. Where the dots sit: OVL-029.
- The check of the front window every 1.5 s serves fullscreen, the slim bar and "read when looked at": OVL-011, NTF-005.
- Waking from sleep checks reminders, disk and weather, and keeps the internet line quiet for 45 s: TLA-026, NTF-022, TLB-005, NTF-018.
- A finished download triggers the disk check: NTF-013, NTF-022. A risky file has no Open button, by the same rule as received files: SET-024, BEA-015.
- A new message surprises Verity: DSN-022.
- "Volume and media only in the notch" (`NotchOnlyPopups`) stands on the same settings page, since 2.10.1 also on Linux, but it replaces the system's volume and media display and silences nothing here: MED-015, DLT-007.
- The battery is described twice in the analysis: NTF-023 is MED-020, NTF-024 is MED-019 and MED-021. It is one feature to build.
- The "Wi-Fi" page is reached through the Holm window: HUB-022. The switches of this area are on the pages "Pop-outs" and "Calls and privacy": HUB-015, HUB-016.
- Synced with the account: all settings of this area except `MutePopOuts`, `DiskWarned` and `ReadToasts`: ACC-012, SET-018. A synced change takes effect at once and never starts a program or opens a system page (P2T-001).
- Reading Windows' notification database and Cursor's sign-in need the same kind of file reader; one is enough: NTF-006, AI (DLT-003).
- Texts that were English in every language in the old app and must be translated (OVL-044): "camera", "microphone", "after", "VPN connected" in the line and in the tooltip without a name, "Downloading…", the reasons why a drive cannot be ejected, "Removable drive", "USB drive", the names and fixed values of the network rows, "Ping", "Download", "Upload", "public IP", and the hints about notification access.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| NTF-003 | While music plays: should the red number stand left of the app logos, as the changelog promised, or right of them, as the app does it? | number first everywhere / logos first beside music | number first everywhere |
| NTF-006 | On Windows the old app counted an app's whole number again after you had looked at the app, and announced even a falling number. What should count after a look? | only what came since, a falling number says nothing / as it was | only what came since; the same number set again is one new message |
| NTF-008 | Fix the message switch (works at once after a sync, leaves no old rows, Linux reconnects)? And should "Show messages" and the switch per messenger also be on a settings page, not only in the right-click menu? | fix only / fix and add to settings / leave as it was | fix and add nothing; the menu stays the place |
| NTF-009 | Switching on "All notifications" on one computer must not open a system page on the other one: agreed? And should Holm offer a button to Windows' Do Not Disturb settings, as 1.12.0 promised? | fix only / fix and add the button | fix only; the help text already names Do Not Disturb |
| NTF-012 | Start watching downloads as soon as the Downloads folder exists, instead of staying off silently? | yes / no | yes |
| NTF-015 | Should Holm keep quiet about its own calls, and name the real app when Linux only reports a system service? | yes / no | yes; if the app cannot be found, say "An app is using the camera" |
| NTF-019 | "Tailscale · exit node" was promised but never appeared. Build it, or drop the words? | build / drop | build |
| NTF-020 | Notice the first USB stick on Linux also when its folder did not exist before? And should external hard disks also get a card on Windows (on Linux they do)? | fix only / fix and show hard disks / leave | fix only; hard disks as before |
| NTF-022 | If the disk gets full during a fullscreen app, show the warning afterwards instead of losing it? | yes / no | yes |
| NTF-023 | Warn at 20, 10 and 5 % also when the level jumps over the number? And should there be a switch for the battery pop-outs? | fix only / fix and add a switch / leave | fix only |
| NTF-024 | The lines "headphones connected" and "mouse battery low" worked until 1.12.11 and practically never appear in 2.10.1. (Also decides MED-021 and WIN-022.) Build them so that they work, or drop them? The battery chips stay either way. | build / drop | build, driven by the system's events |
| NTF-025 | Correct the network page (all rows about the same connection, no endless waiting, the hint is not copied)? | yes / no | yes |
| NTF-027 | May the unused pieces listed below be left out? | leave out / name what to keep | leave out |
| NTF-028 | What should quiet hours and mute silence: only messages and other apps, as today, or also friends' chat, friend notices, files, invitations and reminders? | as today / also everything from friends / everything except calls, timers and reminders | Decided by the planner: as today, written down in one table. No one misses something that came through in 2.10.1 |

## Not carried over

- Reader for the text output of the program `dbus-monitor` on Linux, with its three tests: the app has long read the messages directly. The rule behind it stays: text inside a message can never pass as a second notification.
- One-line summary of the network link ("Wi-Fi · Home · 4 of 5 bars · link 866 Mbps"): nothing showed it; the network page lists the values.
- Writing a time of day back as "07:00" (used only by a test): the menu has fixed times, and stored times are shown as they are.
- A second copy of the size text of a USB drive: never used; the card and row have their own.
- Holm for Android with phone notifications, calls and songs in the notch (2.3.0): removed on purpose in 2.4.0.
