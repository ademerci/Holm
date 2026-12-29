# Tools A: timer and countdown, clock, calculator, clipboard history, colour picker, reminders, shelf, notepad, today (TLA)

The small everyday tools of the notch. The open notch has a tool bar; notes, reminders, the calculator and the clipboard history open as a page in place of home, the colour picker starts at once, the timer is started from the right-click menu, the shelf takes files dropped on the notch, the large clock opens by clicking a clock, and two "today" cards on home show the next reminder and the note. Everything here is local: nothing in this area uses the network, and the note, the reminders and the shelf never leave the computer.

Features: 35 (2 from the delta or the second pass). Owner decisions: 27.

"Derived" marks behaviour read from the old code that no old test pins and that nobody watched running. Setting names are those stored in `settings.json`. English texts in quotes are the source texts; the other languages follow the language area (OVL-044).

## Features

### TLA-001 Tool bar and tool pages
- **Behaviour:** The open notch has a row of tool buttons. Usual order: `notes`, `reminders`, `calculator`, `search`, `chats`, `totp`, `clipboard`, `mixer`, `ai`, `color`, `beam`, `settings` (the names stored in `HomeTools` and `HomeHiddenTools`). A click on a tool opens its page in place of the player or clock, the today cards, the activity rows and the shelf; the battery and volume section stays. A click on the same tool goes back to home. The open tool's button is lit. Three buttons have no page: Chats and Settings close the notch and open the Holm window, Color starts the colour picker (TLA-021). Closing the notch always resets to home. A button shows if its tool is switched on (`Notes`, `Reminders`, `Calculator`, `ColorPicker`, `ClipboardHistory`, all default `true`; the others belong to other areas) and is not hidden. Timer, shelf and large clock have no button.
- **Edge cases:**
  - While a tool page is open the bar shows even if the user hid the bar section, so there is a way back.
  - If the open tool's button disappears (switched off or hidden), the page closes. Exception: the AI page stays while AI usage is on.
  - More than 9 visible buttons get tighter margins; with too little room the icons shrink. They never lie under the small clock or the weather. With no visible button the bar hides.
  - Unknown tool names in the settings are ignored; missing ones are inserted after their usual predecessor.
  - Showing a switched-off tool on the Start page switches it on for Notes, Reminders, Calculator and Color. For Clipboard it only shows a hint to enable recording under *Calls and privacy*.
  - No visible switch turns `Notes`, `Reminders`, `Calculator` or `ColorPicker` off: they can only be hidden. `false` can come from an older settings file or from account sync and must be respected. A hidden tool goes on working: hidden reminders still ring.
- **Platform:** both.
- **Acceptance:**
  - Given home is shown, when Notes is clicked twice, then the note page opens and home returns.
  - Given a tool page is open, when the notch closes and opens, then home shows.
  - Given the bar section is hidden, when a tool page is open, then the bar is visible.
  - Given the calculator page is open, when an account sync switches the calculator off, then home shows.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-001` and its tool table; same bar as OVL-032; layout rules OVL-034, SET-019; `P2C` C090, C300, C301; `P2S` T232.

### TLA-002 Keyboard focus only while typing
- **Behaviour:** The notch never takes the keyboard, except for its text fields. Opening Notes, Reminders, Search or the typed calculator with a click gives its field the keyboard at once. The keyboard is handed back when the notch closes, when home shows, or when the user clicks into another app. Escape hands it back and closes the notch.
- **Edge cases:**
  - Once a key was typed or the field was clicked, leaving with the mouse does not close the notch. A field that only got the keyboard because its tool was opened does not hold the notch open.
  - If the user switches to another app while typing and the pointer is not on the notch, the notch closes.
  - The keypad calculator takes no keyboard.
  - Ending typing saves the note.
- **Platform:** both. Windows: giving the keyboard back does not bring the previous app to the front. Linux (X11): the window that had the keyboard before gets it back, but only if the notch still has it.
- **Acceptance:**
  - Given Notes was opened and nothing typed, when the mouse leaves, then the notch closes.
  - Given one character was typed, when the mouse leaves, then the notch stays open.
  - Given a field has the keyboard, when Escape is pressed, then the notch closes and further keys go to other apps (Windows: after a click elsewhere).
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-002`; same behaviour as OVL-033; `P2C` C091, C198; `P2S` I010, I011.

### TLA-003 Notes
- **Behaviour:** One plain-text note with several lines. Enter makes a new line. It is saved 800 ms after the last change, when typing ends and when the notch closes, as `NoteText` (default empty) in `settings.json`, and it survives restarts. Placeholder: "Jot something down – it stays here, even after a restart". The field grows from 96 to 170 px, then scrolls.
- **Edge cases:**
  - At most 4000 UTF-16 code units, in the field and on saving. The cut never splits a character such as an emoji.
  - Unchanged text is not written again.
  - The first note that is not blank counts for the achievement counter `notes`, only while that counter is 0.
  - The note is never synced with the account, never sent and never logged.
- **Platform:** both.
- **Acceptance:**
  - Given a typed note, when 800 ms pass or the notch closes, then `NoteText` holds it, line breaks included.
  - Given 4050 letters, when saved, then 4000 are kept.
  - Given 3999 letters followed by an emoji, when saved, then the 3999 letters are kept and no broken character.
  - Given a signed-in account, when settings are synced, then the note is not among them.
- **Old behaviour:** the cut counted code units only, so an emoji at the limit could be cut in half (derived).
- **Status:** keep, fix (no split characters)
- **Source:** `analysis/tools-a.md TLA-003`; `P2C` C092, C283; `P2T` S-039, S-040, T-017; `P2S` T230; `NotepadTests.Notes_are_limited_in_length`, `NotepadTests.The_note_survives_a_restart_through_the_settings_file`, `NotepadTests.Settings_from_before_notes_still_load`.

### TLA-004 Start a timer
- **Behaviour:** Right-click the notch › Timer › 1, 5, 10, 15, 25, 30, 45 minutes or 1 hour. There is one timer at a time, no free input, no tool button and no switch.
- **Edge cases:**
  - While a timer runs, the submenu shows its controls (TLA-006) instead of lengths, so a second one cannot be started.
  - A length of zero or less is never accepted.
  - Whether a running timer survives a restart of Holm is an owner decision; the last acceptance line states the planner's default. A paused timer then comes back paused with the same rest. It is kept in `holm3.json`, because old Holm has no place for it.
- **Platform:** both.
- **Acceptance:**
  - Given no timer, when "25 minutes" is chosen, then the notch shows 25:00 counting down.
  - Given a 5-minute timer, when 3:30 min have passed, then 90 s are left; at 299.9 s it is not done, at 300 s it is, and it never goes below zero.
  - Given a timer with 10 min left, when Holm restarts after 2 min, then 8 min are left; if the end passed meanwhile, the timer goes off at start.
- **Old behaviour:** the timer lived only in memory: quitting Holm, also for an update, lost it without a word.
- **Status:** decide (should a running timer survive a restart?)
- **Source:** `analysis/tools-a.md TLA-004`; `P2C` C081; `P2S` T227; `CountdownTests.Runs_down_and_goes_off_at_the_end`, `CountdownTests.A_timer_needs_a_length`.

### TLA-005 Running timer display
- **Behaviour:** Closed notch: a view of its own (170 × 30) with a timer icon in orange (#FF9F0A) and the time left. While music plays, the time takes the equalizer's place instead. Open notch: a row in the activity section with the time left, the length in words or "Paused", and pause and stop buttons. A paused time is drawn at 50 % opacity.
- **Edge cases:**
  - The time left is worked out from the moment the timer ends, so sleep or a busy computer never slows it.
  - Format `m:ss`, from one hour on `h:mm:ss`. Seconds are rounded up: 0:00 only at the very end.
  - The text is redrawn when the shown second changes (15 ms after it); nothing is redrawn while paused.
  - Length in words, rounded to whole minutes: "1 minute", "25 minutes", "1 hour", "2 hours", "1 h 30 min".
  - A timer ranks below calls, downloads and music and above Focumon, message badges and the idle view. Over a maximized browser it shrinks to the idle pill.
  - In December a candle replaces the icon if that winter effect is on.
- **Platform:** both.
- **Acceptance:**
  - Given the seconds left in the first column, then the text in the second shows:

    | Left | Shown | Left | Shown |
    |---|---|---|---|
    | 300 s | 5:00 | 0 s | 0:00 |
    | 299.2 s | 5:00 | −3 s | 0:00 |
    | 299 s | 4:59 | 1500 s | 25:00 |
    | 59.5 s | 1:00 | 3600 s | 1:00:00 |
    | 0.4 s | 0:01 | 3905 s | 1:05:05 |
  - Given lengths of 1, 25, 60, 90 and 120 minutes, then "1 minute", "25 minutes", "1 hour", "1 h 30 min" and "2 hours" show.
  - Given the computer slept past the end, when it wakes, then the timer goes off at once.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-005`; `P2X` (sentence for TLA-005); `P2T` T-042; `P2S` T300; order of views OVL-007; candle DSN-029; `CountdownTests.Late_ticks_never_make_it_slow`, `CountdownTests.Time_left_reads_like_a_clock`, `CountdownTests.Lengths_are_described_in_words`.

### TLA-006 Pause, more time, stop
- **Behaviour:** The row in the open notch has pause/resume and stop. The right-click menu shows "Timer · 4:59" while a timer runs, with Pause or Resume, "+1 minute", "+5 minutes" and Stop.
- **Edge cases:**
  - Pausing or resuming twice changes nothing.
  - Added time also raises the stated length. Added while paused, it is added to the rest. Added after the end, it counts from now.
  - The menu is filled before it is visible, so it does not jump.
- **Platform:** both.
- **Acceptance:**
  - Given 6 min left, when the timer is paused for hours and resumed, then 6 min are left.
  - Given a 5 min timer after 2 min, when "+5 minutes" is chosen, then 8 min are left and the length reads "10 minutes".
  - Given a paused timer with 3 min left, when "+5 minutes" is chosen, then 8 min are left and it stays paused.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-006`; `P2S` T227; menu P2C-016 (OVL-037); `CountdownTests.Pausing_stops_the_clock`, `CountdownTests.Pausing_or_resuming_twice_changes_nothing`, `CountdownTests.More_time_adds_to_what_is_left`, `CountdownTests.More_time_after_it_went_off_counts_from_now`.

### TLA-007 Timer done
- **Behaviour:** The alarm sounds once (TLA-033) and a card shows "Timer done" with "25 minutes are up" and the buttons "+5 min" (starts a new 5-minute timer) and "OK". The card hides after 30 s, but stays while the mouse rests on it; a click elsewhere closes it. The achievement counter `timers` rises by 1.
- **Edge cases:**
  - Lengths that begin with "1 " say "is up" ("1 hour is up", also "1 h 30 min is up"), all others "are up".
  - If the mouse is on the card when its time runs out, a full 30 s start again.
  - While a file transfer shows, or another card waits for an answer (OVL-024), that card is not replaced: a line "Timer done" with the length shows for 8 s.
  - The card closes the open notch.
  - Mute pop-outs and quiet hours do not stop a timer: the user asked for it.
  - If the notch is hidden (fullscreen app, or "Hide the notch"), the alarm sounds at once and the card waits until the notch is visible again. Its 30 s count from then.
- **Platform:** both.
- **Acceptance:**
  - Given a 25-minute timer reaches its end, then the alarm plays once and the card shows with both buttons.
  - Given a fullscreen app is in front, when the timer ends, then the alarm plays, and when the app is left, then the card shows.
  - Given a transfer is running and the notch is open, when the timer ends, then the user can still read afterwards that it ended.
- **Old behaviour:** behind a fullscreen app or a hidden notch the card ran out unseen, only the sound remained (derived). The 8 s line was dropped without trace if the notch was open or hidden. Only the card of a running transfer was spared; any other waiting card, such as a friend request, was replaced.
- **Status:** keep, fix (a finished timer is never shown unseen)
- **Source:** `analysis/tools-a.md TLA-007`; `P2F` table "what quiet hours, mute and fullscreen stop"; `P2S` T229; card rules OVL-022, OVL-024.

### TLA-008 Timer as friend activity
- **Behaviour:** With activity sharing on (`ShareActivity`), friends see "On a timer" with "4:59 left" while a timer runs and nothing more important does (stream, call, game, music).
- **Edge cases:** Not while the timer is paused.
- **Platform:** both.
- **Acceptance:** Given activity sharing and a running timer without music, then friends see the timer. Given the timer is paused, then they do not.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-008`; `P2F` seam list; what is sent belongs to FRD-014 and HUB-026.

### TLA-009 Small clocks
- **Behaviour:** The time as `HH:mm`, always 24 hours, in the idle notch, on home, and small beside the tool bar while a player is shown. Home adds the date. The clocks change 50 ms after each full minute; on home the new time rolls in if animations are on.
- **Edge cases:**
  - Date by language: German and Swiss German `dddd, d. MMMM`; Spanish `dddd, d 'de' MMMM`; Italian and French `dddd d MMMM`; others `dddd, MMMM d`.
  - Short date beside the player: German and Swiss German `ddd, d. MMM`; Spanish `ddd, d MMM`; Italian and French `ddd d MMM`; others `ddd, MMM d`.
  - Names of days and months follow Holm's language.
  - The system's 12-hour setting is ignored. The separator is always `:`, in every clock and reminder time.
- **Platform:** both.
- **Acceptance:**
  - Given 27 October 2026, then English shows "Tuesday, October 27" and German "Dienstag, 27. Oktober".
  - Given a system whose time separator is a dot, when it is half past two in the afternoon, then every clock shows 14:30.
- **Old behaviour:** the small clocks, the time on the reminder card ("Reminder · 14:30") and the reminder time in the idle notch used the system's separator. The large clock, the reminder list, the live line and the today card always used `:` (derived).
- **Status:** keep, fix (same separator everywhere)
- **Source:** `analysis/tools-a.md TLA-009`; `P2C` C121, C171; `P2T` T-001; `P2S` T252, T296.

### TLA-010 Large clock
- **Behaviour:** A left click on a clock in the open notch, also on the small one beside the player (tooltip "Large clock"), fills the notch with a large clock: `HH:mm`, seconds, date, and the buttons Back, Customize clock and pin. A click on the digits (tooltip "Back to notch") goes back. The pin ("Pin clock open" / "Unpin clock") keeps the notch open when the mouse leaves or the user clicks elsewhere.
- **Edge cases:**
  - A click on the digits does nothing while the clock is pinned or being customized.
  - The pin is not saved and ends with the view. The view closes with the notch. The keyboard shortcut closes a pinned clock.
  - Unpinning with the mouse outside starts the usual closing delay (300 ms).
- **Platform:** both.
- **Acceptance:**
  - Given the large clock is pinned, when the mouse leaves for a minute, then it stays; when it is unpinned with the mouse away, then the notch closes.
  - Given home is shown, when the clock is right-clicked, then only the menu opens.
- **Old behaviour:** any mouse button on the small clock opened the large one, and any button on the digits went back (derived).
- **Status:** keep, fix (left button only)
- **Source:** `analysis/tools-a.md TLA-010`; same view as OVL-035; `P2C` C197; `P2S` T132, T134, T136, I027 to I029.

### TLA-011 Large clock look
- **Behaviour:** The customize panel switches Seconds (`ClockShowSeconds`, `true`), Date (`ClockShowDate`, `true`) and Music (`ClockShowMedia`, `true`), cycles the style light → bold → mono → light (`ClockStyle`, `"light"`) and picks one of six colours (`ClockColor`, `"white"`). Each change is saved at once and synced with the account. The buttons read "Seconds", "Date", "Music" and "Style: Light" (or Bold, Mono); the colour dots have the tooltips "Colour: Theme", "Auto", "Amber", "Cyan", "Green", "Rose".
- **Edge cases:**
  - Colours: `white` is called "Theme" and is the design's ink; `sky` is called "Auto" and is the cover's accent if there is a cover, else the sky colour, else the ink (its dot is #5E9EFF); `amber` #FF9F0A, `cyan` #64D2FF, `green` #30D158, `rose` #FF375F.
  - Values are read in any letter case (the colour also with blanks around it). Unknown ones count as light and white.
  - "Mono" is the text font, semibold, with digits of equal width.
  - In December and at New Year a countdown and a village can appear below.
  - If a sync changes these settings while the large clock is open, the clock and its buttons change at once.
- **Platform:** both.
- **Acceptance:**
  - Given `ClockStyle` is "BOLD", then bold is used; "foo" gives light.
  - Given `ClockColor` is "sky" and music with a cover plays, then the digits take the cover's accent.
  - Given the large clock is open, when the other computer switches the seconds off and the settings sync, then the seconds go without reopening.
- **Old behaviour:** an open large clock kept its old buttons, and until the next music event its old look, after a sync.
- **Status:** keep, fix (follows a sync while open)
- **Source:** `analysis/tools-a.md TLA-011`; P2T-001 (the part about the large clock); `P2T` S-081 to S-085; `P2C` C197; `P2S` T131, T133, T296; winter DSN-027.

### TLA-012 Music bar in the large clock
- **Behaviour:** Cover, title, artist, previous, play/pause and next under the large clock, if both `ClockShowMedia` and `MediaControls` are on.
- **Edge cases:**
  - No player: "Not playing" / "No active media" with disabled buttons.
  - A missing title falls back to the app's name, then to "Playing". A missing artist shows the app's name.
  - The buttons follow what the player allows. The play icon flips at once, before the player confirms.
- **Platform:** both.
- **Acceptance:** Given no player, then the three buttons are disabled. Given `MediaControls` is off, then the bar does not show.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-012`; same feature as MED-012; `P2S` T135, I030.

### TLA-013 Calculator, typed
- **Behaviour:** One line of text (placeholder "12,5 × 4 + 15%"). The result ("= 57.5") shows while typing; an incomplete or invalid input shows "…"; an empty field shows nothing. Enter or a click on the result copies it without "= " and says "57.5 copied". Hints: "+ − × ÷ ^ % ( ) · sqrt, sin, ln, pi" without a result, "Click or Enter to copy" with one. Typed text is only ever calculated, never run as code. All sums use 64-bit floating point.

  **Step 1, clean the input.** Replace, in this order: `×` and `·` by `*`; `÷` by `/`; `−` and `–` by `-`; `:` by `/`; `,` by `.`; `'` by a space. Trim, drop all `=` at the end, trim again.

  **Step 2, read it by this grammar.** White space between parts is skipped.

  | Rule | Definition | Meaning |
  |---|---|---|
  | expression | `term (('+' or '-') term)*` | left to right; see the percent rule |
  | term | `unary (('*' or '/') unary, or unary directly)*` | left to right; the direct form is an implied `×` and is allowed only if the next character is `(` or a letter. It has the same rank as `*` and `/` |
  | unary | `('-' or '+') unary`, or `power` | sign |
  | power | `postfix ('^' unary)?` | right to left; binds tighter than a sign in front |
  | postfix | `primary '!'* '%'*` | factorials first, then percent signs, each `÷ 100` |
  | primary | `'(' expression ')'`, or number, or name | the closing bracket is required |

  - **Number:** starts with a digit or `.`; then digits, dots, and single spaces that stand between two digits (`1 000 000` is a million, `2 3` is 23). If `e` or `E` follows directly and after it comes a digit, `+` or `-`, it is an exponent: that character and all following digits belong to the number. Then the text without spaces must be one valid decimal number, else there is no result.
  - **Name:** the longest run of letters, in any letter case. Constants: `pi`, `π`, `e`. Functions: `sqrt` (also `wurzel`), `sin`, `cos`, `tan` (radians), `ln`, `log` (base 10), `abs`. If `(` follows, the function takes exactly that bracket (`ln(e)^2` is (ln e)²); without a bracket it takes the whole *unary* that follows (`sqrt 2 ^ 2` is √(2²)).
  - **Percent rule:** `15%` is 0.15. If the whole term after `+` or `-` is only a percentage (one *postfix* that ends in `%`: a number, constant, bracket or function with its bracket, also with factorials, white space or further `%` in between, with or without a sign), it is a share of the value so far. A term with `*`, `/`, an implied `×` or `^`, a percentage inside a bracket, or one inside a function's argument is an ordinary number.

  **Step 3, show it.** At most 12 significant digits, no trailing zeros, always `.` as decimal separator whatever the language. A magnitude below 1e-12 shows as `0` (never `-0`). Large values use an exponent: `1.23456789012E+14`.
- **Edge cases:**
  - No result for: empty input, more than 300 characters, unfinished input, a missing `)`, an unknown name, anything left over at the end, division by zero, a result that is not a finite number, a factorial of a number that is negative, not whole or above 170 (refused at once, not counted up to).
  - `x` is not a multiplication sign but an unknown name. `pie` and `pi2` are unknown or incomplete; `2pi` and `pi e` work. After a closing bracket a digit is no implied product: `(2)3` has no result.
  - A dot and a comma both mean the decimal point, so `1.000,5` has no result and `1.000` is 1, not a thousand. Thousands are written with a space or `'`.
  - The numbers at which plain digits change to an exponent (expected: from 1e12 up, and below 0.0001) and the rounding of the 12th digit are to be fixed by reference vectors in CI, not by this text.
  - Clipboard busy: "Clipboard busy, try again".
- **Platform:** both.
- **Acceptance:**
  - Given the input, then the result is as in this table (tolerance 1e-9):

    | Input | Result | Input | Result | Input | Result |
    |---|---|---|---|---|---|
    | `1+2` | 3 | `50 + 15%` | 57.5 | `sqrt(16)+1` | 5 |
    | `2+3*4` | 14 | `80 - 25%` | 60 | `sqrt 2 ^ 2` | 2 |
    | `(2+3)*4` | 20 | `12,5 × 4 + 15%` | 57.5 | `abs(-3)` | 3 |
    | `10/4` | 2.5 | `50 + 2*15%` | 50.3 | `log(1000)` | 3 |
    | `2^10` | 1024 | `50 + (15%)` | 50.15 | `1 000 000 / 4` | 250000 |
    | `2^3^2` | 512 | `15%` | 0.15 | `1e3+1` | 1001 |
    | `-2^2` | −4 | `50 + 10%^2` | 50.01 | `3 * 4 =` | 12 |
    | `(-2)^2` | 4 | `200*15%` | 30 | `.5+.25` | 0.75 |
    | `--3` | 3 | `1,5 × 2` | 3 | `5!` | 120 |
    | `2pi` | 2π | `9 ÷ 3` | 3 | `0!` | 1 |
    | `ln(e)` | 1 | `7 − 2` | 5 | `3!+1` | 7 |
    | `sin(pi)` | 0 | `2(3+4)` | 14 | `-3!` | −6 |
    | | | | | `3!!` | 720 |
  - These rows follow from the grammar and had no old test: `6/2(1+2)` = 9; `100+10%+10%` = 121; `50 + -15%` = 42.5; `100 + (10+5)%` = 115; `2e` = 2 × e; `2e3` = 2000; `2e-1` = 0.2; `50 + 2*(15%)` = 50.3; `50 + 2*(1+15%)` = 52.3; `ln(e)^2` = 1; `sqrt(16)!` = 24; `sqrt(16)%` = 0.04; `50 + sqrt(16)%` = 52; `50 + 15 %` = 57.5; `50 + 5!%` = 110; `50 + 10%%` = 50.05.
  - Given one of these inputs, then there is no result and no error message: empty, blanks only, `1+`, `(1+2`, `1/0`, `2*/3`, `hello`, `Process.Start("calc")`, `sqrt(-1)`, `10^400`, `(-1)!`, `2.5!`, `171!`, `1e300!`.
  - Given a value, then this is shown: 42 → `42`; 2.5 → `2.5`; 1/3 → `0.333333333333`; 0.1 + 0.2 → `0.3`; −0 → `0`; 1e-17 → `0`; 123456789012345 → `1.23456789012E+14`.
  - Given `12,5 × 4 + 15%`, when Enter is pressed, then the clipboard holds `57.5`.
- **Old behaviour:** a product or quotient whose last bracket ended in a percentage was wrongly taken as a percentage itself: `50 + 2*(15%)` gave 65 and `50 + 2*(1+15%)` gave 165. A function also swallowed what followed its bracket: `ln(e)^2` was read as ln(e²) and gave 2, `sin(2)^2` gave sin(4), `sqrt(16)!` gave √(16!), `sqrt(16)%` gave 0.4 and `50 + sqrt(16)%` gave 50.4 (all derived).
- **Status:** keep, fix (percentage inside a bracket; power, `!` and `%` after a function)
- **Source:** `analysis/tools-a.md TLA-013`; both defects were found while writing this chapter (`Holm.Core/Calculator.cs:77-146, 164-187`); `P2C` C094; `P2S` T233, I014; `CalculatorTests.Calculates`, `CalculatorTests.Knows_pi_and_e`, `CalculatorTests.Refuses_what_isnt_a_complete_calculation`, `CalculatorTests.Formats_without_noise`, `CalculatorTests.Settings_from_before_the_calculator_still_load`.

### TLA-014 Calculator keypad
- **Behaviour:** With `CalculatorKeypad` (`false`) the calculator is a keypad with one large number, as on a phone, instead of the text field. Keys, row by row: AC/C, ±, %, ÷ · 7 8 9 × · 4 5 6 − · 1 2 3 + · 0 (double width) . =. A click on the number copies it ("Click the number to copy"). Mouse only.

  The keypad remembers: the **shown number**; the **waiting sum** (numbers, operators and open brackets entered so far); whether the shown number **counts** as entered (it does not while it is only an in-between result after an operator or an opening bracket); whether it is being **typed**; and the **last step** (operator and number) for repeating. At the start 0 is shown, counts, and is not being typed.

  | Key | What happens |
  |---|---|
  | digit, `.` | Not typing: starts a new number (`.` starts `0.`). Typing: appends; a second `.` is ignored; at most 12 digits; leading zeros go. |
  | `+ − × ÷ xʸ` | If the shown number does not count, the operator only replaces the one before and the shown number stays; directly after `(` it is ignored. If it counts, it and the operator join the waiting sum, and what is certain is shown: after `+` or `−` the value of the current bracket so far, after `×` or `÷` the value since the last `+` or `−`, after `xʸ` the number stays. |
  | `=` | Works out the waiting sum with the shown number, closing open brackets. Directly after an operator the shown number stands in for the missing one. The last operator and number become the last step; if the waiting sum ends in an open bracket (`5 × ( 3 =`), there is no last step. If nothing waits, the last step is applied to the shown number; without one nothing changes. |
  | `%` | After `+` or `−`: the shown number becomes that share of the current bracket so far. Otherwise a hundredth. |
  | `±` | Directly after an operator or `(`, or on a fresh 0: starts a negative number and shows −0. Otherwise changes the sign of the shown number. |
  | `C` | While typing: only the typed number goes, 0 shows and the operator lights again. |
  | `AC` | Not typing: everything goes, the last step too. |
  | `(` `)` | See TLA-015. |

  The sums follow the ranks of TLA-013: `xʸ` before `×` and `÷` before `+` and `−`. The operator pressed last is lit (inverted) until the next number.
- **Edge cases:**
  - An impossible sum shows "Error" and nothing can be copied. Only a digit, `.` or C goes on; all other keys are ignored.
  - The number is shown with the typographic minus, but copied with `-`.
  - Results are shown as in TLA-013, but the sum goes on with the exact value, not with the shown digits.
  - A negative number raised with `xʸ` is taken as shown: −2, `xʸ`, 2 is 4.
  - A long number shrinks to fit on one line.
- **Platform:** both.
- **Acceptance:** Given the keys, then this is shown:

  | Keys | Shown | Keys | Shown | Keys | Shown |
  |---|---|---|---|---|---|
  | `1 2 + 3 =` | 15 | `1 0 - ± 3 =` | 13 | `2 + 3 = 1 0 =` | 13 |
  | `2 + 3 × 4 =` | 14 | `2 × 3 +` | 6 | `5 0 + 1 0 %` | 5 |
  | `2 × 3 + 4 =` | 10 | `2 + 3 ×` | 3 | `5 0 + 1 0 % =` | 55 |
  | `1 0 - 4 ÷ 2 =` | 8 | `2 + 3 × 4 -` | 14 | `8 0 - 2 5 % =` | 60 |
  | `2 xʸ 1 0 =` | 1024 | `2 + 3 × 4 ×` | 12 | `2 0 0 × 1 5 % =` | 30 |
  | `2 + 3 xʸ 2 =` | 11 | `2 + 3 = =` | 8 | `1 5 %` | 0.15 |
  | `3 + × 2 =` | 6 | `2 + 3 = = =` | 11 | `1 2 3 4 5 6 7 8 9 0 1 2 3 4` | 123456789012 |
  | `0 0 1 . 5` | 1.5 | `2 + 3 × 4 = =` | 56 | `± 5` | −5 |
  | `. 5` | 0.5 | `5 - 2 = = =` | −1 | `1 ÷ 3 = × 3 =` | 1 |
  | `1 . . 2` | 1.2 | `2 + =` | 4 | `2 ± xʸ 2 =` | 4 |
  | `5 ± × 3 =` | −15 | `5 × ± 3 =` | −15 | `2 + 3 × -` | 3 |
  | `2 + 3 + ×` | 5 | `2 + 3 + × =` | 17 | `5 × ( 3 = =` | 15 |

  - Given `9 ÷ 0 =`, `9 ÷ 0 +`, or `1 0 xʸ 4 0 0 =`, then "Error" shows. Given then `+`, `√`, `=`, then still "Error"; given then `5 + 1 =`, then 6.
  - Given `5 + 3`, when C is pressed, then 0 shows and `+` is lit; `4 =` gives 9; the key now reads AC; after AC, `=` shows 0.
  - Given `3 ×`, then `×` is lit; when `-` is pressed, then `-` is lit; when 2 is pressed, then nothing is lit.
- **Old behaviour:** all derived: the sum was built from the shown digits, so `1 ÷ 3 = × 3 =` gave 0.999999999999, and −2 `xʸ` 2 gave −4, while the `x²` key gave 4. `±` on the fresh 0 was forgotten at the next digit (`± 5` gave 5). A waiting sum that grew past 300 characters ended in "Error"; with exact values there is no such limit.
- **Status:** keep, fix (exact values, sign of a power, `±` at the start)
- **Source:** `analysis/tools-a.md TLA-014`; key rules from `Holm.Core/CalculatorKeypad.cs:41-181`; `P2C` C295; `P2T` S-044; `P2S` T122, I015, I016; `CalculatorKeypadTests` (`Works_like_a_phone_calculator`, `Shows_what_can_be_worked_out_so_far`, `Repeated_equals_repeats_the_last_step`, `Percent`, `Errors`, `After_an_error_only_a_number_or_clear_goes_on`, `Clear_takes_the_typed_number_then_everything`, `The_operator_lights_up_until_the_next_number`, `Long_numbers_stop_at_twelve_digits`). The rows `± 5`, `1 ÷ 3 = × 3 =` and `2 ± xʸ 2 =` are new.

### TLA-015 Scientific keys
- **Behaviour:** `CalculatorScientific` (`false`) adds the keys ( ) π x² x³ xʸ √ 1/x n! sin cos tan ln log e: a block of 3 columns and 5 rows beside the keypad, or rows of 8 under the typed sum, in this order.
  - **Typed sum:** a key types its text at the caret: `√` types `sqrt(`, `1/x` types `1/(`, `π` types `pi`, `x²` types `^2`, `x³` types `^3`, `xʸ` types `^`, `n!` types `!`, `sin`, `cos`, `tan`, `ln` and `log` type their name and `(`; `(`, `)` and `e` type themselves.
  - **Keypad:** a function works on the shown number, inside the running sum, and its result counts as entered. π and e replace the shown number.
  - **Brackets on the keypad:** `(` after a typed number, or after any number inside a running sum, means `× (`. A fresh 0 or the result of `=` before `(` does not count; nor does, at the very start of a sum, π, e or the result of a function or of `%` (as in 2.10.1). `)` works out the bracket and shows its value; after an operator the shown number stands in for the missing one; without an open bracket it does nothing.
- **Edge cases:** Angles are radians. A bracket closed first in a sum and followed directly by `(` is multiplied like any other number.
- **Platform:** both.
- **Acceptance:**
  - Given the keypad keys, then this is shown:

    | Keys | Shown | Keys | Shown | Keys | Shown |
    |---|---|---|---|---|---|
    | `1 6 √` | 4 | `1 0 0 0 log` | 3 | `2 × ( 3 + 4 ) =` | 14 |
    | `3 x²` | 9 | `1 ln` | 0 | `( 1 + 2 ) × 3 =` | 9 |
    | `2 x³` | 8 | `0 cos` | 1 | `2 ( 3 + 4 ) =` | 14 |
    | `3 ± x²` | 9 | `0 sin` | 0 | `2 × ( 3 + 4 =` | 14 |
    | `4 1/x` | 0.25 | `0 tan` | 0 | `( ( 1 + 2 ) × ( 3 + 1 ) ) ÷ 4 =` | 3 |
    | `5 n!` | 120 | `2 + 9 √ =` | 5 | `2 × ( 3 + 4 )` | 7 |
    | `0 n!` | 1 | `2 × π =` | 6.28318530718 | `( 1 + 2 ) ( 3 + 1 ) =` | 12 |
    | `e ln` | 1 | `π ( 2 ) =` | 2 | `9 √ ( 2 ) =` | 2 |
  - Given `4 ± √`, `0 1/x`, `0 ln`, `3 ± n!`, `2 . 5 n!` or `1 7 1 n!`, then "Error" shows.
  - Given typed `3+` and the √ key, then the text is `3+sqrt(` with the caret at the end.
- **Old behaviour:** a closed bracket at the start of a sum was dropped if `(` followed directly: `( 1 + 2 ) ( 3 + 1 ) =` gave 4 (derived).
- **Status:** keep, fix (bracket times bracket)
- **Source:** `analysis/tools-a.md TLA-015`; `Holm.Core/CalculatorKeypad.cs:134-152`; `P2C` C296; `P2T` S-045; `CalculatorKeypadTests.Scientific_keys`, `CalculatorKeypadTests.Brackets`, `CalculatorKeypadTests.Errors`. The row `( 1 + 2 ) ( 3 + 1 ) =` is new.

### TLA-016 Clipboard history: recording
- **Behaviour:** With `ClipboardHistory` (`true`) Holm keeps the last 20 copied texts and pictures, newest first. It reads 120 ms after the change, so that the copying app can finish.
- **Edge cases:**
  - If a copy offers both text and picture, the text counts. Copied files are not recorded.
  - Left out: blank text, text over 200 000 UTF-16 code units, pictures over 40 000 000 pixels, and everything TLA-017 excludes.
  - The same content moves to the top instead of appearing twice. Texts are the same only if every character is, letter case included; pictures only if size and pixels are.
  - Several changes within the 120 ms count as one; the time runs from the first of them.
  - Holm's own copies (calculator results, colour codes and so on) count as copies. For 2FA codes see TLA-035.
  - Holm listens only once, however often the switches are changed.
  - If the system offers no way to notice copies, the clipboard page says so.
- **Platform:** both. Linux: through the X11 clipboard, on Wayland through XWayland; whether every copy between native Wayland apps is noticed there is unknown and needs a test.
- **Acceptance:**
  - Given 20 entries, when another text is copied, then the oldest goes.
  - Given "one", then "two" were copied, when "one" is copied again, then the list is "one", "two".
  - Given a large picture, when it is copied twice in quick succession, then it is listed once, with its thumbnail.
  - Given Linux without the needed system libraries, when the clipboard page opens, then it says that copies cannot be noticed.
- **Old behaviour:** a picture copied twice while it was being saved lost its thumbnail. On Linux, switching off and on could leave two listeners, and without the X11 libraries nothing was recorded, silently (all derived).
- **Status:** keep, fix (thumbnail, one listener, no silent failure)
- **Source:** `analysis/tools-a.md TLA-016`; `P2C` C095; `P2T` S-048, T-043; `ClipboardHistoryTests.Newest_comes_first`, `Keeps_the_last_twenty_and_hands_back_the_rest`, `Copying_the_same_again_moves_it_up_instead_of_adding_it_twice`, `Keys_tell_texts_and_pictures_apart`, `Only_texts_worth_keeping`, `Huge_texts_are_left_out`, `Settings_from_before_the_clipboard_history_still_load`.

### TLA-017 Private clipboard content is never read
- **Behaviour:** Before Holm reads a copy, it looks only at the names of the formats on the clipboard.
  - **Private** (a password manager marked it): `ExcludeClipboardContentFromMonitorProcessing` or `x-kde-passwordManagerHint` is present.
  - **Skip** (the app asked to be left alone): `Clipboard Viewer Ignore` is present, or `CanIncludeInClipboardHistory` holds the 32-bit value 0.
  - Everything else is ordinary. Only ordinary content is read, listed or searched for codes. Private wins over Skip.
- **Edge cases:**
  - The names are compared exactly, letter case included. `CanIncludeInClipboardHistory` that is unreadable or shorter than 4 bytes counts as 0. The KDE hint counts by being there; its value is not read.
  - Logs hold only the kind of an error, never content.
  - A password copied from an app that sets no mark cannot be recognised and is recorded. The page's text must not promise otherwise.
- **Platform:** both; the same rule for all marks on each system. Whether password managers' marks reach Holm on every Wayland desktop needs a test.
- **Acceptance:**
  - Given a copy with `text/plain` and `x-kde-passwordManagerHint`, then nothing is read or listed.
  - Given a copy with `Clipboard Viewer Ignore`, then nothing is listed and nothing is wiped later (TLA-018).
  - Given `CanIncludeInClipboardHistory` is 1 or missing, then the copy is listed.
  - Given an empty list, then the text says that passwords marked by a password manager are left out, not that no password ever shows.
- **Old behaviour:** the empty page promised "Passwords never do.", which is not true for apps without a mark.
- **Status:** keep, fix (honest wording)
- **Source:** `analysis/tools-a.md TLA-017`; `P2C` C096; `P2T` N-009; `P2F` dead code; `ClipboardFormatsTests` (all three).

### TLA-018 Copied passwords are wiped after 30 s
- **Behaviour:** With `ClearPasswords` (`true`), content marked Private (TLA-017) is cleared from the clipboard 30 s later if nothing else was copied since, and the notch says "Password cleared from the clipboard".
- **Edge cases:**
  - Holm does not read the password: it only counts clipboard changes. Any other copy cancels the wipe; a new password starts the 30 s again.
  - If the clipboard is busy, Holm tries up to 3 times, 30 ms apart, and stops at once if something else was copied meanwhile. If all tries fail, the user is told that the password is still there.
  - It wipes once. It also works with the history off. "Skip" content is not wiped. Switching `ClearPasswords` off cancels a waiting wipe.
  - If Holm is closed normally within the 30 s, it wipes the password before it ends.
- **Platform:** both. Whether Windows' own clipboard history (Win+V) keeps such a password is unknown; Holm clears only the clipboard.
- **Acceptance:**
  - Given a marked password was copied, when 30 s pass without another copy, then the clipboard is empty.
  - Given something else was copied after 10 s, then it stays.
  - Given a second password was copied after 20 s, then it is wiped 30 s after the second copy.
  - Given a marked password was copied, when Holm is quit after 5 s, then the clipboard is empty.
- **Old behaviour:** quitting within the 30 s left the password on the clipboard, and a busy clipboard was only noted in the log.
- **Status:** keep, fix (wipe on quitting, no silent failure)
- **Source:** `analysis/tools-a.md TLA-018`; same feature as TLB-022; `P2C` C097, C256; `P2S` T184; `ClipboardWipeTests` (all seven).

### TLA-019 Clipboard page
- **Behaviour:** One row per entry: one line of text (90 characters) or a thumbnail with "Picture · 800 × 600", plus its age ("now", "4 min", "2 h", "3 d"). A click puts the entry back on the clipboard and says "Copied – paste it with Ctrl+V"; Holm does not paste itself. Each row has a remove button; the header has a button that clears the list. Tooltips: "Copy again", "Remove", "Clear the list". The thumbnail is 28 px high and at most 64 px wide.
- **Edge cases:**
  - Empty list: "Copy a text or a picture: the last 20 show up here.", followed by an honest sentence about passwords (TLA-017).
  - An entry put back moves to the top and is not added again. The next real copy is always recorded, whatever happened to the notice for Holm's own copy.
  - A missing picture file or a busy clipboard gives "Clipboard busy, try again".
  - Only plain text and pictures are put back, no formatting.
  - In the preview each run of white space, line breaks and control characters becomes one space; a cut text ends in "…" without a space before it, and the cut never splits a character.
  - Ages are cut, not rounded, and do not tick while the page is open. The list is at most 236 px high, then it scrolls.
- **Platform:** both.
- **Acceptance:**
  - Given three entries, when the last is clicked, then the clipboard holds it, it is first, and there are still three.
  - Given ages of 0, 59 and 60 seconds, 59 min 59 s, 1 hour and 25 hours, then "now", "now", "1 min", "59 min", "1 h" and "1 d" show.
  - Given the text `  line one`, two line breaks, `  line two`, two tabs, `end  `, then "line one line two end" shows. Given a limit of 5: `abcdefghij` gives "abcde…", `abcd efghij` gives "abcd…", `abc  defghij` gives "abc d…" and `hello` stays "hello".
  - Given 89 letters followed by an emoji and more text, then the preview shows no broken character.
  - Given an entry was put back and the system sent no change notice, when another text is copied, then it is listed.
- **Old behaviour:** if the notice for Holm's own copy never came, the next real copy was taken for Holm's own and lost (derived). The preview was cut by code units, so an emoji at the 90th place could be cut in half (derived).
- **Status:** keep, fix (no lost copy; no split characters)
- **Source:** `analysis/tools-a.md TLA-019`; `P2S` T127, T129, T130, I020; `ClipboardHistoryTests.Previews_fit_one_line`, `ClipboardHistoryTests.Says_how_long_ago`, `ClipboardHistoryTests.Remove_and_clear`.

### TLA-020 Clipboard history lifetime
- **Behaviour:** Texts are kept only in memory. Pictures are PNG files in a private temp folder that only this user can read, with a 72 px thumbnail in memory. The folder is emptied when Holm starts and when it closes. Switching the history off clears everything at once. The history does not survive a restart, on purpose.
- **Edge cases:**
  - A picture that is finished after the switch went off is deleted.
  - Links in the folder are skipped, never followed.
  - A removed or pushed-out entry's picture file is deleted.
  - Switching the history off stops the recording, not the watching: Holm goes on noticing copies while any of `ClipboardHistory`, `ClearPasswords`, `Beam`, `Screenshots` or `Totp` is on, because those features need it (see *Cross-area behaviour*). With all five off nothing is watched. Switching any of them on or off takes effect at once.
- **Platform:** both.
- **Acceptance:**
  - Given entries, when Holm restarts, then the list is empty and the folder holds no picture.
  - Given entries, when the history is switched off, then list and files are gone at once.
  - Given any copies, then `settings.json` never contains clipboard content.
  - Given all five are off, when Beam is switched on and a text with a Beam code is copied, then the code is offered without a restart.
- **Old behaviour:** switching Beam on or off did not start or stop the watching. With the other four off, copied codes were noticed only after a restart of Holm or once another of the five was switched (derived).
- **Status:** keep, fix (Beam switch takes effect at once)
- **Source:** `analysis/tools-a.md TLA-020`; `P2F` seam 5; `P2T` S-048, T-043; temp folders SET-020; `ClipboardHistoryTests.The_history_is_never_saved_with_the_settings`.

### TLA-021 Colour picker: start and result
- **Behaviour:** Started from the tool bar (`ColorPicker`, `true`) or from the page "Color picker" of the Holm window, which hides its window meanwhile. The notch closes, 250 ms later the screen is captured and the picker opens (TLA-022). A pick puts `#RRGGBB` in capital letters on the clipboard (the only format) and shows the code for 4 s with a dot in that colour and "copied". The page in the Holm window shows the last colour of this session. Before the first pick it shows "–" and "The hex code goes on the clipboard."; its button reads "Pick a color".
- **Edge cases:**
  - A second start while picking does nothing. Cancelling changes nothing.
  - Screen not readable: "Can't pick colors right now".
  - Clipboard busy: the code shows with "(clipboard busy)" and without "copied", and the page in the Holm window says the same, not "Copied to the clipboard".
  - The last colour is not saved. The achievement counter `colors` rises by 1 per pick.
- **Platform:** both.
- **Acceptance:**
  - Given a pixel of red 10, green 132, blue 255, when it is picked, then the clipboard holds `#0A84FF`. Black gives `#000000`, white `#FFFFFF`.
  - Given the clipboard is blocked by another app, when a colour is picked from the Holm window, then its page does not claim that it was copied.
- **Old behaviour:** the page in the Holm window said "Copied to the clipboard" even when the clipboard was busy (derived). The line in the notch then said both "(clipboard busy)" and "copied".
- **Status:** keep, fix (true message)
- **Source:** `analysis/tools-a.md TLA-021`; same feature as HUB-023; `P2C` C098, C318; `P2T` S-052; `P2S` T061, T137 to T139; `ColorPickTests.Hex_codes`, `ColorPickTests.Settings_from_before_the_color_picker_still_load`.

### TLA-022 Colour picker: overlay
- **Behaviour:** A still picture of the screen fills the display, with a crosshair pointer and a magnifier that shows 11 × 11 pixels at 10 times their size, the middle one framed, with a swatch and the hex code. Left click or Enter picks; Escape, right click or losing the keyboard cancels. The arrow keys move one pixel, with Shift ten.
- **Edge cases:**
  - Only the display the notch is on can be picked. The colour is that of the moment the picker opened.
  - It starts at the centre of the screen. Movement stops at the edges of the picture; pixels outside it show black.
  - The magnifier sits 24 units right of and below the pointer and flips to the other side at the right and bottom edges, also on displays with negative coordinates.
  - On scaled displays the picture lies exactly over the real screen, not enlarged.
- **Platform:** both, identical.
- **Acceptance:**
  - Given a display of 1920 × 1080 and a magnifier of 140 × 160: pointer (500, 300) puts it at (524, 324); (1900, 300) at (1736, 324); (500, 1000) at (524, 816).
  - Given a display from (−2560, −200) to (0, 1240): pointer (−2550, −200) puts it at (−2526, −176); (−10, 1230) at (−174, 1046).
  - Given Shift and the left arrow, then the position moves 10 pixels to the left, at most to the edge.
  - Given a display at 150 %, when the picker opens, then nothing on the screen seems to move.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-022`; `P2C` C098, C134, C249; `P2S` I099, I100; `ColorPickTests.Magnifier_sits_below_right_of_the_cursor`, `Magnifier_flips_at_the_right_and_bottom_edges`, `Magnifier_stays_on_a_display_left_of_the_main_one`, `Reads_a_pixel_from_a_bgra_buffer`, `Arrow_keys_move_one_pixel_or_ten_with_shift`.

### TLA-023 Screen capture for the picker
- **Behaviour:** Holm takes one still picture of one display, in real pixels, only when the user starts the picker (or the QR scan, TLB-012). It is never saved for good.
- **Edge cases:**
  - Linux pictures delivered as a file: at most 32 MiB, 16384 px per side and 64 Mi pixels.
  - If a tool delivers the whole desktop, the picture is cut to the chosen display, also when displays have different scaling. If the right part cannot be found, Holm says "Can't pick colors right now" rather than show the wrong area.
  - Temporary picture files are deleted after reading.
- **Platform:** both. The button always shows, because Holm cannot know beforehand whether a capture will work. Linux on Wayland tries in this order: `grim` (3 s), the desktop's screenshot portal without a dialog (4 s), `spectacle` (4 s), `gnome-screenshot` (4 s), then X11. These are the times of 2.10.1; a longer wait for the desktop's permission question, and what happens when only the X11 way is left, whose picture can lack native Wayland windows, are decided with LNX-027. Linux on X11 reads the screen directly. What the portal does at first use needs a test.
- **Acceptance:**
  - Given a Wayland session without any capture tool or permission, when picking starts, then a picture or "Can't pick colors right now" shows, and Holm waits no longer than the listed times.
  - Given two displays with different scaling, when picking starts, then the picture shows the display of the notch.
- **Old behaviour:** with different scaling the whole desktop picture could be used, so the picked area was wrong (derived).
- **Status:** keep, fix (right area with mixed scaling)
- **Source:** `analysis/tools-a.md TLA-023`; same capture as TLB-011; `LinuxScreenTests` and `LinuxScreenGrabberTests.Capture_bounds_are_clamped_to_the_current_root`.

### TLA-024 Reminder entry in plain words
- **Behaviour:** The user types a time and what for, in English or German, in one field (placeholder "20 min laundry · 14:30 dentist · tomorrow 9:00 call"). A line below shows live what was understood; Enter adds the reminder and empties the field.
  - Empty field: "Type a time and what for – Enter to add".
  - Understood: "Laundry · in 20 min · Enter to add".
  - No time found: "Add a time: 20 min, 1 h, 14:30, 9 Uhr, tomorrow 8:15"; Enter then says "Couldn’t find a time – try “20 min laundry” or “14:30 dentist”" and keeps the text.
  - A time was found but cannot be used: the line gives the reason (already passed today, no such time, more than 7 days, time skipped by the clock change).

  **The grammar.** Letter case never matters. Input is trimmed; empty input or more than 200 characters is refused.

  | Part | Form |
  |---|---|
  | Relative time | optional `in` and a space, then one or more pairs of number and unit, with only white space or nothing between them (`1 h 30 min`, `1h30m`). The number may have one decimal point or comma. The unit must end there or be followed by a digit. |
  | Hours | `stunden stunde std hours hour hrs hr h` |
  | Minutes | `minuten minute minutes mins min m` |
  | Seconds | `sekunden seconds secs sec s` |
  | Clock time | optional `um` or `at` and a space, an hour of 1 or 2 digits, optionally `:` or `.` with exactly 2 digits for the minutes, optionally (with or without a space) `uhr`, `am`, `pm`, `a.m.` or `p.m.` |
  | Day word | `heute` / `today`; `morgen` / `tomorrow`; `übermorgen` / `uebermorgen` |

  - Neither time may directly follow a letter, digit, `_`, `:`, `.` or `,`. A clock time may also not be directly followed by one of these. So `14:30, dentist` is not understood.
  - A number without minutes and without `uhr`, `am` or `pm` is no clock time and is skipped ("buy 3 apples").

  **Which time counts.** Only the first relative time in the text is looked at. Clock times that start before it are tried from left to right, and the first one wins. If there is none, the relative time counts. All other times and durations stay in the text.

  **Clock time.** With `am` or `pm` the hour must be 1 to 12 (`12am` is 0:00, `12pm` is 12:00). An hour above 23, a minute above 59, a wrong am/pm hour or digits of another script refuse the whole input, even if a usable time follows. Digits of another script refuse it in a relative time too. A day word counts only directly beside the clock time, before or after it, with nothing but white space between, and not if a letter, digit, `_` or apostrophe (' or ’) follows it ("tomorrow's") or a letter, digit or `_` stands directly before it. With a day word on both sides the first one counts and the other stays in the text. Without a day word the time means today, or tomorrow if it has passed; exactly now counts as passed. With a day word, a passed time is refused.

  **Relative time.** Each pair and the sum may be at most 7 days; the sum must be more than 0. It is elapsed time, also across a clock change.

  **Clock changes.** A time that the change skips is refused, also without a day word (it does not move to tomorrow). A time that comes twice means the first one still ahead.

  **The text.** The input without the time (and without its day word). White space is collapsed. One word or sign at the start is dropped if a space follows it: `in um at to for für zum zur` or `- – : ,`. Then `-`, `–`, `:`, `,` and spaces are trimmed at both ends, and the first letter becomes a capital. If nothing is left, the text is "Reminder" in the user's language.
- **Edge cases:**
  - There are no days or weeks as units, no weekdays, no dates and no repeats. The singular forms "second" and "Sekunde" are not known.
  - "milk 2.50" is a reminder for 2:50, and "milk 2.99" is refused. The live line shows this before Enter.
  - "tomorrow dentist 14:30" means today 14:30 with the text "Tomorrow dentist", because the day word is not beside the time. The live line shows it.
- **Platform:** both; needs the system's time zone.
- **Acceptance:** Now is Tuesday 27 October 2026, 13:05, in UTC.
  - Given a relative time, then it is due after so many minutes with this text:

    | Input | Minutes | Text |
    |---|---|---|
    | `20 min Wäsche` | 20 | Wäsche |
    | `in 20 min laundry` | 20 | Laundry |
    | `20m tea` | 20 | Tea |
    | `1 h 30 min call Lena` | 90 | Call Lena |
    | `1h30m stretch` | 90 | Stretch |
    | `2 Stunden Parkuhr` | 120 | Parkuhr |
    | `1,5 Stunden lernen` | 90 | Lernen |
    | `Pizza in 12 Minuten` | 12 | Pizza |
    | `45 minutes` | 45 | Reminder |
    | `in 20 min call tomorrow's guests` | 20 | Call tomorrow's guests |
  - Given a clock time, then it is due then with this text:

    | Input | Due | Text |
    |---|---|---|
    | `14:30 Zahnarzt` | 27 Oct 14:30 | Zahnarzt |
    | `dentist at 14.30` | 27 Oct 14:30 | Dentist |
    | `um 17 Uhr Sport` | 27 Oct 17:00 | Sport |
    | `9 Uhr Arzt` | 28 Oct 09:00 | Arzt |
    | `2:30pm pick up the kids` | 27 Oct 14:30 | Pick up the kids |
    | `9am standup` | 28 Oct 09:00 | Standup |
    | `12am backup` | 28 Oct 00:00 | Backup |
    | `tomorrow 8:15 train` | 28 Oct 08:15 | Train |
    | `morgen 7 Uhr Joggen` | 28 Oct 07:00 | Joggen |
    | `übermorgen 10:00 Termin` | 29 Oct 10:00 | Termin |
    | `tomorrow 08:15 walk 20 min` | 28 Oct 08:15 | Walk 20 min |
    | `14:30 tomorrow's guests` | 27 Oct 14:30 | Tomorrow's guests |
    | `13:04 just passed` | 28 Oct 13:04 | Just passed |
  - Given one of these, then it is refused: empty, `laundry`, `buy 3 apples`, `25:00 nope`, `today 09:00 dentist`, `13pm nope`, `0 min nothing`, `30 days holiday`, `200 h too far`, `99999999999999999 hours laundry`, `100 h 100 h too far in total`, `١٤:٣٠ dentist`.
  - Given the zone Europe/Zurich and now 29 March 2026 00:45 UTC or 24 October 2026 23:45 UTC, when `2 h laundry` is entered, then it is due exactly 2 hours later in UTC.
  - Given `laundry`, when Enter is pressed, then nothing is added, the text stays and the hint shows an example. Given `today 09:00 dentist` in the afternoon, then the hint says that this time has passed.
- **Old behaviour:** the same two texts served every reason, although the changelog of 1.12.5 promised that unreadable reminders say why. "Reminder" as the fallback text was never translated.
- **Status:** keep, fix (says the reason; fallback text translated)
- **Source:** `analysis/tools-a.md TLA-024`; P2C-011; grammar read again in `Holm.Core/Reminders.cs:24-147`; `P2C` C093, C203, C278 to C280; `P2S` T194, I017; `ReminderParserTests.Relative_times`, `Times_of_day`, `What_isnt_a_time_is_refused`, `Relative_times_keep_elapsed_duration_across_clock_changes`.

### TLA-025 Reminder list
- **Behaviour:** The reminders page lists all waiting reminders by due time, each with its text, when it is due and a remove button. "When" reads "in 20 min" below one hour (rounded up, at least 1), else "today at 14:30", "tomorrow at 09:00", or the short weekday, "Fri at 08:15". German: "heute um", "morgen um", weekday "um". The other languages have their own wording.
- **Edge cases:**
  - No limit on the number; the list scrolls from 168 px on.
  - Two clicks on remove within 400 ms remove only one reminder. Reminders cannot be edited.
  - `Reminders` (`true`) switched off: they are kept but do not ring. What is overdue rings when it is switched on again.
  - Reminders are kept in `ReminderList` in `settings.json` and survive restarts. They are never synced with the account.
  - Seven days ahead shows today's weekday name.
  - 59 min 30 s ahead reads "in 60 min"; from exactly 60 min on the day and time show ("today at …", or "tomorrow at …" past midnight).
  - An overdue reminder (TLA-026) reads "today at 09:00" or, from an earlier day, the short weekday with the time, as in 2.10.1.
- **Platform:** both.
- **Acceptance:**
  - Given reminders added in any order, then the soonest is first.
  - Given Tuesday 13:05 and a reminder in 20, 59, 85, 1200 and 4320 minutes, then "in 20 min", "in 59 min", "today at 14:30", "tomorrow at 09:05" and "Fri at 13:05" show. (If TLA-034 is accepted, the third reads "14:30".)
  - Given the language is French, Spanish, Italian or Swiss German, then these texts are not English.
  - Given a signed-in account, when settings are synced, then no reminder is among them.
- **Old behaviour:** "when" texts existed only in English and German; users of the other four languages, Swiss German included, saw English.
- **Status:** keep, fix (all languages)
- **Source:** `analysis/tools-a.md TLA-025`; `P2C` C200, C281, C282; `P2T` S-041, S-042, F-001; `P2S` T195, I018; `ReminderParserTests.Says_when_in_short_words`, `ReminderListTests.Keeps_them_in_order_and_takes_out_the_due_ones`, `ReminderListTests.Removing_by_id`, `ReminderListTests.Reminders_survive_a_restart_through_the_settings_file`.

### TLA-026 Reminder rings
- **Behaviour:** At the due time the alarm sounds once and a card shows the text, "Reminder · 14:30", "+10 min" (the same text again, 10 minutes from now) and "OK". The card hides after 60 s, but not while the mouse is on it: then a full 60 s start again. The achievement counter `reminders` rises by the number of reminders that rang. **No due reminder is ever lost:** it stays saved until the user has answered it (OK, "+10 min" or remove).
- **Edge cases:**
  - Several due at once: the alarm sounds once, and every text can be read and answered on its own, the earliest first.
  - Missed while Holm or the computer was off: rings at the next start. After sleep: checked on waking. Holm looks again at least every 15 minutes, so a changed clock does not delay a reminder.
  - Notch hidden (fullscreen app, or "Hide the notch"): the alarm sounds at the due time; the card follows when the notch is visible again.
  - During a transfer or an update, or while another card waits for an answer (OVL-024): a line with the text shows for 10 s; the card follows afterwards. Another card that takes its place does not count as an answer: the reminder stays in the list as overdue.
  - Card closed without an answer (after 60 s or by a click elsewhere): the reminder stays in the list as overdue and does not sound again by itself until Holm's next start.
  - Mute pop-outs and quiet hours do not stop reminders.
  - An older Holm that reads the same settings file finds overdue reminders in the list and rings them; that is fine.
- **Platform:** both.
- **Acceptance:**
  - Given a reminder due an hour ago, when Holm starts, then it rings.
  - Given three reminders came due while Holm was off, when it starts, then all three texts can be read, and "+10 min" on the second repeats the second.
  - Given a fullscreen app, when a reminder comes due, then the alarm sounds, and when the app is left, then the card shows.
  - Given Holm ends unexpectedly between the alarm and the answer, when it starts again, then the reminder rings again.
  - Given "+10 min", then a reminder with the same text is due 10 minutes later. Given "OK", then it is gone from the list.
- **Old behaviour:** a due reminder was deleted and saved before it was shown, so behind a fullscreen app or with a hidden notch it was gone after the sound. Of several due at once only the first text showed, with "and 2 more"; the others were never shown and "+10 min" repeated only the first. The 10 s line was dropped if the notch was open. A card nobody answered closed after 60 s or by a click elsewhere, and the reminder was gone. Only a transfer or an update was spared; any other waiting card was replaced.
- **Status:** keep, fix (no due reminder is lost)
- **Source:** `analysis/tools-a.md TLA-026`; `P2F` table "what quiet hours, mute and fullscreen stop" and the wake-up seam; `P2C` C093; `P2T` T-018; `P2S` T196; `ReminderListTests.Reminders_missed_while_the_PC_was_off_come_all_at_once`, `ReminderListTests.Waits_until_the_next_one_but_never_longer_than_a_quarter_of_an_hour`.

### TLA-027 Idle notch status
- **Behaviour:** The idle notch shows one thing on its right: a bell and the time (`HH:mm`) of the next reminder if it is due within 12 hours, else the shelf icon with the number of items if the shelf is not empty, else nothing.
- **Edge cases:** Exactly 12 hours counts as within; so does an overdue reminder. Checked every minute and on every change. With `Reminders` off a reminder never shows.
- **Platform:** both.
- **Acceptance:** Given a reminder in 13 hours and 3 items on the shelf, then "3" shows; given one in 5 hours, then its time shows. Given an unanswered reminder from an hour ago, then its time shows. Given neither, then nothing shows.
- **Old behaviour:** a due reminder left the list at once, so an overdue one could not show here while `Reminders` was on.
- **Status:** keep, fix (follows TLA-026: overdue reminders stay in the list)
- **Source:** `analysis/tools-a.md TLA-027`; `P2C` C077, C087; `P2T` N-025, T-001; `TodayTests.A_reminder_today_comes_first`, `TodayTests.Then_the_shelf_then_nothing`.

### TLA-028 Put files on the shelf
- **Behaviour:** Dragging files over the notch opens the drop view with its targets; dropping on "Shelf" parks files and folders there. The "Shelf" button of a new screenshot does the same, and so does a click on the target after files were picked with a click. Only the paths are kept, as `Shelf` in `settings.json`; nothing is copied or moved. The notch says "On the shelf" for one item, or "3 items on the shelf" with the number just added, and at the right the total ("1 item", "10 items").
- **Edge cases:**
  - Only files and folders of this computer or its network, no text, links or pictures from a browser ("A text can't go on the shelf").
  - Blank paths and paths that do not exist are skipped; if nothing could be added for that reason, the message says so. "Already on the shelf" shows only if that is true.
  - Whether two paths are the same is decided as the system does: on Windows without regard to letter case, on Linux with it.
  - At most 30 items. Beyond that the oldest leave, and the message says so.
  - With Beam off the shelf is the only target; dropping beside it says "Drop it on “Shelf” to keep it here".
  - Refused while a transfer runs, while the notch is hidden for a fullscreen app, while the phone page shows, and for drags that come from the shelf itself.
  - The drop view closes 250 ms after the drag has left, or after 3 s without any sign of it.
- **Platform:** both. Whether native Wayland apps can drop here needs a test on GNOME and KDE.
- **Acceptance:**
  - Given 30 items, when 2 more are dropped, then the 2 oldest are gone, 30 remain, and the user is told.
  - Given a file is already there, when it is dropped again, then nothing is added and "Already on the shelf" shows.
  - Given Linux and two files `a.txt` and `A.txt` in one folder, when both are dropped, then both are on the shelf.
  - Given Windows and `C:\a.txt` on the shelf, when `C:\A.TXT` is dropped, then nothing is added.
- **Old behaviour:** "Already on the shelf" showed whenever nothing was added, also for unusable paths. On Linux `a.txt` and `A.txt` counted as the same file. The oldest items left without a word.
- **Status:** keep, fix (true messages; letter case on Linux)
- **Source:** `analysis/tools-a.md TLA-028`; drop view BEA-002, BEA-003, OVL-026; `P2C` C076, C078; `P2T` S-035; `P2S` T091, T217; `ShelfTests.Adds_what_exists_once`, `ShelfTests.The_oldest_make_room`.

### TLA-029 Shelf row
- **Behaviour:** Home shows "Shelf · 10 items" ("Shelf · 1 item") and the 8 newest items as chips with icon and name, then "+2". The cross clears the shelf ("Clear the shelf (the files stay where they are)"). The row is hidden while the shelf is empty or a tool page is open. There is no switch for it.
- **Edge cases:**
  - Items stay until they are dragged out, cleared or pushed out by the limit; there is no expiry.
  - At start, items whose file was deleted are forgotten. Items on a drive or network share that is not connected right now stay.
  - Files deleted meanwhile stay visible until they are used.
  - A single item can only be removed by dragging it out. Items beyond the 8 can only be reached by taking everything (TLA-031).
  - Names are split at `\` and `/` on both systems; a drive shows as `D:\`.
  - Holm's own copies of clipboard screenshots, normally deleted after two days, are kept while they are on the shelf.
  - The shelf is never synced with the account.
- **Platform:** both.
- **Acceptance:**
  - Given 10 items, then 8 chips and "+2" show, newest first.
  - Given a parked file was deleted, when Holm starts, then it is no longer listed.
  - Given an item on a USB drive, when Holm starts without the drive and again with it, then the item is there.
  - Given `C:\Users\me\Photos\`, then "Photos" shows; given `D:\`, then `D:\`.
- **Old behaviour:** at start every path that could not be found was forgotten, also when only the USB or network drive was missing (derived).
- **Status:** keep, fix (items on unplugged drives stay)
- **Source:** `analysis/tools-a.md TLA-029`; `P2T` S-035; `P2S` T216, I058; TLB-009; `ShelfTests.Forgets_files_that_are_gone`, `ShelfTests.Shows_the_name`.

### TLA-030 Open a shelf item
- **Behaviour:** A click opens the file or folder with the system's app and closes the notch. The item stays on the shelf. Its tooltip shows the full path and "Drag it where it should go, or click to open it".
- **Edge cases:**
  - Files that could run a program are not opened but shown in the file manager. This is decided by a list of file types, a missing file type, a link, or the first bytes of the file (`MZ`, ELF, `#!`, `[Desktop Entry]`); a file that cannot be read counts as dangerous.
  - Network paths (`\\server\…`), links and paths over 4096 characters are refused: "Can't open" and the name. So a file on a network path can be parked and dragged out, but not opened from here.
- **Platform:** both. If the Linux file manager cannot select a file, its folder is opened.
- **Acceptance:** Given `setup.exe` on the shelf, when it is clicked, then its folder opens with it selected and it does not run. Given `report.pdf`, then it opens in the system's app and stays on the shelf.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-030`; guards SET-024; `P2S` T218, I057; `ClientPlatformSecurityTests` (opening files).

### TLA-031 Drag off the shelf
- **Behaviour:** Dragging a chip (from 4 px of movement) takes one item, dragging the title (tooltip "Drag to take everything off the shelf at once") takes everything. The app that receives it decides between copying, moving and linking. After an accepted drop the items leave the shelf.
- **Edge cases:**
  - Deleted files are taken off the shelf first; for items on a drive that is not connected the rule of TLA-029 applies.
  - Only the dragged paths leave the shelf; which paths are the same is decided as in TLA-028.
  - A cancelled drag keeps the items, except those that no longer exist afterwards because the app moved them without saying so.
  - The title starts the drag as soon as it is pressed.
  - The notch ignores its own drag.
- **Platform:** both. Whether native Wayland apps accept the files needs a test on GNOME and KDE.
- **Acceptance:** Given a chip is dropped into a folder window, then the file arrives and the chip is gone. Given Escape during the drag, then the chip stays. Given an item on an unplugged USB drive, when everything is dragged off, then the other items arrive and this one stays. Given Linux with `a.txt` and `A.txt` on the shelf, when `a.txt` is dropped into a folder, then `A.txt` stays.
- **Old behaviour:** a drag first forgot every path that could not be found, also on a drive that was only unplugged. On Linux dragging `a.txt` out also took `A.txt` off the shelf (both derived).
- **Status:** keep, fix (follows TLA-028 and TLA-029)
- **Source:** `analysis/tools-a.md TLA-031`; `P2C` C082; `P2S` I056, I057; `ShelfTests.Removes_by_path_whatever_the_case`.

### TLA-032 Today cards
- **Behaviour:** Under the clock on home are two cards. Reminder card: the text of the next reminder and when it is due, or "No reminders" / "Add one: 20 min laundry". Note card: the first line of the note and below it the second, or "{second line} · +2 more" if there are more; with one line "Your note"; with none "Notes" / "Jot something down". A click opens the tool. There is no calendar, weather or task list in them.
- **Edge cases:**
  - Hidden while a player is shown, even a paused one.
  - The section can be hidden or moved and its two sides swapped. One card alone takes the full width; with both tools off the row is hidden.
  - The cards depend on the switches `Reminders` and `Notes`, not on whether the tool buttons are hidden.
  - The next reminder shows however far away it is (unlike TLA-027).
  - An overdue reminder that nobody answered (TLA-026) is the next one; its time reads as in TLA-025.
  - Blank lines in the note are ignored, blanks around a line are trimmed.
- **Platform:** both.
- **Acceptance:**
  - Given the note "Call Lena", "Buy oat milk", "Book the train", "Pack" on four lines, then "Call Lena" and "Buy oat milk · +2 more" show.
  - Given "Call Lena", a blank line and "Buy oat milk", then these two show. Given only blank lines, then "Notes" and "Jot something down".
  - Given no reminder, then "No reminders" and "Add one: 20 min laundry" show. Given an unanswered reminder from an hour ago and one for tomorrow, then the overdue one shows.
- **Old behaviour:** a due reminder left the list at once, so the card went on to the next one.
- **Status:** keep, fix (follows TLA-026: overdue reminders stay in the list)
- **Source:** `analysis/tools-a.md TLA-032`; `P2C` C088; `P2X` (nothing to add for TLA-032); `P2S` T307, I041; section rules OVL-031, OVL-034; `TodayTests.The_note_card_shows_its_first_lines`, `TodayTests.The_reminder_card`.

### TLA-033 Alarm sound
- **Behaviour:** Timers and reminders play the system's alarm sound once. There is no volume, choice or off switch of its own.
- **Edge cases:** If the alarm file is missing, a simpler sound plays; without any way to play sound it stays silent, and the card still shows.
- **Platform:** both. Windows: `%WINDIR%\Media\Alarm01.wav`, else the system's exclamation sound. Linux: the first that exists of `alarm-clock-elapsed`, `complete` and `bell` (`.oga` in `/usr/share/sounds/freedesktop/stereo/`) through `paplay`, else `pw-play`; without them three beeps made by Holm (880 Hz, 0.12 s each, 0.10 s apart), also through `aplay`.
- **Acceptance:** Given Linux without a sound theme but with `aplay`, when a timer ends, then three beeps play.
- **Status:** keep
- **Source:** `analysis/tools-a.md TLA-033`; overlaps with MED-026 and LNX-031; `LinuxSoundTests.The_fallback_beeps_are_a_playable_wav`.

### TLA-034 A reminder for today shows just the time
- **Behaviour:** **Not built** (decided by the planner): the wording stays "today at 14:30" (TLA-025). The idea was: a reminder due today in an hour or more shows "14:30" instead of "today at 14:30", in the reminder list, in the live line under the field and on the today card.
- **Edge cases:** Below one hour it says "in 20 min" either way. Tomorrow and later days keep their wording (TLA-025).
- **Platform:** both.
- **Acceptance:** Given a reminder is due today in 3 hours, then all three places say "today at …". Only if the owner wants the idea: just the time shows in all three places.
- **Old behaviour:** the changelog of 1.12.9 promised this, but neither the old Windows app nor 2.10.1 has code for it: both say "today at 14:30".
- **Status:** restore? (no, decided by the planner; promised by the changelog, never in the code)
- **Source:** P2C-027, `P2C` C214 and its table of contradictions; the old wording is pinned by `ReminderParserTests.Says_when_in_short_words`.

### TLA-035 Copied 2FA codes in the clipboard history
- **Behaviour:** A two-factor code that the user copies from Holm's authenticator does not appear in Holm's clipboard history *(proposal, decided with TLB-017)*. For that, Holm puts the marks of TLA-017 on its own copy, so other clipboard tools can leave it out too. With the Private marks the code is also wiped after 30 s (TLA-018).
- **Edge cases:**
  - Codes copied from other authenticators cannot be recognised and are recorded.
  - A setup key that the user copied from a website (TLB-019) is an ordinary copy: in 2.10.1 it is in the history even after Holm added it to the authenticator, and it is worth more than a code. Holm then removes it (TLB-017).
- **Platform:** both; each system has its own mark.
- **Acceptance:** Given the history is on, when a code is copied from Holm's authenticator, then it can be pasted, and it is not in the list.
- **Old behaviour:** the code was copied as ordinary text, so it stayed in the history (up to 20 entries, until Holm closed) and on the clipboard.
- **Status:** decide (security)
- **Source:** `analysis/tools-a.md TLA-016` and its *Unknowns*; TLB-017; `P2F` seam "Copied 2FA code goes to the clipboard history".

## Cross-area behaviour

### One clipboard notice, several features: the order of checks
The system tells Holm only that the clipboard changed. This one notice feeds several features in several areas. **The order was documented nowhere**: each area file gives only its own delay, and the second pass (`P2F` seams 4 and 5) found the gap. This is what the old code does; the new app keeps it in one place, as one rule.

| After the change | Check | Runs if | What it does |
|---|---|---|---|
| at once | Snip (TLB-009) | `Screenshots`; Windows only | If a snipping tool owns the clipboard, it starts (or restarts) a wait of 1500 ms. Nothing is read yet. |
| 120 ms | 1. Password (TLA-018) | `ClearPasswords` | Looks at the format names only. Private starts the 30 s; anything else, "Skip" included, cancels them. Ignored if another change came meanwhile. |
| 120 ms | 2. History (TLA-016) | `ClipboardHistory` | Records ordinary content. Changes within the 120 ms are merged into one. |
| when the text is read (120 ms) | 3. Holm codes | `Beam` | Searches the text for an invite code (FRD-003, CRY-010), then a long friend code (FRD-004), then a Beam code (BEA-007). The first kind found ends the search, even if it is the user's own or was offered before; then nothing is offered. |
| 180 ms | 4. 2FA key (TLB-019) | `Totp` | Offers to add a setup key or export. Holm's own copied code, stored keys and the key offered last are skipped. |
| 1500 ms | 5. Snip picture (TLB-009) | the wait is running | Keeps the picture as a file and shows the screenshot card, unless a screenshot card already showed within the last 4 s. |
| 30 s | 6. Wipe (TLA-018) | the password check started it | Clears the clipboard if nothing changed since. |

- Checks 1 to 4 each look at the privacy marks themselves (TLA-017); 2 to 4 read only ordinary content. The snip check does not look at the marks.
- Checks 3 and 4 offer nothing while Holm is busy, a card shows, or the notch is hidden. The offer is then dropped, not postponed. So a card from check 3 suppresses check 4: **one copy gives at most one offer**, and Holm codes win over 2FA keys. (Read from the code; whether two cards could follow each other in practice was not observed.) Checks 1 and 2 do not care about cards.
- History and password checks at 120 ms start in this order, but do not wait for each other.
- An entry put back from the history (TLA-019) is a change like any other for all checks except the history.
- Holm watches the clipboard while any of the five switches is on (TLA-020).
- Acceptance: Given a text with both an invite code and a 2FA link, when it is copied, then only the invite is offered, and the text is in the history. Given a marked password, then no offer and no entry appear, and 30 s later the clipboard is empty.

### Other seams
- The menu entry "Receive with copied code" reads the clipboard without looking at the privacy marks: BEA-007 decides; TLA-017 describes the watcher.
- Note, reminders and shelf live in `settings.json` with all other settings (SET-002, SET-003) and are never synced (SET-018); the account page promises this. The switches of these tools, the calculator, clock and start page settings are synced (ACC-012).
- If `settings.json` cannot be read, SET-002 applies: note, reminders and shelf are not treated as empty, nothing is saved, the file stays as it is and the user is told. An unreadable note or reminder list alone already makes the whole load count as failed. (2.10.1 took the defaults, so all three looked empty and the next save overwrote them; it kept one copy, `settings.json.corrupt`.)
- Quiet hours and mute (NTF-010, NTF-011) do not stop timers and reminders. Fullscreen and "Hide the notch" (OVL-011, OVL-040) hide the card, not the sound: TLA-007, TLA-026.
- Waking from sleep checks reminders (TLA-026), as well as disk space and weather (NTF-022, TLB-005).
- An account sync that changes `Reminders` checks due reminders at once on the other computer (ACC-012).
- A new screenshot can go straight to the shelf (TLB-008 → TLA-028); its two-day copy is kept while it is there (TLB-009 → TLA-029).
- Beam off leaves the shelf as the only drop target (BEA-001, BEA-002 → TLA-028).
- A running timer is shared as activity (TLA-008 → FRD-014, HUB-026). Counters `timers`, `reminders`, `notes` and `colors` feed the achievements (HUB-024).
- Winter effects dress the timer icon and the large clock (DSN-027, DSN-029 → TLA-005, TLA-011).
- Self-test pictures must show no real note, reminder or clipboard entry (OVL-046, P2C-012).
- Icon-only buttons of these tools (pin, remove, clear, pause, stop) need names for screen readers (HUB-005, OVL-051, P2C-006, P2S-012).
- Untranslated in the old app, to be fixed with OVL-044: "Pause", "Resume", "+1 minute", "+5 minutes", "is up", "are up", "+5 min" (timer); "+10 min" and the placeholder (reminders); "1 item" and the chip's tooltip (shelf); "Clipboard busy, try again" on the clipboard page; "(clipboard busy)" (colour picker); the calculator's hint line; the names of the clock colours.

### Described twice: count only once
| Here | Also in |
|---|---|
| TLA-001 | OVL-032 |
| TLA-002 | OVL-033 |
| TLA-004, TLA-006 (menu) | OVL-037 |
| TLA-010 | OVL-035 |
| TLA-012 | MED-012 |
| TLA-018 | TLB-022 |
| TLA-021 | HUB-023 |
| TLA-023 | TLB-011, LNX-027 |
| TLA-033 | MED-026, LNX-031 |
| TLA-035 | TLB-017 |

## Owner decisions

| ID | Question | Options | Planner's default |
|---|---|---|---|
| TLA-003 | An emoji exactly at the 4000-character limit of the note could be cut in half. Correct this? | correct / leave | Correct. |
| TLA-004 | Should a running timer go on after Holm restarts, for example after an update? | survives / is lost as today | It survives; a timer that vanishes without a word misleads. |
| TLA-007 | If a timer ends behind a fullscreen app, should its card wait until you are back? | card waits / only the sound, as today | Card waits. |
| TLA-009 | Always write times as 14:30, even where the system uses a dot? | always `:` / as the system | Always `:`. |
| TLA-010 | Should only the left mouse button open the large clock? | left only / any button | Left only; the right button opens the menu. |
| TLA-011 | Should an open large clock change at once when the settings arrive from your other computer? | at once / when reopened | At once. |
| TLA-013 | The calculator gave 65 for `50 + 2*(15%)` instead of 50.3, and 2 for `ln(e)^2` instead of 1; `!` and `%` after a function's bracket went wrong in the same way (`sqrt(16)%` gave 0.4 instead of 0.04). Correct all? | correct / leave | Correct. |
| TLA-014 | On the keypad: exact values (1 ÷ 3 × 3 = 1), −2 to the power of 2 = 4, and ± before the first digit. Correct all three? | correct / leave | Correct all three. |
| TLA-015 | On the keypad `(1+2)(3+1)` gave 4 instead of 12. Correct this? | correct / leave | Correct. |
| TLA-016 | Correct the small defects of the recording (lost thumbnail, double listening on Linux), and say so when Linux cannot record? | correct / leave | Correct. |
| TLA-017 | The page promises "Passwords never do." Holm only recognises passwords that a password manager marked. Say it honestly? | reword / leave | Reword. |
| TLA-018 | If you quit Holm within 30 s after copying a password: wipe it then? And say so if wiping failed? | wipe and say / leave it there silently | Wipe and say. |
| TLA-019 | In a rare case the copy after putting an entry back was not recorded. Correct this? | correct / leave | Correct. |
| TLA-019 | An emoji at the end of a shortened clipboard entry could be cut in half. Correct this? | correct / leave | Correct. Same as TLA-003. |
| TLA-020 | With everything else that reads the clipboard off, switching Beam on noticed copied codes only after a restart. Correct this? | correct / leave | Correct. |
| TLA-021 | Should the colour page stop saying "Copied" when copying failed? | correct / leave | Correct. |
| TLA-023 | Decided with LNX-027: how long to wait for the desktop's permission question, the right area with displays of different scaling, and what to do when no complete picture is possible. | see LNX-027 | as LNX-027 |
| TLA-024 | Should a reminder that cannot be used say why ("already passed today")? | give the reason / one general hint, as today | Give the reason. |
| TLA-025 | "today at 14:30" was English for French, Spanish, Italian and Swiss German users. Translate it? | translate / leave | Translate. |
| TLA-026 | No due reminder may be lost. How should several at once show, and what happens to one nobody answers? | one card after the other / one card with a list; stays in the list as overdue / goes after 60 s, as today | One card after the other; unanswered ones stay in the list as overdue. |
| TLA-027 | Should the idle notch also show a reminder that is overdue and unanswered? | yes / only coming ones | Yes. Follows TLA-026. |
| TLA-028 | Shelf: say truly why nothing was added, say when old items leave at 30, and treat `a.txt` and `A.txt` as two files on Linux? | correct / leave | Correct. |
| TLA-029 | Should shelf items on an unplugged USB or network drive stay on the shelf? | stay / are forgotten at start, as today | Stay. |
| TLA-031 | When dragging off the shelf: keep items on an unplugged drive, and on Linux take only `a.txt`, not `A.txt` as well? | correct / leave | Correct. Same decisions as TLA-028 and TLA-029. |
| TLA-032 | Should the reminder card on home show an overdue, unanswered reminder first? | yes / only coming ones | Yes. Follows TLA-026. |
| TLA-034 | Show a reminder due today as "14:30" instead of "today at 14:30", as the changelog once promised? | "14:30" / "today at 14:30" | "today at 14:30": it is clearer, and nobody has ever seen the other. |
| TLA-035 | Decided with TLB-017: keep copied 2FA codes and an added setup key out of the clipboard history, and wipe them? | see TLB-017 | as TLB-017 |

## Not carried over
- A second set of rules for private clipboard content, used only by old tests: TLA-017 has the one that counts.
- A one-line preview of the note (first line, 80 characters): written for the idle notch, but nothing shows it. Its two old tests are not needed.
- A helper that turned key codes into picker movement: only tests used it; the movement itself is TLA-022.
- A way to ask whether a password wipe is waiting: only tests used it.
- The clipboard history of an earlier session: it never survived a restart, so there is nothing to take over (TLA-020).
- Taking over note, reminders and shelf from the former WinNotch folder: the old code for it never ran (SET-006 decides).
