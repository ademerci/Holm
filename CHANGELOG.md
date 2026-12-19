# Changelog

## 2.10.1 – 2026-12-19

### Added

- **Linux: volume and media keys can show only in the notch.** *Replaces the system volume and media pop-ups* now works on X11 too. A key your desktop already holds (GNOME, KDE) stays with the desktop, and turning the switch off gives every key back.
- **Linux: the weather finds your approximate location by itself.** Holm asks the desktop's location service (GeoClue) once, at city accuracy, and rounds the position to about 10 km. Without that service, or if you say no, you pick a place as before.

### Fixed

- **Linux: Holm starts on a fresh account.** When `~/.config` didn't exist yet, Holm quit without a message.

## 2.10.0 – 2026-12-15

### Added

- **Cursor usage in the AI page and rings.** Holm reads Cursor's included usage (Auto and Composer, API models) and the reset date, the numbers Cursor's dashboard shows, with the sign-in Cursor keeps on this PC. Newer Cursor versions encrypt that sign-in; Holm opens it for the same user only (Windows DPAPI, Linux's basic safe storage). It is only sent to Cursor, at most every five minutes, and an expired one is never sent. Cursor gets its own mark and can take a ring in the closed notch after Claude and Codex.
- **GitHub Copilot quotas.** Premium requests (or chat and code completions on the free plan) and their monthly reset appear under GitHub Copilot when a Copilot editor plugin is signed in on this PC.

## 2.9.2 – 2026-12-12

### Security

- **Relay, Sentinel and Watch hardening.** The relay normalizes IPv6 `/64` addresses and bounds rate, topic and seen-client caches with LRU eviction. Sentinel reserves high-severity ledger capacity, clusters non-Holm TLS fingerprints, separates decoys strictly onto `TTC_KEY`, routes hard traps through shadow responses, and runs paginated chain verification in Watch. Inboxes enforce v2 ownership reclaim, per-sender ring-buffer fairness, flood detection, and distinct unbound vs bad-token checks; Watch uses session tokens with canonical constant-time HMAC checks and single-use WebSocket tickets; and `/.well-known/security.txt` is now served.
- **P2P sharing, PeerGuard, crypto, streams and LAN.** Added PeerGuard per-peer and stranger rate limits, offer spacing, decline backoff, escalating auto-quarantine and persistent blocked keys with chat blocking, safety-number pinning and name-collision warnings. Isolated unauthenticated transport deduplication from persistent replay history with per-sender fairness and debounced saves, disabled legacy unauthenticated ntfy fallback by default, canonicalized P-256 keys, restricted inbox servers to trusted HTTPS on port 443, made `SecureChannel` fail closed with counter caps, added `RelayLink` public-IP checks, bounded stream and call frame decoding, added magic-byte and symlink inspection to Beam, and hardened nearby, phone-share, file-transfer, folder-pack, group-chat and own-device handling.
- **Client, platform, updater, media and account hardening.** Hardened OS shell, URI and AppId launching across Windows and Linux, expanded dangerous received-file checks (42 extensions plus extensionless, symlink and magic-byte inspection), moved temp files into private directories and bounded badge and logo caches. The updater and Handy bridge enforce manual HTTPS:443 GitHub redirect validation, Authenticode signature verification, link re-checks and PowerShell TOCTOU guards. Firebase document paths reject percent-encoded traversal, profile pictures enforce JPEG/WebP dimension caps, `FriendsSync` validates topics and canonical P-256 keys, and GIF/Focumon decoders, Linux platform helpers, design imports and Settings lock backoff are hardened.
- **Firebase and website hardening.** Tightened Firestore security rules on `users/{uid}` and sync sections with exact per-section size caps, strict single-field base64url ciphertext validation, no collection listing and vault overwrite protection. Hardened `holmnotch.ch` security headers (HSTS, `Permissions-Policy`, COOP, CORP, `object-src 'none'`, `upgrade-insecure-requests`), replaced `innerHTML` release rendering with pure DOM construction, locked down official release URLs and pagination, and hardened the website dev server and build scripts against path and symlink traversal.

## 2.9.1 – 2026-12-09

### Added

- **Video calls with friends.** The video button in a friend's chat calls them. Picture and sound travel end-to-end encrypted over the relay, a dropped call reconnects up to three times, and busy, declined and missed calls are shown to the caller. On Windows and Linux.
- **Dev and Admin badges.** Holm's developers carry a small badge and a coloured ring on their profile, on friends' cards and in chats. It is tied to their friend key, so a name or status can't fake it.

### Changed

- **Holm is now licensed under Apache 2.0.**

### Fixed

- **German texts read naturally** ([#32](https://github.com/ademerci/Holm/issues/32)). About 150 machine-translated strings now use "du", short button labels and Holm's own words: *Notch* and *Ablage* instead of "Kerbe" and "Regal", *Nicht senden* instead of "Senden Sie nicht".
- **Synced lyrics no longer go missing on a busy PC.** Cleaning up a title like "Song - Remastered 2020" could time out under load, and the lyrics search then found nothing.

## 2.9.0 – 2026-12-05

### Added

- **Group chats.** End-to-end encrypted group chats for up to 16 friends, with GIFs, reactions, safety numbers, adding friends and leaving. They run over the same encrypted friend inboxes, no extra server.
- **Edit sent messages.** Correct a text message in a chat or group: an editing bar appears above the message box (Esc cancels) and the bubble shows *Edited*.
- **Your chats on all your PCs.** Messages, GIFs, reactions and edits you send also appear on your other PCs signed in to the same Holm account.
- **2FA codes in the notch.** A new authenticator tool shows the current and next code, scans a QR code from the screen, imports Google Authenticator, Aegis and 2FAS backups and spots setup keys you copy. Secrets are stored encrypted on this PC only.
- **Synced lyrics.** Optional time-synced lyrics from lrclib.net in the open music player, with click to jump. Off by default, *Settings › General*.
- **Hide the notch and pick your own shortcut.** Hide the notch completely and fade it in with a keyboard shortcut of your choice on Windows and Linux, instead of the fixed Ctrl+H. If the shortcut is taken, the notch stays visible.
- **City suggestions in the weather search**, picked with the arrow keys, Enter or a click.
- **Mute Teams and Spotify pop-outs** when every notification shows in the notch (Spotify is muted by default), and an option to hide messenger badges in the closed notch.
- **Choose the open notch width** from 460 to 820 px under *Customize › Expanded width*.
- **Optional password for Settings** on shared PCs (PBKDF2-SHA256, off by default, never synced).
- **Error codes for Beam and streams.** A failed transfer or stream shows a short code (HM-R01 to HM-X00) for 10 seconds; an empty `diag.on` file in the data folder keeps diagnostic logging on.

### Changed

- **Screen streams run at up to 24 FPS** and reconnect by themselves up to 5 times after a dropped connection.
- **The Settings window can be resized and maximized,** and remembers where you were: Back button, Alt+Left or the mouse back button.
- **Starting Holm a second time wakes the running Holm** and opens Settings, on Windows and Linux.

### Fixed

- **Album covers show up reliably.** When a player such as Spotify sends the title before the artwork, Holm now asks again; on Windows it rewinds the cover stream, retries once and gives up on a stalled stream after 10 seconds instead of blocking.
- **The stream viewer's Full screen and Stop watching buttons are visible again,** and a stream invitation shows its progress with a Cancel button.
- **Beam finds devices faster** after a restart or network change, removes stale duplicates at once, and falls back to the encrypted friend relay when Wi-Fi blocks direct connections between devices.
- **Your own PCs stay in the Beam bar** instead of disappearing after 10 idle minutes, and transfers between them are accepted automatically.
- **File offers wait 45 seconds** and no longer fail when a friend's PC clock is off.
- **The open notch no longer closes** when you dismiss a notification, clipboard item or reminder under the pointer.
- **Send Later survives a restart on Linux,** and Windows screen capture no longer leaks its display handle.

### Security

- **Holm only talks to Holm.** Holm and its relay refuse HolyNotch servers, the HolyNotch bridge and fork invite codes.
- **Fixes from the 2026-11-25 security audit:** a silent LAN connection can no longer block nearby transfers; names lose hidden text-direction marks; beamed text always saves as .txt and more launcher file types are never opened; server answers are size-limited; replay protection keeps 20,000 time-stamped notes; phone uploads are pinned to the approved file and a hard 10-minute session.
- **Chats are encrypted on disk** (AES-256-GCM, existing history is migrated) and each chat shows a 60-digit safety number to compare with your friend.
- **Linux keys and private files** are checked on the open file and written atomically; profile pictures and app logos are decoded with size limits; the Handy installer is checked for its signature and removed after use.
- **The relay** gets rate limits, a cap on new inboxes and locked-down admin pages; CI checks its inputs and pins package hashes, and Windows security tests now run in CI.

## 2.8.2 – 2026-12-03

### Added

- **Winter in the notch and Settings.** Snow falls while the notch is open, including during media playback, and in Settings. A strand of amber bulbs spans the top of the open notch, with a thin layer of snow at the bottom.
- **Festive design and individual Winter switches.** Festive adds midnight-blue surfaces and frosted accents. Winter effects start enabled and work with any design during the season. Use *Settings › Winter* to choose which effects to show.
- **Seasonal touches for Verity, the clock, and more.** Verity wears a Santa hat and can leave tracks or toss a snowball. Look for a winter village, a Christmas Eve sleigh, a New Year countdown and sparkle, frosted media controls, a Beam ribbon, and candles for timers and Focumon.
- **More providers in AI Usage.** See local usage for Gemini CLI, Antigravity, GitHub Copilot CLI, and Pi alongside Claude and Codex. Antigravity shows quota and reset times when available.

### Changed

- **AI Usage uses the same layout across providers.** Provider cards show quota meters and reset times when reported, with local token totals for tools that supply those counts.

### Fixed

- **The screen color picker is back in the notch toolbar.** Move or hide it from *Settings › Start page*. The reorder controls now stay clear of the tool icons.
- **German translations read more naturally,** with toolbar buttons sized to keep translated labels within the notch.

## 2.8.1 – 2026-12-03

### Fixed

- **The laptop battery follows every percent.** On Windows the battery chip only changed when you plugged in or unplugged, so it could lag several percent behind and the low-battery notice at 20, 10 and 5 % could be missed. Holm now hears about each percent, reads the battery fresh when the notch opens and checks it once a minute in case a change was missed (also on Linux without UPower).

## 2.8.0 – 2026-12-02

### Added

- **A gear in the tool bar opens Settings.** It is on by default; hide or move it like the other tools under *Settings › Start page*.

### Changed

- **The color picker moved to the Holm window.** It left the notch's tool bar and sits beside Wi-Fi under *Tools*: *Pick a color* hides the window, lets you pick, copies the hex code and shows it with its colour.

### Fixed

- **Holm no longer quits when a received file can't be opened.** *Open* or *Show* on a file that was moved or removed by antivirus software ended Holm; now nothing happens.
- **Chat messages aren't lost or misplaced by a wrong clock.** A message from a friend whose clock runs slow could vanish on arrival once a chat held 300 messages, and one from a fast clock sorted your reply above it. Messages sent in the same second keep their order.
- **Unreadable settings are kept.** If `settings.json` or the achievements can't be read, Holm keeps the file as `settings.json.corrupt` before it starts with defaults, instead of overwriting your friends, notes and reminders.
- **Signing out during a sync can't damage the account.** The sync stops writing as soon as you sign out, and an unexpected error no longer leaves *Syncing…* on for good.
- **The notch starts its services once.** After leaving a fullscreen app Holm no longer started them all over again.
- **Sending a folder to your phone without Wi-Fi no longer leaves *Packing…* stuck** over the notch.
- **Folders with very old files can be sent.** One file dated before 1980 made the whole folder fail with *Couldn't pack the folder*.
- **Closing the Holm window stops its pages.** *Active now*, chats and the network page kept running in the background, once more for every time the window was opened.
- **Pasting text with an extremely long combined character no longer freezes Holm** in a chat.
- **Smaller fixes:** the phone link closes its port after 30 minutes, *Receive with copied code* waits while another transfer runs, a Bluetooth device listed twice (Linux) and an audio device that refuses access no longer end Holm.

## 2.7.1 – 2026-12-02

### Fixed

- **Every tool bar icon takes its click again.** The small clock above the player and the weather reached over the outer icons of the tool bar, so a click on Notes or Beam could land on them. The icons now sit between the clock and the weather, still in the middle, and get a little smaller when there isn't room.

## 2.7.0 – 2026-12-02

### Added

- **Search the web from the notch.** A new search tool with a magnifier sits in the tool bar: type what you want to look up, press Enter, and the results open in your browser. Pick Google, DuckDuckGo, Bing, Ecosia or Brave under the field. Nothing is sent before you press Enter. Hide or move it under *Settings › Start page*.

### Changed

- **Drag tools into place.** Under *Settings › Start page* you can now drag the tool icons along the bar to reorder them, as with the sections; the arrows still work.

## 2.6.0 – 2026-12-02

### Added

- **A phone-style calculator.** *Settings › Start page › Calculator keypad* turns the calculator into a keypad like on a phone: a big number over round keys, × before +, and pressing = again repeats the last step. Off, you type the sum as before.
- **Scientific calculator.** *Settings › Start page › Scientific calculator* adds √, x², xʸ, 1/x, π, brackets, sin, cos, tan (in radians), ln, log and n! to the calculator, with the keypad or without.

### Changed

- **Language has its own page.** The language picker moved from *Settings › Design* to its own *Language* entry with a globe, right under *Profile*, and lists every language with a tick on the chosen one.

## 2.5.0 – 2026-12-02

### Added

- **Five new display languages.** Holm is now available in German, Spanish, Italian, French, and Swiss German. Choose a language under **Settings → Design → Language**, or let Holm follow your system language.

## 2.4.2 – 2026-11-29

### Fixed

- **The notch comes back after you tab out of a game.** Windows keeps reporting a fullscreen app while a game runs in the background, so Holm stayed hidden over every other window. It now hides only while the window in front covers the screen.

### Changed

- **Holm uses about 8 MB less memory.** It keeps a smaller garbage-collector budget, so idle Holm holds less memory.

## 2.4.1 – 2026-11-26

### Fixed

- **Verity stays calm.** She no longer twitches on short stretches of the notch or after being thrown.

### Security

- **Friend inboxes need their read token.** The relay no longer hands out an inbox's sealed notes without the owner's read token, so Holm older than 2.4 can't read friend notes any more; update Holm. New inboxes are named after their read token, so nobody can claim one before its owner.

## 2.4.0 – 2026-11-26

### Removed

- **Holm for Android and phone integration.** Holm for Android and the desktop phone tab and phone-status integration have been discontinued and removed. Browser QR-code phone file transfer and PC-to-PC Holm account sync remain available. Upgrading from 2.3.x cleanly strips legacy phone settings and ignores legacy phone notes without errors.

### Changed

- **Windows and received-file safety.** Locked native DLL searches to System32 and resolved `explorer.exe` via the Windows directory. Received files and downloads now show exact saved filenames and hide one-click *Open* for dangerous executable, script, shortcut, or installer extensions (offering *Show* instead).
- **Beam LAN and QR phone-transfer hardening.** Unverified LAN peers are marked `(LAN)`, cannot shadow authenticated account devices or be overwritten from another IP, and display a 6-digit verification code (SAS) on both sides alongside offer and idle timeouts. Browser QR phone transfers now enforce approved file-count and byte quotas, client IP pinning, per-IP connection caps, header and write timeouts, and a 30-minute lifetime ceiling.
- **Stronger friend invites and encrypted messaging.** Friend invite codes now use 80-bit PBKDF2-stretched codes (`HOLM-XXXX-XXXX-XXXX-XXXX`) with single-use redemption, revocation, persistent replay protection, strict NIST P-256 key validation, and public HTTPS inbox URLs without mirroring to `ntfy.sh` by default.
- **Relay and admin hardening.** Added per-IP and per-topic rate limits, streaming body caps, storage-free empty reads with automatic cleanup alarms, authenticated `wnf-*` inbox reads, non-evicting WebSocket limits, and constant-time rate-limited admin stats with strict security headers.
- **Media, network, and Linux privacy hardening.** Blocked SSRF to private and non-public IPs across GIF, cover, and relay fetches, bounded bitmap and cover decoding before allocation, moved temporary and state files to private `0700`/`0600` locations, switched Linux notifications to binary D-Bus monitoring, stopped Linux dictation from searching `~/Downloads`, and required SHA-256 verification for Windows Handy downloads.
- **Least-privilege CI workflows.** Scoped all GitHub Actions workflows to least-privilege permissions and pinned every action to a full commit SHA.

### Fixed

- **Tests stay out of your settings.** The tests use a folder of their own, and an inbox on this computer (only tests have one) that got into the settings is set back to Holm's relay.

## 2.3.1 – 2026-11-25

### Fixed

- **Verity in the Instrument layout.** When the open notch has no music playing, Verity moves into the free space as the layout changes and keeps clear of the toolbar.
- **Notch animation on Linux.** The notch fits each animated frame inside the window while X11 catches up with a resize.
- **Network details on Linux.** The Network page keeps showing adapter details, including addresses, gateways and DNS servers.
- **Reminders for today.** A time that has already passed is rejected when you explicitly say “today.” A time without a date still rolls over to tomorrow.
- **Reminder titles.** Day words and durations in the title stay in the title. For example, “in 20 min call tomorrow’s guests” and “tomorrow 08:15 walk 20 min” use the intended time.
- **Reminders across clock changes.** A two-hour reminder takes two elapsed hours across daylight-saving changes. On the fall-back night, a repeated clock time uses the first occurrence that is still ahead.
- **Long reminder lists.** Scroll to see and remove reminders beyond the first six.
- **Re-enabling reminders.** Pending reminders start firing again when Reminders is turned back on.
- **Mobile notes.** The editor and saved note use the same 4,000-character limit. Pasted text is clipped at the limit without splitting emoji.

## 2.3.0 – 2026-11-24

### Added

- **Holm for Android.** A new app in `mobile/`: Beam files and text to your PC, keep the clipboard in sync, chat with friends and keep a note. Sign in with your Holm account and your PCs reach the phone on any network.
- **Dynamic Notch on Android.** The phone app draws a notch around the camera with up to two live activities: music with controls, notifications, timers, downloads, Holm transfers and offers, chat, charging, Wi-Fi, Bluetooth, VPN, Quick Share, Live Updates and reminders. Fit its size, position and corners to your phone with a live preview; open, it can use a Nothing look.
- **The phone app updates itself.** It finds new versions on Holm's update server, says so with a notification and an *Update* button, and installs them after Android's confirmation. In the notch, each open corner can have its own radius, notifications swipe away, single apps and Android's own notices (battery saver) can be kept out, and Shizuku unlocks hiding Android's pop-ups without a computer.
- **Your phone in the notch.** With the phone app signed in to the same Holm account, the notch pops out the phone's notifications and calls, the song that starts there, its timers, and when it is fully charged.
- **Holm for Android 1.2.** Reply to messages in the notch, answer and end calls, see the volume, navigation, camera and microphone in use, headphone batteries, send a fresh screenshot to the PC, a clipboard notice from the PC, quiet hours, gestures, an overview with a tap on the camera, app colours and Holm's 24 designs. Updates can be checked by hand and test versions chosen; the app is now signed with its own release key.
- **Your devices, anywhere.** PCs and phones signed in to the same Holm account show up in the share view as your devices, even on another network. Files and copied text go to them over the relay, encrypted as for friends.
- **Verity grows up.** She has her own switch on *Settings › General* and one for the closed notch. Pet, drag and throw her in the open notch, feed her with a right-click, and while music plays she sits beside the song's title.

## 2.2.3 – 2026-11-20

### Added

- **Mute pop-outs in Settings.** Find the same switch under *Settings › Pop-outs* and in the notch’s right-click menu. Unread counts still appear while pop-outs are muted.

### Changed

- **AI usage on the Start page.** Turn AI usage on or off under *Settings › Start page* and see its effect in the preview right away. The separate switch for the two closed-notch rings is still under General.
- **Smoother transitions.** Holm does less layout and drawing work while animating. On Windows, it uses finer timing during the animation to better follow the display refresh rate.
- **More Jelly.** The notch jiggles more when poked, and the Settings window wobbles more when dragged or clicked. Buttons respond before the wobble starts.

### Fixed

- **Closing and reopening the notch.** The notch settles without the final twitch when it closes, and rows keep their place if you reopen it mid-animation.
- **Changes while the notch is open.** The notch adjusts its height smoothly when controls appear. Unchanged battery and Bluetooth information no longer causes the device controls to redraw.
- **Old Discord notifications.** Dismissed notifications stay dismissed after restarting Holm. Older unread notifications remain in the count without popping out again.
- **Portable and Microsoft Store copies.** The portable Windows app won’t launch while the Microsoft Store copy is running.
- **Weather while music plays.** Click the small weather icon in the open notch to change your location.
- **Theme contrast.** Start page checkboxes, Account details, Chat shortcuts, avatar initials, and unread badges stay readable on light themes such as Frutiger Aero. The large clock’s default color now follows the selected theme.

## 2.2.1 – 2026-11-20

### Fixed

- **Every friend when sharing.** Drag a file onto the notch and Beam shows all your friends, not only the first eight.

## 2.2.0 – 2026-11-20

### Added

- **Mute pop-outs.** Right-click the notch and choose *Mute pop-outs*: messages and notifications no longer pop out of the notch. They still count in the closed notch, and the open notch says that pop-outs are muted. Choose it again to switch them back on.

### Changed

- **Much less memory.** Holm now draws on the processor instead of the graphics card. Its windows are small, and the graphics card's drivers and caches cost far more memory than they saved. On Windows, an idle Holm drops from about 115–340 MB to about 50 MB of private memory, and it stays near 60 MB after you open and close the notch (it was over 200 MB). Should Holm draw badly on your system, start it with the environment variable `HOLM_GPU=1` to use the graphics card again.

## 2.1.1 – 2026-11-20

### Fixed

- **Notch sizing.** The sides stay visible during bouncy animations, and the notch scales down to fit narrow or high-DPI displays.
- **Volume keys.** With *Volume and media only in the notch* on, Windows volume and mute keys show the level in Holm, even when the open view hides its volume slider.
- **Phone QR card.** Hovering over the card keeps it open. Long transfer messages leave room for **Done**, **Copy link**, and the receive buttons.
- **Add Friend.** The full invite code placeholder fits and sits in the middle of the field.
- **Media controls.** Previous, Play, Pause, and Next sit in the center of their hover backgrounds.

## 2.1.0 – 2026-11-20

### Added

- **Beam tool.** All of Beam sits in one tool at the end of the open notch's tool bar. Drop files on it or click to pick them, then send them to a friend, a nearby PC, the shelf or your phone. *Settings › Beam* shows or hides the button.
- **Photos and files from your phone.** Choose *From your phone* in the Beam tool, or right-click the notch and pick *Receive from phone…*. Scan the QR code, pick photos or files in the phone's browser, and accept them on the computer. They land in Downloads. No app and no cloud: the phone sends straight to this computer over your Wi-Fi.
- **Verity.** A small smiley pet can move into your notch. Type her name on *Settings › General* to find her. She hops, dances to music, sends up hearts when you pet her and sleeps at night. Finding her unlocks a new achievement.

## 2.0.3 – 2026-11-19

### Fixed

- **Always on top.** The notch stays above other windows again on Windows. Since 1.13, opening or clicking another window could leave the notch behind it. Holm now puts it back on top as soon as another window comes to the front.
- **Minimize over browser tabs.** The notch turns into the small pill only while a maximized browser is the window in front on the notch's screen. It reacts the moment you switch windows: it grows back as soon as you switch to another app and shrinks again when you return to the browser.

## 2.0.2 – 2026-11-19

### Fixed

- **Friend requests.** Resending a request keeps the original acceptance valid. Unanswered incoming requests stay available after restarting Holm.
- **Settings.** Interrupted saves preserve the previous settings file and notes.
- **Reminders.** Invalid times and durations show a validation error.
- **App volume.** Mixer operations run in order and apply pending changes before closing.
- **Clipboard.** Password clearing stops retrying after you copy something else.
- **Linux.** USB eject commands time out and report power-off failures. Album art can recover after a temporary loading error.

## 2.0.1 – 2026-11-19

### Changed
- **Start page settings.** Toolbox visibility, Media controls and Focumon are in Settings › Start page. Clipboard recording is under Calls and privacy.
- **AI usage icons.** The toolbox, Start page preview and AI usage settings use a speedometer icon.

### Fixed
- **Chat alignment.** The Add a friend button is centered beside Search, and the message placeholder and text are centered in the composer.

## 2.0.0 – 2026-11-19

**Friends requires Holm 2.0.0 or later.** We moved Friends to a new server and changed how friend codes work. Friends features are no longer available on older versions, including friend requests, chat, online status, and sharing with friends. Everyone in a conversation needs to update. Use friend codes generated in the updated app when adding friends.

### Changed
- You can show or hide each Start page tool individually.
- The closed notch shows branded notification icons and keeps the unread count first while media is playing.
- You can remove a friend from Chat.
- The AI toolbox uses a usage glyph, and the AI launcher shows branded icons and additional Copilot choices.

## 1.18.0 – 2026-11-19

### Added
- **A new series, Herm.** The Holm window shows the name beside the version number.
- **AI usage rings switch.** You can now hide the two small usage rings at the ends of the closed notch while keeping the usage visible on the AI page of the open notch. *AI usage* still turns the whole feature off.
- **Arrange the start page.** *Settings › Start page* (or right-click › *Customize* › *Start page…*) lets you decide what the open notch shows and where. Drag its sections into another order (the tool bar, the player and clock, the reminder and note, the activity, the shelf, and the battery and volume), hide the tool bar, the two cards or the battery and volume, swap a section's left and right side, and put the tools of the bar in your order. A small preview shows the result, and each change applies at once. Until you change something the open notch looks as before, and *Reset to default* brings that back. With a Holm account the layout is the same on every computer.

### Changed
- **Friends on Holm's own server.** Invites, friend requests, chat and online status now go through Holm's relay instead of ntfy.sh's free tier, whose daily limit made short friend codes fail with "refused the note (429)". Messages left while a friend's Holm is closed now wait a week instead of 12 hours. Friends on older Holm versions keep reaching you: Holm still listens on ntfy.sh and tells them your new address by itself.
- **Notification count on the left.** In the closed notch the red count now always sits at the left, before the apps' logos, also beside the music and in the instrument layout.

### Fixed
- **Color picker on scaled displays.** At 150 % or 200 % scale the picker showed the screen zoomed in, so only part of it could be picked. It now shows the whole screen exactly as it was.

## 1.17.2 – 2026-11-19

### Fixed
- Centered the bundled icons within their buttons, tiles and badges, including achievements, notifications and settings.
- The closed notch centers the update arrow and shows a green progress ring while Holm downloads an update. Discord notifications use Discord’s own icon.

### Added
- **Seven new designs.** Pick Blueprint, Matcha, Kiln, Nocturne, Signal Box, Margin Notes or Command Deck in *Settings › Design*. Each also works as the base for an imported design.

### Changed
- **Prism Glass.** A silver tint and dark lettering keep the notch readable over light and dark desktops. The notch rim catches light as the pointer moves, and clear slider and switch thumbs magnify the coloured track underneath.

## 1.17.1 – 2026-11-19

### Changed
- **Close the account card.** The sign-in card on the profile page has a small cross. It folds the card to one line with *Sign in…* to bring it back, and Holm remembers it. On the first-start offer the cross means *Not now*.

### Fixed
- **The notch after switching monitors.** On a display with another scale, for example a laptop at 125 % and a monitor at 100 %, the open notch showed clipped into a shifted rectangle until Holm restarted. Holm now fits itself to the new display at once.

## 1.17.0 – 2026-11-18

### Added
- **Dot Matrix in real dots.** The Dot Matrix design now writes the clock in the notch, the big clock, the weather temperature and the page titles of the Holm window in a dot font, and lays a fine grid of dots over the notch and the sidebar, like the dot display on the back of a phone. Pick it under *Settings › Design*. The other designs look as before. Made by Diekartoffel19.
- **A new series, Lundy.** The Holm window shows the name beside the version number.
- **Holm account, if you want one.** Sign in on each computer and your settings, profile, achievements and friends stay the same everywhere, with one friend code. It sits on the profile page under your profile, and Holm offers it once at the first start. Everything is encrypted on your computer before it goes: the account service (Google Firebase, stored in Zürich) keeps your email address and data it can't read. Notes, reminders, chats and files stay on each computer. A forgotten password can't be reset. Without an account Holm works as before.

## 1.15.3 – unreleased

### Fixed
- **Files in chats and Beam arrive after Accept.** After the other person pressed *Accept*, the transfer could stand still at 0 % on both sides: the receiver waited for its own check "did the sender cancel?" to stop before answering, and on some systems that check never stopped, while the sender waited for the answer. The receiver now answers straight away.

## 1.15.2 – 2026-11-18

### Fixed
- **Beam nearby can't be blocked any more.** A device on the same network that connected and then sent nothing kept Beam busy until Holm restarted: other nearby files were turned away and dropping files, copied codes and friend requests stopped working. Holm now lets such a connection go after 30 seconds.

### Changed
- **Clearer questions for incoming files.** A file from someone nearby says *nearby, not verified*, since the name is only what their device says. An offer with a program in it, such as an `.exe`, `.msi` or script, says so.

## 1.15.1 – 2026-11-18

### Changed
- **Prism Glass.** The design formerly called Liquid Glass now has a translucent notch with an iridescent rim that follows its motion, a floating toolbar and a rounded Holm window with a glass sidebar. Pick it under *Settings › Design*. If you already use Liquid Glass, Holm switches to Prism Glass automatically.

## 1.15.0 – 2026-11-18

### Added
- **Island names.** This series is called Skokholm. The Holm window shows the name beside the version number.

### Changed
- **Frutiger Aero.** Blue skies, green hills and glossy water bubbles come to the open notch and the Holm window. The notch's buttons and cards have a glass finish. Pick it under *Settings › Design*. Classic is still the default.
- **A little more Jelly.** The Easter egg now makes the notch lean when you drag it and the Holm window wobble when you click or move it.

### Fixed
- **Long chat messages wrap.** Sent and received messages stay inside the conversation, even when a long word has no spaces.

## 1.14.1 – 2026-11-18

### Fixed
- **Automatic updates work again.** Holm 1.13.0 and 1.14.0 couldn't install updates by themselves: the updater only accepts an app named Holm, and those builds carried another name inside. This version has the right name, so Holm 1.13.0 and 1.14.0 can update to it (and to everything after it) with *Update*.

## 1.14.0 – 2026-11-18

### Added
- **Designs.** Settings › Design has 17 looks: Classic, Instrument, Frosted Glass, Neon, Paper, Terminal, Brutalist, Aurora, Liquid Glass, Material, Mica, Dot Matrix, Hardware, Aero, Retro 98, Pocket and Album. Each changes the notch and the Holm window: surfaces, lines and glow, corners, glass, type, and whether tools show as icons or words. Holm restarts to switch.
- **Accent colour.** Pick one of eight colours, type a hex code or take one from the screen. It colours buttons, switches and the progress in the notch.
- **Your own designs.** A design is a small JSON file. *Copy AI prompt* gives an AI everything it needs to write one; *Import a design…* checks every value and adds it to the list.

### Changed
- The *Instrument look* switch in General is replaced by the Design page. If it was on, Holm starts in the Instrument design.

## 1.13.0 – 2026-11-17

### Added
- **Holm for Linux.** The notch, music, volume and Bluetooth, messages and notifications, Beam, friends and chat, the tools, weather and the AI usage rings work on Linux too (PulseAudio or PipeWire, BlueZ, NetworkManager, UPower). Copying text from screenshots uses `tesseract` when it is installed. On Linux, *Update* opens the release page.

### Changed
- **New foundation.** Holm is built with Avalonia instead of WPF, one app for both systems. It reads the same settings file, friends key, chats and achievements as 1.12 and keeps the same autostart entry.

## 1.12.11 – 2026-11-17

### Changed
- **The classic look is back.** Holm opens with the design from before 1.12.9 again: the cover's colours over the open notch, tool icons, rounded cards and the original settings window. The app icons beside the notification count in the closed notch are back too, and so are the earlier settings texts.

### Added
- **Instrument look, if you prefer it.** *Settings › General › Instrument look* switches to the design from 1.12.9 and 1.12.10: a black notch with white ink, small corners, tools as words and only the count in the closed notch. Holm switches at its next start.

## 1.12.10 – 2026-11-17

### Changed
- **Only the count in the closed notch.** New notifications show as a red number in the middle of the closed notch, without app icons. Open the notch to see which apps wrote, each with its logo.

## 1.12.9 – 2026-11-17

### Changed
- **A calmer look.** The open notch stays black: Holm no longer washes the cover's colours over it, and the progress bar, volume and equalizer share one white ink. Tools are words in place of icons, top right, or in a row under the clock while music plays. Today's reminder and note sit as rows under a hairline, and Holm drops the greeting.
- **A plain settings window.** Black panels with white as the only signal colour, a list between hairlines in place of cards and coloured icons, and square switches.
- **Settings in plain words.** Holm rewrote every setting's description by the [stop-slop](https://github.com/hardikpandya/stop-slop) rules: you or Holm do something in each sentence, without filler. A reminder due today shows its time alone, "14:30" in place of "today at 14:30".

## 1.12.8 – 2026-11-17

### Changed
- **AI usage, the Codenotch way.** The closed notch now carries a ring at each end – Claude on the left, Codex on the right – that fills and turns from green to yellow to red as a limit runs out, with a thin arc circling while an agent works. Hover or click a ring to open the notch on the new *AI usage* page: every limit with its reset time ("Resets in 51 min") and the sessions at work. Ported from [Codenotch](https://github.com/vinzdg/codenotch) by Vinz (MIT).
- **Claude's real limits.** Claude's percentages now come from Anthropic, the same numbers `/usage` shows, using the sign-in Claude Code already keeps on your PC. Holm only reads it and sends it nowhere but Anthropic, asks at most every five minutes, and never sends an expired sign-in. Without one, it falls back to the estimate from the logs and says so.

## 1.12.7 – 2026-11-16

### Added
- **Put the notch where you want it.** *Settings › General › Drag notch position* lets you hold the notch by its top edge and move it left or right along the selected screen. Its position is remembered after a restart and stays put when dragging is switched off. The small *Reset Position* button beside the switch brings it back to the centre.

### Fixed
- **Codex usage follows the reported limit.** A weekly allowance could show as a five-hour limit because Holm assumed the first limit was always five hours. The card now reads each limit's actual duration from Codex's local logs, shows additional limits only when reported, and includes the date in reset times. Old readings say they may be outdated; passing the reset time no longer invents zero usage.

## 1.12.6 – 2026-11-16

### Added
- **AI usage beside the notch.** A small black circle sits at the notch's right shoulder, like a second activity on the iPhone's island: the mark of the coding agent that matters most right now (Claude Code's spark or OpenAI's knot for Codex) inside a thin ring that fills with its usage. It shows in every closed state, also while music plays; beside the minimized notch it flattens into a capsule with a bar, and the open notch grows over it. Hovering it (which doesn't open the notch) shows a calm card with each agent you use: the percentage, when it resets, and the sessions at work with their project and latest step. Codex logs its real 5-hour and weekly limits; Claude Code logs only tokens, so its ring compares the current 5-hour window with your busiest one this week. Read from the tools' own logs on this PC at most once a minute, off the UI thread and only what was added since the last look; nothing is sent or shared. *Settings › General › AI usage ring* turns it off.

### Fixed
- **Snapshots stay private.** Holm's `--snap` picture mode no longer lets a friend's real chat message pop out over a pose.

## 1.12.5 – 2026-11-15

### Changed
- **Leaner and faster, part 1** (led by Djordje Mojsilovic, see `docs/opt/REPORT.md`; not finished yet). The notch is ready about a fifth sooner after start (median 1.56 → 1.27 s in 25 interleaved runs), because efficiency mode now starts once the notch is up, not during start-up. The Holm window's logo no longer carries a second copy of the 381 KB icon.
- **Fewer clicks.** Opening notes, reminders, the calculator or the weather place puts the cursor in its field; if you only look, the notch still closes when the mouse leaves. Enter in the profile's name or status applies it.
- **Keyboard and screen readers.** The Holm window's switches, sidebar and close button work with Tab and Space/Enter and say whether a switch is on; 21 icon-only notch buttons have names, and previous/play/next have tooltips.
- **Clearer texts.** Beam says *Couldn't reach …* instead of blaming a friend as offline and shows plain words when a connection drops; the invite page says that anyone with the code becomes your friend and that *New code* doesn't stop the old one; settings explain the weather location, what the clipboard history keeps and that Beam looks at copied text for codes; the phone link warns that it isn't encrypted; unreadable reminders say why.

### Fixed
- **Double clicks.** A double click on a reminder's × no longer removes the next reminder too, and a double click on *Accept* no longer cancels the transfer it just accepted.
- **Weather place search.** Only one search runs at a time, nothing is saved after you close the notch, and a failed forecast no longer asks you to choose a city again.
- **Speed test.** A ping that gets no answer gives up after 5 seconds instead of hanging.

## 1.12.4 – 2026-11-15

### Added
- **Large clock view in the open notch.** Clicking the clock in the open notch (on home or in the top bar while music plays) opens a large clock that fills the notch. Pin it open so it stays on screen, customize seconds, date, font style (*Light*, *Bold*, *Mono*) and colour, and control playback from the toggleable music bar at the bottom.

### Changed
- **More room for Bluetooth devices.** Battery chips in the open notch get vertical space between rows, and devices in the Bluetooth menu sit in taller rows.

## 1.12.3 – 2026-11-15

### Changed
- **A smaller Holm.exe.** The self-contained exe drops from 213 to about 157 MB: the framework keeps its own precompiled code instead of being compiled again into one large image, with nothing left out.
- **Bigger app icons in the closed notch.** While notifications wait, their app icons in the closed notch are as big as the album art, so they read at a glance.

## 1.12.2 – 2026-11-15

### Added
- **Sky colours can be switched off.** *Settings › Weather › Sky colours*: off, the open notch stays plain black when nothing plays, and the greeting is grey instead of tinted. On by default.

## 1.12.1 – 2026-11-15

### Added
- **Ctrl+H opens the notch.** Press Ctrl+H anywhere to open the notch, and again to close it (a click elsewhere closes it too). While it's on, other apps don't get Ctrl+H (browser history, Replace in editors); *Settings › General* turns it off.

## 1.12.0 – 2026-11-14

### Changed
- **Physics-based, bouncier motion.** The notch's size, corner radius, shoulders and scale now run on a live damped harmonic oscillator instead of fixed-duration ease curves, so interrupting mid-flight preserves momentum and every refresh rate stays identical. Opening springs further with a softer vertical squash-and-stretch bounce, normal collapses snap back into place gently, hovering the closed notch swells slightly toward the cursor, in-place volume/peek updates give a small physical pulse, open rows cascade out, switching tools or toggling settings switches bounces lightly, and chat reaction hovers/pops use spring curves.
- **Choose how bouncy.** *Settings › General › Bouncy motion* turns the bounce off (everything glides in without overshooting, still on springs), and right-click › *Customize › Bounce* picks *Subtle*, *Normal* or *Lively*.

### Added
- **Chats in the tool bar.** A chat bubble in the middle of the open notch's tool row, between *Calculator* and *Clipboard*, opens your chats in the Holm window straight away.
- **Dictation with Handy.** *Settings › Calls and privacy › Dictation with Handy* hooks Holm into [Handy](https://github.com/cjpais/Handy), the free, offline dictation app by CJ Pais (MIT licence). While Handy listens, the closed notch shows a softly breathing violet dot with *Listening*, and Handy's own pink overlay is kept off screen. Holm finds an installed Handy and starts it in the tray if it isn't running; without Handy it offers to fetch the official installer from Handy's GitHub releases (you go through Handy's own installer). Handy's overlay must stay on (*minimal* or *live*) in Handy's settings: it's how Holm can tell that Handy listens.
- **All notifications in the notch.** *Settings › Pop-outs › All notifications in the notch* pops every app's notification out at the top in the notch, not only messages: Slack, Teams, mail, calendars. Windows has no way for an app to move its own banners, so the switch offers to open Windows' notification settings: with *Do not disturb* on, Windows' banners stay away and the notifications still reach Holm. Needs notification access, like messages.
- **Volume and media only in the notch.** *Settings › Pop-outs › Volume and media only in the notch* stops Windows' own volume and media pop-up from showing next to the notch's. Windows has no way to hide that pop-up from another app, so Holm takes the volume and media keys before Windows sees them and changes the volume (in Windows' own 2 % steps) or the track itself; a key Windows never receives opens no pop-up, and the notch shows the change. Media keys are taken only while something plays that Holm can control, and in a fullscreen game, where the notch steps aside, Windows gets the keys and shows its own pop-up as before. Brightness keys usually go through the PC's firmware, not as keys, and stay with Windows. Windows itself shows no Caps Lock pop-up; one on your PC comes from its maker's software (Lenovo Vantage, HP, Dell) and is turned off there.
- **Wi-Fi and speed test.** Right-click › *Wi-Fi and speed test…* opens a new *Wi-Fi* page under *Tools* in the Holm window. It measures ping, download and upload against Cloudflare's public speed test, with the Cloudflare location and your public IP once it has run, and shows the connection's details: network name, signal bars, link speed, IPv4 and IPv6 address, gateway, DNS servers, DHCP, DNS suffix, MAC address and adapter. A click copies a value. The test runs only when you press *Start* (about 15 seconds, at most ~600 MB on a very fast line) and stops when you leave the page; the details are read from Windows and refresh when the network changes.
- **Tailscale in the VPN indicator.** Tailscale counts as a VPN while it's connected to your tailnet (it holds a 100.64.0.0/10 or fd7a:115c:a1e0::/48 address), and says *exit node* when your internet goes through one. Turning an exit node on or off is noticed at once: Holm now also listens for route changes, not only address changes. A VPN that carries all traffic still wins over Tailscale used only for the tailnet.

### Changed
- **The AI button wears a proper icon.** Claude, Gemini and ChatGPT show as small rounded tiles with their mark in their colors, like the messenger icons, instead of the apps' plain icons.
- **The Holm window isn't always on top any more.** It comes to the front when it opens and stays there until you click somewhere else (at most 10 seconds if Windows won't make it the active window), then it behaves like any window: others can go over it.

### Fixed
- **The chat opens in a moment and keeps up.** Measured with a 300-message chat on the same PC: opening it took 23.6 s on 1.11.1 and takes 1.5 s now; sending a message and getting an answer froze the window for 11 s (up to 20 s) and now takes about a tenth of a second. Every change in a chat (added, sent, read) rebuilt every bubble; changes in a row are now caught up with once, after input, and bubbles that didn't change are kept. The chat shows the latest 80 messages, with *Show earlier messages* above them. The emoji font, which took 2–4 s on the UI thread the first time, loads in the background as soon as you open the notch or a friend writes: until then Holm is as light as before (137 MB private on 1.11.1, 139 MB now, measured idle with `tools/Measure-Footprint.ps1`), afterwards it holds some 75 MB more, as 1.11.1 did after the first chat. Plain text no longer goes through the color emoji renderer. The window's shadow is drawn once instead of blurring the whole window again on every change, Holm no longer pages out its memory while the Holm window is open (the next click waited for it), the window opens straight on the page it was opened for, and the Activity page isn't built first and thrown away.
- **GIFs cost far less.** Decoding a 480×270, 100-frame GIF allocated 50.8 MB; now 12.9 MB. GIFs that are out of sight or hidden stop moving, and GIFs in the Holm window move only while it is the window you use (left open behind other windows, its chat's GIFs kept half a CPU core busy), GIFs in the picker move only while you point at them, GIFs that won't move decode only their first frame, the cache holds its 96 MB limit once a decode finishes instead of only at the next request, and the GIF in a message pop-out no longer keeps animating in the notch after the pop-out closed.
- **Sending files no longer gets stuck.** Cancelling *Add* on a copied invite code left the notch busy until Holm restarted, so every file sent or received was refused. Connecting to the relay now tries its IPv4 addresses first, with 5 s each, and a connection that times out is retried until the time is up instead of ending the send; on networks that silently drop IPv6 every send failed. The sender now waits 40 s for the friend's notch instead of 15. Both of you need 1.12 for every fix to apply.
- **Screen sharing holds up on a slow connection.** Frames are at most 1280 px on their longer side and start at JPEG quality 60 (168 KB → 107 KB a frame on a 1920×1080 screen), captured and shrunk by GDI in one step with buffers kept from frame to frame. A viewer on 1.12 sends a receipt for every frame it shows, and the next frame waits for it, so the relay and routers no longer pile up seconds of old frames; the time it takes sets the quality between 30 and 75. A viewer that was busy still gets the latest picture, one that stops answering is let go after 15 s, and nothing is captured while no viewer can take a frame. Older Holm on either side keeps working as before.
- **Fewer ways to crash.** A download renamed at the wrong moment could end Holm from a timer thread; crashes off the UI thread are now logged.
- **Bluetooth keyboards show a keyboard.** Bluetooth LE keyboards such as *MX Keys* showed the mouse icon, because the name was checked for mice first. Keyboard names now come first (*clavier* and *teclado* count too, *trackball* and *trackpad* are mice), classic keyboards with a touchpad show a keyboard, and gamepads and joysticks show a controller.

## 1.11.1 – 2026-11-12

### Changed
- **Sunshine in gold.** The top-right glow of the open notch is a muted golden yellow in sunny daytime weather, instead of turquoise.

### Fixed
- **The notch stays within reach over browser tabs.** *Settings › General › Minimize over browser tabs* now shrinks Holm to the same small pill as *Minimize when idle*, instead of hiding it completely. Hover over or click the pill to open it; moving away from the maximized browser brings the normal notch back. Messages, volume, downloads, calls and privacy indicators still get their normal space.

## 1.11.0 – 2026-11-12

### Added
- **A sky when nothing plays.** Open with no music, the notch glows in the colours of the time of day (dawn, day, dusk, night with a few stars) and of the weather (rain, snow, fog, clouds), says *Good morning*/*Good afternoon*/*Good evening* with your first name above the clock, and the clock rolls over to each new minute. All of it is drawn once and stays still, so it costs no CPU while you look at it.

### Changed
- **Smoother opening and closing.** The notch springs open with a slight bounce and glides shut (a damped spring instead of the old ease curves); the rows of the open notch unfold from under the closed one and the small views pop in. Opening no longer waits for a first layout of everything in it or for the list of audio outputs: the output device, Bluetooth and the AI button are refreshed once the notch has landed. Views out of sight leave the layout, so the moving shape doesn't measure them on every frame.

### Fixed
- **Idle CPU.** The notch re-asserted *always on top* every 1.5 seconds, which made the window draw itself again about 40 times a minute with nothing changing. It now does so only when another window really covers it. Measured idle on an 8-thread laptop: from 0.7–1.3 s to 0.3–0.5 s of CPU per minute.
- **Memory after the Holm window.** Its first few openings leave ~85 MB behind (caches, not a leak: it levels off). Closing it now lets go of the decoded GIFs of its chats (the files stay cached) and, 5 seconds later, hands the memory back to Windows, so Task Manager shows ~16–20 MB again.

## 1.10.0 – 2026-11-11

### Added
- **Invite codes.** *Add a friend* (in the Holm window, the *+* beside the chat search, or Friends › *Add a friend…* in the right-click menu) shows a short code like `HOLM-7KQ2X-9XF4M` to copy, send or read out; a friend who types or pastes it in their *Add a friend* page is your friend at once, nobody has to accept anything. The code works for everyone you give it to for 12 hours; *New code* makes another. It leads to your friend card, left sealed on the server with a key from the code (`holm-inv-…` topic, HKDF-SHA256, AES-GCM), and the request it sends carries a proof only the code gives (new note field `X`), which your notch accepts on its own. A copied invite code pops out of the notch with *Add*. The long friend code still works in the same box, for friends on Holm 1.9.5 and older.
- **Requests in the Holm window.** *Add a friend* lists requests to answer (*Accept*, *Decline*; the page shows how many in the sidebar) and the ones you sent (*Withdraw*).

### Fixed
- **Friends no longer disappear.** A friend request that wasn't answered within 2 minutes used to be withdrawn, and a withdrawal that arrived after the other person had said yes took you off their list again. Requests now stay open until they're answered (kept in the settings for 2 days), a late yes still makes you friends (with a pop-out), and only *Withdraw* takes one back.

## 1.9.5 – 2026-11-11

### Added
- **Send files from a chat.** The *+* at the left of the message box opens a file picker for one or more files and sends them to the friend whose chat is open. It uses Beam: the friend is asked to accept, progress shows in the notch, and, if *Send later* is on, files for an offline friend wait until their Holm is back. Beam must be on.

### Changed
- **Updates have a page in Settings.** *Settings › Updates* shows the current version, checks for a new stable release and offers *Update and restart* when one is available. Automatic checks remain on by default, shortly after startup and every two hours; the switch on the page turns them off or back on immediately. Existing update notifications remain in the notch. The old right-click *Updates* submenu is gone.
- **The message box.** *GIF* sits next to the send arrow; the file *+* sits on the left and shows a round highlight on hover.

### Fixed
- **GIF search in the 1.9.5 download.** The release assets now include the GIPHY key; the original 1.9.5 files were published without it. If you already downloaded 1.9.5, download the replacement to get the fix.

## 1.9.4 – 2026-11-10

### Changed
- **The chat, redesigned.** One card split in two: searchable conversations with the time of the last message and a blue unread count, and the conversation with a header (*Active now*, wave, share screen), bubbles that run together with joined corners and a blue-to-purple gradient for yours, their face beside their last bubble, times only after a pause of 15 minutes, one to three emoji shown big without a bubble, *Sent* under your last message, and a round message box with *GIF* and a send button that lights up. An empty chat greets with their face and *Say hi 👋*.
- **A click outside Holm closes the notch.** While the notch is open, or a pop-out that goes away on its own shows (a message, the volume, a screenshot), a press on any window that isn't Holm's closes it at once. Holm's own windows and menus don't count; pop-outs that wait for an answer stay. A timer checks the mouse buttons every 35 ms only while something is open.

### Fixed
- **GIFs can't take Holm down.** Every GIF is walked block by block in safe code (`GifInspector`) before Windows' decoder sees it: an absurd canvas or frame (over 2048 px) is turned away, a cut-off or junk-filled file is cut back to its whole frames and closed properly, and very long GIFs are cut to what Holm draws. Decoding catches everything a broken file can throw, two GIFs decode at a time, decoded GIFs together stay under 96 MB (16 MB each), a cached file that doesn't decode is fetched again, and loading or showing a GIF in the chat or the notch can't throw. A test feeds 3000 damaged GIFs through it.

## 1.9.3 – 2026-11-10

### Changed
- **GIF search works out of the box.** Release builds carry a GIPHY API key, built in at build time from the `GIPHY_API_KEY` secret or an ignored `giphy.key` file and never in the source; a key added in the GIF picker still comes first.

## 1.9.2 – 2026-11-10

### Added
- **Reactions in the chat, like on Instagram.** A smiley beside each bubble opens the quick reactions (❤️ 😂 😮 😢 😡 👍) and *+* every emoji; a double click gives a heart. One reaction per side and message, shown on both PCs in a pill under the bubble (new sealed note kind `react`, ignored before 1.9.2). The notch's message pop-out offers the first two quick reactions next to *Reply*; *Customize reactions* changes them (saved as `QuickReactions`). Emoji in the chat are drawn in color (Emoji.Wpf, with Windows' Segoe UI Emoji).
- **GIFs in the chat.** A GIF picker with GIPHY search (needs a GIPHY API key) and recent GIFs; a pasted GIF link goes as a GIF. A GIF is a chat note with its link and a new flag (`G`), so Holm 1.9.1 and older show the link. GIFs are fetched over https (10 MB at most, checked to be a GIF), cached in `gifs` next to the settings, decoded with their frames put together like a browser does (disposal, delays, at most 120 frames) and play in the bubble, as a small preview in the conversation list and in the notch's pop-out.
- **Equalizer that follows the music.** The four bars react to the sound from the default output (WASAPI loopback, only while they show): RMS every 10 ms, attack 0.7 and release 0.15 as in the Dynamic Island Windhawk mod, the bars reading the history 40 ms apart, plus an automatic gain. On by default; *Settings › General › Equalizer follows the music* brings back the bounce, which also stands in while the sound can't be read.

## 1.9.1 – 2026-11-10

### Added
- **Weather during playback.** The open media notch keeps the weather icon and temperature at the top right. Hover for conditions and click anywhere in the weather area to change the city.

### Changed
- **Screen sharing.** The button in a chat now says *Share my screen*.
- **Holm icon.** The settings and friends sidebar uses the same white Holm icon as the app.

### Fixed
- **Text fields.** The cursor sits to the left of the placeholder in chat, profile and other Holm window inputs.
- **Changing the weather city.** During media playback, the small clock and weather stay visible while choosing a city, without a second large clock. The top toolbar stays centered.

## 1.9.0 – 2026-11-09

### Added
- **The Holm window.** Settings… and Friends and chat… open one window with a sidebar instead of two long columns of switches: your profile card, Active now, Chat and Achievements on top, then the settings one page at a time. Each switch has an icon and a line of help; the Apply flow is unchanged.
- **Chat.** Messages with friends, each a sealed friend note (new kind `chat`, ignored by Holm before 1.9), with an id so a repeated note shows once. The text travels as base64 of its UTF-8 so 1500 bytes, emoji included, fit ntfy's 4 KB limit; longer texts are split between words. History stays on this PC in chats.json (300 messages per friend). A message pops out of the notch with Reply (switchable); the sidebar counts unread ones.
- **Active now.** Your activity (a stream, a call, a fullscreen game, the song that plays, a running timer) and how many achievements you have ride in the ping and here notes friends exchange anyway; older Holm ignores the new fields. A card per friend with what they do and for how long, then online and offline friends. Share my activity turns it off.
- **Streaming.** Invite a friend to watch your screen: a sealed `stream` note with a fresh secret, Watch / Not now in their notch, then JPEG frames over the transit relay and a SecureChannel, up to 8 a second, the newest to each viewer when they're ready. The notch, the LIVE badge and the Holm window are excluded from capture. Viewers get a window with full screen; the stream ends on Stop, 20 seconds of silence or closing the window.
- **Achievements.** 21 achievements with counters where things happen, a trophy pop-out on unlock (switchable), and a page with progress. Kept in achievements.json, in memory only under the test runner and in snapshots.

### Changed
- The right-click menu has *Friends and chat…*; Friends has *Chat…* and *Stream my screen to*.

## 1.8.0 – 2026-11-09

### Added
- **Profiles.** Choose a picture, a name, a status line and a color for your initials, at the top of *Settings…* or with Friends › *Edit my profile…*. Your friends see your picture wherever they used to see your initials (sharing, file offers, waves), and your status in their Friends menu. The profile goes to each friend in one sealed note when it changes or when you become friends; friends you already have get it once on the first start. The picture is cut to a square and made small (64 pixels, under 1.5 KB) so the note fits the inbox server's 4 KB limit. Holm before 1.8 leaves the note unopened and keeps showing initials.
- **Friends in the Friends menu.** Each friend with their picture, status and whether their Holm is online.

### Changed
- The name you type in your profile is also the one people nearby and friends see when you send files; empty means your Windows name, as before.
- The settings window scrolls when it would be taller than the screen.

## 1.7.9 – 2026-11-09

### Added
- **Open a beamed file from the notch.** After you accept a Beam transfer, the saved pop-out offers *Open* as well as *Show*, like a finished browser download – so you can open the file without going through Downloads in Explorer.

## 1.7.8 – 2026-11-04

### Added
- **Hide over browser tabs.** A new switch in *Settings › General*: while a maximized browser is in front on the notch's screen, the resting notch (idle, music, unread badge, a timer) steps aside so the tabs under it can be clicked. A Beam offer, a message, the volume, a download or a call bring it back at once; unlike fullscreen, nothing is declined meanwhile. Off by default. Knows Chrome, Edge, Firefox, Brave, Opera (GX), Vivaldi, LibreWolf, Waterfox, Floorp, Zen, Thorium, Chromium and Arc.
- **Pixel-exact color picking.** While the color picker is out, the arrow keys move the cursor one pixel (ten with Shift) and Enter picks the color under it.
- **Tests on every push.** The *Test* workflow runs the 800 tests on Windows for every push and pull request that touches the app; until now they only ran right before a release.

### Changed
- **About 106 MB less memory.** The release exe was a compressed single file, and a compressed bundle unpacks every part of .NET and WPF it loads into Holm's own memory. Without compression Windows reads those parts straight from the exe. Measured idle on Windows, three runs each: 148 MB private memory before, 42 MB now; the peak while starting drops from 256 to 130 MB, and starting takes about a third less CPU (1.4 s to 1.0 s). The exe on disk grows from 86 to 219 MB; the download (the zip) only from 79.6 to 80.9 MB. The GC settings tried alongside (a smaller gen0 budget, `GCConserveMemory`) made no difference and were left out.
- `tools/Measure-Footprint.ps1` measures Holm's idle memory and CPU, and the *Footprint* workflow runs it on Windows, optionally against a second build with other settings.

## 1.7.7 – 2026-11-02

### Added
- **Focumon in the closed notch.** During a focus or break session, the closed notch shows your monster and timer instead of the weather. Compact media view can show it too when no Holm timer is running.
- **Focumon for Holm browser extension.** Ships in `extension/focumon`: reads the floor sprite next to your blue *Productive Me!* bubble and posts the session to Holm on this PC only.

### Fixed
- **Wrong Focumon sprite.** The companion extension no longer picks another trainer's monster from party lists or shared floor containers; it probes above each floor slot for your *Productive Me!* bubble.

## 1.7.6 – 2026-11-01

### Added
- **Focumon in the open notch.** When the companion browser extension is running, your monster and focus/break timer appear in the open notch's top bar next to the sleep timer. Click the chip to open Focumon. Off switch in *Settings › Open notch*.

## 1.7.5 – 2026-10-30

### Tested
- Added regression coverage confirming that active camera records are rechecked and cleared when a stop notification is missed. The privacy-monitoring behavior is unchanged from 1.7.4.

## 1.7.4 – 2026-10-28

### Added
- **Live microphone monitoring.** Observe Windows audio-session events across all recording endpoints, including muted capture, without reading audio samples. Older privacy records remain a fallback if live monitoring is unavailable.
- **Live camera monitoring.** Observe Media Foundation camera-activity reports without opening a camera or reading frames, retaining privacy-record fallback for other capture paths. Some legacy DirectShow virtual cameras may not be reported by Windows.

### Changed
- **Internal privacy dots.** Microphone and camera indicators now sit inside the closed notch, just before the unread count in badge view, with reserved space in idle, call and media views.

### Fixed
- **Missing active calls and microphone indicators.** Live recording sessions detect current Discord calls even when Windows' older privacy records are stale or missing; old executable records remain rejected.
- **Stable call start times.** Continuous live reports retain the original start time, while a stopped and restarted recording gets a new one.

## 1.7.3 – 2026-10-28

### Added
- **Updates in the notch.** A clickable notification offers to update and restart Holm. Available updates stay in the notification list and closed-notch badges until dismissed, without repeatedly popping out for the same version.
- **Dismiss notifications.** Close individual message or update rows, or use *Clear all* above the message list. A dismissed update remains available in the menu.
- **Media controls switch.** On by default in *Settings › Open notch*. Turn it off to keep the idle clock and today card while music or video plays, without track details, artwork or album backgrounds; call-driven playback actions and the sleep timer are also inactive. Saved choices are preserved.
- **Automatic weather setup.** If no place is saved, try Windows approximate location once at startup, round coordinates to one decimal place before saving or sending to Open-Meteo, and reuse the saved place. No separate IP lookup provider or continuous location tracking. Respects Windows location services, keeps manual city selection, and has a Settings switch and a menu action to detect again.

### Changed
- **Stable open-notch layout.** The top toolbar stays in the same place during idle, playback and tool pages. Removed duplicate tool chips from the idle card. Idle time and date stay below the toolbar; media playback keeps a small time and date at the upper left. The sleep timer stays aligned at the right.
- **Settings apply flow.** Switches stage changes until *Apply*. Added *Reset to defaults* and apply/discard confirmation for unsaved changes. Confirmation dialogs stay inside Settings and blur the full surface behind them; action buttons have clearer interaction states.
- **Release downloads.** Both the ZIP and the executable named `Holm.exe` contain the self-contained Windows x64 app; no .NET installation is required.

### Fixed
- **Stale Discord calls.** Match desktop microphone and camera records to the exact executable and process lifetime, recheck active records after apps exit, and refresh the call start time when the same app starts recording again.
- **Device-menu toggles.** Clicking the Bluetooth, audio-output or sleep-timer button again closes its menu without reopening it on mouse-up.
- **Disabled animations.** Turning animations off also stops notch shape and view transitions, including ones already in progress.
- **Weather recovery.** City setup opens during media playback and returns to the player afterwards; loading and failed forecasts expose their status and allow choosing another city.

## 1.7.2 – 2026-10-27

### Changed
- **Screenshot pop-out.** A click on its empty space (not on *Send*, *Shelf*, *Copy text* or the picture) closes it. Other pop-outs are unchanged.

## 1.7.1 – 2026-10-27

### Changed
- **Settings window.** The right-click menu had grown taller than the screen. Its on/off switches now live in a window of their own (right-click › *Settings…*), grouped and with real switches; Esc closes it. The menu keeps the timer, sleep timer, Beam text, receiving, friends and updates; messages, quiet hours, weather, the AI button and the sizes are under *Customize*.

## 1.7.0 – 2026-10-27

### Added
- **Today at a glance.** The idle notch shows the time (or the weather) and, on its right, the one thing that matters most: the next reminder within 12 hours, else what's on the shelf. Open without music, the notch is a card for today: time and date, the weather, the next reminder and your note (each opens its tool), and chips for the calculator, the color picker, the clipboard and the mixer. The player and the card cross-fade when music starts or stops; with *Animations* off it's instant.
- **Tools in the open notch.** A tool bar under the player opens a page in place of home; click it again to go back. The notch takes the keyboard only while you type into one of its fields, and gives it back as soon as you click elsewhere, press Esc or it closes.
- **Notes.** A small note in the open notch, saved as you type and kept after a restart. It stays on this PC.
- **Reminders in plain words.** "20 min laundry", "14:30 dentist", "tomorrow 9:00 call", "1h30m tea" (German works too: "morgen 9 Uhr"). On time the notch rings with *+10 min* and *OK*; reminders survive a restart, and one missed while the PC was off or asleep shows as soon as it's back.
- **Calculator.** Type a sum, the result is there at once; click it or press Enter to copy. + − × ÷ ^ %, brackets, comma or point, sqrt, sin, cos, tan, ln, log, abs, pi and e; "50 + 15%" adds 15 % of 50, as on any calculator. Its own small parser: nothing typed is run as code.
- **Clipboard history.** The last 20 texts and pictures you copied; a click puts one back. What password managers mark as private (ExcludeClipboardContentFromMonitorProcessing, Clipboard Viewer Ignore, or kept out of Windows' own history) is never read or kept. The list lives in memory only, pictures in a temp folder emptied when Holm starts and quits; nothing is saved, logged or sent.
- **Copied passwords are wiped.** A password copied from a password manager leaves the clipboard after 30 seconds, but only if nothing else was copied since (Holm compares the clipboard's sequence number and never reads the password).
- **Color picker.** The eyedropper closes the notch; the next click anywhere copies that pixel's hex code, and the notch shows the color. A magnifier follows the cursor; Esc or a right click cancels. There is no overlay, so the color read is exactly what the screen shows.
- **Text from screenshots.** The screenshot pop-out has *Copy text*: Windows' own OCR reads the picture on this PC and the text goes on the clipboard. The button shows when Windows has an OCR language installed.
- **Volume per app.** A mixer page with a slider for each app that plays sound (all of an app's sessions under one slider); its icon mutes it. It follows Windows' audio session events while the page is open.
- **Sleep timer.** The moon in the open player stops the music after 15, 30 or 60 minutes (also in the right-click menu).
- **Pause for calls.** Music pauses when a call starts and plays on when it ends, if Holm paused it.
- **Weather.** Temperature and a symbol in the idle notch, the sky and the next hour's rain ("Rain in 20 min · 0.6 mm") in the open one. From Open-Meteo, without a key, for the city you type in the open notch, and asked at most every 30 minutes; only the city name and its coordinates leave the PC.
- **Quiet hours.** From one time of day to another (22:00 to 07:00 by default) messages don't pop out; they still count on the badge, and the open notch says it's quiet. Apps or people you choose still pop out. Off by default.
- **Caps Lock.** The notch says when Caps Lock goes on or off. A low-level keyboard hook compares each key with Caps Lock only; no key is stored or logged.
- **Low disk space.** One warning when the system drive gets under 10 % or 10 GB free, with *Clean up* (Storage Sense); again only after it had room in between.
- **USB drives.** A USB stick or SD card pops out with *Open* and *Eject*, and stays in the open notch while plugged in. *Eject* works like Safely Remove Hardware and says so when a program still uses the drive.
- **Internet connection.** "No internet" the moment it drops, "Back online · after 3 min" when it returns, from Windows' Network List Manager events. Drops shorter than two seconds and those around sleep don't count.
- **Wave at a friend.** Friends › *Wave at* pops up on their notch with *Wave back*. At most once per friend every 30 seconds each way.
- **Send folders.** A folder dropped on a person is packed as a ZIP, sent, and the ZIP deleted afterwards.
- **Beam text.** Send copied text to a friend, someone nearby, your phone or a code (*Beam text* in the menu, or the arrow next to a text in the clipboard history). It lands on their clipboard.
- **Send later.** When a friend's Holm isn't running, what you dropped on them waits and goes once their Holm is back; *Don't send* takes it back. Holm asks every 15 minutes for two hours, then hourly, and leaves a "waiting" note every six hours, which a Holm 1.7 answers as soon as it starts. After a week it gives up.

### Changed
- Every new feature has its own switch in the right-click menu, and settings files from older versions load as before.
- New friend notes (*wave*, *waiting*) and the text mark on beamed files are ignored by older Holm versions: they leave unknown notes unopened and save a beamed text as an ordinary file in Downloads.
- The right-click menu's *Animate equalizer* is now *Animations*; it also covers the new cross-fades.

### Fixed
- The open notch could come out too short or too tall right after its content changed (a longer note, new rows), because it was measured before the layout caught up.

## 1.6.1 – 2026-10-23

### Changed
- A blue circular download icon appears immediately after the **Updates** text in the right-click menu when a new version is available.
- Incoming file offers play a short bundled chime alongside the accept/decline prompt, even when Windows system sounds are disabled.
- The microphone and camera privacy indicators show separate orange and green dots side by side when both sensors are active.

## 1.6.0 – 2026-10-23

### Added
- **Screenshots pop out.** After Win+Shift+S, Print Screen or Win+Print Screen the notch shows the picture small, with *Send* and *Shelf*; click the picture to open it. *Send* opens the share view to click instead of drop – a friend, someone nearby, *Phone* or *Code* – and closes again when the mouse leaves. Holm watches the Screenshots folder (Windows reports new files, nothing is polled) and, for snips that only go to the clipboard (Windows 10, or with the Snipping Tool's saving off), keeps a copy of the clipboard picture for two days – only when the Snipping Tool put it there, never for images copied elsewhere. Right-click › *Screenshots* turns it off.

### Changed
- A question or result in the notch no longer disappears while you're pointing at it.
- **Beam to your phone.** Dragging files onto the notch now offers *Phone*: the notch shows a QR code, and the phone's camera opens a page with the files – to download, or to open photos, videos and PDFs right away. No app, cable or cloud: Holm serves them itself on the Wi-Fi, from a small web server that only knows those files, behind a link with 128 random bits, read-only, with range requests so videos play. The notch shows when the phone connects and how far each file got, and the link closes when you click *Done*, ten minutes after it opened, or 15 seconds after everything reached the phone. *Copy link* puts the address on the clipboard. QR codes come from the QRCoder library (MIT).
- **Shelf.** Dragging files onto the notch now also offers *Shelf*: drop them there to park them, go to the folder or window where they belong, and drag them out of the open notch – one by one, or everything at once by the *Shelf* title; click one to open it. They move or copy like they would from Explorer and leave the shelf once dropped; files moved or deleted meanwhile drop off by themselves. The idle notch shows how many are waiting. Only the paths are kept (in the settings, up to 30), and the shelf works with Beam switched off, when it's the only thing to drop on.
- **Calls.** While Discord, Teams, Zoom, WhatsApp, Slack, Signal, Telegram, Skype, Webex or a browser (Meet and the like) uses the microphone, the notch shows a call: the app's icon and how long it has been running, in green, with a red mark while your microphone is muted. Open, it says which call and has *Mute* / *Unmute*. When the call ends, a pop-out says how long it was. It comes from the same record as the microphone dot, so nothing extra runs; right-click › *Calls* turns it off.
- **Microphone and camera dot.** Like on a phone, a small dot beside the notch shows while an app records: orange for the microphone, green for the camera. When an app starts, the notch says which ("Discord is using the microphone"); the open notch lists them with how long, and a *Mute* button that mutes the microphone for every app – the default recording device and the one calls use. Holm reads the record Windows keeps for its own privacy settings and Windows says when it changes, so nothing is polled; desktop apps also have to be running, so a crash while recording doesn't leave the dot on. Right-click › *Microphone and camera dot* turns it off.
- **Timer.** Right-click › *Timer* starts one from 1 minute to 1 hour. The time left counts down in the notch – in orange, in place of the equalizer while music plays, on its own otherwise – and the open notch has pause and stop; the menu also adds a minute or five. When it's up, the notch rings (Windows' Alarm 1 sound) and offers *+5 min*. It keeps the moment it ends instead of counting ticks, so sleep or a busy PC never makes it run slow, and it only ticks once a second while one runs.

## 1.5.8 – 2026-10-23

### Changed
- Bluetooth battery scans run away from the UI thread so device enumeration cannot stall the notch; overlapping scans are skipped.
- The open notch updates its clock and volume visuals only when their displayed values change, reducing unnecessary redraws.

## 1.5.7 – 2026-10-23

### Changed
- The expanded notch is wider, and device badges wrap onto another line when needed so the Bluetooth and audio controls stay visible.
- Automatic update checks run every two hours instead of every six hours.
- Published self-contained single-file builds use compression to reduce download and disk size.
- The Bluetooth menu no longer shows a redundant *Add a device…* entry; *Bluetooth settings* remains available for pairing new devices.

## 1.5.6 – 2026-10-23

### Added
- **Bluetooth in the notch.** A Bluetooth button next to the output device button opens a list: a switch that turns Bluetooth on and off (like the one in Settings), your paired devices with a tick at the connected ones and their battery level, then *Add a device…* and *Bluetooth settings*. Picking headphones, earbuds or a speaker connects or disconnects them – music and calls alike – through the same request the Bluetooth settings page sends to the audio driver; the batteries and the "connected" pop-out follow once Windows has connected. Mice, keyboards and phones are listed but greyed out: they connect by themselves, and Windows has no way for an app to do it. The button is dimmed while Bluetooth is off and only there on a PC with Bluetooth.

## 1.5.5 – 2026-10-23

### Added
- **Output device.** A new button next to the volume in the open notch lists your speakers, headphones and headsets, with a tick at the one playing now and an icon for each kind (headphones, headset, speakers, a monitor over HDMI). Picking one makes it the default for music, games and calls alike, like choosing it in Windows' Sound settings. The button is only there when there's more than one device to pick.
- **Friends online.** Dragging files onto the notch now asks your friends' notches whether Holm is running; those that are answer within a second or two and get a green dot on their avatar ("One friend is online."). Each friend is asked at most once a minute and answers at most every 10 seconds – every note counts against ntfy.sh's daily limit – and counts as online for two minutes. Only friends get an answer. Older versions ignore these notes.
- **VPN indicator.** While a VPN is connected, a small lock shows in the idle notch and a green lock (with the VPN's name as tooltip) next to the batteries in the open notch; connecting and disconnecting pop out "VPN connected · NordVPN" / "VPN disconnected". It recognises Windows' own VPN connections (with the name you gave them) and the tunnel adapters of WireGuard, OpenVPN, NordVPN, Proton VPN, Mullvad, ExpressVPN, Surfshark, Cisco AnyConnect, GlobalProtect, FortiClient and others, and ignores Hyper-V, WSL, Teredo and the like. Windows reports address changes, so nothing is polled. Right-click › *VPN indicator* turns it off.

### Fixed
- Debug builds' `--snap` (the README pictures) could show real messages that had come in before it took over, and could save its pose – equalizer off, normal sizes – into your settings when the friends inbox caught up. It now clears the messages first and never saves settings.

## 1.5.4 – 2026-10-23

### Changed
- Friend requests now wait for the recipient to accept or decline before either list is updated. Accepting synchronizes both lists, including when an older one-sided friend entry exists; cancelling closes the other person's pending request and undoes an addition if the accept and cancellation crossed.
- The friend removal notice now appears as one line, so its text no longer overlaps.
- Holm now fully exits if its old process remains alive 10 seconds after an update; normally it exits in about 2 seconds. Debug builds also expose switches for checking the shutdown behavior.
- The README now shows the updated Holm logo and describes the current friend request flow.

### Fixed
- **After an update, the old Holm could stay alive without a window.** On 23 October a quit Holm 1.5.1 was found still running 35 minutes after its update, with no notch left; the updater gave up waiting for it after 90 seconds and kept the old version (a second Holm then updated). Now, if the process still exists 10 seconds after Holm quit, it notes that in `error.log` and ends itself – normally it is gone after about 2 seconds and this never fires.
- Starting an update also restarted Beam and the friends inbox for a moment: `Shutdown()` only queues the quit, and the code after it switched sharing back on before the app closed. The update now marks the app as closing first.
- Debug builds take `--quit-after N` and `--linger` to check that the process really ends.

## 1.5.3 – 2026-10-23

### Changed
- Removing a friend now sends a sealed removal notice so their Holm removes you from its list too. If the notice cannot be delivered, Holm says so.
- Holm now removes duplicate or invalid saved friend entries on startup, keeping the latest entry for each public key.
- The application icon now uses the updated Holm logo.

## 1.5.2 – 2026-10-23

- File sending checks that the recipient's notch is open before offering files; no answer within 15 seconds reports that they're offline or Holm is closed.
- Incoming file offers play a sound, and cancelling while the recipient's accept prompt is open now tells them the sender cancelled.
- Adding a friend you already have now shows that they're already in your friends list and skips adding or notifying them again.

### Fixed
- **The 5-second check for messages read everything every time.** Since 1.5.0 Holm looks for new messages every 5 seconds in case Windows' folder events go missing, and every look asked the notification center for all its notifications (43 here) and copied the notification database for the badges. Idle, that came to about 1.2 % CPU on an 8-thread laptop – more than 20 times 1.4.0 – and 20–30 MB more working set. Now a timer compares a marker that Windows rewrites with every change to the database (a fifth of a millisecond) every 2 seconds and reads only when it moved; the notification center, the expensive part, is only asked when a notification arrived, changed or went, not for a new badge. New messages show up within 2–4 seconds, as fast as before (measured with silent test notifications).
- **The equalizer kept running after the music stopped.** Its bars stood still, but their endless animations went on ticking in the background until .NET happened to clean up, often for minutes – as much CPU as playing (about 0.2 % instead of 0.03 % on an 8-thread laptop). They're stopped properly now. The same happened whenever the equalizer paused for a pop-out or a size change while music played.

### Changed
- **Less work in the background.** Beam's announcement once a minute no longer lists every network adapter each time (the addresses are kept until Windows reports a change), and Holm runs its precompiled code as it is instead of compiling busy methods again in the background (.NET's tiered compilation is off; that also saves the 3–5 MB steps it caused). Idle, Holm now needs about 0.02–0.03 % CPU: half of 1.4.0 (0.055–0.095 % in the same runs) and a fortieth of 1.5.1.
- **Memory goes back to Windows more often:** also a few seconds after the music stops, and once after the update check shortly after start, which otherwise brought back about 25 MB right after the first hand-back. After music, Holm now sits at about 18 MB in Task Manager and 48 MB working set instead of 26 and 75 MB.
- **Honest numbers in the README.** The working set is only 10–16 MB for a moment after Holm hands its memory back to Windows. Idle it settles at about 20–35 MB in Task Manager (55–80 MB working set), while music plays at about 45–55 MB (95–120 MB).
- Tests for the database marker (it moves with every write, also after the log starts over) and for the toasts' fingerprint (a badge leaves it alone; a new, removed, re-timed or replaced notification changes it; no text ends up in it); that stopping music really stops the equalizer's clocks and hands memory back, and that a paused Spotify doesn't.

## 1.5.1 – 2026-10-22

### Changed
- **WinNotch is now called Holm** – a holm is a small island, and many other projects already use the name WinNotch. The app, its window, the menus, the release files (`Holm-…-win-x64.zip`) and the repository (github.com/ademerci/Holm) carry the new name.
  - Your settings carry over: on its first start Holm copies them from `%AppData%\WinNotch` to `%AppData%\Holm` and moves the *Start with Windows* entry over, so the old app no longer starts as well.
  - Beam keeps working with friends who still run WinNotch: codes, friend codes and the encryption labels are unchanged.
  - WinNotch 1.5.0 can't update itself to Holm (the release has a new name); download it once from the release page.
- **New icon:** a small island with a palm under the notch, on a sea-coloured tile.
- **Teams is no longer part of messages.** Its notifications and its taskbar number stay out of the notch; WhatsApp, Discord, Outlook, Telegram, Signal and Slack remain.

### Added
- Unread messages are grouped by app, with a separate row and badge count for each app.

### Fixed
- Discord messages stay available in the expanded notch after their Windows toast expires, and Discord uses its installed app icon.
- Starting Holm while it is already running now displays an error and prevents a second instance from opening.

## 1.5.0 – 2026-10-22

### Fixed
- **Every ping from a paused Spotify cost a full refresh.** Spotify re-sends its timeline about every 4.5 seconds, also when nothing plays, and WinNotch answered every one with a full round trip to the player and a pass over the notch. Now a timeline on its own is only checked against the position the notch already shows, and an update only reaches the notch when something you can see changed: 1 update in 45 seconds of Spotify playing instead of 11. Paused, CPU went from about 0.05 % to 0.03 % and memory stays about 3 MB lower. Most of the climb after WinNotch trims its memory (to about 45 MB within a minute) comes from the checks it runs every minute, not from Spotify.
- The open notch made a new cover brush for every update. The compact and the open notch now share one per cover.
- Tests that repeated updates aren't passed on and keep their cover, backdrop and colour brushes.

### Added
- **Updates in the app:** automatic checks shortly after startup and every six hours, a manual check in the right-click menu, and an option to download a new stable release and restart in place. Settings and friends are preserved; a failed startup restores the previous executable.
- Regression tests for release checks, verified downloads, update menu states, replacement and recovery.
- New message alerts are checked every five seconds as a fallback when Windows misses a notification database change event.

### Fixed
- New messages can reappear after opening Teams or WhatsApp even when the app's unread conversation count stays unchanged. WinNotch tracks fresh Windows badge updates and refreshed notifications that reuse the same id.
- **Missing message badges and pop-outs:** numeric badge fallback now covers WhatsApp and all supported messengers, including when reading Windows notifications fails. Existing unread counts appear at startup; new increases pop out. An unchanged zero Teams badge no longer hides a new notification, and opening one app leaves the others' unread counts alone.
- New messages can trigger an alert when an app reuses a Windows notification id or keeps the same unread conversation count.

## 1.4.0 – 2026-10-22

### Added
- **Messages from more apps:** WhatsApp, Discord, Outlook (new, classic and the old Mail app), Telegram, Signal and Slack pop out of the notch like Teams messages – also when they run in Chrome, Edge or Firefox. The unread badge takes the colour of the app, clicking the message opens the app (or the site), and looking at the app clears its messages. Right-click › *Messages* switches single apps off.
- **Downloads:** while a browser saves a file to Downloads (Chrome, Edge, Brave, Opera, Vivaldi, Firefox), the notch shows its name, size and speed – over music only for a moment when it starts, and as a row in the open notch. When it's done: *Open* or *Show*. Right-click › *Downloads* turns it off.
- Tests for recognising the apps (also in the browser), reading badges from a database laid out like Windows', the unread count, the browsers' download steps (Chrome, Firefox, cancelled, copied) and – on request – real silent notifications through the notification center.

### Fixed
- **Teams messages never showed up** when Teams uses its own notification style: then it sends nothing to Windows' notification center. WinNotch now also reads the number on Teams' taskbar icon (works in every style, no notification access needed) and shows *Microsoft Teams · N unread messages*. For names and text, set Teams' notification style to Windows; the menu says so while Teams only sends numbers.
- A Beam test failed about one run in four: it changed the last character of a sealed note, which may only carry padding bits. It now changes a character that always counts.

### Changed
- The setting *Teams messages* is now *Messages* and carries over.

## 1.3.1 – 2026-10-22

### Added
- **Independent sizes:** right-click › *Collapsed size* and *Expanded size* each offer Small (85 %), Normal (100 %), Large (115 %) and Extra large (130 %).
- 37 regression test cases covering saved size preferences, migration, all 16 size combinations and transitions between states.

### Changed
- The previous shared size preference carries over to both new settings. Pop-outs and Beam prompts follow the collapsed size.
- The notch smoothly transitions between the two sizes while staying centred, with room for the outgoing view during animation.
- The README and contributor credits acknowledge GPT-6 Astra working alongside Claude on the project.

## 1.3.0 – 2026-10-22

### Added
- **Friends.** Add someone once with a friend code (right-click › *Friends › Copy my friend code*, they copy it, their notch offers to add you, yours offers to add them back) and they appear in the share view whenever you drag files onto the notch. Dropping files on a friend works anywhere, also on networks that keep devices apart: WinNotch makes a one-time code as with *Code* and leaves it, sealed for that friend, in their inbox on ntfy.sh; their notch picks it up and asks *Accept* / *Decline*. Only small sealed notes go through ntfy.sh, files still go through the relay, so there's no new size limit.
  - Notes are sealed with AES-256-GCM under a key the two friends derive from their key pairs (ECDH P-256); notes from anyone you haven't added are ignored, and nobody can write in a friend's name. The private key is stored with DPAPI.
  - A friend who is busy or in a fullscreen game declines straight away instead of leaving you waiting.
- **Size:** right-click › *Size* makes the whole notch smaller or bigger (85 % to 130 %).
- Tests for friend codes, sealed notes (forged sender, other inbox, tampering) and two friends meeting through ntfy and the relay.

### Changed
- **AirDrop is now called Beam** (AirDrop is Apple's name). The setting carries over.

### Fixed
- Received file names lose invisible text-direction marks, so `holiday‮gpj.exe` can no longer pose as `holidayexe.jpg` in the question or in Explorer.

## 1.2.1 – 2026-10-22

### Fixed
- **AirDrop: a file held still over a chip missed it.** Windows only reports a drag while the mouse moves, so the share view closed half a second after you stopped moving, and the file then landed on the bare notch ("Drop it on a person or on Code"). The view now stays open until the drag really leaves the notch or ends. Found by a live test that drags a real file onto the notch.
- The chips are no longer rebuilt during a drag when no one new showed up, so the chip under a still mouse stays highlighted.

### Added
- End-to-end test for the other direction: a running notch sends (a file dropped on *Code*), the test receives it through the relay and checks name and bytes.
- `--diag` logs drags and drops on the notch.

## 1.2.0 – 2026-10-22

### Added
- **AirDrop.** Drag files onto the notch and drop them on a person nearby (other WinNotch users on the same network) or on **Code** to send them anywhere over the internet. The receiver's notch shows who sends what and asks *Accept* / *Decline*; files are saved to Downloads.
  - Same network: discovery over UDP broadcast (port 47811), transfer over TCP, a fresh ECDH key per transfer (protects against eavesdropping; peers are not authenticated).
  - Anywhere: a one-time code (`WN-…`, 128 bits) that is copied for you; when your friend copies it, their notch offers to receive. Data goes through the public magic-wormhole transit relay, which only sees encrypted bytes.
  - AES-256-GCM for everything; tampered or replayed data is rejected. File names are sanitised, existing files are never overwritten, cancelled transfers leave nothing behind, received files carry Windows' "downloaded from the internet" mark.
  - Right-click › *AirDrop* switches it all off; *Receive with copied code* starts a receive by hand.
- **Volume pop-out:** the notch shows the system volume when it changes (keys, taskbar, other apps). Event driven, and it follows a change of output device.
- **Shuffle and repeat** buttons in the open notch (when the player supports them), the album name next to the app, and clicking the cover or title brings the player to the front.
- **Test project** (`dotnet test WinNotch.Tests`) with 41 tests – codes, encryption, transfer protocol, malicious senders, network discovery and real relay transfers – plus an end-to-end test that sends a file to a running notch (runs only on request).

### Fixed (found by the end-to-end test before release)
- Accepting a file sent with a code failed with a threading error: the question was shown from a worker thread.

### Changed
- New app icon: a clean blue–violet tile with the notch.
- Version 1.2.0.

## 1.1.1 – 2026-10-21

### Changed
- **Teams messages no longer poll every 2 seconds.** WinNotch now watches the folder of Windows' notification database and only reads notifications when it changes, with a check once a minute as a safety net (every 10 s if the folder can't be watched). The feature's CPU cost dropped from about 1–3 % to no measurable difference.
- `--diag` logs which apps currently have notifications in the notification center (app names and counts only, never message text), to help find out why Teams messages don't show up.

### Fixed
- **Right-click menu glitching:** the menu was filled after it had opened, so it visibly jumped when the AI entry turned into a submenu and the screen entries were added. It is now filled before it opens.
- The notch no longer pushes itself in front of an open right-click menu (it re-asserts "always on top" every 1.5 s, which made the menu flicker).

### Docs
- README explains that Teams must send its notifications to Windows (*Notification style: Windows* in the new Teams); otherwise WinNotch can't see them.

## 1.1.0 – 2026-10-21

### Added
- AI button in the open notch: opens Claude, Gemini, ChatGPT or any app you pick (installed app first, website otherwise).
- Teams messages: new messages pop out of the notch, a badge counts unread ones, the open notch shows the newest.
- Submenus and dark tooltips in the right-click menu.

## 1.0.0 – 2026-10-21

First release: media controls, album-colour backdrop, laptop and Bluetooth battery levels, live activities, fullscreen detection, screen picker, right-click menu.
