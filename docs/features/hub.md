# Hub window, settings pages, achievements, activity (HUB)

The Holm window ("the hub") is the one normal window of the app. A sidebar leads to the friends pages, the tools and the settings; the chosen page shows on the right. The user opens it from the notch to flip switches, chat, see what friends are doing, look at achievements, manage the account and update Holm. This chapter covers the window itself, every settings page with its switches, the settings lock, achievements and activity. Pages owned by another area appear here only with their place in the window.

Features: 30 (1 from the delta or the second pass). Owner decisions: 24 (19 features; HUB-006 has three questions, HUB-002, HUB-010 and HUB-024 have two each).

The full navigation tree, the list of every switch and the list of the 22 achievements follow after the features.

## Features

### HUB-001 Open the hub
- **Behaviour:** Opening the hub first closes the open notch, then shows the hub on the requested page and brings it to the front. There is never a second hub: an existing one is restored from minimized, taken to the page and activated. After that it behaves like any window and can be covered by others. Ways in:

| From | Page |
| --- | --- |
| Notch tool "Settings"; right-click "Settings…"; starting Holm a second time | General |
| Right-click "Customize › Start page…" | Start page |
| Right-click "Wi-Fi and speed test…" | Wi-Fi |
| Right-click "Friends and chat…"; notch tool "Chats" | Chat |
| "+" or "Add a QR code or key in Settings…" in the notch's authenticator | Authenticator |
| "Show" on an achievement card | Achievements |
| "Reply" on a message card; "Message" on Active now | Chat, with that friend or group |
| First-start account offer; the question "Which friend code?" | Profile |

- **Edge cases:** An unknown page opens Active now in a new hub and is ignored in an open one. Opening a chat selects that friend or group even if Chat already shows. With the settings lock on, the page opens after unlocking (HUB-010).
- **Platform:** both.
- **Acceptance:**
  - Given the hub is minimized on Chat, when Settings is clicked in the notch, then the same window is restored, in front, on General.
  - Given Holm runs, when Holm is started again, then the second process ends and the first shows the hub on General.
  - Given the hub is open, when another window is clicked, then that window can cover the hub.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-001`; `P2C` C188; OVL-042

### HUB-002 Window frame, size and position
- **Behaviour:** The window is titled "Holm" and draws its own frame. It opens centred at 980 × 740, never higher than the screen's work area minus 24 and never wider than the screen, and cannot be made smaller than 720 × 520. Edges (6 px) and corners (12 px) resize it. The sidebar is 232 wide. Dragging the brand row or the page header moves it. Two round 30 px buttons stand at the top right: "Maximize / Restore" and "Close (Esc)". Double-clicking the header, or the first of these buttons, maximizes and restores it; maximized it has no margin, no round corners and no resize edges. It does not remember size or position: every opening is centred at the default size.
- **Edge cases:** On Linux without a compositor the window must still be readable, without transparent or blurred parts. It has Holm's icon in the taskbar on both systems (how old Holm does both on Linux could not be settled by reading). Designs with glass or a special outline change the look, not the behaviour (DSN-005, DSN-012).
- **Platform:** both. The clipped rounded outline of the Prism design exists on Windows only.
- **Acceptance:**
  - Given a work area 700 high at scale 1, when the hub opens, then it is 676 high.
  - Given a work area 900 wide, when the hub opens, then no part of it is off the screen.
  - Given the header is double-clicked twice, then the window is maximized and then back at its former size.
- **Old behaviour:** Only the height was limited to the screen, not the width.
- **Status:** `decide` (remember size and position?; fit a narrow screen?)
- **Source:** `analysis/hub.md HUB-002`; `P2C` C336; `P2S` T265, T268, I065, I066

### HUB-003 Version and island name
- **Behaviour:** Under "Holm" in the sidebar stands `<x.y.z> • <island>`, for example "2.10.1 • Skomer".
- **Edge cases:** Without an island only the version shows. The island belongs to the build and is not a setting.
- **Platform:** both.
- **Acceptance:** Given version 3.0.0 with island X, then the sidebar shows "3.0.0 • X"; given no island, then "3.0.0".
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-003`; DLT-013; UPD-014; `P2C` C226; `P2T` E-025, E-026

### HUB-004 Sidebar, page header, badges
- **Behaviour:** The sidebar has, from top to bottom, the brand row, the user's own card, and three groups with captions in capitals: FRIENDS, TOOLS, SETTINGS. The open page is marked, entries light up under the pointer, and the sidebar scrolls if it is too high. The header shows the page's title and subtitle. Red badges show unread messages (Chat) and waiting friend requests (Add a friend). The own card shows picture or initials, name, status or "Set a status", and for Holm's developers a ring and the badge "Dev" or "Admin"; a click opens Profile (hint "Edit your profile").
- **Edge cases:** Badges read "99+" above 99 and disappear at 0. Without a profile name the computer's account name shows. The instrument layout hides subtitles and row icons; some designs write titles in capitals. A page that is left stops its timers and requests at once. The switch pages and Profile keep their state while the window is open; every other page is built anew each time it is opened. No sidebar entry is ever hidden.
- **Platform:** both.
- **Acceptance:**
  - Given 120 unread messages, then Chat shows "99+"; given they are read, then the badge is gone.
  - Given the user leaves Active now, then that page asks friends nothing more.
  - Given a new profile name is applied, then the own card shows it at once.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-004`; `P2C` C140, C149; `P2S` T078, T160, T214, T266, T267

### HUB-005 Back navigation, keys, and flipping a switch
- **Behaviour:** The hub remembers the pages visited since it opened. The round back button, Alt+Left and the mouse's back button go to the previous page; with none left they close the window. Esc closes an open question, else the window. On the switch pages the **whole row** is the switch: a left click on icon, title or help text flips it, the row lights up under the pointer and shows a hand. The knob slides over in 240 ms with a slight overshoot, at once with Animations off. Rows are at least 40 high, 56 with a help text. Space or Enter flips a focused switch. Enter in the name or status field of Profile does the same as *Apply*, for the drafts of all pages.
- **Edge cases:** A button inside a row ("Reset Position", "Change…") does not flip the row. Only the left mouse button flips. While a question is open, no key or mouse button changes the page behind it. In Chat, Esc ends editing a message first (CHT). The back button's hint names the previous page ("Back to {0} (Alt+Left)"); without one it reads "Close (Esc)", like the close button. There is no "forward".
- **Platform:** both.
- **Acceptance:**
  - Given General and then Beam were opened, when Alt+Left is pressed, then General shows; pressed again, then the window closes.
  - Given "Animations" is on, when its help text is clicked with the left button, then the switch is off; when it is clicked with the right or middle button, then nothing changes.
  - Given a question is open, when the mouse's back button is pressed, then the page stays.
- **Old behaviour:** A right or middle click flipped a switch too. The mouse's back button worked behind an open question. Without a previous page the hint read "Back (Esc)" although both close the window.
- **Status:** `keep, fix` (left button only; nothing moves behind a question; honest hint)
- **Source:** `analysis/hub.md HUB-005`; `P2S-016`, `P2S` I063, I064, I067, I102; `P2C` C115, C336; SET-009

### HUB-006 Two ways of editing: drafts with Apply, or at once
- **Behaviour:** Each page follows one of two rules:

| Pages | Rule | Reset to defaults |
| --- | --- | --- |
| General, Winter, Pop-outs, Calls and privacy, Beam, Friends, Weather | **Draft.** A flipped switch changes nothing until *Apply* | *Reset to defaults* stages the default of every switch on **all seven** pages; Apply makes it real |
| Profile (picture, name, status, colour) | **Draft**, applied by the same *Apply* | not reset |
| Account card below Profile | at once | none |
| Start page, including its five check boxes | at once | own button "Reset to default", layout only |
| Language, Design | saved at once, shown after a restart | none |
| Settings lock, Updates, all Friends and Tools pages | at once | none |
| Buttons inside a row ("Reset Position", "Change…") | at once | not reset |

  - The footer with *Reset to defaults* and *Apply* shows only on the draft pages. Apply is active only with changes and applies the drafts of all pages together. On Profile, too, *Reset to defaults* concerns the switches, not the profile.
  - Applying a switch takes effect at once, without a restart.
  - Reset asks "Reset settings?" / "Restore the switches to their defaults? Click Apply afterwards to save them." with Cancel and Reset to defaults.
  - Closing with drafts asks "Unapplied changes" / "Your changes have not been applied. Apply them before closing, or discard them?": *Keep editing*, *Discard*, *Apply and close*.
- **Edge cases:**
  - Drafts survive changing the page. One switch that fails does not stop the others; it goes back to its real state. Proposal, question (3): the user is told which one failed.
  - Proposal, question (3): a setting changed elsewhere while the hub is open (the notch's menu, the Start page, the account) shows its new value in its row, is **not** counted as a draft and is not undone by Apply.
  - Proposal, question (2): a sync from the account takes over new values but keeps the user's drafts; a draft wins when it is applied.
  - Reset leaves alone: profile, start page, bounce strength, sizes, position, design, language, lock, shortcut and everything chosen only in the notch's menu. It stages "Start with Windows" / "Start at sign-in" as off, and the hidden jelly switch as off.
- **Platform:** both.
- **Acceptance:**
  - Given Animations was switched off but not applied, when Esc is pressed, then the question appears and `settings.json` is unchanged; given Discard, then it still is.
  - Given Reset was confirmed on Weather, when Apply is clicked, then changed switches on General are at their defaults too.
  - Given a draft on General, when the account syncs, then the draft is still there and Apply is still active.
  - Given no draft and the hub open, when the Authenticator is switched on through the Start page, then closing asks nothing and the switch on "Calls and privacy" shows on.
- **Old behaviour:** An account sync threw all drafts away without a word. Of the changes made elsewhere, only "Mute pop-outs" from the notch's menu reached the open window; others (the tools Beam and Authenticator on the Start page, "Use approximate location" in the menu) looked like unapplied changes, and Apply undid them (read from code). Without drafts the window reads all values again whenever it comes to the front. A failed switch was only logged and flipped back.
- **Status:** `decide` (one way of editing or two; what a sync does to drafts; changes made elsewhere and failed switches)
- **Source:** `analysis/hub.md HUB-006`; `P2S-016`, `P2S` T269, T271; `P2C` C122; `P2T-001`, `P2T` F-010; seam "Settings sync" of `P2F`; SET-009, SET-010, ACC-012, ACC-024

### HUB-007 Questions inside the window
- **Behaviour:** Questions are cards (460 wide, buttons at the bottom right) over the blurred, dimmed and disabled window, not system dialogs. Each button closes the card and does what it says. Used for reset, unapplied changes, the account's "Which friend code?" (*Keep this computer's* / *Use the account's*) and the confirmations of account, chat and groups.
- **Edge cases:** Esc closes a question without choosing anything. While one is open the window does not close. A question raised while another is open waits until that one is answered. One raised while the hub is locked shows after unlocking.
- **Platform:** both.
- **Acceptance:**
  - Given a question is open, when Esc is pressed, then only the question closes and nothing was done.
  - Given "Unapplied changes" is open, when the account asks "Which friend code?", then both questions are shown, one after the other.
- **Old behaviour:** A second question replaced the first, which was lost (read from code).
- **Status:** `keep, fix` (questions queue)
- **Source:** `analysis/hub.md HUB-007`; `P2C` C122; ACC-017

### HUB-008 Closing the hub gives everything back
- **Behaviour:** Closing the hub does not quit Holm. It stops the shown page, its timers, winter effects and motion, drops decoded GIFs, and about 5 s later returns the unused memory to the system.
- **Edge cases:** Skipped if the hub was opened again meanwhile. Memory is not trimmed while the notch is open; the trim follows later (UPD-015). While the hub is open, the regular trim of a resting notch does not run.
- **Platform:** both.
- **Acceptance:**
  - Given a chat with GIFs was open, when the hub closes, then no decoded GIF is kept and the notch keeps running.
  - Given the hub was opened and closed ten times, then no page timer is left running.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-008`; `P2C` C174, C312; `P2T` T-010

### HUB-009 Hidden from your own screen stream
- **Behaviour:** While the user streams the screen, viewers never see the hub.
- **Edge cases:** Holds when the hub opens during a stream and when a stream starts with the hub open. Where the system cannot leave a window out of a capture, its area is blacked out and follows the window (at least every 100 ms).
- **Platform:** Windows leaves the window out of the capture; Linux blacks it out.
- **Acceptance:** Given a running stream, when the hub opens or is moved, then viewers see none of its content.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-009`; CAL-004; `P2C` C145

### HUB-010 Settings lock
- **Behaviour:** Optional password, off by default, asked each time the hub is newly opened. The whole hub, chat and friends included, is covered by "Settings locked" / "Enter your password to open Holm Settings." with a password field, *Unlock* and *Close*. After the right password the requested page opens. The page "Settings lock" acts at once and starts with "Require a password each time Holm Settings is opened on this computer (off by default). This locks the Settings window only; it does not encrypt settings.json on disk."
  - Off: "Status: Off", the fields "New password" and "Confirm password", the button "Enable password lock"; then "Settings lock enabled. It will ask for your password next time you open Settings."
  - On: "Status: Locked with password", the fields "Current password", "New password" and "Confirm new password", the buttons "Change password" and "Disable lock" (both need the current password); then "Password updated." or "Settings lock disabled."
- **Edge cases:**
  - At least 4 characters ("Use at least 4 characters."); different entries: "Passwords do not match.", when changing "New passwords do not match."; wrong on the lock screen: "Incorrect password.", when changing "Current password is incorrect.", when disabling "Enter your current password to disable the lock." Enter unlocks; on the page Enter in the last field enables or changes.
  - After 5 wrong tries in a row there is a wait of 5, 10, 20, 40, 80, 160, then 300 s: "Too many attempts. Try again in {n}s." Closing the hub does not end it; the right password sets it back. **Proposal, question (1):** the wait also survives a restart (the end of the wait and the number of tries are kept in `holm3.json`) and counts for those fields.
  - Esc, *Close* and the cross close the locked window. Messages do not count as read while locked. Checking the password never freezes the window.
  - A hub that is already open or minimized does not ask again. The notch, its chat cards and its right-click menu stay usable without the password.
  - Lock on without a stored password counts as off. Forgotten or damaged password: SET-012, whose sentence stands at the end of the page. Never synced.
- **Platform:** both.
- **Acceptance:**
  - Given the lock is on and the hub closed, when "Reply" on a message is clicked, then the lock shows, and after the right password that chat opens.
  - Given 5 wrong tries, when Holm is restarted at once, then the rest of the wait still applies.
  - Given 5 wrong entries in "Current password", then the next one is refused with the waiting time.
  - Given 5 wrong tries, when the hub is closed and opened again at once, then the rest of the wait still applies.
  - Given a lock set in 2.10.1, then its password opens the new Holm.
- **Old behaviour:** The check of the "current password" fields ran on the window's own thread, so the window could stop for a moment (read from code).
- **Status:** `decide` (security: keep the wait over a restart; how much the lock should cover)
- **Source:** `analysis/hub.md HUB-010` (its "back closes the locked window" is wrong: only Esc and the two close buttons do) and its *Compatibility contract*; SET-012; CRY-030; `P2C` C332, C362; `P2T` S-128, S-129; `P2S` T215, T270, I069; `SettingsLockTests` (all); `ClientPlatformSecurityTests.ProgressiveLockoutDelay_escalates_after_5_failures_and_caps_at_300s`

### HUB-011 General page
- **Behaviour:** 14 switches (table *Switches*, General; one of them hidden, HUB-012). Two rows have a button that acts at once: "Reset Position" puts the notch back in the middle, "Change…" records a new shortcut (HUB-013).
- **Edge cases:** "Hide the notch" keeps the shortcut working even if the shortcut's own switch is off, as it is the only way in; if the shortcut is taken by another app, the notch stays visible and says so for 8 s (OVL-040). Rows that need another switch stay usable and say what they need. Switching Verity on for the first time unlocks her achievement. The two help texts that name the shortcut always name the current one. If "Start with Windows" / "Start at sign-in" cannot be changed, the switch goes back and the user is told (SET-008).
- **Platform:** both; the label of the sign-in switch differs.
- **Acceptance:**
  - Given "Hide the notch" is applied, when the shortcut is pressed, then the notch shows, open.
  - Given the shortcut is changed to Ctrl+Alt+N, then both help texts name Ctrl+Alt+N without reopening the hub.
  - Given the system refuses the sign-in entry, when it is applied, then the switch shows off and a message says why.
- **Old behaviour:** The help texts named the old shortcut until the hub was reopened. A refused sign-in entry was silent.
- **Status:** `keep, fix` (current shortcut in the texts; refusal is shown)
- **Source:** `analysis/hub.md HUB-011`; `P2C` C007, C149, C327; `P2S` T207; `P2T` F-009; OVL-038 to OVL-040, UPD-011, UPD-012

### HUB-012 Secret jelly switch
- **Behaviour:** Typing `jelly` on the General page, outside a text field, shows the hidden switch "shi lwk jelly" ("Adds a jelly wobble."). With it on, the hub wobbles on clicks, page changes, Apply and when it is dragged; the notch wobbles too (DSN-032).
- **Edge cases:** Any other key, or a letter with Ctrl, Alt or Win, starts the word again, as do changing the page, a question and losing focus. While jelly is on the row always shows, so that it can be switched off; while it is off, every newly opened hub hides it again. No wobble with Animations off or while a question is open. The wobble never cuts off content.
- **Platform:** both.
- **Acceptance:** Given General is shown, when j-e-l-l-y is typed, then the switch appears; given Ctrl+J, then e-l-l-y, then it does not. Given jelly is on, when the hub is opened again, then the switch shows.
- **Old behaviour:** The row was hidden in every new window even while jelly was on.
- **Status:** `decide` (with DSN-032: a joke feature; it also reaches into the notch's motion)
- **Source:** `analysis/hub.md HUB-012`; DSN-032, OVL-020; `P2C` C228; `P2S` I068, I070; `P2T` S-008; `JellyTests` (both)

### HUB-013 Change the keyboard shortcut
- **Behaviour:** "Change…" opens the small dialog "Keyboard shortcut" (380 wide), centred on the hub, which is blocked meanwhile: "Press the new shortcut" / "It opens and closes the notch from anywhere. Ctrl, Alt or Win with a letter, a digit, F1–F12 or Space. Esc cancels.", the current shortcut in large type and "Now: {shortcut}". It records one combination and closes. Allowed: A to Z, 0 to 9, F1 to F12 and Space, with Ctrl, Alt or Win; Shift may be added. F keys may stand alone. Success shows "Shortcut: {0}" / "Opens and closes the notch from anywhere" in the notch for 4 s. Esc cancels.
- **Edge cases:** The old shortcut rests while recording. Pressing only modifiers shows a preview. An invalid combination shows "Add Ctrl, Alt or Win (or use an F-key)" in red and keeps waiting. If the new one is taken, the old one stays and the notch says "{0} is taken by another app" / "The shortcut stays {0}" for 6 s. Cancelled or unchanged: nothing changes. With "Hide the notch" on, no success line shows. With the shortcut switched off (and the notch not hidden) the new combination is only saved: it is neither tried nor active until the switch is on.
- **Platform:** both.
- **Acceptance:**
  - Given Ctrl+Alt+N is free, when it is pressed in the dialog, then it opens the notch and `HotKeyCombo` is "Ctrl+Alt+N".
  - Given another app holds it, then the old shortcut still works and the notch says so.
  - Given only K is pressed, then the dialog stays open with the hint.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-013` and its *Compatibility contract*; OVL-039 (same feature); `P2C` C328; `P2S` T272, I071; `HotKeyComboTests` (all)

### HUB-014 Winter page
- **Behaviour:** 16 switches, all on by default, one for each winter effect (table *Switches*, Winter). The page's subtitle is "Choose winter effects for any design."; a second line under it says "Winter effects show in December." (DSN-025). Changes show at once after Apply.
- **Edge cases:** The page is there all year, but effects run only in December; the countdown and the midnight sparkle also in the first minute of 1 January. Snow, the snow edge and the lights show inside the hub too, and stop while it is minimized or closed. With Animations off, decorations stand still.
- **Platform:** both.
- **Acceptance:**
  - Given it is November, then no winter effect or hat shows although all switches are on.
  - Given December, when one effect is switched off, then only that one disappears, in the hub and in the notch.
  - Given the hub is closed, then its decoration no longer draws.
- **Status:** `unnecessary?` (16 switches for one month a year; one or a few would do)
- **Source:** `analysis/hub.md HUB-014` and its *Compatibility contract*; DSN-025 to DSN-031; `P2C` C314, C315; `P2F-006` (winter checks); `P2S` T259; `P2T` S-004, N-027; `WinterTests`

### HUB-015 Pop-outs page
- **Behaviour:** 13 switches for what may pop out of the notch (table *Switches*, Pop-outs).
- **Edge cases:** Switching on "All notifications in the notch" asks the system for access; if access was refused, the system's settings page opens. That happens only when the user applies the switch on this computer, never because the account changed it; the row then says that this computer still needs a click (ACC-025). Switched off, Holm stops reading notifications unless messages still need them. The rows for Teams and Spotify need "All notifications", stay usable without it and say so. "Mute pop-outs" can also be changed from the notch's menu; both always agree.
- **Platform:** "Volume and media only in the notch" shows on Windows, and on Linux only with an X display. The help of "Copy text from screenshots" names Windows OCR or Tesseract; the row shows even if Tesseract is missing.
- **Acceptance:**
  - Given Linux without an X display, then "Volume and media only in the notch" is not listed; given one, then it is.
  - Given notification access is refused, when "All notifications" is applied, then the system's access page opens; given access is granted, then nothing opens.
  - Given "All notifications" is switched on on another computer, when this one syncs, then no system page opens here.
- **Old behaviour:** A sync from the account could open the system's settings page on an unattended computer.
- **Status:** `keep, fix` (system pages open only on the user's own click)
- **Source:** `analysis/hub.md HUB-015`; DLT-007, DLT-008; `P2C-009`; `P2T-001`; `P2S` T208; NTF-008 to NTF-010, SET-011

### HUB-016 Calls and privacy page
- **Behaviour:** 8 switches (table *Switches*, Calls and privacy). Beyond showing or hiding, some do something when applied: clipboard history off empties the list; "Clear copied passwords" off cancels a wipe that is waiting; Dictation on looks for the program Handy and starts it, or offers to get it.
- **Edge cases:** Calls off also ends "In a call" for friends (HUB-026). With clipboard history off, Holm still looks at copied content as long as another feature needs it (passwords, codes, screenshots, Beam). A Dictation switch that arrives from the account starts no program and shows no offer until the user confirms it on this computer (ACC-025).
- **Platform:** both; no row is hidden.
- **Acceptance:**
  - Given 5 clipboard entries, when the history switch is applied off, then they are gone.
  - Given Dictation is switched on on another computer, when this one syncs, then Handy is neither started nor offered here by itself.
- **Old behaviour:** Such a sync started Handy or showed the card "Dictation needs Handy".
- **Status:** `keep, fix` (programs start only on the user's own click)
- **Source:** `analysis/hub.md HUB-016`; `P2T-001`; `P2C` C250, C253; seam 5 of `P2F`; `P2S` T209

### HUB-017 Beam, Friends and Weather pages
- **Behaviour:** Beam has 5 switches (with `BeamText`, BEA-018), Friends 5 (4 in 2.10.1, CHT-022), Weather 2 (table *Switches*). "Beam (drop files on the notch)" starts or stops all sharing, friends and chat together.
- **Edge cases:** "Beam in the tool bar" and the Beam tool on the Start page change the same thing and always agree. With Beam off the friends pages stay in the sidebar and ask to turn Beam on. "Set up weather using approximate location" asks for the location once, only while no city is set; the rounded coordinates then go out with every forecast request, and the switch's help text must not say "once" (TLB-006).
- **Platform:** both. Since 2.10.1 the location switch shows on Linux as well.
- **Acceptance:**
  - Given Beam is off, when Add a friend is opened, then it says to turn on Beam instead of showing a code.
  - Given Linux, then the Weather page has two switches.
- **Old behaviour:** The help text said that the coordinates are sent once.
- **Status:** `keep, fix` (true help text, with TLB-006)
- **Source:** `analysis/hub.md HUB-017`; DLT-010; `P2C` C260; `P2S` T162, T210 to T212; BEA-001, TLB-004

### HUB-018 Switches on the Start page
- **Behaviour:** Below the arrangement of the start page (OVL-034) are five check boxes that act at once, each with its help text below (table *Switches*, Start page).
- **Edge cases:** Media controls off also ends the sleep timer. The hub's "Reset to defaults" does not reach these five; the page's own "Reset to default" resets only the arrangement.
- **Platform:** both.
- **Acceptance:** Given the Start page is open, when AI usage is unticked, then it is saved without Apply and the usage rings go.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-018`; `P2C` C253; `P2S` T206; `P2T` S-017

### HUB-019 Language page
- **Behaviour:** A list with a tick on the chosen entry: System default, English, Deutsch, Español, Italiano, Français, Schwiizerdütsch. A choice is saved at once and shows "Restart Holm to apply your changes." with *Restart now*, which closes Holm and starts it again.
- **Edge cases:** An unsupported system language gives English. A click on the ticked entry does nothing. The banner belongs to the opened page: after leaving and coming back it is gone, although the restart is still due. Fix: with unapplied drafts, *Restart now* first asks as closing does (HUB-006); *Keep editing* stops the restart. If design and language change at once (owner decision OVL-043), the banner and this question go.
- **Platform:** both.
- **Acceptance:**
  - Given English, when Deutsch is chosen and *Restart now* is clicked, then one Holm comes back, in German.
  - Given a draft, when *Restart now* is clicked, then the question appears before anything closes.
- **Old behaviour:** Whether the question stopped the restart could not be settled by reading; the new process was started before the old one closed.
- **Status:** `keep, fix` (never lose drafts through a restart)
- **Source:** `analysis/hub.md HUB-019` and its *Unknowns*; `P2C` C297; `P2S` I075; SET-027, OVL-043, OVL-044

### HUB-020 Updates page
- **Behaviour:** Shows "Holm {version}", the check box "Check for updates automatically" (`CheckForUpdatesAutomatically`, on, acts at once), a status line, "Check for updates" ("Checking…" while it runs) and, if there is a newer release, "Version {0} is ready to download" and the update button ("Updating…" while it runs). All texts: UPD-002, UPD-006.
- **Edge cases:** Buttons are disabled while checking or installing. A failed check, manual or automatic, says "Couldn't check for updates. Please try again." on the page; it never pops up (UPD-001). If GitHub limits the requests, the text says so (UPD-002). An update does not start while a transfer, card or share view is active: "Finish or dismiss the current activity, then try again." If this copy cannot replace itself, the update is still announced, but the button is disabled, the reason stands below the status line, and a link leads to the release page.
- **Platform:** Windows: "Update to {0} and restart". Linux: "Get {0}" opens the release page and is never disabled for that reason.
- **Acceptance:**
  - Given no newer release, when Check for updates is clicked, then "You're up to date · {version}" shows.
  - Given a Windows copy that cannot replace itself and a newer release, then the button is disabled, the reason is visible without pointing at anything, and the release page can be opened from here.
- **Old behaviour:** There was no link to the release page in that case, although one reason sent the user there; the reasons were always in English. A limit from GitHub gave the general error text.
- **Status:** `keep, fix` (link and translated reason)
- **Source:** `analysis/hub.md HUB-020`; `P2S-015`; `P2S` T237, T238; `P2C` C164; UPD-001, UPD-002, UPD-006, UPD-010; `SettingsTests.Automatic_update_preference_defaults_on_and_round_trips`

### HUB-021 Pages of other areas
- **Behaviour:** Chat (CHT), Add a friend and Profile (FRD), the account card below Profile (ACC), Authenticator (TLB), Start page (OVL) and Design (DSN) are pages of the hub with the place and title given in the navigation tree. The Holm account has no sidebar entry of its own. 4 s after the very first start the hub opens once by itself on Profile to offer an account.
- **Edge cases:** The offer never repeats (`AccountOffered`) and is skipped when signed in or when the build has no account service. "Not now" on that first offer closes the hub.
- **Platform:** both.
- **Acceptance:** Given a fresh installation, when 4 s have passed, then the hub opens on Profile; given a restart, then it does not.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-021`; ACC-001, ACC-002; `P2C` C235; `P2T` S-125, S-126

### HUB-022 Wi-Fi page
- **Behaviour:** A speed test (Start / Stop / Again) with ping, download and upload, and the details of the connection. A click on a value copies it and shows "Copied" for 1.5 s. Details are defined in NTF-025 and NTF-026.
- **Edge cases:** The test runs only on a click and may use up to 600 MB, which the page says. Leaving the page stops it. Details follow a change of network after 1 s. Without a network: "Not connected to a network."
- **Platform:** both.
- **Acceptance:** Given a running test, when another page is opened or the hub closes, then the test and its traffic stop.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-022`; NTF-025, NTF-026; `P2C` C184, C202; `P2S` T069 to T071

### HUB-023 Color picker page
- **Behaviour:** "Pick a color" hides the hub, freezes the screen, and the next click copies the pixel's hex code; the hub comes back and shows the colour (56 px swatch), its code and "Copied to the clipboard". Before the first pick it shows "–" and "The hex code goes on the clipboard."; below stands "Pick a color from the screen (Esc cancels)". The last colour of this run shows when the page is opened again. The picker itself: TLA-021.
- **Edge cases:** Esc or a right click cancels; the arrow keys move one pixel, with Shift ten; Enter picks. After cancelling, the hub comes back too. If the clipboard was busy, the page says so (TLA-021). The QR scan on the Authenticator page hides the hub the same way (TLB-012).
- **Platform:** both.
- **Acceptance:** Given the page is open, when a pixel is picked, then its hex code is on the clipboard and the hub is in front; given Esc instead, then the clipboard is unchanged and the hub is back.
- **Old behaviour:** The page said "Copied to the clipboard" even when the clipboard was busy.
- **Status:** `keep, fix` (true message; same fix as TLA-021)
- **Source:** `analysis/hub.md HUB-023`; TLA-021; `P2C` C302; `P2S` T061

### HUB-024 Achievements: list and counting
- **Behaviour:** 22 achievements (table *Achievements*), each unlocked when its counter reaches its goal. An unlocked one stays unlocked even if the counter falls. A day counts for the streak when Holm starts **or the notch is opened** on it; the night owl needs one of the two between 02:00 and 03:59 local time.
- **Edge cases:** Several uses on one day count once. A missed day starts the streak at 1. One jump can unlock several. Fix, question (2): a counter that is already at its goal, for example after a sync or when a new version adds an achievement, unlocks at the next start, quietly. Self-tests and test runs count nothing. A damaged progress file is kept as a copy and the user is told (SET-017). Progress of old Holm is taken over.
- **Platform:** both.
- **Acceptance:**
  - Given a streak of 6 with yesterday as its last day and Holm running without a restart, when the notch is opened today, then `streak-7` unlocks.
  - Given Holm has run since the evening, when the notch is opened at 02:30, then `night-owl` unlocks; at 04:00 it does not.
  - Given 5 friends and one is removed, then `friends-5` stays unlocked.
- **Old behaviour:** 2.10.1 counts days and the night owl only when Holm starts, so a week without a restart is one day. Up to 1.12.11 every opening of the notch counted as well; this was lost in the move to Avalonia. A counter already past its goal unlocked only when it changed again. A damaged progress file was copied, but the user was not told.
- **Status:** `restore?` (streak and night owl count use, not only starts; a counter at its goal unlocks at the next start)
- **Source:** `analysis/hub.md HUB-024`, its *Compatibility contract* and *Unknowns*; `P2C` C147; `P2S` T291; old code `git v1.12.11:WinNotch/MainWindow.xaml.cs:429`; `VerityTests.Finding_her_unlocks_one_achievement_once`; removed tests of v1.12.11: `AchievementTests` (`Days_in_a_row_count_up_and_start_over_after_a_gap`, `The_night_owl_is_awake_between_2_and_4`, `One_jump_can_unlock_several`, `An_unlocked_achievement_stays_when_the_counter_drops`, `Progress_survives_a_restart_and_a_damaged_file_starts_over`)

### HUB-025 Achievements: card, page, sharing, sync
- **Behaviour:** An unlock shows a card in the notch for 8 s: "Achievement unlocked", "{title} · {description}", with *Show* (opens the page) and *OK*. Several at once: "{0} achievements unlocked", naming the first. If the notch is busy, a 5 s line shows the same heading and only the title instead. `AchievementPopups` (on) switches both off. The page shows "{0} of {1} unlocked" with a bar, then one tile each: unlocked first (newest first, "Unlocked " and the date as day, short month, year), then those closest to their goal (bar and "{value}/{goal}"). Tiles are 203 wide and wrap. Friends see only the number, as a gold mark beside the name on Active now (hint "{0} has {1} achievements"; none at 0).
- **Edge cases:**
  - Below the count the page says "Your friends see how many you have."; with all 22 unlocked "You have them all."; with *Share my activity* off it does not claim that friends see it.
  - Unlocked while the notch is open: the card waits until it closes; several such unlocks are shown together, none is dropped.
  - A streak or night owl reached at start shows its card once the notch is ready (whether old Holm really showed it could not be settled by reading).
  - Over a fullscreen app or with the notch hidden, no card shows; the page has it.
  - Unlocks found at start (friends or a picture already there) and those that arrive from the account are quiet. Verity cheers for an unlock even with the cards off.
  - An open page updates when something unlocks.
  - Account: the higher counter, the earlier unlock and the later streak day win (ACC-014). A streak broken here can therefore come back from another computer.
- **Platform:** both.
- **Acceptance:**
  - Given the notch is open, when two achievements unlock one after the other, then after closing one card names "2 achievements unlocked".
  - Given 22 of 22, then "You have them all." shows.
  - Given *Share my activity* is off, then friends get no number and the page does not say they do.
- **Old behaviour:** Only the last unlock made in the open notch was announced; the page said "Your friends see…" even with sharing off; it did not update while open.
- **Status:** `keep, fix` (nothing dropped, no false statement, live page)
- **Source:** `analysis/hub.md HUB-025`; `P2S-019`; `P2S` T012, T013, T019, T073; `P2C` C147, C148; `P2T` S-092; ACC-014; `AccountSyncTests.Achievements_keep_the_most_progress_and_the_first_unlock`

### HUB-026 Your activity for friends
- **Behaviour:** With `ShareActivity` (on), friends see the one thing that says most, in this order: streaming to viewers ("Streaming their screen", in 2.10.1 also to whom; whether names are shown is decided with CAL-010); in a call (the app's name); a game; playing music (title, artist or player); a running timer ("On a timer", "{time} left"). It is sent only inside the question and answer "are you there?" between friends. Limits and format: FRD-014.
- **Edge cases:** A game is a fullscreen program in front, on the display the notch is on, that is neither a browser nor one of the known video players (`vlc`, `mpc-hc`, `mpc-hc64`, `mpc-be`, `mpc-be64`, `PotPlayerMini`, `PotPlayerMini64`, `wmplayer`, `Video.UI`, `mpv`, `Netflix`, `ApplicationFrameHost`, `totem`, `celluloid`, `smplayer`); it shows under its program name with a capital first letter. Paused music and paused timers do not count. "In a call" means a call in another app and needs the switch "Calls"; Holm's own calls with a friend are not named as one. The start time stays while the activity stays the same. The fixed words are in the sender's language.
- **Platform:** both; games depend on finding the window in front, calls on the microphone.
- **Acceptance:**
  - Given music plays and a call starts, then friends see the call.
  - Given a fullscreen video player, then friends do not see a game.
  - Given sharing is off, then friends see only that the user is online.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-026`; FRD-014; `P2C` C143, C150; `P2S` T076, T077; `P2T` S-093

### HUB-027 Active now page
- **Behaviour:** On top, what friends see of the user: "Friends see: …"; "Friends see you as online" / "Friends can see music, games, calls, timers and streams."; or "You don't share your activity" / "Enable Share my activity in Settings › Friends." Below, each sorted by name and with its count ("Active now — {0}", "Online — {0}", "Offline — {0}"; an empty group is left out): "Active now" cards (300 wide; face with a green dot, name, badge, achievements, status, and on a strip in the activity's colour what it is in capitals ("Listening to", "In a call", "Playing", "On a timer", "Live"), title, detail and "for 12 min"; buttons *Message*, *Wave*, *Stream to* with the hint "Invite {0} to watch your screen"), then the "Online" and "Offline" lists (offline dimmed) with a round message button. Without a status it says "Online" or "Offline". Friends are asked when the page opens and while it is open; times advance every minute.
- **Edge cases:** No friends: "No friends yet" / "Exchange invite codes to see friends here." with *Add a friend*. Nobody online: "Refreshes every few minutes." *Stream to* is missing for a friend who is streaming. With Beam off nobody is asked. A friend whose Holm keeps running never flips to Offline while the page is open, and all friends are asked, not only the first 30 (FRD-013). Unknown activities from newer versions are ignored. Times: "just now", "for {0} min", "for {0} h {1} min"; none if the start is unknown or in the future.
- **Platform:** both.
- **Acceptance:**
  - Given a friend has listened to music for 12 minutes, then the card shows the title and "for 12 min".
  - Given the page stays open for 10 minutes and a friend's Holm runs quietly, then the friend stays under Online.
  - Given the page is closed, then it asks nobody any more.
- **Old behaviour:** Asked every 3 min although a friend counts as online for only 2, so entries flipped to Offline in between; only the first 30 friends were asked.
- **Status:** `keep, fix` (no flipping; everybody is asked)
- **Source:** `analysis/hub.md HUB-027`; FRD-013, FRD-015; `P2C` C139, C143; `P2S` T014 to T018, T020, T029, I078; `P2T` T-050

### HUB-028 Waves
- **Behaviour:** *Wave* greets a friend. The friend's notch shows "{0} waves at you" / "Just saying hi" with *Wave back* and *OK* for 12 s, or a 4 s line when busy. The sender sees "You waved at {0}". `Waves` (on) switches incoming ones off.
- **Edge cases:** Once in 30 s per friend and 20 in an hour; too early shows "You just waved at {0}" / "again in {0} s". If a wave could not be delivered, the user is told and may try again at once. Waves older than 120 s or from strangers do not show. A clock that was set back does not block waving. Nothing shows over a fullscreen app or with the notch hidden.
- **Platform:** both.
- **Acceptance:** Given a wave 10 s ago, when *Wave* is clicked again, then nothing is sent and the wait of 20 s shows. Given no connection, when *Wave* is clicked, then the user reads that it was not delivered.
- **Old behaviour:** "You waved at {0}" showed even when nothing was sent.
- **Status:** `keep, fix` (no success shown for an undelivered wave; same fix as FRD-017)
- **Source:** `analysis/hub.md HUB-028`; FRD-017 (same feature; limits and note); `P2C` C109; `P2S` T074, T075; `P2T` S-098; `WaveTests`

### HUB-029 Other windows
- **Behaviour:** Besides the hub there are: the shortcut dialog (HUB-013), the fullscreen colour picker (TLA-021) and QR selection (TLB-012), the call window, the stream viewer and the "Holm LIVE" badge (CAL), and the system's file pickers for profile picture, design, authenticator import, chat and Beam files, and the AI app.
- **Edge cases:** No settings page opens a system message box.
- **Platform:** both.
- **Acceptance:** Given a call or a watched stream runs in its own window, when the hub closes, then that window stays open.
- **Status:** `keep`
- **Source:** `analysis/hub.md HUB-029`; `P2T` T-050

### HUB-030 Hub by keyboard and with a screen reader
- **Behaviour:** Everything in the hub can be reached and used without a mouse: Tab and Shift+Tab move through sidebar, header buttons, page and footer; Space or Enter acts; the focused element is visibly marked. A screen reader hears a name for each of them, for switches also whether they are on, for sidebar entries the badge count and which page is open.
- **Edge cases:** Buttons that show only an icon are named at least by their hint. An open question or the lock screen keeps the focus inside itself. Also covered: row buttons, design tiles, colour dots, chat bubbles, start page rows. The notch itself: OVL-051; the usage rings already have names (AI-021).
- **Platform:** both (Narrator on Windows, Orca on Linux).
- **Acceptance:**
  - Given the hub is open, when Tab is pressed repeatedly, then every sidebar entry is reached, and Enter opens it.
  - Given a screen reader and the focus on "Animations", then it says the name and "on" or "off"; after Space it says the new state.
  - Given a question is open, when Tab is pressed, then the focus stays among its buttons.
- **Old behaviour:** Release 1.12.5 had this. Since the move to Avalonia the sidebar, back, maximize and close buttons cannot take the focus, and only the switches have a name, without saying whether they are on. Not tried with a real screen reader.
- **Status:** `restore?`
- **Source:** `P2C-006` (C199), `P2S-012`; `analysis/hub.md HUB-005`; old code `git v1.12.11:WinNotch/SettingsWindow.cs:347-367, 521`

## Navigation tree

Sidebar order from top to bottom. "Draft" and "at once" are the two rules of HUB-006. Nothing in the sidebar is hidden by system or state.

| Group | Page key | Title | Subtitle | Rule | Feature |
| --- | --- | --- | --- | --- | --- |
| (brand) | | Holm, version and island | | moves the window | HUB-002, HUB-003 |
| (own card) | `profile` | own name and status | hint "Edit your profile" | opens Profile | HUB-004 |
| Friends | `activity` | Active now | | at once | HUB-027 |
| | `chat` | Chat (badge: unread) | Messages with your friends, sealed so only you two can read them | at once | CHT |
| | `achievements` | Achievements | | read only | HUB-025 |
| | `add` | Add a friend (badge: requests) | Share your invite code, or type in a friend's | at once | FRD |
| Tools | `totp` | Authenticator | Two-factor codes, screen QR scanner and backup import | at once | TLB |
| | `network` | Wi-Fi | Speed test and connection details | at once | HUB-022 |
| | `color` | Color picker | Pick a color from the screen and copy its hex code | at once | HUB-023 |
| Settings | `profile` | Profile, account card below | How your friends see you | draft; account at once | FRD-016, ACC-001 |
| | `language` | Language | The language Holm speaks. | at once, after a restart | HUB-019 |
| | `general` | General | | draft | HUB-011 |
| | `winter` | Winter | Choose winter effects for any design. | draft | HUB-014 |
| | `popouts` | Pop-outs | | draft | HUB-015 |
| | `privacy` | Calls and privacy | | draft | HUB-016 |
| | `beam` | Beam | Share with friends, nearby devices or your phone. | draft | HUB-017 |
| | `friends` | Friends | | draft | HUB-017 |
| | `weather` | Weather | | draft | HUB-017 |
| | `start` | Start page | Arrange sections and tools. | at once | OVL-034, HUB-018 |
| | `design` | Design | Theme and accent colour. | at once, after a restart | DSN-002, DSN-004 |
| | `lock` | Settings lock | Protect Holm Settings with a password | at once | HUB-010 |
| | `updates` | Updates | | at once | HUB-020 |

## Switches

Every switch of the settings pages, in order, as of 2.10.1. Setting names as in `settings.json`. "Synced" = travels with the account.

| Page | Label | Setting (default) | Synced | Help text | Hidden when |
| --- | --- | --- | --- | --- | --- |
| General | Animations | `Animations` (on) | yes | | |
| | Bouncy motion | `Bounce` (on) | yes | Adjust the bounce under Customize › Bounce. | |
| | shi lwk jelly | `Jelly` (off) | no | Adds a jelly wobble. | `jelly` was not typed in this window; 2.10.1 hides it even while jelly is on (fix in HUB-012) |
| | Verity | `ShowVerity` (off) | yes | Click to pet, drag to throw, right-click to feed. | |
| | Verity in the closed notch | `VerityInClosedNotch` (off) | yes | | |
| | Equalizer follows the music | `ReactiveEqualizer` (on) | yes | Reads volume without recording audio. | |
| | Synced lyrics | `Lyrics` (off) | yes | Shows time-synced lyrics in the open player when available. Sends the current track title and artist to lrclib.net. | |
| | Drag notch position; button "Reset Position" | `Draggable` (off); the button empties `NotchPosition` | yes; position no | Drag the top edge left or right. | |
| | Minimize when idle | `MiniIdle` (off) | yes | | |
| | AI usage rings | `AiRings` (on) | yes | Requires AI usage on the Start page. | |
| | Start with Windows / Start at sign-in | none: the system's own entry (off) | no | | |
| | Keyboard shortcut opens and closes the notch; button "Change…" | `HotKey` (on); the button sets `HotKeyCombo` ("Ctrl+H") | yes; combination no | Press {0} anywhere to open or close the notch. Reserves {0} across all apps. | |
| | Hide the notch | `HideNotch` (off) | no | Hides the notch and its pop-outs until you press {0}. | |
| | Minimize over browser tabs | `HideOverBrowsers` (off) | yes | Keeps tabs clickable in maximized browsers. | |
| Winter | Falling snow | `WinterFeatures`, value 1 (on) | no | Snow drifts inside Settings and the expanded notch, including during playback. | |
| | Snow along the bottom | value 2 (on) | no | A thin layer of snow along the bottom of Settings and the open notch. | |
| | Match local weather | value 4 (on) | no | Adjust falling snow to the weather Holm already shows. | |
| | Warm string lights | value 8 (on) | no | Steady amber lights along the top edges of Settings and the open notch. | |
| | Santa hat | `WinterSidebarHat` (on) | no | Put a red Santa hat on the Holm icon in the sidebar. | |
| | Verity's Santa hat | value 32 (on) | no | Put a Santa hat on Verity when Verity is enabled. | |
| | Verity's paw prints | value 64 (on) | no | Verity leaves little tracks when animations are enabled. | |
| | Verity's snowball | value 128 (on) | no | Pet Verity to toss a tiny snowball when animations are enabled. | |
| | Winter village | value 256 (on) | no | Light up a row of tiny houses below the clock. | |
| | New Year's countdown | value 512 (on) | no | Count down to local midnight on December 31. | |
| | Midnight sparkle | value 1024 (on) | no | Show a short sparkle at the start of January 1. | |
| | Christmas Eve sleigh | value 2048 (on) | no | A sleigh crosses the first time you open the notch on December 24. | |
| | Winter music colors | value 4096 (on) | no | Blend the album art's accent with an icy tint. | |
| | Frosted progress bar | value 8192 (on) | no | Add a rim of frost to the expanded player's seek bar. | |
| | Beam transfer ribbon | value 16384 (on) | no | Turn the Beam transfer progress bar into a festive ribbon. | |
| | Timer candle | value 32768 (on) | no | Show a small candle on Holm timers and Focumon focus sessions. | |
| Pop-outs | Mute pop-outs | `MutePopOuts` (off) | no | Unread counts stay visible. | |
| | Downloads | `Downloads` (on) | yes | | |
| | Screenshots | `Screenshots` (on) | yes | | |
| | Copy text from screenshots | `ScreenshotText` (on) | yes | Uses Windows OCR. / Requires Tesseract. | |
| | Caps Lock hint | `CapsLock` (on) | yes | | |
| | All notifications in the notch | `AllNotifications` (off) | yes | Use Do Not Disturb to hide duplicate system banners. | |
| | Teams notifications | `TeamsPopups` (on) | yes | Requires all notifications. Off mutes Microsoft Teams in the notch. | |
| | Spotify notifications | `SpotifyPopups` (off) | yes | Requires all notifications. Off by default so track changes don't pop out. | |
| | Messages in closed notch | `ClosedNotchMessages` (on) | yes | Show unread messenger badges on the closed notch. Off shows them only when open. | |
| | Volume and media only in the notch | `NotchOnlyPopups` (off) | yes | Replaces the system volume and media pop-ups. | Linux without an X display |
| | Low disk space warning | `DiskWarning` (on) | yes | | |
| | USB drives | `UsbDrives` (on) | yes | Open or eject a connected drive. | |
| | Internet connection lost | `Connectivity` (on) | yes | | |
| Calls and privacy | Calls | `Calls` (on) | yes | Shows call duration and a mute button. | |
| | Pause music during calls | `PauseForCalls` (on) | yes | Resumes playback after the call. | |
| | Microphone and camera dot | `Privacy` (on) | yes | Lights up while either sensor is in use. | |
| | Dictation with Handy | `Dictation` (off) | yes | Shows when Handy listens. Works offline. | |
| | VPN indicator | `Vpn` (on) | yes | | |
| | Record clipboard history | `ClipboardHistory` (on) | yes | Stores 20 recent items. Switching off clears them. | |
| | Clear copied passwords after 30 s | `ClearPasswords` (on) | yes | Private clipboard entries are skipped. Pictures stay in temp storage until cleared or Holm restarts. | |
| | Authenticator (2FA) | `Totp` (on) | yes | 2FA codes in the open notch and clipboard offer for copied 2FA keys. Stored encrypted on this computer. | |
| Beam | Beam (drop files on the notch) | `Beam` (on; stored as `AirDrop`) | yes | Enables friends and chat. Checks the clipboard for codes only, without saving or sending its contents. | |
| | Beam in the tool bar | entry in the list `HomeHiddenTools` (shown) | yes | | |
| | Send folders as ZIP | `SendFolders` (on) | yes | | |
| | Send later when a friend is offline | `SendLater` (on) | yes | | |
| | Beamed text goes to the clipboard | `BeamText` (on) | yes | Off, received text is saved as a file in Downloads. | |
| Friends | Share my activity | `ShareActivity` (on) | yes | Shares music, games, calls and timers with friends. | |
| | Chat pop-outs | `ChatPopups` (on) | yes | | |
| | Load GIFs by themselves (new, CHT-022) | in `holm3.json` (on) | no | Loading a friend's GIF shows your internet address to GIPHY or Tenor. Off, it loads when you click it. | |
| | Waves from friends | `Waves` (on) | yes | | |
| | Achievement pop-outs | `AchievementPopups` (on) | yes | | |
| Weather | Set up weather using approximate location | `WeatherAutoLocation` (on) | yes | If no city is set, sends rounded coordinates to Open-Meteo once. (2.10.1; corrected with TLB-006) | the system offers no location service (neither Windows nor Linux in 2.10.1) |
| | Sky colours | `SkyColors` (on) | yes | Matches the time and weather when music is idle. | |
| Start page | Media controls | `MediaControls` (on) | yes | | |
| | Show Focumon | `Focumon` (on) | yes | Requires the Focumon browser extension. | |
| | AI usage | `AiUsage` (on) | yes | Limits and recent activity for supported AI tools. | |
| | Calculator keypad | `CalculatorKeypad` (off) | yes | The calculator as a keypad, as on a phone: a big number over round keys, × before +, and = again repeats the last step. Off, you type the sum. | |
| | Scientific calculator | `CalculatorScientific` (off) | yes | More keys in the calculator: √, x², xʸ, 1/x, π, brackets, sin, cos, tan (in radians), ln, log and n!. | |
| Updates | Check for updates automatically | `CheckForUpdatesAutomatically` (on) | yes | Checks at startup and every two hours. You choose when to install. (hint) | |

"Set up weather using approximate location" shows on both systems in 2.10.1. In the classic layout each row starts with a white icon on a 30 px tile in the colour of its page: General `636366`, Winter `266880`, Pop-outs `FF9F0A`, Calls and privacy `34C759`, Beam `0A84FF`, Friends `FF375F`, Weather `32ADE6`; the instrument layout has no row icons.

Icon of each row, in the order of the table, as code points of the icon font (DSN-040):

- **General** (page `E713`): Animations and Bouncy motion `E945`; shi lwk jelly, Verity and Verity in the closed notch `E76E`; Equalizer `E8D6`; Synced lyrics `EC4F`; Drag notch position `E7C2`; Minimize when idle `E921`; AI usage rings: the drawn speedometer of the AI tool (AI-016); Start with Windows / at sign-in `E7E8`; Keyboard shortcut `E765`; Hide the notch `E8F8`; Minimize over browser tabs `E774`.
- **Winter** (page: a drawn snowflake): Falling snow and Snow along the bottom `E708`; Match local weather `E706`; Warm string lights, Santa hat, Verity's Santa hat, Winter village, Midnight sparkle and Christmas Eve sleigh `E734`; Verity's paw prints and snowball `E76E`; New Year's countdown and Timer candle `E916`; Winter music colors `E790`; Frosted progress bar `E8D6`; Beam transfer ribbon `E724`.
- **Pop-outs** (page `EA8F`): Mute pop-outs and Teams `E74F`; Downloads `E896`; Screenshots `E722`; Copy text from screenshots `E8D2`; Caps Lock hint `E765`; All notifications `E7E7`; Spotify `E8D6`; Messages in closed notch `E8BD`; Volume and media only in the notch `E995`; Low disk space `EDA2`; USB drives `E88E`; Internet connection lost `E701`.
- **Calls and privacy** (page `E72E`): Calls `E717`; Pause music during calls `E769`; Microphone and camera dot and Dictation `E720`; VPN indicator `E72E`; Record clipboard history `E77F`; Clear copied passwords and Authenticator `E8D7`.
- **Beam** (page `E724`): Beam and Beam in the tool bar `E724`; Send folders as ZIP `E8B7`; Send later `E823`.
- **Friends** (page `E716`): Share my activity and Waves `E716`; Chat pop-outs `E8BD`; Achievement pop-outs `E734`.
- **Weather** (page `E706`): approximate location `E81D`; Sky colours `E790`.
- **Start page** (page `E8A9`): Media controls `E8D6`; Show Focumon `E7FC`; AI usage: the drawn speedometer; both calculator rows `E8EF`.
- The other pages: Language `E774`, Design `E790`, Settings lock `E72E`, Updates `E896`, Authenticator `E8D7`, Wi-Fi `E701`, Color picker `EF3C`.

The value 16 of `WinterFeatures` is retired and ignored. The complete list of synced settings is owned by ACC-011 and `settings.md`.

## Achievements

| Id | Title | Description | Counter | Goal |
| --- | --- | --- | --- | --- |
| `friend-1` | Better together | Add your first friend | `friends` | 1 |
| `friends-5` | Squad | Have five friends | `friends` | 5 |
| `beam-1` | Beam me up | Send your first file | `files-sent` | 1 |
| `beam-25` | Courier | Send 25 files | `files-sent` | 25 |
| `beam-gb` | Heavy lifter | Send 1 GB in total | `mb-sent` | 1024 |
| `chat-1` | Say hi | Send your first chat message | `messages` | 1 |
| `chat-100` | Chatterbox | Send 100 chat messages | `messages` | 100 |
| `wave-1` | Hello there | Wave at a friend | `waves` | 1 |
| `stream-1` | Going live | Stream your screen to a friend | `streams` | 1 |
| `stream-60` | Broadcaster | Stream for an hour in total | `stream-minutes` | 60 |
| `watch-1` | Front row | Watch a friend's stream | `watched` | 1 |
| `timer-10` | On the clock | Finish 10 timers | `timers` | 10 |
| `reminder-10` | Never forget | Have 10 reminders ring on time | `reminders` | 10 |
| `notes-1` | Note to self | Write a note in the notch | `notes` | 1 |
| `shots-25` | Snap happy | Take 25 screenshots | `screenshots` | 25 |
| `color-10` | Color nerd | Pick 10 colors from the screen | `colors` | 10 |
| `songs-100` | Soundtrack | Play 100 songs | `songs` | 100 |
| `profile` | That's me | Give yourself a profile picture | `profile-picture` | 1 |
| `night-owl` | Night owl | Use Holm between 2 and 4 at night | `night` | 1 |
| `streak-7` | Regular | Use Holm 7 days in a row | `streak` | 7 |
| `streak-30` | Part of the furniture | Use Holm 30 days in a row | `streak` | 30 |
| `verity` | Verity | Invite Verity into your notch on Settings › General | `verity` | 1 |

Colours on card and tile: friends `FF375F`; `beam-…` `0A84FF`; chat and wave `30D158`; stream and watch `FF453A`; timer, reminder and notes `FF9F0A`; screenshots and colours `32ADE6`; songs, profile and night owl `5E5CE6`; streak and Verity `FFC43D`.

Icons, as code points of the icon font: `friend-1` `E8FA`, `friends-5` `E716`, `beam-1` `E724`, `beam-25` `E7B8`, `beam-gb` `EDA2`, `chat-1` `E8BD`, `chat-100` `E8F2`, `wave-1` `E76E`, `stream-1` `E714`, `stream-60` `E93E`, `watch-1` `E7B3`, `timer-10` `E916`, `reminder-10` `EA8F`, `notes-1` `E70B`, `shots-25` `E722`, `color-10` `E790`, `songs-100` `E8D6`, `profile` `E77B`, `night-owl` `E708`, `streak-7` `E787`, `streak-30` `E734`, `verity` `E76E`.

How the counters move:

| Counter | Rule |
| --- | --- |
| `friends` | the current number of friends, at start and on every change; can fall |
| `files-sent`, `mb-sent` | after a transfer that arrived: number of items (a folder is one), and whole MiB per transfer (under 1 MiB adds nothing; a folder counts with the size of its ZIP) |
| `messages` | when sending starts, per message part, also GIFs and groups; failed ones count, a second try does not |
| `waves` | 2.10.1: every wave the waiting time allows, delivered or not; with the fix of HUB-028 only a delivered one |
| `streams`, `stream-minutes` | a stream starts, even before anyone watches; whole minutes of each stream |
| `watched` | the first picture of a friend's stream arrives |
| `timers`, `reminders` | a timer runs out; a reminder falls due |
| `screenshots` | only when the screenshot card shows |
| `colors` | each colour picked with the tool, not the accent picker on the Design page |
| `songs` | the track changes while playing, and has a title |
| `notes` | the first note that is not empty, once |
| `profile-picture`, `verity` | set to 1 when a picture is saved or already there at start; when Verity is switched on |
| `streak`, `night` | see HUB-024 |

## Cross-area behaviour

- A switch changed on another computer takes effect here after the sync (ACC-012, `P2T-001`), but starts no program and opens no system page by itself: HUB-015, HUB-016. An open hub shows the new values and keeps drafts: HUB-006.
- `Messages`, `MutedApps`, quiet hours, `Ai`, `Weather`, `SleepTimer` and the clock options have no switch in the hub, only in the notch's menus (NTF-008, NTF-011, AI-015, TLB-006, MED-024, TLA-011). `BeamText` had none in 2.10.1; the Beam page now has one (BEA-018 a).
- Showing the Authenticator or Beam tool on the Start page also switches that feature on (OVL-034); the hub's own row must follow: HUB-006.
- Applying a new profile name restarts nearby discovery, so computers nearby see the device again (FRD-016, BEA-008, seam 6 of `P2F`).
- A person without a picture shows initials on a colour made from the name, in the own card and on Active now (`P2F-001`, FRD-016).
- Beam off ends sharing, friends, chat and calls together (BEA-001): HUB-017, HUB-027.
- Achievement cards and waves ignore quiet hours and *Mute pop-outs*; over a fullscreen app or with the notch hidden they do not show (NTF-010, NTF-011, OVL-022).
- Files, chats, streams, timers, reminders, notes, screenshots, colours, songs and Verity feed the achievements (BEA-025, CHT, CAL-010, TLA, TLB-008, MED, DSN-016): HUB-024.
- SET-012 describes the same lock and leaves the two open points (wait after a restart, "current password" fields) to the owner decision HUB-010 (1).
- While the hub is locked, chat messages do not count as read (CHT): HUB-010.
- All texts of the window go through translation (OVL-044). Always English in 2.10.1: "Discard", "Too many attempts. Try again in {n}s.", the title "Chat", the achievement's title on its card, "Checking GitHub for a new release…", the reasons in HUB-020, labels on the Wi-Fi page, "Name", "Status" and the example "e.g. 🎧 in focus, back at 3" on Profile, "left" behind a timer, "to" before the names of viewers, "Playing" and "Live" on the Active now cards.
- Described twice, one implementation: HUB-013 = OVL-039, HUB-022 = NTF-025 and NTF-026, HUB-023 = TLA-021, HUB-026 = FRD-014, HUB-027 = FRD-015, HUB-028 = FRD-017, HUB-006 = SET-009, SET-010 and ACC-024, HUB-012 = DSN-032, HUB-014 = DSN-025, HUB-015 and HUB-016 = ACC-025 for synced switches, HUB-019 = OVL-043, HUB-020 = UPD-002, HUB-003 = UPD-014.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| HUB-002 | Should the Holm window open where and as large as you left it? | (a) yes, remember size and position on this computer; (b) always centred at the standard size, as before | (b), as before; (a) is a small addition if you want it |
| HUB-002 (2) | On a screen narrower than the window, make the window fit? | (a) yes; (b) leave, part of it is off the screen | (a) |
| HUB-005 | A right or middle click also flipped a switch. Correct this and the two small back-button faults? | (a) yes, left click only; (b) leave | (a) |
| HUB-006 (1) | Some pages wait for *Apply*, others act at once. One way for all? | (a) keep both, as before; (b) everything at once, no Apply; (c) everything with Apply | (a), because it changes nothing you know; (b) is simpler to use and to build |
| HUB-006 (2) | The account brings new settings while you have unapplied changes in the window. What happens to yours? | (a) they stay until you apply or discard them; (b) they are thrown away, as before | (a), nothing is lost silently |
| HUB-006 (3) | A switch changed elsewhere (start page, notch menu) looked like your own unapplied change, and Apply undid it; a switch that failed said nothing. Correct both? | (a) yes; (b) leave | (a) |
| HUB-007 | If two questions come at the same time, show them one after the other? | (a) yes; (b) the second replaces the first, as before | (a) |
| HUB-010 (1) | From the 5th wrong password on, each try has to wait longer. How far should this wait reach? | (a) also over a restart and in the "current password" fields; (b) only in the lock itself | (a), one rule for every place that asks for the password |
| HUB-010 (2) | How much should the lock cover? | (a) only a newly opened window, as before; (b) also lock an open window after a while; (c) also the notch's right-click menu | (a) |
| HUB-011 | Show the current shortcut in the help texts at once, and say so when "Start with Windows" is refused? | (a) yes; (b) leave | (a) |
| HUB-012 | Keep the hidden jelly joke? Decided with DSN-032. | see DSN-032 | as there |
| HUB-014 | 16 switches for winter effects that run one month a year. Keep them all? | (a) keep 16; (b) one switch for all; (c) a few groups | (a), so that nobody's choice is lost |
| HUB-015 | You switch on "All notifications" on one computer. May another computer open its system settings page by itself? | (a) no, only after a click there; (b) yes, as before | (a) |
| HUB-016 | You switch on Dictation on one computer. May another computer start the program Handy by itself? | (a) no, only after a click there; (b) yes, as before | (a) |
| HUB-017 | Correct the help text that says coordinates are sent "once"? Decided with TLB-006. | see TLB-006 | as there |
| HUB-019 | "Restart now" while you have unapplied changes: ask first? | (a) yes; (b) restart at once | (a) |
| HUB-020 | If Holm cannot update itself, offer a link to the download page and the reason in your language? | (a) yes; (b) leave | (a) |
| HUB-023 | Should the colour page stop saying "Copied" when copying failed? (same as TLA-021) | (a) yes; (b) leave | (a) |
| HUB-024 | What counts as "using Holm" for the 7 and 30 days in a row and for the night owl? | (a) starting Holm or opening the notch, as up to 1.12.11; (b) only starting Holm, as in 2.10.1; (c) any day on which Holm runs | (a) |
| HUB-024 (2) | A counter can already be at its goal, for example after a sync. Unlock the achievement at the next start, without a card? | (a) yes; (b) only when it counts again, as before | (a) |
| HUB-025 | Announce every achievement, update the open page, and stop saying friends see the number when sharing is off? | (a) yes; (b) leave | (a) |
| HUB-027 | Keep friends from flipping to "Offline" while their Holm runs, and ask all friends instead of 30? (decided together with FRD-013) | (a) yes; (b) leave | (a) |
| HUB-028 | Say so when a wave could not be delivered, instead of "You waved at …"? (same as FRD-017) | (a) yes; (b) leave | (a) |
| HUB-030 | Make the whole window usable by keyboard and screen reader again, as in 1.12.5? | (a) yes, from the start; (b) later; (c) only the switches, as now | (a), much cheaper at the start than afterwards |

## Not carried over

- A prepared "something happens when the secret word is typed" step for hidden switches: never used by the old app.
- "Finding" Verity by typing her name on General (2.1.0): replaced on purpose by the open switch "Verity"; the old setting that remembered it does not switch her on (`VerityTests.She_waits_until_switched_on_even_with_the_old_setting_saved`).
- The "Instrument look" switch and the menu entries for friends and updates in the notch: replaced by the Design page and by pages of the hub.
- Keeping the hub on top of all windows for a moment after opening (1.12.0): an old Windows workaround; the hub simply comes to the front (HUB-001).
- The usage counter that the website's privacy page places on "Calls and privacy" (`P2F-010`): neither the counter nor the switch exists in the app. The page needs correcting (SRV).
- The details of how the old app cleaned up its memory: only the result counts (HUB-008).
