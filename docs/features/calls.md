# Screen streaming, video call, calls (CAL)

The user can show their screen live to one or more friends and can make a one-to-one video call with a friend. Both start in a friend's chat, are answered in the other person's notch and run end-to-end encrypted. Separately, the notch notices calls in *other* apps (Discord, Teams, a browser and so on): it shows how long they run, offers a mute button for the whole computer, and pauses music meanwhile. "Stream" below always means Holm's screen stream, "call" Holm's own video call, "app call" a call in another app.

Features: 32 (4 new: CAL-029 to CAL-032, from the analysis, the verifications and a check of the changelog). Owner decisions: 26.

**Proposal** marks what differs from 2.10.1; it is built unless the owner says otherwise (`docs/open-decisions.md`). *Old behaviour* then says what 2.10.1 does. A new Holm must stream to and call a 2.10.1, so every time, number and order here counts. The byte layouts (invitation note, encrypted messages, stream and call messages, reconnect secrets) are left out on purpose: whoever builds CAL-006, CAL-008, CAL-011, CAL-019 to CAL-025 and CAL-030 needs them from the design document; until it exists, from the *Compatibility contract* in `analysis/calls.md`.

## Features

### CAL-001 Invite a friend to watch my screen
- **Behaviour:** "Share your screen with {name}" in the chat header, or "Stream to" on an active friend's card, sends an invitation. The notch card shows each step: "Asking {name} to watch… / Sending the invitation", "Waiting for {name}… / Invitation sent · their notch shows Watch", "{name}'s notch is open / Waiting for them to click Watch…" (the invitation has arrived), "You're live / {name} is watching your screen · Stop in the red badge". Every waiting step has *Cancel*. The screen is captured only after the friend clicked *Watch*. Needs `Beam` (default true).
- **Edge cases:**
  - Pop-outs: Beam off: "Turn on Beam to stream". Already watching: "{name} is watching already". Another task card is running: "Busy with another transfer / Try again in a moment". A second click while asking sends nothing.
  - Refused: "{name} can't watch now / They clicked Not now, or are busy", 5 s. No answer: "{name} didn't answer / Error HM-R02 · offline, Holm closed, or the invitation didn't reach them", 10 s. Screen can't be read: "Couldn't read the screen / Error HM-S01 · the screen couldn't be captured", 5 s. Any other failure: "Couldn't stream to {name}" with its code, 10 s. *Cancel*: "Cancelled", 5 s. "You're live" stays 5 s.
  - Asking ends 70 s after the click at the latest; this covers the note, the meeting (at most 60 s after the note) and the friend's answer. Switching Beam off also ends it ("Cancelled").
  - The streamer sends nothing until the friend's answer. *Cancel* only closes the connection; there is no message for it. What the friend then sees: CAL-002.
  - *Cancel* does nothing in the first 600 ms after the user accepted something, so that a double-click on *Accept* doesn't cancel at once (shared with Beam).
  - A friend on Holm older than 1.9 doesn't know streams; the user sees "didn't answer".
- **Platform:** both. The button is always there; where the screen can't be read the user gets HM-S01 (CAL-005).
- **Acceptance:**
  - Given Beam is on and Lena is online, when I invite her and she clicks *Watch*, then my badge says "Lena is watching" and she sees my screen.
  - Given she clicks *Not now*, then I read "Lena can't watch now" and nothing was captured.
  - Given the card waits for Lena, when I click *Cancel*, then the waiting ends and no stream starts.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-001`; `P2C-022`; P2C C144, C339; P2S T223

### CAL-002 Receive a stream invitation
- **Behaviour:** The notch shows "{name} is streaming / Watch their screen?" with *Watch* and *Not now*, without a sound. Holm meets the streamer at once, so they see that the invitation arrived. No answer for 45 s counts as *Not now*, also for the pause of CAL-017.
- **Edge cases:**
  - Holm waits 25 s for the streamer, the card stays 45 s all the same.
  - Nothing shows and nobody is told: the sender is no friend, the invitation is older than 60 s, blocked or repeated, or the friend is in the pause after a decline (CAL-017).
  - Declined automatically: a task card is busy, an update installs, the notch is hidden (full-screen app or by choice), or Beam is off. At most two automatic answers run at a time, each at most 5 s (CAL-014); beyond that the streamer gets none and reads "didn't answer".
  - Only one invitation at a time: a newer one, from anyone, replaces the waiting one, which is declined. That starts no pause.
  - A stream invitation does show during a running Holm call and while streaming or watching another stream.
  - **Proposal:** if the streamer cancels or disappears before the answer, the card goes by itself.
  - **Proposal:** a waiting invitation keeps the card: a file offered meanwhile is declined automatically, as during any other card.
  - The invitation shows in quiet hours and with *Mute pop-outs* on (one common rule for all pop-outs: NTF-028).
  - **Proposal:** switching Beam off while the invitation waits closes the card and declines it, so the streamer is told.
- **Platform:** both.
- **Acceptance:**
  - Given an invitation, when 45 s pass, then the card goes and the streamer reads "can't watch now".
  - Given a full-screen app is in front, when a friend invites me, then no card shows and the streamer is told no.
  - Given an invitation waits, when I switch Beam off, then the card goes and the streamer reads "can't watch now" within a few seconds.
  - Given an invitation waits, when the streamer clicks *Cancel*, then the card goes within a few seconds and no window opens.
- **Old behaviour:** (all from the code, not run) Switching Beam off closed the connection without an answer: the streamer read "Couldn't stream to {name}" with HM-R03 at once, or "didn't answer" if the two hadn't met yet. The card stayed with two dead buttons. After the streamer's *Cancel* the card stayed too, up to 45 s; *Watch* then opened a window that tried to reconnect five times and ended with "Lost connection to {name}'s stream". A file offered while the invitation waited took its card; after 45 s the invitation was declined unseen and the file's card vanished with it.
- **Status:** `keep, fix` (always answer when Beam is switched off; no dead or lost invitation cards)
- **Source:** `analysis/calls.md CAL-002`; P2T T-045; P2S T225; `second-pass-coverage.md` (table of quiet hours, seams)

### CAL-003 LIVE badge and several viewers
- **Behaviour:** While live, a red "● LIVE" badge floats centred over the notch's window, its top 40 units below the notch's top edge, always on top. It says "{name} is watching", "{n} watching" for several (their names in the tooltip), "Waiting for viewers…" or, when nobody is connected and someone is being reconnected, "Reconnecting…", and has *Stop*. More friends can be invited while live; they join the same stream.
- **Edge cases:** At most 16 viewers. **Proposal:** with 16 viewers no further friend can be invited, and the user is told why. When no viewer, invitation or reconnect is left, the stream ends by itself.
- **Platform:** both.
- **Acceptance:**
  - Given two viewers, when one closes their window, then the badge names the other and the stream goes on; when the last leaves, then the stream ends.
  - Given 16 viewers, when I invite a 17th friend, then I read that the stream is full and no invitation goes out.
- **Old behaviour:** The 17th friend's connection was closed without a word, although the streamer read "{name} is watching your screen"; their window tried to reconnect five times and ended with "Lost connection" (from the code, not run).
- **Status:** `keep, fix` (say that the stream is full)
- **Source:** `analysis/calls.md CAL-003`; P2C C146; P2S T280, I098

### CAL-004 Holm's own windows stay out of the stream
- **Behaviour:** Viewers never see the notch, the LIVE badge, or the Holm window with settings and chats. **Proposal:** every other Holm window is kept out as well: the call window, the window of a stream being watched, menus, colour picker, QR selection and shortcut dialog.
- **Edge cases:**
  - Where the system can leave windows out, they are left out while live and visible to other recorders again afterwards. Elsewhere they are painted black in each picture.
  - Black covers the notch's visible shape and a small rim (8 units), not the whole transparent area around it. If leaving out fails for one window, all are painted black.
  - **Proposal:** a window opened while live is hidden from its first picture; a moved window doesn't show for a moment.
- **Platform:** Windows leaves windows out (Windows 10 2004 or newer). Linux can't; there they are painted black.
- **Acceptance:**
  - Given I'm live, when I open a chat, then viewers never see its text, on either system.
  - Given I'm live and in a Holm call, then viewers don't see the call window.
- **Old behaviour:** Fewer windows were kept out.
- **Status:** `decide` (call and viewer window in a stream)
- **Source:** `analysis/calls.md CAL-004`; P2C C144; `second-pass-coverage.md` seam "Own windows kept out of a stream"

### CAL-005 What viewers see: the whole screen
- **Behaviour:** The stream shows the whole monitor the notch is on, with the mouse pointer, scaled down so that the longer side is at most 1280 pixels. Up to about 24 pictures a second.
- **Edge cases:**
  - There is no choice of monitor, window or area, and no sound (CAL-029).
  - A smaller screen is never enlarged. The monitor and its size are fixed when going live; a later change isn't followed.
  - If a picture can't be taken for a moment (lock screen, system password question), it is skipped and the stream goes on. **Proposal:** the viewers get the sign of life every 3 s (CAL-006) meanwhile, so that they stay connected.
  - The pointer shrinks with the picture, but stays readable (a 32-pixel pointer at least 12 pixels). Broken or oversized pointer pictures are skipped.
  - **Proposal:** if the system shows Holm only part of the screen, Holm says so and doesn't stream a black or partial picture.
- **Platform:** What 2.10.1 does:
  - Windows: whole screen. HM-S01 only if no monitor is found.
  - Linux on X11: whole screen. HM-S01 only if no monitor is found or the X server can't be opened a second time.
  - Linux on Wayland (GNOME, KDE, wlroots alike): Holm runs through XWayland and reads the X screen there too. Only windows of X11 programs are in it; the rest is missing or black. The system is not asked, no question shows, HM-S01 doesn't come, and the streamer reads "You're live". The system's screenshot service and `grim` are used for single pictures only (LNX-027), never for a stream.
  - Wayland without XWayland: Holm itself doesn't start.
  - Wayland, first release: Holm stays with XWayland and says **before** sharing that only some windows will be visible. Asking the desktop itself for the screen is the next Linux step (LNX-029).
- **Acceptance:**
  - Given a 2560×1440 screen, then viewers get 1280×720. Given 1024×768, then 1024×768.
  - Given a stream, when the computer is locked for a minute, then the viewer's window doesn't reconnect and the picture goes on after unlocking.
  - Given a Wayland desktop, when I go live, then I read before sharing that only some windows will be visible.
- **Old behaviour:** On Wayland as described, without any hint to the streamer. While no picture could be taken, viewers got no sign of life either: after 20 s they counted the connection as lost, and after about two minutes all five attempts (CAL-008) were used up. The same happens if a system never lets Holm read the X screen (both from the code, not run).
- **Status:** `decide` (Wayland, together with LNX-029; viewers lost during the lock screen)
- **Source:** `analysis/calls.md CAL-005`; `analysis/platform-linux.md LNX-029`; P2C C192, C335; `LinuxScreenGrabberTests`

### CAL-006 The stream adapts to each viewer
- **Behaviour:** Each viewer has at most one picture on the way. A slow viewer skips pictures and gets the newest one when ready; a fast viewer isn't slowed down. The picture quality is shared and follows the slowest viewer: JPEG quality 60 at the start, always between 30 and 75. With each new confirmation it changes by the slowest viewer's time from sending a picture to its confirmation: over 700 ms 10 down, over 400 ms 4 down, under 200 ms 3 up, otherwise unchanged. The time is smoothed: 60 % of the old value and 40 % of the new one.
- **Edge cases:**
  - While the picture doesn't change, nothing is sent but a sign of life, 3 s after the last message to that viewer. It isn't confirmed. A long still screen never counts as a lost viewer.
  - On a fast connection a still screen gets sharper: each confirmation raises the quality, and the same screen goes out again until quality 75 is reached (six pictures from 60). This must stay.
  - A viewer who joins or reconnects gets a picture at once, also of a still screen.
  - Nothing is captured while every viewer is still busy.
  - **Proposal:** a still screen isn't compressed again once its quality has settled, and nothing is captured while no viewer is connected.
  - A picture that is too large to send (1 MiB or more) is skipped and the quality drops to 30.
  - A viewer who hasn't confirmed a picture for 15 s, or to whom one message can't be sent within 15 s, is dropped and reconnected (CAL-008).
  - The viewer speaks first, with *Watch* or *Not now*, also after every reconnect. Any other first message counts as *Not now*. Confirmations are sent only if the viewer offered them and the streamer asked for them.
  - Viewers on Holm older than 1.12 send no confirmations. They still get pictures, the quality stays as it is, and the streamer notices that they left only when sending fails.
- **Platform:** both.
- **Acceptance:**
  - Given a slow and a fast viewer, then the fast one's picture rate is unaffected and the quality follows the slow one.
  - Given a screen that doesn't change for a minute, then the picture reaches quality 75 on a fast connection, after that nothing is compressed, the viewer stays connected, and the next change shows at once.
  - Given a viewer confirms every picture after 800 ms, then the quality goes 60, 50, 40, 30 and stays at 30.
- **Old behaviour:** A still screen was captured and compressed up to 24 times a second, only to find that nothing had changed. Capturing also went on while all viewers were reconnecting.
- **Status:** `keep, fix` (wasted computing on a still screen; nothing changes for the other side)
- **Source:** `analysis/calls.md CAL-006` and *CPU and memory*; P2C C192, C335; P2T T-046; `SharingSecurityHardeningTests.StreamHost_static_screen_then_new_frame_does_not_drop_healthy_viewer`

### CAL-007 Window for watching a stream
- **Behaviour:** A dark window (1100×700, at least 420×280) titled "{name}'s screen" with the friend's face, a red LIVE mark, "{n} fps · {width}×{height}" (every 2 s), *Full screen* and *Stop watching* (tooltips "Full screen (double-click)" and "Stop watching (Esc)"). It opens in the middle of the screen, in front, without a title bar of the system. Double-click (also on the bar) or F11 toggles full screen. Esc leaves full screen, otherwise it stops watching. The bar at the top moves the window (not when maximized or in full screen). The picture keeps its shape.
- **Edge cases:**
  - Before the first picture: "Connecting to {name}…". While reconnecting: the last picture at 45 % and "Connection lost · Reconnecting to {name} (n/5)…".
  - At the end the last picture stays at 25 %, with "{name} stopped streaming", "Lost connection to {name}'s stream" (with an error code) or "Stopped watching {name}'s stream" (CAL-011). The window stays open until the user closes it.
  - Pictures the computer can't draw in time are skipped but still confirmed. Pictures above 2560 pixels on a side or 4,194,304 pixels in all are not shown.
  - Several streams can be watched at once, each in its own window.
  - The window stays open when the Holm window is closed. Switching Beam off doesn't end watching.
  - If the friend couldn't be met at all, the window goes through the same reconnect texts.
- **Platform:** both.
- **Acceptance:**
  - Given I watch, when I press Esc outside full screen, then the window closes and the streamer sees at once that I left.
  - Given the streamer presses *Stop*, then the window says "{name} stopped streaming" and stays open.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-007`; P2C C339; P2S T226, T278, T279, I096, I097

### CAL-008 A dropped stream comes back
- **Behaviour:** After a dropped connection both sides meet again without a new invitation or question. There are at most 5 attempts **in all per stream and viewer**; a successful reconnect doesn't give new ones.
- **Edge cases:**
  - A clean end (*Stop*, window closed) never reconnects.
  - The viewer notices a drop after 20 s of silence at the latest, waits 1 s before each attempt and then up to 12 s for the other side. The streamer starts at once, also waits up to 12 s (15 s in all, with the viewer's *Watch*), and pauses 1 s between attempts.
  - Both sides must use the same attempt number. It counts up over the whole stream and never starts again. A failed attempt uses up its number.
  - So the two only meet if they notice the drop at nearly the same time: if the viewer notices it 11 s or more after the streamer, all five attempts miss each other (calculated from these times, not tried). The new app keeps the times towards old Holms.
  - If the streamer presses *Stop* while a viewer is reconnecting, that viewer isn't reached any more and ends with "Lost connection" after the remaining attempts. If the viewer closes the window while reconnecting, the streamer isn't told and tries on, up to about a minute.
  - Text at the end: "Lost connection to {name}'s stream · Error HM-… · reason".
  - An attempt needs no invitation, so it doesn't count for the pauses of CAL-017.
- **Platform:** both.
- **Acceptance:**
  - Given a running stream, when the network is cut briefly, then the picture returns without a click and the badge said "Reconnecting…".
  - Given a stream that already reconnected twice, when it drops again, then the new and an old Holm meet at attempt 3.
  - Given a sixth drop, then the viewer reads that the connection was lost.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-008`; `analysis/crypto.md CRY-016` with both verifications; P2C C145, C335 (1.9.0 ended the stream after 20 s of silence; since 2.9.0 it reconnects); P2T T-046; `ScreenStreamTests.Unexpected_drop_reports_unclean_ViewerDropped_for_reconnect`, `.ReconnectSecret_is_deterministic_32_bytes_and_unique_per_attempt_and_secret`. The test vectors in `analysis/calls.md` were calculated by the analyst, not produced by old Holm; record real ones in Phase 4.

### CAL-009 Stop streaming
- **Behaviour:** *Stop* in the badge ends the capture at once, tells every viewer, removes the badge and shows "Stream ended" (this also shows when the last viewer has left). **Proposal:** switching Beam off, installing an update and quitting Holm end the stream in the same way.
- **Edge cases:** **Proposal:** a picture being sent is finished first, so that the goodbye still gets through, and one slow viewer doesn't delay the goodbye to the others. A viewer who can't be reached within a few seconds (2.10.1: 2 s) is simply disconnected.
- **Platform:** both.
- **Acceptance:**
  - Given two viewers, when I press *Stop*, then both windows say "{my name} stopped streaming", also if a picture was just on its way.
  - Given I'm live, when I switch Beam off, then the badge goes, nothing more is captured, and viewers read that I stopped.
  - Given I'm live, when I quit Holm, then viewers read that I stopped, without attempts to reconnect.
- **Old behaviour:** Switching Beam off or starting an update did not stop a running stream. Quitting said no goodbye. A *Stop* in the middle of a picture could lose the goodbye, so the viewer tried to reconnect; the viewers were told one after the other, each up to 2 s (from the code, not observed). Quitting while live also lost the streamed minutes of CAL-010.
- **Status:** `decide` (does Beam off end a running stream?)
- **Source:** `analysis/calls.md CAL-009`; P2C C145; P2S T224, I098; `second-pass-coverage.md` seam "Beam off"; `ScreenStreamTests.Host_dispose_ends_stream_cleanly_without_triggering_ViewerDropped`, `.Closing_viewer_sends_End_and_reports_clean_drop`

### CAL-010 A stream shows in activity and achievements
- **Behaviour:** With `ShareActivity` on (default true), friends who look at *Active now* see "Streaming their screen" and since when. **Proposal:** beside it only to how many friends, not to whom. This goes before any other activity. Achievements count going live, whole minutes streamed, and the first picture watched.
- **Edge cases:** Nothing is shared while nobody watches. A stream under one minute adds no minutes. Watching counts once per viewer window.
- **Platform:** both.
- **Acceptance:** Given Lena watches my stream, when another friend opens *Active now*, then they see that I'm streaming to one friend, without Lena's name.
- **Old behaviour:** The detail read "to {names}" ("to" in English in every language), so every friend saw the names of all viewers. An old Holm shows whatever text it gets there.
- **Status:** `decide` (share viewers' names?)
- **Source:** `analysis/calls.md CAL-010`; HUB-024, HUB-026, FRD-014; P2S T077; `second-pass-coverage.md` seams

### CAL-011 Protection from a hostile streamer or viewer
- **Behaviour:** Both sides limit what the other may send. A streamer who sends too much, or something invalid, ends watching for good with "Stopped watching {name}'s stream". A viewer who sends too much is dropped.
- **Edge cases:**
  - A viewer accepts per second at most 45 pictures, 20 other messages (signs of life, the request for receipts, empty and unknown ones together) and 24 MiB; the end, a sign of life and the request for receipts have at most 16 bytes, any message at most 1 MiB. One more ends watching.
  - A streamer accepts per second from each viewer at most 45 messages of at most 16 bytes, of which 15 that nobody asked for (unknown, empty, or a confirmation without a picture waiting for it).
  - Seconds are counted in blocks: a new block starts with the first message after the last one is over.
  - Confirmations nobody asked for don't count for the quality.
  - The size of a picture is read and checked before it is unpacked (limits: CAL-007). A damaged picture is skipped, not an error. Streams and calls carry JPEG only; anything else is skipped.
  - Data that fails decryption counts as a lost connection, not as invalid: the viewer reconnects.
  - The side that drops the other says nothing. A dropped viewer may come back with the attempts of CAL-008; a streamer whose viewer left for good tries in vain.
  - What a viewer can make the streamer do: get the next picture, lower the shared quality for all viewers to 30 at worst by confirming late, and leave. Nothing else: no choice of picture, size or rate, no input, no longer capture.
- **Platform:** both.
- **Acceptance:**
  - Given a streamer sends 25 signs of life within a second, then watching stops and doesn't reconnect.
  - Given a viewer sends 20 confirmations nobody asked for within a second, then they are dropped and none is counted.
  - Given a streamer sends a PNG picture, then it isn't unpacked or shown.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-011` and *Limits and constants*; `SharingSecurityHardeningTests.StreamHost_ignores_unsolicited_Acks_and_disconnects_ack_flooder`, `.StreamProtocol_WatchAsync_rejects_control_flood`

### CAL-012 Call a friend
- **Behaviour:** "Video call with {name}" in the header of a one-to-one chat. The card shows "Calling {name}… / Sending the call", then "… / Their notch rings once the call reaches it" (both with *Cancel*), then "Ringing {name}… / Waiting for them to answer" with *Hang up*. When the friend accepts, the card goes and the call window opens. There is no dial tone. Needs `Beam`.
- **Edge cases:**
  - Beam off: "Turn on Beam to call". Already calling, ringing or in a call: "You're in a call already". Another task card is running: "Busy with another transfer / Try again in a moment".
  - Results: "{name} is busy / They're in another call or can't take calls now", "{name} declined the call", "{name} didn't answer" (all 5 s; with "Error HM-R02 · offline, Holm closed, or the call didn't reach them" and 10 s if no answer came at all), "Call cancelled" (5 s), "Couldn't call {name}" with its code (10 s).
  - Reaching the other notch may take 70 s (at most 60 s of them after the note went out), the answer another 60 s. If the user hangs up or the time runs out, the friend's notch stops ringing. If the user cancels before the two have met, nothing can be told: the friend's notch rings up to 20 s and then shows a missed call.
  - A friend on Holm older than 2.9.1 doesn't know calls; the user sees "didn't answer" with HM-R02.
  - A call note without a complete secret is ignored.
- **Platform:** both. The button is always there on Windows and Linux, also without microphone and camera (CAL-022).
- **Acceptance:**
  - Given Noah is online, when I call and he accepts, then both see a call window.
  - Given it rings at Noah's, when I hang up, then his ringing stops and he reads "Missed call from {my name}".
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-012`; P2C C354; P2S T053, T245; P2T N-021; `VideoCallTests.A_call_note_opens_with_its_secret`, `.A_call_note_without_a_whole_secret_stays_unopened`

### CAL-013 An incoming call rings
- **Behaviour:** The card "{name} is calling / Video call" shows with *Accept* and *Decline*. The incoming-file chime plays at once and every 3 s for 45 s.
- **Edge cases:**
  - In quiet hours (`QuietHours`, `QuietFrom`, `QuietUntil`) the card shows without a sound. *Mute pop-outs* has no effect.
  - While it rings, no other card can take its place.
  - If the caller hangs up, can't be met within 20 s, or the connection breaks, the ringing stops and it is a missed call (CAL-015).
  - *Accept* before the two have met waits for the caller, up to the same 20 s; no window shows yet. If the caller doesn't come: "Couldn't reach {name}" for 4 s.
  - Calls from people who aren't friends, or older than 30 s, never ring.
  - Nothing the caller sends right after *Accept* gets lost.
- **Platform:** both.
- **Acceptance:**
  - Given quiet hours, when a friend calls, then the card shows and no sound plays.
  - Given nobody reacts, then the ringing stops after 45 s and the caller reads "didn't answer".
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-013`; P2T S-025, T-045; P2S T247; `second-pass-coverage.md` (table of quiet hours); `VideoCallTests.The_receive_started_while_ringing_counts_as_the_first_message`

### CAL-014 Declined, busy, not available
- **Behaviour:** *Decline* tells the caller "declined". Without ringing, Holm answers by itself: **busy** when the user is in a Holm call, calls or is being called, a task card is busy, an update installs, or a stream invitation waits; **no answer** when the notch is hidden (full-screen app or by choice), Beam is off, or calls aren't possible. Beam off is checked first, then busy, then hidden.
- **Edge cases:**
  - At most two automatic answers at the same time, together with files and streams, each at most 5 s. Further callers get none and see "didn't answer". A clicked *Decline* or *Not now* needs one of the two places too.
  - Beam switched off while it rings: the caller reads "didn't answer".
  - A call in another app doesn't make the user busy, nor does streaming or watching a stream.
  - **Proposal:** waiting for the answer to a friend request doesn't make the user busy (FRD-030).
  - A refusal without or with an unknown reason counts as "declined".
- **Platform:** both.
- **Acceptance:**
  - Given I'm in a Holm call, when another friend calls, then nothing rings and they read "{my name} is busy".
  - Given my notch shows "Asking {name}…" for a friend request, when another friend calls, then it rings.
- **Old behaviour:** While the answer to a friend request was awaited (up to 2 minutes), calls were answered "busy" and files and streams declined.
- **Status:** `keep, fix` (the wait for a friend's answer no longer blocks; decided with FRD-030)
- **Source:** `analysis/calls.md CAL-014`; `second-pass-coverage.md` seam 1, `P2F-003`; P2T N-021; P2S T245; `VideoCallTests.Answers_are_read_as_sent`

### CAL-015 Missed call
- **Behaviour:** "Missed call from {name}" shows on the card for 10 s; *OK* closes it.
- **Edge cases:** It isn't kept anywhere: no entry in the chat, no unread count. A call that never rang (busy, notch hidden, too old) leaves no trace for the person called. Switching Beam off while it rings shows no missed call.
- **Platform:** both.
- **Acceptance:** Given a ringing call, when the caller hangs up, then "Missed call from {name}" shows for 10 s.
- **Status:** `decide` (keep a lasting trace?)
- **Source:** `analysis/calls.md CAL-015`; P2C C354; P2S T249

### CAL-016 One call at a time, and two friends calling each other
- **Behaviour:** There is only one Holm call at a time, incoming or outgoing. **Proposal:** if two friends call each other at the same moment, they are connected without ringing, because both wanted the call.
- **Edge cases:** The proposal must also work if the friend runs an old Holm: that one answers our call with "busy", but its own call can be accepted. If both run the new app, both must pick the same one of the two calls. A call from anyone else is still answered "busy".
- **Platform:** both.
- **Acceptance:**
  - Given A and B (both new) call each other at once, then one call starts and neither reads "is busy".
  - Given A has the new and B an old Holm, when they call each other at once, then they are connected.
- **Old behaviour:** Both sides answered "busy" and both read "{name} is busy"; no call came about.
- **Status:** `decide` (connect or refuse)
- **Source:** `analysis/calls.md CAL-016`

### CAL-017 Pause after a declined or unanswered offer (receiving side)
- **Behaviour:** Files, streams and calls of one friend count together. At least 15 s must lie between two offers and on average at most one per 30 s gets through, two at first: at 0, 15, 30 and 60 s at the earliest (table in FRD-031). After *Decline*, *Not now*, or a call or stream that wasn't answered, that friend's offers are ignored for 30 s, then 60, 120, 240 and 300 s for repeated refusals within 10 minutes.
- **Edge cases:** An ignored offer gets no answer, so the other side waits until its time is up. Three ignored offers within 10 minutes silence that friend completely, chat included, for 5 min, then 30 min, then 24 h (CRY-024). An automatic "busy" or "no answer" and a caller who hangs up start no pause. A restart clears everything.
- **Platform:** both.
- **Acceptance:** Given I declined Noah's call, when a call from him arrives 25 s later, then nothing shows; when one arrives after 31 s, then it rings.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-017`; CRY-023, CRY-024; `analysis/friends.md` *Verification* (correction 5); `SharingSecurityHardeningTests.PeerGuard_applies_offer_spacing_and_escalating_post_decline_cooldown`

### CAL-018 Call window
- **Behaviour:** A dark window (960×620, at least 480×360) titled "Video call with {name}". It opens in the middle of the screen, in front. The friend's picture is large and keeps its shape; the user's own is small at the bottom right (208×128) and mirrored, only for the user. At the top left: name, a red mark when the friend is muted, and the duration. At the bottom: *Mute*, *Camera*, *Hang up*; at the top right: *Full screen*. Keys: M microphone, V camera, F11 or double-click full screen, Esc leaves full screen. Tooltips: "Mute (M)" / "Unmute (M)", "Turn camera off (V)" / "Turn camera on (V)", "Hang up", "Full screen (F11)". *Mute* and *Camera* turn white with a crossed-out sign while off.
- **Edge cases:**
  - Closing the window hangs up. Esc outside full screen does nothing. Two quick clicks on a button aren't a double-click on the picture.
  - Without a picture the friend's face shows with "Connecting…", "Waiting for their camera…" or "Camera off".
  - While reconnecting: "Reconnecting (n/3)…" in place of the duration, and the last picture at 40 %. **Proposal:** the text stays until the call is back; the duration counts on and shows again then.
  - At the end the reason shows and the window closes after 3 s.
  - Pictures above 4096 pixels on a side or 33,554,432 pixels in all aren't shown, but confirmed. The window doesn't stay on top of others.
- **Platform:** both.
- **Acceptance:**
  - Given a call, when the friend turns the camera off, then their face and "Camera off" replace the picture.
  - Given full screen, when I press Esc, then the window returns to its size and the call goes on.
  - Given the connection is lost for 10 s, then "Reconnecting (1/3)…" can be read the whole time.
- **Old behaviour:** The running duration wrote over "Reconnecting (n/3)…" within a second, so only the dimmed picture told of the drop (from the code, not run).
- **Status:** `keep, fix` (the reconnect text stays readable)
- **Source:** `analysis/calls.md CAL-018`; P2C C354; P2S T031 to T033, I094, I095; P2T T-050

### CAL-019 Microphone and camera in a call
- **Behaviour:** Both start **on**. *Mute* stops sending sound and tells the other side. *Camera* off closes the camera, so its light goes out; on opens it again.
- **Edge cases:** While muted, nothing is sent, not even silence; the microphone itself stays open. Without a microphone the button does nothing and the friend sees that the user is muted. A camera that can't be opened counts as off. A camera switched off while still opening closes at once. Switching it on again tries to open it again. Each side tells what is on at the start of every connection, before anything else, and on each change. While the camera is still opening it counts as off, so the friend first reads "Camera off". Mute in the call window is separate from the mute for the whole computer (CAL-026).
- **Platform:** both.
- **Acceptance:**
  - Given a call, when I press V, then the camera light goes out and the friend sees "Camera off".
  - Given a call, when I press M, then no sound leaves the computer and the friend sees the red mark.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-019`; P2S I094; `VideoCallTests.State_says_what_is_on`

### CAL-020 Sound of a call
- **Behaviour:** Holm uses the system's microphone and speakers for communication; there is no choice in Holm. Speech sounds clear enough for talking (16 kHz mono, not compressed). After a disturbance the sound never stays more than about 240 ms behind.
- **Edge cases:**
  - Sound goes out in pieces of 40 ms. If more than six wait to be sent, the oldest is dropped. If playing a piece would leave more than 240 ms waiting, that new piece is dropped. After a gap playback starts with a short cushion of 60 ms.
  - Echo suppression is asked of the system; Holm has none of its own. How well it works was never measured.
  - If a device is unplugged, the call goes on with the system's new default device.
- **Platform:** both. On Windows Holm switches to the new device itself. On Linux it relies on the sound server (PulseAudio or PipeWire) to move the sound (from the code, not tried).
- **Acceptance:**
  - Given a network pause of one second, then the sound afterwards is at most about a quarter of a second behind.
  - Given a call over a headset, when it is unplugged, then the call goes on over the computer's own devices, on both systems.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-020`; WIN-045, LNX-030; `VideoCallTests.Sound_messages_carry_the_samples_unchanged`, `.The_chunker_hands_out_whole_pieces_in_order`, `.Playout_cushions_a_dry_speaker_and_drops_when_far_behind`, `.Sound_that_cannot_leave_in_time_is_dropped_not_piled_up`

### CAL-021 Pictures of a call
- **Behaviour:** The camera picture is sent within 640×480 pixels, keeping its shape, at most about 15 times a second. On a slow connection quality and rate go down; sound always goes first. JPEG quality: 55 at the start and whenever the camera is switched on, always between 30 and 70, kept over a reconnect. Before each picture it changes by the smoothed time (as in CAL-006) from sending a picture to its receipt: over 500 ms 10 down, over 250 ms 4 down, under 150 ms 2 up.
- **Edge cases:** Smaller pictures are never enlarged; width and height are even numbers. Pictures are sent unmirrored. Only one picture is on the way at a time; if its receipt is missing for 4 s, the next one goes. There is no choice of camera: Holm takes the front camera if the system names one, else the first usable. If another app holds the camera, Holm tries to share it.
- **Platform:** both. Front camera and sharing only on Windows. On Linux only cameras that appear as ordinary video devices are found, so a camera may be missing in some sandboxes.
- **Acceptance:** Given a 1280×720 camera, then the friend gets 640×360. Given 480×640, then 360×480. Given 320×240, then 320×240.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-021`; WIN-046, LNX-030; `VideoCallTests.Pictures_fit_the_call_size_keeping_their_shape`, `.Quality_backs_off_on_a_slow_connection_and_stays_in_range`, `.Both_sides_get_sound_pictures_and_state_then_a_hang_up_ends_both`; `V4l2CameraTests`

### CAL-022 Device problems don't stop a call
- **Behaviour:** The call goes on with what works, and the window says what doesn't: "{device}: none found", "{device}: blocked by the system's privacy settings", "{device}: another app is using it" or "{device}: couldn't be opened", for microphone, speakers and camera.
- **Edge cases:** **Proposal:** if several devices fail, all are named, and a device that stops working during the call and has no replacement is reported as well. Nothing is sent until microphone and speakers have opened or failed; this must take less than 12 s, or the other side counts the call as dropped (CAL-023).
- **Platform:** both.
- **Acceptance:**
  - Given no camera, when I accept a call, then I hear and am heard, and read "Camera: none found".
  - Given neither microphone nor camera, then the window names both.
- **Old behaviour:** Only one problem showed (microphone before speakers before camera), and a device lost during the call wasn't reported.
- **Status:** `keep, fix` (name every problem)
- **Source:** `analysis/calls.md CAL-022`; P2S T068; P2T N-023

### CAL-023 A dropped call comes back
- **Behaviour:** After a lost connection Holm tries to come back up to 3 times **in a row**, each about 18 to 20 s, without ringing again. Microphone and camera stay ready. A successful reconnect gives 3 new tries for the next drop.
- **Edge cases:**
  - A drop is noticed after 12 s of silence at the latest, or when one message can't be sent for 8 s. When nothing else went out for 2 s, a sign of life does.
  - Each try waits up to 18 s for the other side, without a pause between tries. If both notice the drop within 12 s of each other, the same try overlaps by at least 6 s (calculated).
  - The attempt number both sides use counts up over the whole call and **never starts again**, so attempts 4, 5 and so on do occur. An app that starts again at 1 never meets an old Holm after a second drop.
  - After the last try: "The connection was lost". Hanging up works at any time, but while reconnecting the friend can't be told: they go on trying and read "The connection was lost".
  - How well the two sides meet when one notices the drop much later was never measured.
- **Platform:** both.
- **Acceptance:**
  - Given a call, when the network is away for 10 s, then it goes on without ringing again.
  - Given a call that already came back once on attempt 1, when it drops again, then new and old Holm meet at attempt 2, not 1.
  - Given the network stays away, then the call ends after 3 tries.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-023`; `analysis/crypto.md CRY-016` and *Second verification* (correction of "3 times"); P2T T-046, N-022; `VideoCallTests.A_dropped_connection_ends_the_call_as_lost`, `.Reconnect_secrets_are_per_attempt_and_differ_from_a_streams`. The test vectors in the analysis were calculated by the analyst, not produced by old Holm.

### CAL-024 Hanging up
- **Behaviour:** The button or closing the window ends the call for both. Both notches show for 4 s why it ended and how long it was: "Call ended", "{name} hung up", "The connection was lost" or "The call stopped because of an error". The length reads 1:05, from an hour on 1:02:03.
- **Edge cases:**
  - Switching Beam off, installing an update and quitting Holm hang up too.
  - **Proposal:** a message being sent is finished first, so that the hang-up gets through; this takes a few seconds at most, and the user doesn't wait for it. (2.10.1 gives the goodbye 1 s.)
  - If a call was accepted but the caller can't be reached: "Couldn't reach {name}".
  - A camera that is still opening is closed at once.
- **Platform:** both.
- **Acceptance:**
  - Given a call of 65 s, when Lena hangs up, then I read "Lena hung up" and "1:05".
  - Given I hang up while a picture is being sent, then the friend reads "{my name} hung up" and no "Reconnecting…".
- **Old behaviour:** Hanging up in the middle of a message could lose the goodbye, so the other side tried to reconnect (from the code, not observed). Whether the goodbye got out when Holm was quit was never tried.
- **Status:** `keep, fix` (the hang-up always gets through)
- **Source:** `analysis/calls.md CAL-024`; P2T N-022; P2S T066, T246, T248

### CAL-025 Protection from a hostile call partner
- **Behaviour:** Holm limits how much of each kind and in all the other side may send per second. Whoever goes beyond that is treated like a lost connection.
- **Edge cases:**
  - Accepted per second: 30 pictures, 60 sound messages, 15 changes of microphone or camera, 40 receipts, 15 signs of life, 15 unknown or empty messages; 120 messages and 8 MiB in all. A control message has at most 8 bytes. Seconds are counted as in CAL-011.
  - Before the answer the caller accepts at most 60 signs of life; an answer of more than 16 bytes ends the call attempt with HM-P01.
  - What the partner can't do: switch on this user's camera or microphone, or see anything before *Accept*.
  - The user can hang up at any time, also while Holm reconnects after a flood; that ends all tries (CAL-023).
  - A sound message without samples, with an odd number of bytes or with more than 8000 samples is ignored, but counts. Unknown messages are ignored in small numbers, which leaves room for later versions. A lost connection leads to the usual reconnect tries (CAL-023).
- **Platform:** both.
- **Acceptance:**
  - Given a partner sends 20 signs of life within a second, then the connection ends as lost.
  - Given a sound message with an odd number of bytes, then nothing is played and the call goes on.
- **Status:** `keep`
- **Source:** `analysis/calls.md CAL-025` and *Limits and constants*; `second-pass-tests.md` sentence for CAL-025; `SharingSecurityHardeningTests.CallSession_disconnects_peer_on_inbound_flood`, `VideoCallTests.Broken_or_oversized_sound_is_refused`

### CAL-026 Calls in other apps show in the notch
- **Behaviour:** While a call app or a browser uses the microphone, the closed notch shows its logo (or a green phone, also for browsers) and the running time in green (190×32), with a red mark while the microphone is muted. The open notch has a row "Discord call" or "Call in Chrome" with the time and *Mute* / *Unmute*, which mutes the microphone **for every app**. At the end "Call ended" shows with the length. Setting `Calls` (default true).
- **Edge cases:**
  - Call apps by program name, any case: `Discord`, `DiscordPTB`, `DiscordCanary`, `Teams`, `ms-teams`, `Zoom`, `slack`, `Telegram`, `Signal`, `Skype`, `WhatsApp`, `WhatsApp.Root`, `CiscoCollabHost`, `webexmta`, `Webex`. By part of a Store package name: `WhatsAppDesktop`, `MSTeams`, `MicrosoftTeams`, `SkypeApp`, `TelegramDesktop`, `Zoom`. Browsers: `chrome`, `msedge`, `firefox`, `brave`, `opera`, `librewolf`, `vivaldi` (a shorter list than TLB-028). Recorders such as OBS never count.
  - The microphone decides: using only the camera is no call; any use of the microphone in a browser is one.
  - Several at once: call apps before browsers, then the longest running.
  - The time counts from the start of the current recording. If the same app starts a new recording or another app takes over, it starts at 0:00 again, and "Call ended" doesn't show for the first one.
  - Hover, sharing, task cards, a phone link, volume, pop-outs and dictation go before the call; the call goes before downloads, media and timer.
  - Switching `Calls` off hides everything without "Call ended", and friends no longer see "In a call".
  - If the system can't tell whether the microphone is muted, it shows as not muted; the button stays.
  - Holm's own video call isn't treated as an app call: no call view, no "In a call" for friends. It gives no "{app} is using the microphone" line (NTF-015).
- **Platform:** both.
- **Acceptance:**
  - Given Discord has used the microphone for 3 minutes, then the closed notch shows 3:00 and counts on.
  - Given Discord (2 min) and Chrome (30 min) use the microphone, then "Discord call" shows. Given Zoom (20 min) and Discord (2 min), then Zoom.
  - Given a Discord call of 5 minutes ended and a new one starts, then the notch counts from 0:00.
- **Old behaviour:** On Windows no code was found that leaves Holm's own call out of the microphone line (not run).
- **Status:** `decide` (should Holm's own call show like an app call?)
- **Source:** `analysis/calls.md CAL-026`; `P2C-023`; `second-pass-tests.md` sentence for CAL-026; P2C C079; P2T S-033, T-042; P2S T123, T124, T297, I060; `CallsTests` (all)

### CAL-027 Music pauses for a call
- **Behaviour:** When an app call starts while music plays, Holm pauses it ("Music paused for the call") and plays it again afterwards, but only if Holm paused it. **Proposal:** a Holm video call does the same. Settings `PauseForCalls` and `MediaControls` (both default true); it works with `Calls` off.
- **Edge cases:** The music resumes only if the same player is still paused. If the user presses play during the call or uses another player, Holm leaves it alone; a late "playing" report right after the pause doesn't count as the user. Changing from one call app to another is still one call. Music that wasn't playing stays off. Switching either setting off forgets the pause, so the music isn't resumed. A player without a name is never paused.
- **Platform:** both.
- **Acceptance:**
  - Given Spotify plays, when a Discord call starts and ends, then Spotify pauses once and plays on afterwards.
  - Given I press play during the call, when it ends, then Holm does nothing.
  - Given Spotify plays, when I accept a Holm call, then it pauses, and it plays on after hanging up.
  - Also the other cases of `CallPauseTests`.
- **Old behaviour:** Holm's own video calls did not pause music.
- **Status:** `decide` (should Holm's own calls pause music?)
- **Source:** `analysis/calls.md CAL-027`; MED-025; P2C C102, C119; P2T S-034; P2S T125; `CallPauseTests` (all 8)

### CAL-028 Stream or call to oneself, for developers
- **Behaviour:** Only in developer builds: `HOLM_DEV_STREAM=1` streams to a viewer window of the same Holm, `HOLM_DEV_CALL=1` calls an echo that sends back the pictures and keeps the sound. Neither uses the network.
- **Edge cases:** Release builds ignore both.
- **Platform:** both.
- **Acceptance:** Given a developer build with the variable set, when Holm starts, then a stream or call runs without a network connection.
- **Status:** `unnecessary?` (not for users; useful for testing pictures, sound and devices)
- **Source:** `analysis/calls.md CAL-028`; P2T E-020; SET-028; P2S T222

### CAL-029 The connection and its limits
- **Behaviour:** Each viewer and each call has one encrypted connection through a public relay run by a third party (`transit.magic-wormhole.io`, port 4001), or through the relay in the setting `Relay`. The relay can't read anything; it sees internet addresses, times and amounts. **Proposal:** if the relay can't be reached, the user is told that, not that the friend didn't answer.
- **Edge cases:** In 2.10.1, if the relay is blocked at the friend's end only, a call rings there for 20 s and then shows as missed, and *Watch* ends in "Lost connection" after the reconnects; the caller or streamer reads "didn't answer". Holm tries again 3 s after each failed connection to the relay. Rules for the address in `Relay`: BEA-024. What does **not** exist, and must not be promised:
  - No direct connection between the two computers, also not in the same network.
  - No separate voice call: a call without a picture is a video call with the camera off. No group calls.
  - No sound in a stream, no remote control, no recording.
  - Every picture is sent whole and sound isn't compressed, so both need more data than usual video apps.
  - Both sides must use the same relay; nothing checks or reports a difference.
  - Company networks often allow only port 443; there streams and calls can't work with this relay (BEA-028).
- **Platform:** both.
- **Acceptance:**
  - Given port 4001 is blocked at my end, when I call or stream to a friend, then I read that the relay can't be reached (HM-R01), not "didn't answer".
  - Given an old and a new Holm in ordinary networks, then streams and calls work in both directions.
- **Old behaviour:** Holm kept trying to reach a blocked relay until the time ran out, then said "{name} didn't answer" with HM-R02 (friend offline).
- **Status:** `decide` (company networks: the same decision as for Beam)
- **Source:** `analysis/calls.md` introduction, *Compatibility contract* 2, 4 to 6 and *Network endpoints* (byte layouts stay there); BEA-028 (the relay and company networks), BEA-023 (codes), BEA-024 (own relay); `analysis/beam.md` *Restricted company network*

### CAL-030 While it rings, the caller stays silent
- **Behaviour:** From the moment the friend's notch rings until the answer, the calling Holm sends nothing. The only exception is the hang-up.
- **Edge cases:** An old Holm takes **any** message during ringing, even a sign of life, as "the caller hung up" and shows a missed call. The person called also sends nothing until they answer; the caller must bear signs of life from them all the same (at most 60, CAL-025). Once accepted, both sides first say what is switched on (CAL-019). After a reconnect there is no ringing and no answer; both sides talk at once.
- **Platform:** both.
- **Acceptance:** Given an old Holm rings because of a call from the new app, when nobody touches it for 40 s, then it still rings, and *Accept* starts the call.
- **Status:** `keep` (needed for old Holm versions)
- **Source:** `analysis/calls.md` *Compatibility contract* 5 and CAL-013; `analysis/crypto.md` contract 3 (who sends first)

### CAL-031 Calling or inviting again too soon
- **Behaviour:** **Proposal:** before a call or stream invitation goes out, Holm checks whether the friend's Holm would ignore it. If so, nothing is sent and the user reads when it is possible, for example "You can call Lena again in 20 s".
- **Edge cases:**
  - Files, streams and calls to a friend count together: at least 15 s between two offers and on average at most one per 30 s (at 0, 15, 30 and 60 s at the earliest), with a second or two in reserve, because the friend's Holm counts whole seconds on arrival (FRD-031).
  - After a refusal the pause is 30 s, then 60, 120, 240 and 300 s for repeated refusals within 10 minutes. A call nobody answered counts as a refusal.
  - "Busy" from a call starts no pause, only the 15 s. For a stream, "can't watch now" can mean *Not now*, 45 s without a click, busy or a hidden notch; for a call, "didn't answer" can mean that it rang in vain or that the notch is hidden. Both count as a refusal. A call the user cancels starts no pause, only the 15 s.
  - The friend's Holm remembers its pause even if this Holm restarts, so a restart must not send too early.
  - Calls and invitations aren't queued; only the user starts them again.
- **Platform:** both.
- **Acceptance:**
  - Given a friend on 2.10.1 declined my call, when I call again after 5 s, then no offer goes out and I read how long to wait; after the pause the call rings.
  - Given I hang up and call again at once, five times in a row, then the friend's Holm never ignores me and my chat messages still arrive.
- **Old behaviour:** The offer went out and was silently ignored; the caller waited over a minute and read "didn't answer". Three such tries within 10 minutes silenced the caller completely for 5 min, then 30 min, then 24 h.
- **Status:** `keep, fix` (tell the user instead of a silent loss; the receiving side stays as it is)
- **Source:** `analysis/calls.md CAL-017`; `analysis/friends.md FRD-025` and *Verification* (correction 5); FRD-031, CRY-023, CRY-024

### CAL-032 Start and stop a stream from the notch's menu
- **Behaviour:** **Not built** (decided by the planner): chat, *Active now* and the badge are enough. The idea: the right-click menu of the notch has "Stream my screen to" with the list of friends; while live it is called "Add a viewer", and "Stop streaming" is there too.
- **Edge cases:** Friends who already watch can't be chosen.
- **Platform:** both; before the move it existed on Windows only.
- **Acceptance:** Given the right-click menu is open, then it has no entry for streams. Only if the owner wants the idea: given I'm not live, when I choose Lena under "Stream my screen to", then the invitation of CAL-001 starts; given I'm live, when I choose "Stop streaming", then the stream ends.
- **Old behaviour:** Was in the last version before the Avalonia move (1.12.11), promised by the changelog for 1.9.0, and is missing since. Streams now start only in the chat and on *Active now*, and stop only in the badge.
- **Status:** `restore?` (no, decided by the planner)
- **Source:** found while writing this chapter: `CHANGELOG.md` 1.9.0 ("Friends has … *Stream my screen to*"); old code `git:v1.12.11:WinNotch/MainWindow.Stream.cs:255-272`; no such menu entry in `Holm.App` at 2.9.2

## Cross-area behaviour

- Beam off ends friends, chats, offers and calls together (BEA-001, HUB-017); the running stream follows CAL-009.
- An update ends sharing before the restart (UPD-006); streams and calls end cleanly (CAL-009, CAL-024).
- Friend notes carry invitations and calls (FRD-008); reconnects need none (CRY-016).
- Watching a friend's stream isn't ended by Beam off (CAL-007).
- Files, streams and calls share the limit for offers, the pause after a refusal and the two slots for automatic answers (BEA-011, BEA-012, CRY-023, FRD-031, CAL-014, CAL-017, CAL-031).
- Waiting for the answer to a friend request blocks neither calls nor streams (FRD-030, CAL-002, CAL-014).
- One task card at a time: a running transfer refuses streams and answers calls "busy" (OVL-024, BEA-011).
- Full-screen app or hidden notch: streams are declined, calls get "no answer" (OVL-011, OVL-040, CAL-002, CAL-014).
- Quiet hours silence only the ring tone, not the cards; one common rule for all pop-outs is in NTF-028.
- The ring tone is the chime for incoming files (BEA-022).
- App calls come from the same record as the microphone dot; `Privacy` off doesn't stop them. The microphone of an app call gets no line and no row of its own (NTF-014, NTF-015, NTF-016).
- The mute button in the call row is the mute for every app (NTF-016).
- Music pause and media controls: MED-025. `MediaControls` off forgets the pause.
- A stream or app call is shown to friends as activity (HUB-026, HUB-027, FRD-014); streams count for achievements (HUB-024).
- Holm's windows in a stream include chats and settings (HUB-009, CHT); a face without a picture shows initials (FRD-028).
- Error codes HM-R01, HM-R02, HM-S01 are defined with Beam and settings (BEA-023, SET-023). The relay itself, its limits and company networks: BEA-028; an own relay: BEA-024.
- Buttons in the chat header: CHT-030. Call and viewer windows stay open when the Holm window closes (HUB-029).
- "Stopped watching {name}'s stream", "LIVE", "Holm LIVE", "Call in {name}" and "{name} call" were English in every language; translate them (OVL-044).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| CAL-002 | Tell the streamer "no" when Beam is switched off while their invitation waits? | a) yes; b) let them wait until the time is up (old) | a |
| CAL-002 | Take the invitation card away when the friend has cancelled the stream? | a) yes; b) it stays up to 45 s, and *Watch* leads to a window that can't connect (old) | a |
| CAL-002 | A file arrives while a stream invitation waits for your answer. What happens? | a) the invitation stays, the file is declined like during any other card; b) the file takes the card and the invitation is lost (old) | a |
| CAL-003 | What happens with a 17th viewer? | a) say that the stream is full; b) drop them without a word (old) | a |
| CAL-004 | People who watch your screen: should they see your call window and the window of a stream you watch? | a) no, as with every Holm window; b) yes | a |
| CAL-005 | On newer Linux desktops (Wayland) Holm can't simply read the screen; friends see only some windows. What then? Also decides LNX-029. | a) ask through the system's own question from the first release on, and say so if it isn't possible; b) first release: stay with XWayland and say before sharing that only some windows will be visible, a) as the next Linux step; c) no streaming there, with a clear message; d) an incomplete picture without a hint (old) | Decided by the planner: b. It keeps the way of 2.10.1 and adds one honest sentence; a needs a new library and comes later |
| CAL-005 | You lock the computer while live. Should viewers stay connected and see the last picture? | a) yes; b) they reconnect after 20 s and lose the stream after about two minutes (old) | a |
| CAL-006 | Stop computing pictures while the screen doesn't change? Nobody notices except in power use. | a) yes; b) as before | a |
| CAL-009 | Should switching Beam off also end a running stream? | a) yes, with a goodbye to the viewers, also for an update and on quitting; b) no, it goes on until *Stop* (old) | a |
| CAL-009 | Finish the picture being sent before saying goodbye, so viewers surely read "stopped streaming"? | a) yes; b) as before | a |
| CAL-010 | Should all your friends see the names of those who watch your stream? | a) only that you stream, and to how many; b) the names too (old) | a |
| CAL-014 | Should calls get through while you wait for the answer to a friend request? | a) yes; b) callers read "busy" (old). Same decision as FRD-030 | a |
| CAL-015 | Should a missed call leave a trace? | a) only the card for 10 s (old); b) also a line in the chat with the unread mark; c) b also for calls that never rang | a for the first version, b later |
| CAL-016 | Two friends call each other at the same moment. What happens? | a) they are connected; b) both read "busy" (old) | a |
| CAL-018 | Keep "Reconnecting (n/3)…" readable in the call window until the call is back? | a) yes; b) the duration covers it after a second (old) | a |
| CAL-022 | Name every device that doesn't work in a call? | a) yes, also during the call; b) only the first one, at the start (old) | a |
| CAL-024 | Finish the message being sent before hanging up, so the friend surely reads "hung up"? | a) yes; b) as before | a |
| CAL-026 | Should a Holm video call show in the closed notch with its time and as "In a call" to friends, like a Discord call? | a) no, it has its own window (old); b) in the notch only; c) both | a |
| CAL-027 | Should music pause for Holm's own video calls too? | a) yes; b) only for calls in other apps (old) | a |
| CAL-028 | Keep the developer switches for a stream or call to oneself? | a) keep in developer builds; b) replace by automatic tests only | a |
| CAL-029 | Calls and streams use port 4001, which many company networks block. Change that? | The same decision as for Beam transfers (Beam chapter, BEA-028); decide once for both. A new way needs the old one beside it for friends on old versions | as decided for Beam |
| CAL-029 | Say clearly when the relay can't be reached? | a) yes; b) "didn't answer" (old) | a |
| CAL-031 | Should Holm hold back a call or invitation that the friend's Holm would ignore, and say how long to wait? | a) yes; b) send it and let it be lost (old) | a |
| CAL-031 | How long does Holm wait after "can't watch now" or "didn't answer", when it can't know whether the friend refused or was only busy? | a) as after a refusal (30 s and more); b) only 15 s, with the risk that the friend's Holm ignores you | a |
| CAL-032 | Bring back "Stream my screen to" and "Stop streaming" in the right-click menu? | a) yes; b) no, chat, *Active now* and the badge are enough | b |

## Not carried over

- The extra 5 s of silence after *Not now* for a stream: the pause of at least 30 s (CAL-017) already covers it.
- An unused second check for stream pictures with its own size limits (`StreamFrame`): no part of the old app called it. The limits that apply are in CAL-007 and CAL-011.
- Counters that only tests read (dropped sound pieces, "holding the music"): no effect for the user.
- The unused text "Couldn't reach {0}'s stream" in the translations.
- Picture formats other than JPEG: never sent by any Holm (CAL-011).
- The 1.9.0 limits (8 pictures a second, end after 20 s of silence): replaced by CAL-005 and CAL-008 in 2.9.0.
- Phone calls from "Holm for Android" in the notch (2.3.0): removed on purpose in 2.4.0.
