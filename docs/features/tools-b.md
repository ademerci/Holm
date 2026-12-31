# Tools B: weather, screenshots and screen text, QR snip, dictation, authenticator, password wipe, Focumon, web search (TLB)

These tools bring something into the notch from outside: the weather for one place, a card for each new screenshot (with text recognition), a "Listening" view while the dictation app Handy records, two-factor codes in an encrypted store, the clean-up of copied passwords, the focus timer of the website Focumon, and a search field that opens the browser. Nothing in this area needs an account or a server of Holm's own.

Features: 29 (1 from the delta or the second pass). Owner decisions: 28.

Words used below:

- **Line**: one line that comes out of the closed notch for a few seconds (OVL-022).
- **Card**: icon or picture, title, second line and buttons (OVL-024).
- **Holm window**: the settings window with its pages.

## Features

### TLB-001 Weather in the notch
- **Behaviour:** With `Weather` on (default `true`) and weather loaded, the closed idle notch shows a small icon and the temperature **instead of** the idle clock. The open notch shows a larger icon, the temperature, "Summary · City" and, if rain is due, "Rain now · 0.6 mm in the next hour" or "Rain in 20 min · 0.6 mm".
- **Edge cases:**
  - Always degrees Celsius and millimetres; there is no unit setting.
  - The temperature is rounded to whole degrees, halves away from zero, and never reads "-0°". Rain has at most one decimal below 10 mm and none from 10 mm on.
  - A 15-minute slot counts as rain from 0.1 mm if it overlaps the next 60 minutes.
  - If rain is due, the small icon in the closed notch is the rain icon; the open notch keeps the icon of the present weather.
  - The city is the place's name up to its first comma. An unknown weather code shows as cloudy; a missing day/night mark counts as day.
  - Without weather to show, the open notch says one of: "+ Weather" (no place yet), "Finding approximate location…", "Choose weather city" (no position found), "Loading weather…", "Weather unavailable · will retry". The closed notch then shows the clock.
  - The rain amount is the sum of all slots that count, the minutes lead to the first of them. The note is worked out when a forecast arrives and does not count down until the next one.
  - Words by weather code: 0 Sunny (night: Clear); 1 Mostly sunny (Mostly clear); 2 Partly cloudy; 3 Cloudy; 45, 48 Fog; 51 to 57 Drizzle; 61, 80 Light rain; 63, 81 Rain; 65, 82 Heavy rain; 66, 67 Freezing rain; 71, 85 Light snow; 73, 75, 77, 86 Snow; 95 to 99 Thunderstorm; any other Cloudy.
  - Icons by weather code: 0 clear; 1, 2 partly cloudy; 3 cloudy; 45, 48 fog; 51 to 57 drizzle; 61 to 67 and 80 to 82 rain; 71 to 77, 85, 86 snow; 95 to 99 thunder; any other cloudy.
  - Closed: icon 12, text 11 semibold. Open: icon 24, temperature 26 light, both lines 11, cut with "…" at 230 wide. Tooltips: "Change the place", "Show the weather for your city".
- **Platform:** both.
- **Acceptance:**
  - Given a forecast of 18.4 °C, code 61, daytime, then the notch shows a rain icon and "18°".
  - Given -0.4 °C, then "0°".
  - Given 0.6 mm in the slot that starts in 20 minutes, then the open notch says "Rain in 20 min · 0.6 mm".
  - Given Holm runs in German, then the rain note is German too.
- **Old behaviour:** the rain note was always English.
- **Status:** keep, fix (rain note translated)
- **Source:** `analysis/tools-b.md TLB-001`, weather codes and words under its *Limits*; `P2C` C103, C125; `P2T` S-074; `P2S` T254, T255, T311, T312. No old test covers forecast, codes or rain note.

### TLB-002 Weather icons
- **Behaviour:** Line icons in a 16×16 box (stroke 1.3, round ends) for eight kinds: clear, partly cloudy, cloudy, fog, drizzle, rain, snow, thunder. Clear and partly cloudy have a sun by day and a moon by night; the others look the same day and night. They are drawn at 12 (closed), 16 (beside the player) and 24 (open notch).
- **Edge cases:** An icon has one colour, taken from the design: the quiet text colour in the closed notch, the main text colour in the open one. They are readable in light and dark designs.
- **Platform:** both.
- **Acceptance:** Given clear weather at night, then a moon is drawn, not a sun. Given a light design, then the icon is dark on light.
- **Status:** keep
- **Source:** `analysis/tools-b.md TLB-002` (its "coloured per kind" is wrong; `Holm.App/WeatherIcons.cs:18-23` and all three callers use one colour), paths under its *Limits*; `P2T` N-026.

### TLB-003 Choosing the weather place
- **Behaviour:** A click on the weather or on "+ Weather" opens a text field in the open notch. From 2 characters on, up to 5 places are suggested, 250 ms after the last key. Up and Down move through them (wrapping round), the pointer highlights, Enter or a click takes one. Enter without suggestions searches for the typed text. The chosen place is saved and its weather is loaded at once.
- **Edge cases:**
  - The field takes 80 characters. Empty, it reads "Your city, for the weather"; Enter then does nothing. The hint shows "Now: X" or "Type a city to see suggestions", and "Looking for X…" during a search.
  - Enter takes the highlighted suggestion; the first one is highlighted by default.
  - A suggestion reads name, region, country. A part equal to the name is left out, and the same label appears only once ("Bern, Switzerland", "Bern, Kansas, United States"). Place names are in English in every language.
  - One search at a time, given up after 15 s without an answer. Nothing found: "No place called “X” – check the spelling or try a larger town nearby". Service not reachable: "Can't reach the weather service – try again", for suggestions as well as for a search.
  - Escape or closing the notch keeps the old place; a reply that arrives later saves nothing.
  - It can be opened while music plays; the player comes back afterwards.
  - The typed text goes to Open-Meteo's place search (`https://geocoding-api.open-meteo.com/v1/search`) at each such pause and on Enter without suggestions, with the number of answers wanted (5, for Enter 1) and the language English. No key, no account. A single character is sent only by Enter.
  - Until new suggestions arrive the earlier ones stay, and Enter takes the highlighted one.
- **Platform:** both.
- **Acceptance:**
  - Given "Zur" is typed, when 250 ms pass, then at most 5 places show, and Enter saves the first.
  - Given the notch closes during a search, then nothing is saved.
  - Given no internet, when "Zur" is typed, then the hint says that the service can't be reached.
- **Old behaviour:** if suggestions could not be loaded, nothing was said until the user pressed Enter.
- **Status:** keep, fix (says when suggestions fail)
- **Source:** `analysis/tools-b.md TLB-003`; `P2C` C125, C201, C329; `P2T` S-087 to S-089; `P2S` T255, T256, I036, I037; `WeatherSuggestTests.ParsePlaces_ReturnsDistinctSuggestionsInOrder`, `.GeocodeUrl_SupportsCustomCountAndClamps`.

### TLB-004 Approximate location
- **Behaviour:** With `Weather` and `WeatherAutoLocation` on (both default `true`) and no place saved, Holm asks the system at start for a coarse position, rounds it to 0.1 degree (about 10 km), saves it as "Approximate location" and loads the weather. While a place is saved, it never asks.
- **Edge cases:**
  - Once per run: after a failure the next start asks again. Switching the setting off and on also asks again.
  - Holm waits at most 12 s. On Windows a position up to 24 hours old will do. A position that arrives later, or after the user began to choose a city, is dropped.
  - No service, refused, or not a place on Earth (not a number, latitude beyond 90, longitude beyond 180): no place, and the notch offers "Choose weather city".
  - The exact position is stored nowhere and sent nowhere. There is no look-up by IP address.
  - The stored label is the fixed text `Approximate location`; it is translated only when shown.
- **Platform:** both. Windows asks for a coarse position that can work without the location permission. Linux asks GeoClue2 for city accuracy; the desktop may ask the user first, and the request is always ended afterwards. The switch shows on Linux even if GeoClue is missing.
- **Acceptance:**
  - Given no saved place and a system position 47.37689, 8.54169, then 47.4 and 8.5 are saved, and only these are sent.
  - Given Linux without GeoClue, then the notch offers to choose a city and nothing fails.
  - Given a saved city, when Holm starts, then the system is not asked for a position.
- **Status:** keep
- **Source:** `analysis/tools-b.md TLB-004`; DLT-010 (Linux, new in 2.10.1); `P2C` C120, C369; `P2T` S-086; `P2S` T254; `LinuxLocationTests.Position_is_rounded_to_a_tenth_of_a_degree`, `.Impossible_positions_are_refused`.

### TLB-005 Weather refresh and failures
- **Behaviour:** The weather is loaded at start, for a new place, when it is switched on (unless a forecast under 30 minutes old for this place is in memory), and then every 30 minutes. After a failure Holm tries again 5 minutes later. Weather older than 3 hours is not shown. The forecast is kept in memory only.
- **Edge cases:**
  - Waking from sleep loads it if it is 30 minutes old or more.
  - If the place changes while a request runs, the old answer is dropped and the new place is loaded at once.
  - An answer over 512 KiB, a redirect or an unreadable answer counts as a failure like any other.
  - If `Weather` is switched on by the account sync, this computer loads the weather at once, without a restart.
  - With `Weather` off, or without a place, no request is sent.
  - Source: Open-Meteo (`https://api.open-meteo.com/v1/forecast`), one request each time, given up after 15 s. Sent are latitude and longitude (at most 4 decimals for a chosen city, 1 for an approximate position) and what is wanted: temperature, weather code, day or night, rain for six quarter-hours. The request names the program "Holm". No key, account, user name or place name is sent.
  - Offline: a forecast up to 3 hours old stays; without one the open notch says "Weather unavailable · will retry" and the closed notch shows the clock.
- **Platform:** both.
- **Acceptance:**
  - Given a loaded forecast, when 30 minutes pass, then exactly one new request is sent.
  - Given Bern was chosen, when the forecast is requested, then the request has its coordinates with at most 4 decimals and not the name "Bern".
  - Given a failed request, then the next attempt is 5 minutes later.
  - Given 3 hours without success, then no temperature shows.
  - Given the place changes during a request, then the weather of the new place shows without further waiting.
  - Given two signed-in computers, when `Weather` is switched on at one, then the other loads the weather after the sync.
- **Old behaviour:** on a computer that stayed awake the weather was renewed only about once an hour; after a failure the next try came with the next 30-minute tick instead of after 5 minutes; without a connection old weather stayed longer than 3 hours; "Loading weather…" could stay until the next tick when the place was changed during a request; after a synced switch the weather came only with the next start.
- **Status:** keep, fix (30-minute refresh, 5-minute retry, no outdated weather)
- **Source:** `analysis/tools-b.md TLB-005`; `P2C` C103 and its table of contradictions; `P2T` S-074, T-004, E-021, P2T-001 (the part about `Weather`). No old test covers the timing; new ones are needed.

### TLB-006 Weather menu and settings
- **Behaviour:** Right-click › Customize › Weather has "Show the weather" (switches `Weather`), "Place: X…" or "Choose the place…", "Use approximate location", and the note "From Open-Meteo, every 30 minutes". Holm window › Weather has the switches "Set up weather using approximate location" and "Sky colours" (DSN-024).
- **Edge cases:**
  - With the weather off, the place entries are greyed out. While a position is being looked for, "Use approximate location" is greyed out.
  - "Use approximate location" also switches `WeatherAutoLocation` on. The present place is replaced only once a position was found.
  - The Weather page of the Holm window cannot switch the weather itself off; that is only in the right-click menu.
  - 2.10.1 says "Sends rounded coordinates to Open-Meteo once." (tooltip of "Use approximate location") and "If no city is set, sends rounded coordinates to Open-Meteo once." (switch). Only the position is asked for once; the rounded coordinates go out with every forecast request (TLB-005). The new texts say so.
- **Platform:** both. The location entry and switch are hidden where the system offers no location.
- **Acceptance:**
  - Given the weather is shown, when "Show the weather" is unticked, then the closed notch shows the clock and no request is sent.
  - Given the tooltip or the switch, then neither says that coordinates are sent only once.
  - Given the place is Bern and no position can be found, when "Use approximate location" is chosen, then Bern stays.
- **Old behaviour:** the saved place was deleted before the look-up, so a failed look-up left the user without any place. Two texts said that the coordinates are sent once, although they went with every refresh.
- **Status:** keep, fix (a failed look-up keeps the place; true text about what is sent)
- **Source:** `analysis/tools-b.md TLB-006`; DLT-010; `P2S` T212, T257; HUB-017; old defect: `Holm.App/NotchWindow.Weather.cs:470-485`.

### TLB-007 Weather beside the player
- **Behaviour:** While the open notch shows a player, icon and temperature sit at the right end of the tool row, beside the moon (icon 16, text 13 semibold; the icon of the present weather, also if rain is due). The tooltip has the summary, the full place name, the rain note if any, and "Click to change location". A click opens the place field (TLB-003).
- **Edge cases:** Hidden while a place is being chosen, without media, and with `MediaControls` off.
- **Platform:** both.
- **Acceptance:** Given music plays and weather is loaded, when the small weather is clicked, then the place field opens, and the player returns afterwards. Given Holm runs in German, then the whole tooltip is German.
- **Old behaviour:** the tooltip was always English.
- **Status:** keep, fix (tooltip translated)
- **Source:** `analysis/tools-b.md TLB-007`; `P2C` C151; `P2S` T220, I035, and its list of untranslated texts.

### TLB-008 Screenshot card
- **Behaviour:** Holm takes no screenshots; it watches the system's screenshot folder. A new PNG file there brings up a card for 6 s: small picture (54×36, corners 6, tooltip "Open"), "Screenshot", "Saved in <folder>", and the buttons Send (choose a target, BEA-003), Shelf and, where possible, Copy text (TLB-010). A click on the picture opens the file. Switch: `Screenshots` (default `true`).
- **Edge cases:**
  - Files created there and files renamed to `.png` count. Subfolders and names starting with "." do not.
  - Holm waits until the file has been quiet for 400 ms, and tries up to 10 times while it is empty or locked.
  - No card while another card or a share is on, Holm is busy, an update installs, the phone view shows, or the notch is hidden (also for fullscreen). It is not shown later.
  - Anything that arrives within 4 s after a card counts as the same picture, without comparing: no second card shows, and the buttons then use the newer file. If a second file arrives while the first is still waited for, only the newer one counts.
  - If the folder does not exist yet, watching starts once it exists.
  - A picture that cannot be read shows no card; a file that cannot be opened gives "Can't open the screenshot".
  - Each card counts for the achievement `shots-25`.
  - A click on the picture or on Shelf closes the card. The 6 s start over while the pointer rests on it.
- **Platform:** both. Windows: the system's Screenshots folder, wherever the user moved it. Linux: `Screenshots` inside the pictures folder; without it, the pictures folder itself, where only files that a screenshot tool named count.
- **Acceptance:**
  - Given `Screenshots` is on, when a PNG is saved in the folder, then the card shows within about a second and goes after 6 s.
  - Given a `.jpg`, then nothing shows.
  - Given a second PNG is saved 2 s after the card came, then no second card shows and Send takes the second file.
  - Given the folder is created while Holm runs, when the first screenshot is saved in it, then the card shows.
  - Given Linux without a `Screenshots` folder, when a photo `holiday.png` is copied into the pictures folder, then no card shows.
- **Old behaviour:** a folder missing at start was not watched until the next start. On Linux without a `Screenshots` folder, any new PNG in the pictures folder was announced as a screenshot.
- **Status:** keep, fix (folder created later; no false screenshots on Linux)
- **Source:** `analysis/tools-b.md TLB-008`; `P2C` C069, C070; `P2T` S-036, T-024; `P2S` T199, T201, I046; LNX-031. No old test covers the watching.

### TLB-009 Snips that are only on the clipboard
- **Behaviour:** If the Windows snipping tool puts a picture on the clipboard without saving a file, Holm waits 1.5 s, keeps a PNG copy and shows the same card with "Copied – a copy is kept for two days".
- **Edge cases:**
  - Only for pictures from the snipping tools (`SnippingTool`, `ScreenClippingHost`, `ScreenSketch`); a picture copied in a browser is ignored.
  - If the snipping tool saves its own file as well, one card shows and its buttons use the saved file.
  - A copy is deleted two days after it was made, also if no further snip follows (checked at start and then daily). Copies that lie on the shelf stay; links are never followed.
  - A busy clipboard is tried 3 times, 30 ms apart.
- **Platform:** Windows only. Linux does not tell which program filled the clipboard.
- **Acceptance:**
  - Given a snip with Win+Shift+S that is not saved automatically, then the card shows and one copy exists in Holm's private temp folder.
  - Given a copy older than two days that is not on the shelf, when Holm starts, then it is gone.
- **Old behaviour:** old copies were deleted only when the next clipboard snip was kept, so the last ones could stay for ever although the card promised two days.
- **Status:** keep, fix (the two days are kept)
- **Source:** `analysis/tools-b.md TLB-009`; `P2C` C071; `P2T` S-036, T-024; `P2S` T201; TLA-029 (shelf).

### TLB-010 Text from a screenshot
- **Behaviour:** "Copy text" on the card reads the picture on this computer, puts the text on the clipboard and says "Text copied · 2 lines". Switch: `ScreenshotText` (default `true`).
- **Edge cases:**
  - Meanwhile the button says "Reading…" and the card stays; it goes 4 s after the result.
  - After success the button reads "Copied" and is off; after any other result it reads "Copy text" again and can be tried again.
  - Windows shows the button as soon as recognition is installed for any language; if none of them is a language of the user, the result is "Windows can't read text: add a language with OCR".
  - Results: "No text found", "Clipboard busy, try again", "Couldn't read the text", or what is missing: on Windows "Windows can't read text: add a language with OCR", on Linux "Install tesseract to read text from pictures".
  - Lines are trimmed and empty ones left out. The recognised text is never logged.
  - A failure, a time-out or a picture that is too large is "Couldn't read the text", never "install something".
- **Platform:** both. The button shows only where text recognition is available. Windows uses its own recognition in the user's languages. Linux uses the program `tesseract` (at most 15 s, pictures up to 32 MiB). Holm names no language, as in 2.10.1, so `tesseract` reads with its default, normally English (LNX-028). Installing `tesseract` takes effect after a restart of Holm.
- **Acceptance:**
  - Given a screenshot with two lines of text, when Copy text is clicked, then both lines are on the clipboard and "Text copied · 2 lines" shows.
  - Given no text recognition, then there is no such button.
  - Given Linux with tesseract installed and a picture it fails on, then "Couldn't read the text" shows.
  - Given Linux, when a picture is read, then `tesseract` is started without a language option (LNX-028).
- **Old behaviour:** on Linux every failure said that tesseract must be installed, even if it was. It always read with tesseract's default language, normally English.
- **Status:** decide (languages on Linux, LNX-028); also a fix: honest failure text
- **Source:** `analysis/tools-b.md TLB-010`; `P2C` C099, C218; `P2T` S-037; `P2S` T202, T208; LNX-028; `ClientPlatformSecurityTests.LinuxScreenPlatform_validates_portal_uris_ocr_paths_and_fully_qualified_PATH`; old defect: `Holm.Platform.Linux/LinuxScreenPlatform.cs:404-428`.

### TLB-011 Reading pixels from the screen
- **Behaviour:** Holm can take one still picture of one display, only when the user starts the QR scan (TLB-012) or the colour picker (TLA-023). It is not used for the screenshot card.
- **Edge cases:**
  - A picture of the whole desktop is cut to the wanted display, also when displays have different scaling. A single display delivered at a higher resolution keeps it.
  - Damaged pictures, or more than 32 MiB, 16384 pixels a side or 64 million pixels: no picture, no crash.
  - If the desktop allows no picture and only X11 is left, Holm uses the possibly incomplete picture with a notice (LNX-027); it says that it failed only when there is no picture at all. A temporary file is deleted after reading.
- **Platform:** both. Linux on Wayland tries in this order: `grim` (3 s), the desktop's screenshot portal (4 s in 2.10.1, also for the user's answer to its question; a longer wait is decided with LNX-027), `spectacle` (4 s), `gnome-screenshot` (4 s), then X11. Linux on X11 reads the screen directly.
- **Acceptance:**
  - Given a 200×100 picture of two displays, when the right 100×100 is asked for, then exactly that half comes back.
  - Given no way, X11 included, delivers a picture, when a scan starts, then "Couldn't read the screen right now." shows.
- **Old behaviour:** when every Wayland way failed, X11 delivered a picture in which normal windows were missing or black, without a notice. A refusal or no answer to the portal's question led to the next way. With different scaling the wrong area could be used. Both derived from the code.
- **Status:** keep, fix (says that it failed; right area with mixed scaling)
- **Source:** `analysis/tools-b.md TLB-011`; same capture as TLA-023; LNX-027; `LinuxScreenTests.Decodes_and_crops_multi_monitor_portal_screenshot`, `.Keeps_full_resolution_when_single_screen_scale_differs`, `.Returns_null_for_corrupt_screenshot_bytes`.

### TLB-012 Scan a QR code from the screen
- **Behaviour:** Holm window › Authenticator › "Scan QR on screen": the Holm window steps aside, the display freezes in a dimmed full-screen picture, and the user drags a box around the code. What the code says goes to the import (TLB-018), and the Holm window comes back.
- **Edge cases:**
  - Hint: "Drag a box around the QR code · Esc or right-click cancels", then "Reading the QR code…".
  - Escape, right-click, or another window coming to the front cancels without a message. A box under 12 units on a side is ignored and can be drawn again.
  - Rotated and light-on-dark codes are read. Only the first code found in the box counts.
  - **What the code says is untrusted.** It is used only as text for the import and must pass the checks of TLB-018. Holm never opens a link from it, sends no request because of it, starts nothing, and neither shows nor logs its content. A code that passes is stored at once, without a question; a title already typed on the page replaces the name of a single code.
  - Messages: "No QR code found in the selected area.", "Couldn't read the screen right now.", and for any other content "Couldn't recognize a TOTP secret, otpauth:// link, or backup export."
  - The scan button is off during a scan. While the code is being read, Escape still cancels; a right-click or another window in front no longer does.
  - The picture stays in memory and is never saved by Holm.
  - 2.10.1 freezes the display the notch is on. **Proposal:** the one the Holm window was on.
- **Platform:** both, within the limits of TLB-011.
- **Acceptance:**
  - Given an `otpauth://totp/` code on the display, when a box is drawn around it, then the entry is added and the Holm window is back.
  - Given Escape, then nothing changes and the Holm window is back.
  - Given a QR code with `https://example.com`, `otpauth://hotp/…` or plain words, when it is scanned, then nothing is opened, requested or stored, and "Couldn't recognize a TOTP secret, otpauth:// link, or backup export." shows.
  - Given two displays with the Holm window and the code on the second, when the scan starts, then the second display is frozen.
- **Old behaviour:** always the notch's display was frozen, without a hint, even if the code and the Holm window were on another one.
- **Status:** decide (which display is scanned)
- **Source:** `analysis/tools-b.md TLB-012`; `P2C` C324; `P2T` N-006; `P2S` T263, T264, T283, I101; `P2F` seam "QR scan hides the Holm window first".

### TLB-013 "Listening" while Handy records
- **Behaviour:** The free offline app Handy does the dictation; Holm only shows it. While Handy listens, the closed notch shows a violet dot (`#9B8CFF`, 8 wide) that breathes about once a second (between full and 35 %, 0.55 s each way), a microphone and "Listening" (13 semibold, `#C9C1FF`). The notch is then 190×32. Switch: `Dictation` (default `false`).
- **Edge cases:** Its place among the views is in OVL-007. With `Animations` off the dot is still. While `Dictation` is on, Handy's use of the microphone is not announced as a privacy event (NTF-015).
- **Platform:** both. Windows: Handy's own small recording bar tells Holm that it listens, and Holm moves that bar off the screen so that only the notch shows it. Linux: Handy using the microphone tells it; its bar stays visible.
- **Acceptance:** Given `Dictation` on and Handy running, when Handy starts to record, then "Listening" shows, and it goes when the recording ends. Given Windows, then Handy's bar is on no display meanwhile.
- **Status:** decide (decided with WIN-041: on Windows it depends on another product's window; default there: keep, off by default)
- **Source:** `analysis/tools-b.md TLB-013`; `P2C` C181; `P2T` S-002, S-066, T-052; `P2S` T148; WIN-041, LNX-031. Unknown: whether current Handy versions still use the same window class and title.

### TLB-014 Finding and starting Handy
- **Behaviour:** With `Dictation` on, Holm looks for Handy at start and when the user switches it on, and starts it hidden if it is not running. If Handy is missing, a card asks for 15 s: "Dictation needs Handy", "Free and offline, by CJ Pais (MIT). Get it from its GitHub releases?", Get Handy (TLB-015) or Not now.
- **Edge cases:**
  - Only a Handy found in the places under *Platform* is started, and the place is checked again right before the start. The Downloads folder is never searched. A link is refused on Windows and for an AppImage in the two folders; `handy` in `PATH` and the path in `HOLM_HANDY_PATH` may be links, and that path may point anywhere.
  - Windows: if Handy's bar is switched off in Handy, Holm cannot see it listening and says for 5 s "Turn Handy's overlay on" / "Handy › Settings".
  - The card comes back at every start while the switch is on and Handy is missing. It does not show while Holm is busy.
  - If the switch arrives through the account sync, 2.10.1 acts as if it had been clicked here: it starts Handy or shows the card. **Proposal:** it starts no program and shows no card until the user confirms on this computer, also not after a restart (ACC-025). It follows Handy if Handy is running there.
- **Platform:** both. Windows: Handy's uninstall entry of this user, else `%LOCALAPPDATA%\Handy\handy.exe`. Linux: `HOLM_HANDY_PATH`, `handy` in `PATH`, or `Handy*.AppImage` in `~/Applications` and `~/.local/bin`.
- **Acceptance:**
  - Given Handy is installed but not running, when the user turns the switch on, then Handy starts hidden.
  - Given an AppImage only in Downloads, then it is not used.
  - Given two signed-in computers, when `Dictation` is switched on at A, then B starts no program and shows no card.
- **Old behaviour:** a synced switch started Handy on the other computer at once, or showed the card there.
- **Status:** decide (security: may a synced setting start a program?)
- **Source:** `analysis/tools-b.md TLB-014`; P2T-001 (the part about `Dictation`), `P2T` S-066, E-014; `P2C` C181; `P2S` T149, T150; WIN-042, LNX-031; `LinuxPlatformTests.Linux_handy_scan_never_includes_downloads`; `ClientPlatformSecurityTests.Windows_shell_and_dictation_enforce_uri_appid_and_install_path_guards`.

### TLB-015 Getting Handy
- **Behaviour:** "Get Handy" opens the page of Handy's latest release (`https://github.com/cjpais/Handy/releases/latest`) in the browser, on both systems; the user downloads and installs it. The card then says "Handy's release page is open" / "Holm hooks in once it's installed", and that is meant literally: while `Dictation` is on, Holm watches for Handy also while it is missing, so its first recording shows without a restart of Holm. (Question 21 in `docs/open-decisions.md`, decided by the planner; in 2.10.1 only Linux opens the page.)
- **Edge cases:**
  - If the page cannot be opened, the user is told (LNX-031).
  - Holm looks for Handy again, to start it, at its next start and when the switch is turned on (TLB-014).
  - **Only if the owner brings the download back (answer 21a)**, on Windows. What 2.10.1 checks before it starts the installer, in this order; the first failure stops it:
    1. The latest release is asked for at `https://api.github.com/repos/cjpais/Handy/releases/latest` (30 s, at most 1 MiB). Here and for the download there are at most 5 redirects, each only to https on the standard port, without a user name, at `github.com`, `api.github.com` or `githubusercontent.com` with its subdomains.
    2. The release has a file whose name ends in `_x64-setup.exe` and whose address starts with `https://github.com/cjpais/Handy/releases/download/` and has the same ending.
    3. The release states `sha256:` and 64 hex digits for this file. Otherwise no installer is requested.
    4. The download is not empty, at most 200 MiB, and done within 15 minutes. It goes into a new private folder.
    5. Its SHA-256 equals the stated one.
    6. The signature check of Windows finds no fault.
    7. Points 5 and 6 are checked again right before the start.
  - With 21a the installer starts with the user's rights, like a double-click. Holm waits until it closes, deletes it, and starts Handy if it is now installed. How the installation ended and the processor type are not checked: it is always the x64 installer.
  - With 21a the card says "Getting Handy…" / "From github.com/cjpais/Handy" with Cancel until the installer has closed; only then comes "Handy's installer is open" / "Holm hooks in once it's installed". Cancel in that time ends only the waiting, not the installer. Failure: "Couldn't get Handy" for 10 s; after Cancel "Cancelled".
- **Platform:** both alike.
- **Acceptance:**
  - Given Windows or Linux, when Get Handy is clicked, then the release page opens, and Holm itself downloads nothing and starts nothing.
  - Given `Dictation` is on and Handy is missing, when the user installs and starts Handy, then its next recording shows "Listening" without a restart of Holm.
  - Only with 21a: given a release without a checksum, then no installer is requested or started. Given a redirect to another host or to http, a sixth redirect, an empty file, one changed byte or an invalid signature, then the installer does not start.
- **Old behaviour:** on Windows Holm downloaded the installer and opened it. While Handy was missing, Holm on Windows did not watch for it.
- **Status:** decide (decided by the planner: the page on both systems)
- **Source:** `analysis/tools-b.md TLB-015`; `P2C` C290; `P2T` N-031; `P2S` T150; WIN-042; `WindowsSecurityTests.Handy_release_requires_a_trusted_url_and_valid_digest_together`, `.Handy_installer_url_must_be_an_https_download_from_handys_own_release`, `.Handy_download_refuses_a_missing_digest_before_making_a_request`, `.Handy_verify_accepts_matching_unsigned_file_and_rejects_mismatch`; `ClientPlatformSecurityTests.HandyBridge_blocks_untrusted_redirects_on_release_and_download`.

### TLB-016 Two-factor codes in the notch
- **Behaviour:** The tool "2FA" shows the stored codes as tiles, two to a row, sorted by title: title, seconds left, the next code in small, and the current code ("123 456"). A click copies the current code without the gap and shows "Copied" for 1.4 s. "+" opens the Authenticator page. Switch: `Totp` (default `true`).
- **Edge cases:**
  - From 5 s left on, code and seconds are red. The copied code is computed at the moment of the click, so it is never an expired one.
  - Heading "Authenticator"; the tooltip of "+" is "Add or import 2FA codes in Settings", that of a tile "Click to copy the current code". The small line reads "Next 123 456", the seconds "12s"; the code is 21 bold with fixed-width digits; "Copied" is green. The list scrolls from a height of 230.
  - 8 digits read "1234 5678", 7 digits have no gap. The tooltip starts with the account name if there is one.
  - Without codes: "No authenticator codes yet." and the row "Add a QR code or key in Settings…", which opens the Authenticator page.
  - If the store could not be opened (TLB-021), the notch says that instead of "No authenticator codes yet.".
  - If the clipboard is busy, the tile says so. The page works once a second only while it is open.
- **Platform:** both.
- **Acceptance:**
  - Given the key and times of RFC 6238, then the codes match the RFC for SHA1, SHA256 and SHA512.
  - Given 5 s left, then the tile is red. Given second 59 of a 30-second code, then 1 s is left, and the "next" code is the one shown at second 60.
  - Given no codes, when the tool opens, then the text and the row show, and the row leads to the Authenticator page.
  - Given a store that cannot be opened, then the notch does not claim that there are no codes.
- **Old behaviour:** with an unreadable store the notch said "No authenticator codes yet.", which looks like data loss. A failed copy said nothing.
- **Status:** keep, fix (unreadable store and failed copy are stated)
- **Source:** `analysis/tools-b.md TLB-016`; P2S-014; `P2C` C323; `P2T` S-049, T-036; `P2S` T234, T235, I022; `TotpTests.Rfc6238_vectors_match`, `.Next_code_is_the_one_of_the_following_period_and_remaining_counts_down`, `.Base32_round_trips_and_ignores_spaces_hyphens_and_case`.

### TLB-017 Copied codes and the clipboard history
- **Behaviour:** In 2.10.1 a code copied from Holm's authenticator is ordinary text: it goes into the clipboard history, if that is on, and stays on the clipboard. **Proposal:** a code copied from Holm's authenticator (notch or Authenticator page) is marked private. It can be pasted, but stays out of Holm's clipboard history and out of others that respect the mark, and is wiped after 30 s (TLB-022).
- **Edge cases:** A setup key that the user copied from a website is an ordinary copy: in 2.10.1 it stays on the clipboard and in the history even after Holm added it (TLB-019). It is worth more than a code, because it makes all future codes. Once Holm has added it, it is removed from the history; the clipboard is cleared unless something else was copied meanwhile.
- **Platform:** both; each system has its own mark.
- **Acceptance:** Given the history is on, when a code is copied in Holm, then it can be pasted, it is not in the history, and 30 s later the clipboard is empty. Given a setup key was copied and then added through the offer, then it is neither in Holm's history nor on the clipboard.
- **Old behaviour:** codes and keys were ordinary text: they stayed in the history (up to 20 entries, until Holm closed) and on the clipboard.
- **Status:** decide (security)
- **Source:** `analysis/tools-b.md TLB-017`; same question as TLA-035; `P2F` seam "Copied 2FA code goes to the clipboard history".

### TLB-018 Adding and importing codes
- **Behaviour:** The Authenticator page adds codes by scan (TLB-012), from a file (`.json`, `.txt`, `.uri`, `.2fas`), or by typing a title and a key or link (Enter in the key field, or Add). Holm understands `otpauth://totp/` links (also a list, one per line), Google Authenticator export links, unencrypted Aegis and 2FAS exports, and a bare setup key.
- **Edge cases:**
  - **Checks on an `otpauth://` link**, whether scanned, typed, copied or from a file: the type must be `totp`; `secret` must have 8 to 256 characters and only Base32 (A to Z, 2 to 7) once spaces, hyphens and `=` are taken out; `digits` 6, 7 or 8; `period` 5 to 300; `algorithm` SHA1, SHA256 or SHA512 in any letter case. Missing values mean 6, 30 and SHA1, and so do `digits` and `period` that are no whole number. Anything else refuses the link. Unknown parameters are ignored; "+" stays a plus sign.
  - Title: `issuer`, else the part of the label before ":", else the label. Account: the part after ":", or the label if there is an issuer; left out if it equals the title. Titles are cut at 80 characters, accounts at 120.
  - A Google export always gives 30 s and 6 or 8 digits; a damaged one gives the entries read before the damage. Lines and entries that fail the checks are left out, the others are taken.
  - A title typed on the page replaces the name of a single typed or scanned entry; it does not count for files or for several entries.
  - Counter-based codes (HOTP), MD5, Steam and values out of range (digits other than 6, 7, 8; period outside 5 to 300 s) are left out. In a 2FAS export an entry whose type is given and is not TOTP is skipped; one without a type counts as TOTP. The same holds for Aegis.
  - A bare key needs 16 to 128 Base32 characters; spaces, hyphens and letter case do not matter. Without a title it is called "Authenticator".
  - A key that is already stored is not stored twice. An import, also by scan, leaves the stored entry as it is. Typed in by hand, it only takes the new title and account; the message then says that the entry was renamed.
  - Encrypted Aegis and 2FAS files, and a `.2fas` file that is a ZIP, cannot be read; the message says so and asks for an unencrypted export.
  - A Google export split over several QR codes: each code is imported by itself, and Holm says which part of how many it was.
  - Files up to 4,000,000 bytes; 500 entries in total. If not everything fits, Holm says how many were added and how many were not.
  - Messages: "Added X.", "Imported N authenticator codes.", "All codes in that export are already in Holm.", "You can store up to 500 codes.", "Enter a secret key or otpauth:// link.", "That file is too large to be an authenticator backup.", "Couldn't save the code securely.", "Couldn't recognize a TOTP secret, otpauth:// link, or backup export.", "Couldn't read file: X". A success is green and empties both fields; an error is red and leaves them.
- **Platform:** both.
- **Acceptance:**
  - Given a Google export with 3 time-based and 1 counter-based entry, then 3 are imported. Given the same export again, then "All codes in that export are already in Holm.".
  - Given a link of type `hotp`, without `secret`, with a secret of 7 characters, or with `digits=9`, `period=4`, `period=301` or `algorithm=MD5`, then nothing is stored and the "Couldn't recognize…" message shows. Given `digits=abc`, then the entry has 6 digits.
  - Given `otpauth://totp/Mail:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub`, then the title is "GitHub" and the account "alice".
  - Given a file of 4,000,001 bytes, then the "too large" message shows and nothing is stored.
  - Given a file with exactly one entry that is already stored under another title, then the stored title stays.
  - Given 499 stored codes and an import of 3, then 1 is added and the message says that 2 were not.
  - Given a 2FAS export with one HOTP, one STEAM and one entry without a type, then only the last is imported.
- **Old behaviour:** a partly full list said only "Imported N", so the user could believe that all codes were in Holm. An import with exactly one known entry renamed it and said "Added". Encrypted exports gave the general "Couldn't recognize…". Missing parts of a split export were not mentioned.
- **Status:** keep, fix (no silent gaps when importing)
- **Source:** `analysis/tools-b.md TLB-018`; `P2C` C324; `P2S` T281, T284, T285, I103; `P2X` addition from `TotpTests.Parses_aegis_and_2fas_exports`; also `TotpTests.Parses_otpauth_link_and_formats_digits`, `.Refuses_links_it_could_not_make_matching_codes_for`, `.Parses_google_authenticator_migration`, `.Google_migration_skips_counter_based_and_md5_entries`, `.Parses_a_list_of_links_and_a_bare_key`, `.Store_deduplicates_by_secret_validates_and_caps_the_list`; old defects: `Holm.App/TotpSettingsPage.cs:218-257`, `Holm.Core/Totp.cs:636-653`.

### TLB-019 Offer for a copied setup key
- **Behaviour:** When the user copies an authenticator link, a Google export link or something that looks like a setup key, a card asks for 18 s "Add X to Authenticator?" or "Import N 2FA codes?", with "2FA key found on the clipboard" or "Google Authenticator export found on the clipboard" below, Add and Not now. Nothing is stored before Add. The answer is a line: "Added X", "Added N codes", or the reason why not: "You can store up to 500 codes", "Couldn't save the code securely".
- **Edge cases:**
  - Never for content marked private or "not for the history", for a code copied from Holm itself, for keys already stored, or for the key offered last. Nothing is offered while Holm is busy, a card shows, or the notch is hidden; the offer does not come later.
  - A bare key counts only if it is one line of at most 96 characters with 16 to 64 Base32 characters, has letters and digits, at least 8 different characters, is no GUID, and is in capitals or in groups of four. It is offered as "New 2FA Code".
  - A link must pass the checks of TLB-018. A list of several links is not offered.
  - Texts over 8192 characters are ignored. What was on the clipboard is never logged.
  - As in TLB-018, Holm says if not all codes fitted.
- **Platform:** both.
- **Acceptance:**
  - Given "JBSW Y3DP EHPK 3PXP" or "jbsw y3dp ehpk 3pxp" is copied, then the offer shows.
  - Given a GUID, a sentence, or `password2345abcdefg`, then nothing shows.
  - Given 499 stored codes and a copied export of 3, when Add is clicked, then the line says that 2 were not added.
  - Given Not now, when the same key is copied again, then it is not offered again.
- **Old behaviour:** if not all codes of an export fitted, the line said only "Added N codes".
- **Status:** keep, fix (says when not all codes fitted)
- **Source:** `analysis/tools-b.md TLB-019`; `P2C` C324; `P2T` S-049, T-043; `P2S` T236; `TotpTests.Clipboard_detection_catches_keys_without_false_positives`.

### TLB-020 Managing the stored codes
- **Behaviour:** The Authenticator page lists all codes with title, account, current and next code, seconds left, Copy and Delete, under the heading "Your codes" with the note "Encrypted on this computer". In 2.10.1 Delete removes the code at once. **Proposal:** Delete asks first, because without the key the user may lose access to that service.
- **Edge cases:**
  - Without codes: "No authenticator codes yet. Scan a QR code on your screen or paste a setup key above." If the store cannot be opened, the page shows only the warning of TLB-021, not this text.
  - Messages: "Copied code for X.", "Removed X.", "Clipboard busy, try again". If a deletion cannot be saved, the entry stays and the page says so.
  - There is no export, no edit (except renaming by adding the key again) and no own order.
  - Each code has a card: on the left the title (14 semibold) and, only if there is one, the account (11.5) below it, both cut with "…"; then "Next 123 456" (10.5) above the current code (20 bold, fixed-width digits), the seconds ("12s"), Copy, Delete.
  - From 5 s left on, code and seconds are red. They change once a second; without codes, or with the page closed, nothing runs. Copy takes the code of the moment of the click.
  - The list follows changes made elsewhere, such as an accepted offer (TLB-019), while the page is open.
- **Platform:** both.
- **Acceptance:**
  - Given an entry, when it is deleted, then it is gone from page, notch and file. Given the question is declined, then it stays.
  - Given an entry without an account, then its card has no second line on the left. Given 5 s left, then code and seconds are red.
  - Given the file cannot be written, when Delete is clicked, then the entry stays and "Couldn't save the code securely." shows.
  - Given a store that cannot be opened, then the page shows the warning and does not say that there are no codes.
- **Old behaviour:** Delete removed the code at once, without a question or a way back. With an unreadable store the warning and "No authenticator codes yet" showed together.
- **Status:** decide (question before deleting; an export of the codes)
- **Source:** `analysis/tools-b.md TLB-020`; P2S-014; `P2S` T282, T286, T287, I104.

### TLB-021 Encrypted store of the codes
- **Behaviour:** The keys are kept only encrypted, in `totp.json` in Holm's data folder, bound to this user on this computer: on Windows by the system's own protection for the signed-in user, on Linux with AES-256-GCM and the key in `secret.key`. The new Holm reads and writes this file **in place and in the old format**, because the old Holm has no export: codes from the old version simply go on working, and the old version can still read the file after a step back. The codes never go to the Holm account or to friends; only the switch `Totp` is synced.
- **Edge cases:**
  - **A store that cannot be opened is never overwritten.** Before the first change after that, its original bytes are kept under a free name (`totp.json.unreadable`; if that is taken, another one). This holds each time, also the second time. If the original cannot be kept, the change is refused.
  - A file that is only locked or not readable for a moment does not count as damaged: Holm tries again, shows the codes as soon as it can, and refuses changes until then.
  - The page says what is true: "couldn't be unlocked" while the file is still in place, "kept aside" with the file's name once it was moved. The note stays after a restart as long as such a file exists.
  - If encryption is not available, the change is refused with "Couldn't save the code securely."; keys are never written as plain text. A plain-text file is not accepted as a store.
  - An entry that is not valid is not shown, but is not deleted either.
  - New entries keep to the old limits (title 80, account 120, key 8 to 256 characters, digits 6 to 8, period 5 to 300 s, 500 entries), because the old Holm cuts longer titles and accounts and drops entries that break the other limits.
  - The lists in notch and Holm window refresh only after a change that was really saved, not after a refused one or an import that added nothing.
  - Linux: the store is sealed with `secret.key`, which also protects the friends identity (CRY-003). If that file exists but cannot be read, it is never replaced by a new one.
  - The file is replaced in one step, so a crash leaves the old or the new list; on Linux only the user can read it (0600). It is never written through a link.
  - The seal carries the purpose of this store, so another sealed file of Holm is not accepted in its place. It protects against other users and a copied file, not against a program that runs as the same user; there is no extra password.
- **Platform:** both, with a different seal on each system; a file cannot be moved from one computer to another (on Linux only together with `secret.key`).
- **Acceptance:**
  - Given a `totp.json` written by Holm 2.9.2 or 2.10.1 under the same user, when the new Holm starts, then every code is there and equals the code the old Holm shows at the same second. Checked on Windows and on Linux.
  - Given a code was added or deleted in the new Holm, when 2.10.1 is started again on the same data, then it shows exactly the same list.
  - Given an unreadable `totp.json` and an existing `totp.json.unreadable`, when a code is added, then the bytes of both unreadable files still exist.
  - Given `totp.json` is locked at start and then released, then the codes appear without a restart and no file was moved.
  - Given a `totp.json` of another user, or one in plain text, then no code shows, the warning shows, and the file is unchanged.
  - Given Linux, when a code was added, then `totp.json` has the mode 0600.
  - Given encryption fails, when a code is added, then no file is written and the user is told.
  - Given a stored code, then neither title, account nor key can be found as plain text in the file.
- **Old behaviour:** if a kept copy already existed, the unreadable file was overwritten and lost. A file that was merely locked at start counted as unreadable. The page said "They were kept aside so nothing is lost" before anything had been moved, and the note vanished after the next change. Invalid entries disappeared at the next change.
- **Status:** keep, fix (codes could be lost)
- **Source:** `analysis/tools-b.md TLB-021`, exact format in its *Compatibility contract*; SET-017, CRY-032; `P2C` C305, C325; `P2X` addition from `TotpTests.Store_raises_Changed_for_changes_only`; also `TotpTests.Store_seals_the_file_and_reloads_it`, `.Store_never_writes_plain_text_when_it_cannot_seal`, `.Store_refuses_a_plain_file_and_keeps_what_it_cannot_open_aside`, `.Store_sealed_for_another_user_is_not_opened`, `.Store_deduplicates_by_secret_validates_and_caps_the_list`; old defects: `Holm.Core/Totp.cs:687-742`. The files for the first two criteria must be written by the old app in CI.

### TLB-022 Copied passwords are wiped
- **Behaviour:** With `ClearPasswords` (default `true`), a copy that a password manager marked as private is cleared from the clipboard after 30 s, and a line says "Password cleared from the clipboard". This is the same feature as TLA-018; the text there counts, this block keeps the number.
- **Edge cases:**
  - Holm looks only at the marks, never at the password. Any other copy cancels the wipe; a new password starts the 30 s again.
  - A busy clipboard is tried up to 3 times, 30 ms apart; if that fails, the user is told that the password is still there.
  - Content marked only "not for the history" is not wiped. If Holm is closed normally within the 30 s, it wipes first.
  - The Linux mark `x-kde-passwordManagerHint` counts by its presence, whatever its value.
- **Platform:** both. Open for Linux: whether the mark reaches Holm (test with KeePassXC).
- **Acceptance:** Given a private copy, when 30 s pass without another copy, then the clipboard is empty. Given another copy after 10 s, then it stays. Given Holm is quit after 5 s, then the clipboard is empty.
- **Old behaviour:** quitting within the 30 s left the password on the clipboard; a busy clipboard was only noted in the log.
- **Status:** keep, fix (as TLA-018)
- **Source:** `analysis/tools-b.md TLB-022`; same feature as TLA-018; `P2C` C097, C256; `P2T` S-051, T-043; `P2S` T184; `ClipboardWipeTests` (all), `ClipboardFormatsTests` (all).

### TLB-023 Focumon session in the notch
- **Behaviour:** Focumon (focumon.com) is a focus and break timer with monsters, used in the browser. With Holm's browser extension (TLB-026) the closed notch shows the monster and the time during focus or break, and the open notch a chip; a click on the chip closes the notch and opens Focumon. While music plays, monster and time stand in the compact player in place of the equalizer. Switch: `Focumon` (default `true`), "Show Focumon" on the Start page.
- **Edge cases:**
  - Its place among the views is in OVL-007. Beside music, a running timer of Holm goes first.
  - The time goes on by itself between messages. It reads "24:13" or "1:02:03", in orange during a break. Counting down stops at 0.
  - Without a picture the first letter of the name shows. The name is cleaned of line breaks and cut to 40 characters.
  - When the page closes, or after 150 s without a message, the display goes. The extension sends only when something changed, so a clock that stands still on the page also makes the display go after 150 s (SRV-017).
  - The extension may also report "idle": then only the chip shows, without a time.
  - No work without a session; with one, Holm redraws at most once a second, when the shown second changes.
  - "Can't open Focumon" if there is no browser. The tooltip reads "X: focused for – click to open Focumon" ("break", or "focusing" when counting down), when idle "X – click to open Focumon"; without a name "Focumon" stands for X. It is translated.
- **Platform:** both.
- **Acceptance:**
  - Given a focus message with 120 s, then the notch shows 2:00 and counts on by itself; after a minute it shows 3:00.
  - Given the page closes, or 151 s without a message, then the display is gone.
  - Given no session, then no Focumon timer runs. Given a session, then the closed notch wakes at most once a second for it.
- **Old behaviour:** Holm woke twice a second during a session although the text changes once a second. Except when idle, the tooltip was always English.
- **Status:** keep, fix (one redraw a second, tooltip translated)
- **Source:** `analysis/tools-b.md TLB-023`; P2T-004, `P2T` S-053, T-021, N-011; `P2C` C129, C130; `P2S` T154, I040; `FocumonTests.A_countdown_ends_when_its_time_is_up`, `.A_count_up_runs_on_by_itself`, `.A_break_is_a_break_and_idle_has_no_clock`, `.Closing_the_page_says_gone`, `.A_name_is_made_safe_to_show`, `.The_clock_reads_like_the_page`, `.A_page_that_went_quiet_is_stale`, `.The_page_closing_is_heard`.

### TLB-024 Local door for the browser extension
- **Behaviour:** With `Focumon` on, Holm listens on `127.0.0.1:47631`, reachable only from this computer, and takes short status messages from a browser extension. A web page cannot send any: Holm checks the sender, the address and a special header. It is on by default, as in 2.10.1, and a switch turns it off.
- **Edge cases:**
  - A message is accepted only if all of this holds, checked in this order:
    1. The head is complete within 8 KiB and is HTTP/1: else 400.
    2. The method is POST: else 405, also for OPTIONS.
    3. The path is exactly `/focumon`; `Host` is exactly `127.0.0.1:47631` or `localhost:47631`; `Origin` starts with `chrome-extension://` or `moz-extension://`; `X-Holm-Focumon` is `1`: else 403. A missing `Origin` is refused too.
    4. `Content-Length` is there and a plain number (else 400), at most 4096 (else 413).
    5. The body is complete JSON, at most 4 levels deep, with `v` = 1 and `phase` = `focus`, `break`, `idle` or `gone`; focus and break also need `seconds` from 0 to 86400: else 400.
  - Every answer has an empty body.
  - A sender gets nothing back from Holm.
  - A message has at most 4 KiB; more than 8 connections at once are dropped; each has 5 s and is then closed.
  - If the port is taken (a second or an older Holm, another program), Focumon stays off without an error, until the next start or until the switch is turned off and on.
  - `Focumon` is synced: switching it on at one computer opens the port on the others too.
- **Platform:** both.
- **Acceptance:**
  - Given the unchanged extension 1.0.13, when it sends a valid status, then Holm answers 204 and the notch shows it.
  - Given a request from a web page, even from focumon.com, or without the header `X-Holm-Focumon`, or to another host name or port, then the answer is 403 and nothing shows.
  - Given GET or OPTIONS, then 405. Given a length of 4097, then 413; given no length, then 400.
  - Given a damaged body, `v` = 2, an unknown phase, or `seconds` of -1 or 86401, then 400 and the notch does not change.
  - Given another computer in the network, when it connects to port 47631, then it gets no connection.
  - Given the port is taken, then Holm starts normally. Given `Focumon` is off, then nothing listens on the port.
- **Status:** decide (the local listener: on by default)
- **Source:** `analysis/tools-b.md TLB-024`, exact protocol in its *Compatibility contract*; SRV-018; `P2C` C131; `P2T` S-053, T-021, N-012; `FocumonTests.The_extension_is_let_in`, `.Localhost_by_name_is_fine_too`, `.A_web_page_is_not_let_in`, `.Without_our_header_nobody_is_let_in`, `.Only_our_own_address_counts`, `.Only_one_thing_can_be_done_here`, `.Messages_are_small`, `.Rubbish_is_not_a_status`, `.A_request_is_read_the_way_a_browser_writes_it`, `.The_extension_tells_and_Holm_hears`, `.A_web_page_gets_nothing_through`, `.Rubbish_from_the_extension_is_turned_down`, `.A_second_Holm_does_not_crash_on_a_busy_port`.

### TLB-025 Monster picture
- **Behaviour:** Holm loads the monster's picture from Focumon's own website and draws it with crisp pixels.
- **Edge cases:** Only pictures (`.png`, `.webp`, `.gif`) from the folders `/assets/focumon/mini/` and `/assets/focumon/battle/` of focumon.com or a subdomain are loaded, over https on the standard port, with an address of at most 300 characters and without a user name. Any other address is ignored; name and time still count. No redirects, 8 s, at most 512 KiB and 1024 pixels a side. After a failure the first letter stays.
- **Platform:** both.
- **Acceptance:** Given the picture address `https://evil.example/x.png`, then no request is sent, and the first letter and the time show. Given a Focumon logo or an address with `?`, `#` or `..`, then no request is sent.
- **Status:** keep
- **Source:** `analysis/tools-b.md TLB-025`; `FocumonTests.Pictures_only_come_from_Focumon_monster_assets`, `.A_picture_from_somewhere_else_is_dropped_but_the_rest_stays`; `ClientPlatformSecurityTests.Focumon_SafeImage_rejects_query_fragment_traversal_and_non_image_extensions`.

### TLB-026 The browser extension
- **Behaviour:** The extension "Focumon for Holm" (1.0.13, in `extension/focumon`) reads phase, clock and the user's own monster from the open Focumon page every second and on page changes, and tells Holm when something changed. Closing the page ends the display. It works unchanged with the new Holm.
- **Edge cases:**
  - Among several trainers on the page it picks the user's own monster by the labels painted around it; without a sign of the user's own, it takes none from the floor.
  - With several Focumon tabs the last message wins, and closing one of them ends the display until the next message.
  - The user loads it by hand as an unpacked extension.
  - Open question: it reads a clock with two parts as hours and minutes. If the page means minutes and seconds, "24:13" becomes more than 24 hours, which Holm refuses, and "12:30" shows as 12:30:00. Only a look at a running session settles it.
  - It runs only on `https://focumon.com` and `https://www.focumon.com`, and its only permission is to reach `http://127.0.0.1:47631`.
- **Platform:** Chrome and Edge according to its instructions; Holm would also accept a Firefox version.
- **Acceptance:** Given the unchanged extension 1.0.13, when a session runs, then the new Holm shows monster and time. Given two trainers in a room, then the user's own monster shows. Given the page shows 24 minutes 13 seconds, then the notch shows 24:13 (with 1.0.13 only if the open question above turns out well).
- **Status:** decide (check the clock on a real session; publish the extension or not)
- **Source:** `analysis/tools-b.md TLB-026` and its *Unknowns*; P2F-005; SRV-017; `P2C` C131. Nothing to rebuild in Rust.

### TLB-027 Web search
- **Behaviour:** The tool "Search" is one text field with the hint "Enter opens Google in your browser" (with the chosen name) and, while empty, "Search the web". Enter opens the results in the default browser, empties the field and closes the notch. Buttons below choose Google (default), DuckDuckGo, Bing, Ecosia or Brave; the choice stays (`SearchEngine`).
- **Edge cases:**
  - Nothing is sent before Enter, and the words are not kept. Blank text does nothing. An unknown engine counts as Google.
  - The field takes 500 characters. Every text that fits is searched, also one with many accents or non-Latin letters.
  - If no browser can be opened, "No browser to open the results" shows and the text stays.
  - `WebSearch` (default `true`) has no switch of its own; the tool is hidden on the Start page (OVL-034).
  - The search uses the system's default browser. It does not use the list of browser names in TLB-028.
- **Platform:** both.
- **Acceptance:**
  - Given DuckDuckGo and "a b&c", when Enter is pressed, then `https://duckduckgo.com/?q=a%20b%26c` opens and the notch closes.
  - Given 500 Japanese characters, when Enter is pressed, then the results open.
  - Given Linux without a program to open links, when Enter is pressed, then the message shows and the text is still there.
- **Old behaviour:** a long text with many special characters made an address over 2048 characters, which was refused with the wrong message "No browser to open the results" (derived). On Linux a missing `xdg-open` failed without a word, and the text was gone.
- **Status:** keep, fix (long texts work; failure is stated on Linux)
- **Source:** `analysis/tools-b.md TLB-027`; OVL-049 (same feature); `P2C` C298; `P2T` S-046, S-047; `P2S` T203, T204, I019; `WebSearchTests.Escapes_the_words_for_the_engine`, `.Unknown_engine_falls_back_to_google`, `.Nothing_typed_searches_nothing`.

### TLB-028 List of known browsers
- **Behaviour:** With `HideOverBrowsers` on (default `false`), the closed notch becomes a slim bar while a maximized browser is in front on its display. This list says which programs are browsers. The behaviour itself is OVL-010.
- **Edge cases:** Whole program name, any letter case: `chrome`, `msedge`, `firefox`, `brave`, `opera`, `opera_gx`, `vivaldi`, `librewolf`, `waterfox`, `floorp`, `zen`, `thorium`, `chromium`, `arc`, `iexplore`. A name that only contains one of them, such as `chromedriver`, is no browser. The names Linux uses (for example `google-chrome`, `chromium-browse`, `firefox-bin`) are translated first; Safari counts too.
- **Platform:** both.
- **Acceptance:** Given the setting on, when a maximized Vivaldi is in front, then the notch is slim; with a maximized editor or `chromedriver` it is not.
- **Status:** unnecessary? (as a feature of its own: it is part of OVL-010; the list is needed there)
- **Source:** `analysis/tools-b.md TLB-028`; P2C-019, `P2C` C133; `P2X` addition; `BrowsersTests.Knows_the_usual_browsers`, `.Other_apps_are_not_browsers`. Call detection (CAL-026) has a shorter list of its own.

### TLB-029 Click on empty space closes the screenshot card
- **Behaviour:** A click on a free area of the screenshot card (not on the picture or a button) closes it at once.
- **Edge cases:** The picture is not opened, and the file and any kept copy stay.
- **Platform:** both.
- **Acceptance:** Given the screenshot card shows, when its empty area is clicked, then it closes and no picture opens.
- **Old behaviour:** promised in 1.7.2 and present in the old Windows app; missing since the move to the present app. The card went after 6 s.
- **Status:** restore? (promised by the changelog, missing in 2.10.1)
- **Source:** P2C-004, `P2C` C116; completes TLB-008.

## Cross-area behaviour

- One copy is checked by several features in a fixed order (snip, password, history, Holm codes, 2FA key), and gives at most one offer: see the table in `tools-a.md`, *Cross-area behaviour* → TLB-009, TLB-019, TLB-022.
- The clipboard is watched while any of `ClipboardHistory`, `ClearPasswords`, `Beam`, `Screenshots`, `Totp` is on: TLA-020. Switching only the history off does not stop it.
- Privacy marks on the clipboard decide what TLB-019 may read and TLB-022 wipes: TLA-017.
- The weather drives the sky and the amount of snow: DSN-024, DSN-026 → TLB-001. Focumon's focus time can carry a candle in winter: DSN-029 → TLB-023.
- Waking from sleep checks weather, reminders and disk space: TLB-005, TLA-026, NTF-022.
- The screenshot card leads to the share view and the shelf: TLB-008 → BEA-003, TLA-028. A kept copy stays while it is on the shelf: TLB-009, TLA-029.
- The same kind of card, with a moving picture, shows a friend's GIF; a click there opens the chat: P2S-007, CHT-027.
- Quiet hours and mute do not stop the screenshot card, the 2FA offer or "Listening"; a hidden notch does: NTF-010, OVL-011, OVL-040.
- Which view wins in the closed notch: OVL-007 → TLB-013, TLB-023.
- Synced with the account: `Weather`, `WeatherAutoLocation`, `Screenshots`, `ScreenshotText`, `Dictation`, `Totp` (switch only), `ClearPasswords`, `Focumon`, `WebSearch`, `SearchEngine`. Never synced: the weather place and the codes. A synced change acts at once, but starts no program: SET-018, ACC-012, P2T-001 → TLB-005, TLB-014, TLB-024.
- `secret.key` on Linux protects the codes and the friends identity alike: CRY-003, CRY-032 → TLB-021.
- An old and a new Holm at the same time cannot both have port 47631: SET-007 → TLB-024.
- Self-test pictures must show no real codes, place or screenshots: OVL-046.
- English in every language in the old app, to be translated with OVL-044: the rain note, the tooltips of the small weather and of the Focumon chip, "Screenshot", "Copied – a copy is kept for two days", "1 line", "Free and offline, by CJ Pais (MIT)…", "From github.com/cjpais/Handy".

### Described twice: count only once
| Here | Also in |
|---|---|
| TLB-010 | LNX-028 |
| TLB-011 | TLA-023, LNX-027 |
| TLB-013 | WIN-041 |
| TLB-014, TLB-015 | WIN-042, LNX-031 |
| TLB-017 | TLA-035 |
| TLB-021 | SET-017, CRY-032 (seal) |
| TLB-022 | TLA-018 |
| TLB-024 | SRV-018 |
| TLB-026 | SRV-017 |
| TLB-027 | OVL-049 |
| TLB-028 | OVL-010 |

## Owner decisions

| ID | Question | Options | Planner's default |
|---|---|---|---|
| TLB-001 | The rain note was always English. Translate it? | translate / leave | Translate. |
| TLB-003 | Without internet the place suggestions just stayed empty. Should Holm say so while the user types? | say so / leave | Say so. |
| TLB-005 | The weather was refreshed about once an hour, not every 30 minutes as promised, and old weather stayed while offline. Correct it? | correct (30 min, retry after 5, nothing older than 3 hours) / keep once an hour and change the text | Correct. |
| TLB-006 | "Use approximate location" deleted the chosen city even if no location was found. Keep the city in that case? | keep the city / as before | Keep the city. |
| TLB-006 | Two texts say that rounded coordinates go to the weather service "once". In fact they go with every refresh. Correct the texts? | correct / leave | Correct: a statement about privacy must be true. |
| TLB-007 | The tooltip of the small weather was always English. Translate it? | translate / leave | Translate. |
| TLB-008 | Linux without a "Screenshots" folder: every new PNG picture was announced as a screenshot. What should happen? Also: watch the folder if it is created later? | only names that screenshot tools use / no card without that folder / as before | Only names of screenshot tools; watch the folder once it exists. |
| TLB-009 | The card promises that a copy is kept for two days, but the last copies could stay for ever. Really delete them? | delete after two days / leave and change the text | Delete after two days. |
| TLB-010 | Linux: say honestly why reading text in a picture failed, instead of always "install tesseract"? (In which languages it reads: decided with LNX-028.) | say so / leave | Say so. |
| TLB-011 | Decided with LNX-027: what if Linux allows no complete picture of the screen, and how long does Holm wait for the desktop's question? | see LNX-027 | as LNX-027 |
| TLB-012 | With several displays, which one is scanned for the QR code? | the one with the Holm window / all displays / the notch's display, as before | The one with the Holm window. |
| TLB-013 | Keep showing when Handy listens? Decided with WIN-041. | see WIN-041 | as there |
| TLB-014 | Dictation switched on at one computer starts the program Handy on your other computers too. Is that wanted? | sync the switch, but never start a program because of it / do not sync this switch any more / as before | Sync, but start nothing. Old Holm versions on other computers still start Handy as long as the switch is synced. |
| TLB-015 | Should Holm on Windows go on downloading and opening Handy's installer? | keep the download / open Handy's page, as on Linux | Open Handy's page on both systems: it is simpler and the same everywhere. |
| TLB-016 | If the saved codes cannot be opened, the notch said "No authenticator codes yet". Show the real reason, there and when copying fails? | show the reason / leave | Show the reason. |
| TLB-017 | Copied 2FA codes stay in the clipboard history. Keep them out and wipe them after 30 s? The same for a setup key that was added? (Also decides TLA-035.) | (a) keep out and wipe both / (b) only the codes / (c) only keep the codes out, no wipe / (d) as before | Decided by the planner: (a). A setup key makes all future codes, so leaving it lying around endangers the account |
| TLB-018 | An import that did not fit completely, or was only a part, still reported success. Say exactly what is missing? | say so / leave | Say so. |
| TLB-018 | Importing or scanning a single code that Holm already has renamed the stored one. Keep the stored title, and rename only when the user typed the key by hand? | keep the stored title / rename as before | Keep the stored title. |
| TLB-019 | The offer for a copied export said only "Added N codes" when not all fitted. Say how many were left out? | say so / leave | Say so. Same as TLB-018. |
| TLB-020 | (a) Ask before a code is deleted? (b) Offer an export of the codes? Today they are lost with the computer. | (a) ask / undo for some seconds / as before; (b) no export / encrypted file with a password / plain export after a warning | (a) Ask. (b) Not in the first version; the file format stays, so it can follow later. |
| TLB-021 | Saved codes that could not be opened could be overwritten and lost. Never overwrite them, and keep every such file? | never overwrite / leave | Never overwrite. |
| TLB-022 | Wipe a copied password also when Holm is closed within the 30 s, and say so if wiping fails? | yes / leave | Yes. Same decision as TLA-018. |
| TLB-023 | Update the Focumon time once instead of twice a second (less power), and translate its tooltip? | yes / leave | Yes. |
| TLB-024 | Holm opens a local port for Focumon on every computer. How strict should the new Holm be? | as before / new installations start with it off | Decided by the planner: as before. The door is reachable only from this computer, passes on nothing, and nobody who uses Focumon loses it |
| TLB-026 | (a) Does the Focumon page show minutes:seconds or hours:minutes? Please look at a running session. (b) Publish the extension in the browser stores? | (a) correct the extension if it is minutes:seconds / nothing to do; (b) publish / keep loading by hand | (a) Look first; keep 1.0.13 working in any case. (b) Keep loading by hand for now. |
| TLB-027 | Long searches in some languages were refused with a wrong message, and Linux failed silently. Correct both? | correct / leave | Correct. |
| TLB-028 | The browser list is part of "slim over browsers" (OVL-010), not a feature of its own. Merge it there? | merge / keep separate | Merge; the names stay. |
| TLB-029 | Bring back that a click on free space closes the screenshot card? | bring back / leave (it goes after 6 s) | Bring back. |

## Not carried over

- A separate helper that counted the lines of recognised text on Windows: nothing used it; the count in TLB-010 stays.
- Made-up weather for developers (`HOLM_DEV_WEATHER`, only in test builds): not a user feature; P2T-003 and the settings chapter decide about developer switches.
- The resting notch disappearing completely over a maximized browser (1.7.8): replaced by the slim bar since 1.11.1 (OVL-010).
- The changelog's promise of a weather refresh "at most every 30 minutes" is not lost: TLB-005 makes it true.
- Not dropped, but never sent by the present extension: the phase "idle" and counting down. Holm goes on understanding both (TLB-023), because they are part of the message format.
