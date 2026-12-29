# Beam: files, folders and text, nearby, relay link, phone, send later (BEA)

Beam sends files, folders and copied text straight from the notch: to a friend, to another computer of the same account, to a Holm in the same network, to anyone who gets a one-time code, or to a phone's browser. It also receives from all of them. Between two Holms everything is encrypted, the receiver is asked first, and what arrives lands in Downloads. The phone gets a short-lived web page from this computer instead; no app is needed. A friend who is away gets the files later.

Features: 32 (7 from the second pass or split out for the rewrite). Owner decisions: 22.

Words used below. *Old Holm*: 2.10.1 or earlier (2.10.0 and 2.10.1 changed nothing here). *Own computer*: signed in to the same Holm account. *LAN peer*: a Holm found in the same network, not verified. *Transit relay*: the public third-party server on which two Holms meet for a transfer over the internet; not Holm's inbox relay for small notes. *Busy*: a transfer, a waiting code or another task holds the notch. *Phone* always means the browser page of BEA-020 and BEA-021; there is no phone app and no protocol for one. Exact bytes are in `analysis/beam.md` (*Compatibility contract*) and `analysis/crypto.md`, and become a specification in Phase 2.

For a feature with Status `decide`, the text describes the planner's default from *Owner decisions*.

## Features

### BEA-001 Beam on/off
- **Behaviour:** The switch *Beam (drop files on the notch)* (`Beam`, stored in `settings.json` as `AirDrop`, default on) turns everything on or off that connects this Holm to other people: sending and receiving, nearby discovery, **and also friends, chat, calls and the inbox**. The switch says so in plain words. Turning it off ends a running transfer, a call, pending stream and call offers, and an open phone link.
- **Edge cases:**
  - With Beam off, files dragged onto the notch can still go on the Shelf, which is then the only target (TLA-028). The Beam tool, *Beam text*, *Receive with copied code* and *Receive from phone…* are hidden or disabled.
  - Nearby cannot start (for example UDP port 47811 is taken): the rest of Beam works.
  - A damaged friend identity does not stop the notch or nearby from starting.
  - Preparing an update also stops sharing until it is done or given up (UPD-006).
- **Platform:** both.
- **Acceptance:**
  - Given Beam is on and a transfer runs, when it is switched off, then the transfer ends, no Holm port is open in the network any more, friends see this Holm as offline, and an open phone link no longer loads.
  - Given UDP 47811 is taken, when Holm starts, then sending to a friend and by code works.
- **Old behaviour:** An open phone link stayed open after switching Beam off. The switch text named friends and chat, not calls.
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-001`; `P2T` S-090; `P2C` C019; `P2F` *Described by at least one area*; running stream: CAL-009

### BEA-002 Drop files on the notch to choose a target
- **Behaviour:** Dragging files or folders onto the notch replaces its content with the share view: a title (`Send “name”` or `Send N files`), a hint line, and one chip per target, in this order: all friends (star badge, green dot when online), own computers, up to 6 LAN peers as `Name (LAN)`, Phone, Shelf, Code. The chip under the pointer is highlighted; dropping on it sends. Opening the view asks nearby Holms and the first 8 friends again who is there (no friend more than once a minute, FRD-013; the local network is asked at every opening), so chips and green dots appear within a second or two.
- **Edge cases:**
  - Hint line, first match wins:
    1. choosing by click (BEA-003): "Click where it should go."; with Beam off "Click Shelf to keep it here."
    2. Beam off: "Drop it on Shelf to keep it here and drag it out later."; the title is then only the name, without "Send".
    3. at least one friend: "Drop it on a friend, on someone nearby, or on Code.", then nothing, "One friend is online." or "{n} friends are online."; the number changes live.
    4. nobody nearby: "No one with Holm on this network – drop it on Code to send it anywhere."
    5. else: "Drop it on a person, or on Code to send it anywhere."
  - Tooltips: a friend's status text; own computer "Your device, signed in to your Holm account"; LAN peer "Unverified device on this local network — check the 6-digit code when sending".
  - While the same people show, the chips stay in place and only dots and the number change, so the highlight under a still pointer is not lost. "Same" means: friends by key, name, colour and picture; own computers by id and name; the first 6 LAN peers by id, name and address.
  - Against impersonation: a LAN peer never gets a friend's picture or colour, only initials (FRD-028). A LAN peer with the name of an own computer (blanks and case ignored) is hidden; one named like a friend stays visible.
  - Refused (no drop possible) while a drag off the shelf runs, Holm is busy, the notch is hidden for a fullscreen app, a phone link shows, or the drag holds no files.
  - The view closes 250 ms after the drag left the notch, or after 3 s without any sign of the drag. Moving between chips is not leaving.
  - Dropped beside the chips: "Drop it on a person or on “Code”". Nothing usable: "Nothing to send". Nothing is sent in either case.
- **Platform:** both. Not known: whether drag and drop from file managers worked in old Holm under Wayland; test it.
- **Acceptance:**
  - Given two friends and one LAN peer, when a file is dragged onto the notch, then the chips are in the order friends, own computers, LAN, Phone, Shelf, Code.
  - Given the drag leaves the notch, when 250 ms pass, then the view closes and nothing is sent.
  - Given a file is held still over a friend's chip, when another friend comes online, then the chip stays highlighted and the drop goes to that friend.
  - Given two of three friends are online, then the hint ends in "2 friends are online." Given Beam is off, then only Shelf is offered, with hint 2.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-002`; `P2S-008`, `P2F-004`, `P2C-014`; `P2S` T090, T091, T093, T094; `P2C` C024, C025, C062, C268; `P2T` T-044

### BEA-003 Choose files with a click, then click the target
- **Behaviour:** The Beam page of the open notch has *Send* (a drop zone; a click opens the system's file dialog, several files allowed) and *Receive* ("From your phone", "With a copied code"). After choosing, the share view of BEA-002 opens and a click on a chip sends. The same view opens for *Send* on a screenshot card (TLB-008) and for copied text (BEA-017). The chat's "+" sends straight to that friend (CHT-032).
- **Edge cases:**
  - After the file dialog the view waits 12 s for the pointer to arrive. Once the pointer was inside, leaving closes the view after 900 ms; that means "never mind".
  - The file dialog offers files, not folders. Entries without a path on this computer are skipped.
- **Platform:** both, with the system's file dialog.
- **Acceptance:**
  - Given two files were chosen, when a friend's chip is clicked, then both are offered to that friend.
  - Given the pointer enters and leaves the view, when 900 ms pass, then it closes and nothing is sent.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-003`; `P2S` T114, T115; `P2C` C070, C260; `P2T` T-044

### BEA-004 Send to a friend
- **Behaviour:** The friend's Holm gets a sealed note, both Holms meet on the transit relay (BEA-028), and the friend is asked. The card shows in order: "Asking X…", "Checking if X is available…", "X's notch is open / Waiting for them to accept…", "Sending to X · n%", then "Sent to X" or "X declined". Works from any network to any network.
- **Edge cases:**
  - The sender waits up to 40 s for the friend's Holm. If it does not come, the send is kept for later (BEA-019); with *Send later* off: "X isn't available / They're offline or Holm is closed".
  - The friend's inbox cannot be reached or refuses: "Couldn't send" with `HM-I01`; this is **not** kept for later.
  - While the friend decides, the friend's own 60 s end it (BEA-010). **Proposal:** if no answer at all has come 90 s after the two have met, the sender ends the try as if nobody had come, because the other end can be a dead connection (BEA-028). 2.10.1 sets no limit there.
  - The receiving Holm ignores an offer older than 45 s, one from a stranger, one it cannot read, and one from a sender whose clock is more than 5 minutes ahead. A clock that is slow by up to about 10 minutes does no harm (FRD-012). An ignored offer gets no answer: the sender only sees that nobody came.
  - "X declined" can mean: a person said no, 60 s passed, Holm there could not ask, or there was no space. Old Holm does not say which.
- **Platform:** both.
- **Acceptance:**
  - Given friend B is online and free, when A drops a file on B, then B's notch asks, and after *Accept* the identical file is in B's Downloads.
  - Given B's Holm is closed and *Send later* is on, then after 40 s A sees "Couldn't reach B right now" with *Don't send*.
  - Given A's clock is 6 minutes fast, when A sends, then B sees nothing and A reads after 40 s that B could not be reached.
  - Both work in either direction between the new app and 2.10.1.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-004`; `P2S` T097, T098; `P2C` C027, C052, C342

### BEA-005 Send to another own computer
- **Behaviour:** Own computers appear as chips under their computer name (FRD-019). Sending works like BEA-004, but the receiving computer accepts by itself, without a question. Only the chosen computer reacts.
- **Edge cases:**
  - It still asks when any offered file is dangerous or has no extension (SET-024). A text is copied without asking (BEA-018).
  - Not reachable: "X isn't available / Holm isn't open there right now" with `HM-R02`. Never kept for later. Holm then asks the own computers to report again.
  - If the other computer has not come after 10 s, the offer is repeated once. **A receiver that already works on an offer, or has answered it, ignores its repetition**; it neither asks twice nor declines it.
- **Platform:** both.
- **Acceptance:**
  - Given PC1 and PC2 share an account, when PC1 sends `photo.jpg` to PC2, then it is saved without a question; when it sends `setup.exe`, then PC2 asks.
  - Given PC2 runs the new app and needs 12 s to reach the relay, when the repeated offer arrives, then the first transfer goes on and succeeds.
  - Given PC1 runs 2.10.1 and PC2 the new app, or the reverse, and both reach the relay at once, then a file arrives in both directions.
- **Old behaviour:** The repetition counted as a second offer. If the first was still connecting, the automatic "no" to the second could end the send as "declined" (read from code, not tested).
- **Open points:** None for the new app. By the published source of the transit relay (BEA-028) a third connection does not disturb two that have met. So the fault appears only if the automatic "no" gets to the relay before the first connection does. An old Holm as receiver can still show it then; the new sender repeats the offer only if the two sides have not met yet.
- **Status:** `keep, fix` (a repeated offer is not a second offer)
- **Source:** `analysis/beam.md BEA-005`, *Second verification* (path "Own device"), *Unknowns*; `P2C` C285, C341; `P2S` T098; `OwnDevicesTests.Files_for_one_device_say_which_and_from_which`

### BEA-006 Send with a code
- **Behaviour:** Dropping on *Code* makes a one-time code `WN-XXXXX-XXXXX-XXXXX-XXXXX-XXXXXX`, copies `Holm Beam code: <code>` to the clipboard and shows it: "Code copied – paste it to your friend". The files go to the first Holm that uses the code. No friendship is needed. Then: "Your friend is connected / Waiting for them to accept…", "Sending", "Sent" or "Your friend declined".
- **Edge cases:**
  - Clipboard not available: "Send this code to your friend"; the code still shows.
  - Nobody comes within 15 minutes: "The code expired / No one used it within 15 minutes". The 15 minutes end when the receiver is there; they do not limit the question or the transfer. Relay not reachable: BEA-028.
  - The code works once, and only while the sender's Holm is open. Whoever has the code can ask for the file, so it must be passed on privately.
  - Holm is busy during the whole wait, so offers from friends are handled as in BEA-011.
- **Platform:** both.
- **Acceptance:**
  - Given A shows a code, when B receives with it and accepts, then the file arrives, also between the new app and 2.10.1.
  - Given 15 minutes pass without a receiver, then A sees "The code expired" and the code no longer works.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-006`; CRY-015; `P2S` T096; `P2C` C013; `RelayTests.A_file_travels_through_the_public_relay_with_only_the_code_shared`, `ShareCodeTests`

### BEA-007 Receive with a code
- **Behaviour:** Copying a text with a Holm code makes the notch offer "Holm code copied / Get the file your friend is sending?" with *Receive* and *Not now* for 20 s. The same can be started by hand: *Receive with copied code* in the right-click menu, or "With a copied code" on the Beam page. Holm shows "Connecting… / Waiting for the sender", waits up to 3 minutes, then asks as in BEA-010.
- **Edge cases:**
  - The code is found anywhere in a text of up to 10,000 characters, in upper or lower case, but not when it is glued to other letters or digits. An invite or friend code in the same text wins (FRD-030).
  - Codes made here and the code offered last are not offered again. Nothing is offered while Holm is busy, a card shows, the notch is hidden or Beam is off; the offer is not made up for later.
  - Content marked private is never read by the automatic offer (TLA-017). By hand the user asked for it, so the clipboard is read and searched for a code only.
  - By hand, no code on the clipboard: "Copy your friend's Holm code first" (an invite or friend code counts as no code). The own code: "That's your own code – send it to a friend". Holm is busy: "Wait until the current task finishes". Nothing connects in any of these cases.
  - Nobody there: "No sender found / The code expired or was already used".
- **Platform:** both; the marks for private content differ.
- **Acceptance:**
  - Given `hey, holm beam code: wn-…` with a valid code, when it is copied, then the offer appears once. Given `XWN-…`, then nothing appears.
  - Given ordinary text on the clipboard, when *Receive with copied code* is chosen, then the hint shows and nothing connects.
  - Given a transfer runs, when it is chosen, then the transfer goes on and the user is told to wait.
- **Old behaviour:** By hand while busy: nothing happened and nothing was said.
- **Status:** `keep, fix` (say something while busy)
- **Source:** `analysis/beam.md BEA-007`; `P2S-009`; `P2S` T107, T108, T112; `P2C` C015, C018, C311; `ShareCodeTests`

### BEA-008 Nearby discovery
- **Behaviour:** Holm finds other Holms in the same network by itself, without a server. A LAN peer appears within about a second when the share view opens and disappears when it says goodbye, or 3 minutes after its last sign of life. The name it shows is the **profile name**. Without a profile name Holm announces itself neutrally as "Holm" and never sends the user's account name into the network; the Beam settings then suggest setting a name.
- **Edge cases:**
  - **Privacy:** the announcement goes unencrypted to everyone in the network, at least every 30 s while Beam is on. That is true for the profile name too.
  - A changed name shows at the other Holms at once. Old Holm does not redraw a known entry whose name changed, so this Holm says goodbye and appears again as a new entry. Saving the same name again changes nothing. A new network (Wi-Fi changed, cable plugged in) is searched at once.
  - A restarted Holm replaces its old entry (same name, same address). Same name at another address, or another name at the same address, stays as its own entry. Two neutral "Holm" peers at different addresses are therefore two entries.
  - An entry cannot be taken over from another address. At most 64 peers, at most 2 per address. Garbage, packets over 2048 bytes, another protocol version and senders outside the local network are ignored; a refused sender gets no answer. Unknown extra fields do no harm. Names are cleaned of control and text-direction characters and cut to 40 characters.
  - Only the question "who is there?" is answered, at most once per address every 2 s and 10 times per second in all, so Holm cannot be used to flood a network.
  - Works only with IPv4 and only in private address ranges; a network that blocks broadcast shows nobody. On Windows the firewall may ask once; on Linux an active firewall must allow it. If blocked, friends and codes still work.
- **Platform:** both.
- **Acceptance:**
  - Given 2.10.1 and the new app in one network, when either opens the share view, then each lists the other within 2 s. When one quits, then it vanishes at the other within seconds.
  - Given no profile name, when the network traffic is recorded, then neither the full name nor the login name of the user appears in it.
  - Given 3 made-up peers from one address, then at most 2 are listed.
  - Given 2.10.1 has its share view open, when the profile name changes here, then the new name replaces the old one there within 2 s.
- **Old behaviour:** Saving the profile, or receiving it from the account, restarted discovery even if the name was the same.
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-008` and *Verification* correction 7; `P2F` seam 6; `P2T` T-015; `P2C` C012, C285; `NearbyServiceTests.Services_find_each_other_and_forget_on_stop`, `.A_restarted_device_replaces_its_old_entry_but_namesakes_elsewhere_stay`

### BEA-009 Send to someone nearby, with a check code
- **Behaviour:** A file for a LAN peer goes directly from computer to computer, without the internet. Both sides show the same 6-digit code: the sender "X's notch is open / Check code 123456 · waiting for them to accept…", the receiver "Code 123456 · file.pdf · 2 MB". If the digits are the same, nobody sits in between. Holm shows the sender's name as `Name (LAN)`, because anyone can choose any name.
- **Edge cases:**
  - The direct connection fails or takes longer than 8 s, but **exactly one** friend has that name (blanks around it and case ignored): Holm sends to that friend over the internet instead (some Wi-Fi keeps its devices apart). The 8 s cover connecting and agreeing on the key. A receiver that hangs up before the key is agreed counts as a failed connection too. Two friends with that name, or an empty name, match nobody, so files never go to the wrong person.
  - Without such a friend: "X isn't available / Offline, Holm closed, or the offer didn't reach them" with `HM-R02`.
  - The other side answers with a wrong key: `HM-P01`, no switch to the friend.
  - The receiver is busy with another nearby transfer: the connection just ends, the sender sees `HM-R03`. If it is busy with something else or cannot show the question, it answers no (BEA-011).
  - After a "no" on the LAN the receiver closes this address's connections for 60 s (BEA-012). If the two are friends, the switch to the friend's way still reaches them; the friend limits apply there.
  - Holm does not force anyone to compare the digits (question in CRY-040).
- **Platform:** both.
- **Acceptance:**
  - Given A and B in one network, when A sends, then both show the same six digits and the file arrives, also between the new app and 2.10.1.
  - Given B's port is blocked and A has exactly one friend " lena " for the peer "Lena", then the file goes to that friend. Given two friends named "Noah", then it goes to neither.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-009`; `P2X` step 4 (BEA-009); CRY-018; `P2S` T095; `P2C` C012, C286, C340; `NearbyServiceTests.A_file_goes_from_one_notch_to_the_other_encrypted`, `OwnDevicesTests.Unique_friend_fallback_matches_only_unambiguous_names`

### BEA-010 The question: accept or decline
- **Behaviour:** The notch shows who ("X wants to send you"), what (`name · size` or `name +n more · size`), *Accept* and *Decline*, and plays a chime (BEA-022). Nothing is written to the disk before *Accept*. No answer in 60 s counts as no. After a no: "Declined / Nothing was saved from X".
- **Edge cases:**
  - While Holm still meets the sender: "X is sending you something / Connecting…" for a friend or own computer, "Connecting… / Waiting for the sender" for a code. A friend who does not come within 25 s: "X is gone / They cancelled or went offline".
  - A friend appears under the name and face known here, never under the name sent along. A name sent along (LAN, code) is cleaned of text-direction, invisible and control characters and cut to 64; a missing or empty one shows as "Someone". File names show as they will be saved (BEA-014), never as sent.
  - The sender cancels before the answer: the question closes at once, "Sender cancelled / They cancelled before you responded". The sender's connection drops: the question closes too.
  - A second click within 600 ms after *Accept* does not hit the *Cancel* that takes its place.
  - Refused before anyone is asked, by ending the connection without an answer: no files, more than 1000 files, more than 100 GiB in total, impossible sizes, anything that is not an offer. Exactly 1000 files and exactly 100 GiB are allowed. Unknown extra fields are ignored.
  - **The sender speaks first and at once.** As soon as the two Holms have met, the sender's Holm sends the whole offer without waiting for anything; the receiver says nothing before it. A receiver waits 10 s for it, nearby 20 s counted from connecting, then ends the connection.
  - A late *Accept* (up to the 60 s) works as well as a quick one.
- **Platform:** both.
- **Acceptance:**
  - Given an open question, when 60 s pass, then the sender sees "declined" and Downloads is unchanged.
  - Given the sender cancels while the question is open, then it closes at once with "Sender cancelled".
  - Given an offer with a negative size or 100 GiB + 1 byte, then no question appears.
  - Given 1000 files on a slow drive, when the two Holms meet, then the complete offer is with a 2.10.1 receiver within 10 s and it asks.
  - Given a receiver that gets no offer, then the connection ends after 10 s; nearby the notch is free at once, for a friend or own computer it tries again and is free when its 25 s wait is over.
  - Given an offered name `holiday` + U+202E + `gpj.exe`, then the question shows `holiday_gpj.exe`.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-010`; `P2S` T099, T105, T109, T110, T113; `P2C` C014, C054, C200, C233; `FileTransferTests.Declined_offers_write_nothing`, `.Sender_names_lose_text_direction_marks`, `.Only_an_offer_can_open_a_transfer`, `FileTransferAcceptLaterTests`, `FileTransferUncancellableReadTests` (all), `SecurityRemediationTests.FileTransfer_ParseOffer_rejects_int64_overflow_and_negative_sizes`

### BEA-011 When the notch cannot ask
- **Behaviour:** An offer that arrives while Holm is busy, a fullscreen app hides the notch, or the user hid the notch is declined at once, so the sender does not wait. Afterwards, once the notch can show something again, one quiet line tells the receiver: "X wanted to send you something". With Beam off nothing listens: nothing is declined, and a friend who sends waits until their own 40 s are over. A sender in the LAN cannot connect and is told right away (BEA-009).
- **Edge cases:**
  - A nearby offer is declined in the same way. An automatic no does not start the pause of BEA-012, neither for friends nor nearby. The sender cannot tell it from a real no (old Holm knows only yes and no).
  - At most 2 automatic declines run at a time, shared with streams and calls, each for at most 5 s in all, from connecting to the no, with one try. If there is no place or the sender is not on the relay in time, no answer goes out; the sender waits 40 s and may keep the send for later.
  - Several missed offers from one person make one line. No line for a sender who is in the pause of BEA-012. LAN peers show with "(LAN)".
- **Platform:** both.
- **Acceptance:**
  - Given B plays a fullscreen game, when A sends a file, then A sees "B declined" within about 5 s; when B leaves the game, then B sees that A wanted to send something.
  - Given B switched Beam off, when A sends, then A sees "Couldn't reach B right now" after 40 s.
- **Old behaviour:** The receiver was never told that someone had tried.
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-011`, *Verification* and *Second verification*; `P2C` C029; `P2F` *One table for all*, seam 1 (settled in FRD-030)

### BEA-012 Protection against pestering
- **Behaviour:** After a no, or 60 s of silence, further offers from the same sender are not shown for a while: 60 s for an address in the LAN; 30, 60, 120, 240, then 300 s for a friend who keeps trying. Offers from one friend (files, streams and calls counted together) must be at least 15 s apart, 2 at first and then one per 30 s. Own computers have no such limits.
- **Edge cases:**
  - An offer that is held back gets no answer. The sender sees "couldn't reach", and the send may wait for later.
  - Each held-back offer counts against the friend; three in 10 minutes silence **all** notes of that friend for 5 minutes, then 30 minutes, then 24 hours (CRY-022 to CRY-024, FRD-025). The new app must not run into this as a sender: BEA-026.
  - A no more than 10 minutes after the last one starts again at 30 s.
  - Silent or hostile connections in the LAN cannot block Holm: at most 4 at once and one per address while connecting (4 from the computer itself), 20 s to make a valid offer, one nearby transfer at a time. The one place is taken only when a valid offer has arrived.
- **Platform:** both.
- **Acceptance:**
  - Given B declined an offer from a LAN peer, when the peer sends again within 60 s, then B sees nothing.
  - Given silent connections fill all places, when 20 s have passed, then a real sender gets through.
  - Given one nearby offer is open, when a second peer sends, then the second is turned away and the first goes on.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-012`, *Second verification*; `P2C` C231 (changelog says 30 s, the code 20 s); `NearbyServiceTests.Only_one_incoming_transfer_at_a_time`, `.Silent_connections_do_not_take_the_transfer_slot`, `.Silent_handshakes_time_out_and_return_their_permits`, `SharingSecurityHardeningTests.NearbyService_enforces_decline_cooldown_per_ip_handshake_cap_and_query_throttle`

### BEA-013 Progress and cancel
- **Behaviour:** Both sides show a bar and the percentage of all bytes, with *Cancel*. One transfer runs at a time in the whole app. Result cards stay 5 s, saved files 8 s, errors 10 s.
- **Edge cases:**
  - The sender cancels, before **or during** the transfer: the receiver sees "Sender cancelled".
  - The receiver cancels during the transfer: the connection ends; the sender sees `HM-R03`, because old and new Holm have no message for it.
  - The own cancel shows "Cancelled", without an error code.
  - There is no resume: a new send starts from zero. A batch of only empty files ends at 100 %.
  - **No pause of 30 s:** after the yes, the receiver gives up when the next piece has not arrived **completely** within 30 s. The sender therefore sends small pieces (old Holm at most 64 KiB) so that a slow line manages, and never pauses that long, also not between two files or before the end. If it happens, both sides show an error and the receiver keeps nothing.
  - "Sent" shows only after the receiver has confirmed that everything arrived; the sender sets no time limit for that. The receiver says nothing between its yes and this confirmation, because old Holm would take it for a fault.
  - After the confirmation, a no or a cancel, the side that said it hangs up at once. The other side first reads what has already arrived, so that this is never shown as a broken connection.
  - Exactly the offered number of bytes is sent per file: what a file gained meanwhile is left out. A file that shrank or vanished ends the transfer (BEA-023).
  - In winter the bar can be a ribbon (DSN-029).
- **Platform:** both.
- **Acceptance:**
  - Given a running transfer, when the receiver cancels, then none of its files stays in Downloads and the sender sees an error.
  - Given a running transfer, when the sender cancels, then a receiver with 2.10.1 and one with the new app both show "Sender cancelled" and keep none of its files.
  - Given a sender that goes silent in the middle, when 30 s have passed, then the receiver shows an error and none of the files stays.
  - Given a line of 10 KB per second, then a file of 1 MiB arrives at a 2.10.1 receiver.
  - Given a receiver that confirms, or says no, and hangs up in the same moment, then the sender shows "Sent to X" or "X declined", not an error.
  - Given a log file that grows while it is sent, then it arrives with the offered size and the send succeeds.
- **Old behaviour:** A sender who cancelled during the transfer just hung up, so the receiver read "the connection dropped". Old receivers already understand the cancel message at that point.
- **Status:** `keep, fix` (a cancel during the transfer is announced)
- **Source:** `analysis/beam.md BEA-013`, contract section 3; `P2S` T111; `P2C` C054

### BEA-014 Received files are saved safely
- **Behaviour:** Files land in the user's Downloads folder under a cleaned name. An existing file is never overwritten: `photo (1).png`, `photo (2).png`, … On Windows they get the "from the internet" mark. If anything goes wrong, **no** file of that batch stays.
- **Edge cases:**
  - A name never leads into another folder and never holds forbidden, invisible or text-direction characters, reserved device names or a leading dot, on both systems (a file for Linux must also be harmless on Windows). At most 150 characters; an extension of up to 20 characters is kept. An unusable name becomes `file`. Full rules and examples: contract section 3.
  - A link that already has the target name counts as taken; Holm never writes through it.
  - More data than offered is refused, and nothing of the batch stays.
  - Free space on **the drive that holds Downloads** must be more than the total plus 50 MiB. Otherwise the receiver sees "Not enough space" with the size needed, and the sender gets a no. If the space cannot be read, the transfer goes on.
  - The disk fills up during the transfer: `HM-F01 · the disk is full` on both systems (SET-023).
  - Downloads is a link, or cannot be written: the receiver is told, and the sender gets the no **before** any data is sent.
  - Two files of one batch with the same name: the second is numbered.
- **Platform:** both. Windows: the user's Downloads folder, wherever it was moved. Linux: `XDG_DOWNLOAD_DIR`, else `~/Downloads`; no internet mark.
- **Acceptance:**
  - Given `a.txt` exists, when `a.txt` is received, then `a (1).txt` appears and `a.txt` is unchanged.
  - Given file 3 of 5 breaks off, then none of the 5 stays.
  - Given the offered name `..\..\Windows\evil.exe`, then `evil.exe` is in Downloads and nowhere else.
  - Given these offered names, then these files appear, on both systems: `CON.txt` → `_CON.txt`; `.bashrc` → `_bashrc`; `x:y?.txt` → `x_y_.txt`; `a` + line break + `b.txt` → `a_b.txt`; `invoice.pdf` + 80 blanks + `.exe` → `invoice.pdf .exe`; `...` or no name → `file`.
  - Given a file offered with 10 bytes, when 11 bytes come, then the transfer ends and no file stays.
  - Given Downloads holds a link `a.txt` to another file, when `a.txt` is received, then `a (1).txt` appears and the other file is unchanged.
  - Given Linux with a full `/home` and an empty `/`, when a file is accepted, then the receiver reads that there is not enough space and nothing is written.
- **Old behaviour:** Linux measured the space on `/`, not where Downloads is. Too little space showed the receiver "the connection dropped". A linked Downloads folder failed only after the yes was sent.
- **Status:** `keep, fix` (right drive, honest message, check before the yes)
- **Source:** `analysis/beam.md BEA-014`; `P2C` C016, C017, C031; `FileTransferTests.Accepted_files_arrive_complete_and_marked_as_downloaded`, `.Existing_files_are_not_overwritten`, `.A_path_in_the_file_name_cannot_escape_the_target_folder`, `.More_data_than_offered_is_refused_and_the_partial_file_removed`, `.A_dropped_connection_mid_file_leaves_no_partial_file`, `.SafeFileName_keeps_only_a_plain_name`, `.SafeFileName_shortens_long_names_but_keeps_the_extension`, `SharingSecurityHardeningTests.FileTransfer_SafeFileName_and_multi_file_abort_cleanup_work`

### BEA-015 Open or show what arrived
- **Behaviour:** The card "Saved X (+n more) / From S · in Downloads" offers *Open* and *Show* for 8 s. *Show* selects the file in the file manager. Both act on the first file. If **any** file of the batch is dangerous (SET-024), there is only *Show*.
- **Edge cases:**
  - Dangerous means by extension, without an extension, or by content; one and the same check for friends, own computers, LAN, codes, phone and a text kept as a file (BEA-018). A file that cannot be read for the check counts as dangerous.
  - The file was moved, deleted or taken away by antivirus software meanwhile: Holm keeps running and says that the file is gone.
- **Platform:** both. If a Linux file manager cannot select a file, the folder opens.
- **Acceptance:**
  - Given `setup.exe`, a file `README` without an extension, or a program renamed to `photo.jpg` arrives, then there is no *Open*.
  - Given `photo.jpg` and `setup.exe` arrive in one batch, in either order, then there is no *Open*.
  - Given the file was deleted, when *Open* is clicked, then a short message shows and Holm runs on.
- **Old behaviour:** If a file was missing, the card simply closed.
- **Status:** `keep, fix` (check all files, one check, say when the file is gone)
- **Source:** `analysis/beam.md BEA-015`; `P2C-028`; `P2C` C135, C284, C303, C360; `P2S` T109; `FileTransferTests.Newly_blocked_extensions_are_never_opened`, `SharingSecurityHardeningTests.SharingGuards_IsDangerousReceivedFile_blocks_extensionless_and_magic_byte_payloads`

### BEA-016 Send a folder as a ZIP
- **Behaviour:** With *Send folders as ZIP* on (`SendFolders`, default on) each dropped folder is packed to `<folder>.zip` ("Packing X… / As a ZIP, to send", with percent and *Cancel*), sent like a file and deleted afterwards. Files and folders dropped together go in one batch, files first. The receiver gets the ZIP; Holm never unpacks it.
- **Edge cases:**
  - Links inside the folder are skipped, a linked folder itself is refused.
  - Limits per folder: 32 levels, 10,000 files, 10 GiB. Exactly these numbers are still allowed. Beyond any of them, also if the folder only grows past one while it is packed, nothing is sent and the card names the limit. The ZIP counts as one of the 1000 files of a send.
  - **Files that cannot be read are left out, and the user is told how many**; a file that fails halfway is left out whole, never sent cut short. The same goes for folders that cannot be read.
  - Empty folders are kept, also inside. Dates a ZIP cannot hold (before 1980, after 2107) become the present time.
  - Names: a second folder of the same name becomes `Docs (2).zip`, then `(3)`. A whole drive `E:\` becomes `E.zip`. An unusable name becomes `Folder.zip`. Names inside the ZIP hold no invisible or text-direction characters, and none leads out of the folder.
  - Switch off: only folders dropped gives "Folders can't be sent – zip them first"; files and folders together send the files **and say that the folders were left out**.
  - Dropped on Phone without a network: the packing card closes, "Connect to Wi-Fi first" shows and the ZIP is deleted. With a link the ZIP lives until the link closes.
- **Platform:** both.
- **Acceptance:**
  - Given folder `Trip` with `a/b.jpg`, when sent, then the receiver gets `Trip.zip` with the entry `Trip/a/b.jpg`. Given a link inside, then it is not in the ZIP.
  - Given one of 10 files is locked, when the folder is sent, then 9 whole files arrive and the sender reads that 1 was left out.
  - Given *Cancel* while packing, then no ZIP remains.
  - Given a received ZIP with an entry `../evil.txt`, then only the ZIP itself is in Downloads; Holm unpacks nothing, also not on *Open* (that is left to the system's program).
- **Old behaviour:** Unreadable files and folders were left out without a word, a file failing halfway stayed in the ZIP cut short, folders in a mixed drop were dropped silently with the switch off, and empty subfolders were lost.
- **Status:** `keep, fix` (never leave something out silently)
- **Source:** `analysis/beam.md BEA-016`; `P2X` step 4 (BEA-016); `P2C-008`; `P2C` C110, C307, C372; `P2S` T091, T092; `P2T` S-099; `FolderPackTests` (all), `SharingSecurityHardeningTests.FolderPack_enforces_depth_file_count_and_byte_limits_and_OwnDevices_caps_seen`

### BEA-017 Beam copied text
- **Behaviour:** Right-click › *Beam text* › *Beam copied text…* opens the share view for the text on the clipboard ("Send the copied text"); a click on a target sends it. The receiver can take it straight to the clipboard (BEA-018). Available whenever Beam is on.
- **Edge cases:**
  - Marked private: "That's private (a password?) – not beamed". Nothing but blanks: "Copy some text first". Over 1 MiB: "That text is too long to beam / Send it as a file".
  - The Shelf refuses it: "A text can't go on the shelf". A phone gets it as a downloadable `.txt` file.
  - The text arrives exactly as copied, line ends included. Holm's own copy of it on the disk is deleted after sending (BEA-031). The text is never written to a log.
- **Platform:** both.
- **Acceptance:**
  - Given "hello" is copied, when it is beamed to a friend who accepts it as text, then their clipboard holds exactly "hello" and their Downloads is unchanged.
  - Given *Beamed text goes to the clipboard* is off here, then *Beam copied text…* is still available.
  - Given a text with umlauts, emoji and both kinds of line ends, when it is beamed between 2.10.1 and the new app in either direction, then the other clipboard holds the same text.
- **Old behaviour:** The switch for receiving also turned sending off: the entry was greyed out, although the switch speaks only of received text.
- **Status:** `keep, fix` (sending does not depend on the receiving switch)
- **Source:** `analysis/beam.md BEA-017`; `P2S-010`; `P2S` T117, T119; `P2C` C111; `P2T` S-100; `TextBeamTests.Ordinary_files_are_no_text`, `.Text_is_one_small_file`, `.Settings_from_before_text_beaming_still_load`

### BEA-018 Receive beamed text
- **Behaviour:** With *Beamed text goes to the clipboard* on (`BeamText`, default on) the question reads "Text from X / Copy it to your clipboard?" with *Copy* and *Decline*; then "Text from X copied / Paste it with Ctrl+V". With it off, the text is saved as a `.txt` file in Downloads. The switch is on the Beam settings page and in the right-click menu under *Beam text*.
- **Edge cases:**
  - An own computer copies it without asking.
  - Clipboard not available: the text is kept in Downloads as `.txt`, "From X (clipboard busy) · in Downloads". Not readable: "Couldn't read the text".
  - Only one single file of at most 1 MiB counts as a text; anything else marked as text is treated as ordinary files.
  - Whatever name was sent, the file ends in `.txt`; without a usable name it is `Beamed text.txt`.
  - The text is read as UTF-8. A byte order mark at the start is dropped, unreadable bytes become the replacement character; neither is an error.
  - Holm before 1.7 saves a text from the new app as an ordinary file.
- **Platform:** both.
- **Acceptance:**
  - Given a text offer named `run.exe`, when it is saved, then it is `run.txt`. Given two files marked as text, then they are ordinary files.
  - Given the settings window is open, when the user looks at the Beam page, then the switch is there.
- **Old behaviour:** The switch existed only in the notch's right-click menu.
- **Status:** `keep, fix` (switch also in the settings)
- **Source:** `analysis/beam.md BEA-018`; `P2S-010`; `P2S` T110, T118; `P2C` C345; `P2T` S-100; `FileTransferTests.A_text_offer_cannot_save_a_program_extension`, `.A_beamed_text_always_ends_in_txt`, `TextBeamTests.A_beamed_text_arrives_marked_as_text_where_the_receiver_wants_it`, `.Holm_before_17_reads_a_text_offer_as_an_ordinary_file`

### BEA-019 Send later
- **Behaviour:** With *Send later when a friend is offline* on (`SendLater`, default on) a send to a friend who could not be reached waits, also across restarts, and starts by itself when the friend's Holm is there. The card says "Couldn't reach X right now / It goes once you're both online" with *Don't send*. Waiting sends are rows in the open notch: "For X: name / Goes when their Holm is back" with *Don't send*. **A "no" does not delete a waiting send:** the row then says that X declined and offers *Try again* and *Don't send*; Holm does not try again by itself, also not after a restart (kept in `holm3.json`).
- **Edge cases:**
  - Only for friends: not for own computers, codes or LAN peers. A nearby send that switched to the friend's way (BEA-009) counts as one to a friend. Not when the inbox failed (BEA-004).
  - Holm asks for the friend every 15 minutes for 2 hours, then hourly, and leaves a "something is waiting" note after about 5 s and then every 6 hours: one note per friend, however many sends wait for them (FRD-031). After 7 days: "Couldn't reach X within a week".
  - Both computers must be on at the same time; nothing is stored on a server.
  - Each try is an ordinary new offer as in BEA-004, with a new secret. A waiting text is still offered as a text.
  - Several sends go one after another, about 30 s apart. Holm busy or the notch hidden here: tried again 30 s later. A try that fails without a no stays in the queue, and so does one the user cancels while it runs.
  - The user's own files are only remembered by path, so a changed file goes in its new form. Some are gone: the others go **and the user is told what is missing**. All gone: "Not sent to X: the files are gone". Files Holm made: SET-021, BEA-031.
  - Friend removed: "Not sent: X is no longer a friend". Switch off: rows stay as "Paused (Send later is off)" and nothing is sent until it is on again.
  - Chat messages do not use this queue, and there is no sending at a chosen time.
- **Platform:** both.
- **Acceptance:**
  - Given B is offline, when A sends and restarts Holm, then the row is still there, and the file is offered once B is online, without any action of A.
  - Given B (2.10.1) is in a fullscreen game when the waiting file is offered, then the row stays with "declined" and *Try again*; after *Try again* with B free, B is asked.
  - Given a queue saved by 2.10.1, when the new app starts, then its rows are there and are sent.
  - Given a waiting text, also one queued by 2.10.1, when the friend is back and accepts, then it lands on their clipboard, not in Downloads.
  - Given 7 days pass, then the row disappears with a message.
- **Old behaviour:** Every no deleted the waiting send for good, also the automatic one of a friend who was only busy or in a fullscreen game. Every waiting send left its own "something is waiting" notes. Missing files were left out silently. A send that was about to be repeated could still go out just after the switch was turned off (read from code).
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-019`, *Verification* (d); same feature seen from the chat: CHT-034, CHT-035; `P2S` T098, T120, T121; `P2C` C112, C114, C163, C373; `P2T` S-101, S-102, T-019, T-020; `SecurityStorageTests.Queued_files_live_in_the_private_data_folder_not_in_a_temp_folder`

### BEA-020 Send to a phone with a QR code
- **Behaviour:** Dropping on *Phone* shows a QR code with "Scan with your phone's camera", *Done* and *Copy link*. The phone's browser opens a page "Files from Holm" with name, size, *Download*, and *Open* for common pictures, videos, sound, PDF and `.txt`. Everything else, web pages included, can only be downloaded. No app, no cable, no cloud. The line beside the code follows the phone: "Use the same private Wi-Fi. The link is unencrypted.", "Your phone is connected", "Sending X · n%", "Sent X", then "Sent to your phone" or "All files are on your phone".
- **Edge cases:**
  - The link ends on *Done*, 15 s after every file arrived whole, or 10 minutes after it opened. **A download that is running at the 10 minutes is finished first**; no new one starts, and 30 minutes after the link opened everything ends in any case. Then "The link for your phone expired", unless everything was delivered.
  - A file counts as delivered when all of its bytes went out, also in several parts (video players fetch parts).
  - No Wi-Fi or cable network: "Connect to Wi-Fi first / Your phone needs the same network". Link cannot open: "Couldn't open a link for your phone". VPN and virtual networks are not used.
  - *Copy link*: "Link copied – it works on this Wi-Fi only", or "Clipboard busy, try again".
  - Repeated visits and downloads are fine while the link is open. A new link closes the old one. A file deleted meanwhile: the phone reads "This file is no longer there".
  - The QR view holds the notch while the link lives (OVL-027).
- **Platform:** both. A firewall can block the page; Holm cannot see that.
- **Acceptance:**
  - Given two files dropped on Phone, when a phone opens the page and downloads both, then the notch says "All files are on your phone" and the page no longer loads 15 s later.
  - Given a large download that started at minute 9, when minute 10 passes, then it still arrives whole.
  - Given a video, when an iPhone opens it, then it plays and can be moved forward.
- **Old behaviour:** The 10 minutes cut a running download. Files fetched in parts never counted as delivered, so the notch reported an expired link although everything had arrived.
- **Status:** `keep, fix` (10-minute cut; delivery in parts)
- **Source:** `analysis/beam.md BEA-020`; `P2C-008`; `P2C` C073, C074, C075, C083, C287, C309; `P2S` T185, T187, T189, T190; `P2T` T-045; `HOLM_DEV_LAN`: SET-028 (`P2T-003`)

### BEA-021 Receive from a phone
- **Behaviour:** *Receive from phone…* (right-click menu) or "From your phone" (Beam page) shows a QR code to a page "Send to your computer" with one button to choose photos and files. The computer asks once per batch, with the chime: "iPhone wants to send IMG_1.jpg +2 more · 8 MB. Accept only if it's yours." No answer in 60 s is a no. The files come one after another; each row on the phone shows percent and "On the computer ✓", the notch "Receiving X · n%" and "Received X · in Downloads". When the link closes: "Saved X (+n more) / From your phone · in Downloads" with *Open* and *Show* (BEA-015).
- **Edge cases:**
  - Files are saved as in BEA-014, but each on its own: a failed one does not remove the others. An upload that breaks off leaves nothing and can be tried again.
  - A yes is for that one phone and what it announced: number of files, total size, the first name, and (up to 32 files) all names. Anything more is refused, and when the announced files are there the yes is used up. A batch may have at most 1000 files and 100 GiB. Names are compared after cleaning, on Windows without regard to case, on Linux exactly.
  - A later file with a dangerous or missing extension is refused unless the first one, which the user saw, had the same; the row says "Not accepted on the computer".
  - If the first file fails, the others of that batch are refused; the user picks again.
  - The phone's name comes from its browser, first match: `iPhone`, `iPad`, `Android phone` or `Android tablet` (with the model in brackets if the browser tells it, at most 24 safe characters), `A Mac`, `A Windows PC`, `A computer`, else `A phone`.
  - The link ends on *Done* or 10 minutes after it opened, with the same rule as BEA-020: an **accepted batch that is running is finished first**, up to 30 minutes after the link opened. A yes has no shorter end of its own. If nothing arrived, the link closes without a message. Uploads that stand still for 60 s end.
  - Nobody can flood the user with questions: one question at a time in all, one open question per device, at most 10 batches per device and 32 per link that are open or were declined. What is over that is refused without a question.
  - The phone's question stays answerable: if a card for another offer covers it, it comes back afterwards and its 60 s count only while it can be seen. The phone leaving the page takes the question away.
  - Other answers on the phone: "Declined on the computer", "Not enough space on the computer", "Not sent. Still on the same Wi-Fi?".
- **Platform:** both.
- **Acceptance:**
  - Given a phone opens the page, when nobody accepts, then nothing is saved. Given a no, when the phone asks again with the same batch, then no second question appears.
  - Given a yes for 1 file of 10 bytes, when 11 bytes come, then they are refused; 10 bytes are saved. Given a yes for `photo.jpg` and one more, when `evil.exe` comes second, then it is refused.
  - Given a yes, when another device uses the same page address, then it is asked about anew and cannot use the first one's yes.
  - Given an open question from a phone, when the same phone asks for a second batch at the same time, then no second question appears.
  - Given an accepted video that needs 12 minutes, then it arrives whole.
  - Given an iPhone, then the question starts with "iPhone"; a Samsung browser that names its model gives "Android phone (SM-S911B)".
- **Old behaviour:** The end of the link, 10 minutes after it opened, cut a running upload. The yes had an end of its own, 10 minutes after the question arrived (not after the yes). A friend's offer covered the phone's question, which then ran out unseen.
- **Status:** `keep, fix` (10-minute cut; covered question)
- **Source:** `analysis/beam.md BEA-021`, *Unknowns* ("Settled while verifying"); `P2X` step 4 (BEA-021, twice); `P2C-008`; `P2C` C261, C287; `P2S` T186 to T188, T191, T316, T317; `PhoneReceiveTests` (all but `.A_link_that_offers_files_takes_none`), `SecurityRemediationTests.PhoneShare_enforces_session_file_count_and_byte_quotas`

### BEA-022 Chime for incoming files
- **Behaviour:** A short chime plays once with every question: friend, LAN, code, phone. It also plays during quiet hours, as in 2.10.1 (NTF-028).
- **Edge cases:** Not played when Holm accepts or declines by itself. *Mute pop-outs* does not hide the question (NTF-028 asks about one rule for all).
- **Platform:** both. Windows falls back to a system sound; Linux without a sound player stays silent.
- **Acceptance:** Given a question appears, then the chime plays once. Given quiet hours, then the question appears and the chime plays.
- **Old behaviour:** The chime also played during quiet hours, unlike the ring tone of a call.
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-022`; `P2F` *One table for all*; `P2C` C053; NTF-011, NTF-028

### BEA-023 Error codes of transfers
- **Behaviour:** A failed transfer shows "Couldn't send" or "Couldn't receive" with `Error HM-xxx · reason` for 10 s. The table of codes is SET-023. In a transfer they mean:

  | Code | When |
  | --- | --- |
  | `HM-R01` | the transit relay cannot be reached from this network (BEA-028) |
  | `HM-R02` | the relay was reached, or the LAN tried, but the other side did not come |
  | `HM-R03` | the connection broke off, or the other side hung up |
  | `HM-I01` | the friend's inbox did not take the note; the number of the answer shows |
  | `HM-C01` | the encryption did not match |
  | `HM-P01` | the other side sent something Holm does not understand |
  | `HM-F01` | a file on this computer: disk full, no permission |
  | `HM-X00` | anything else |

- **Edge cases:** No data for 30 s in the middle of a transfer: 2.10.1 shows `HM-R02`; **proposal:** `HM-R03`, because the other side had come (SET-023). What the user can solve gets plain words instead of a code for something else: not enough space (BEA-014), a folder over a limit (BEA-016), more than 1000 files or 100 GiB, a file that shrank or vanished while sending. 1000 files with long names in any script must still go, also to old Holm, which takes an offer of at most 1 MiB.
- **Platform:** both, with the same code for the same cause.
- **Acceptance:** Given the inbox answers 429, then `Error HM-I01 · the inbox answered 429` shows. Given 1001 files are dropped on a friend, then the user reads that 1000 is the limit. Given 1000 files on Windows whose names are 250 Chinese characters long, then a friend with 2.10.1 is asked. Given a file is deleted while it waits its turn, then the sender reads which file is missing.
- **Old behaviour:** Folder limits, too little space, more than 100 GiB and a shrunken file all read "the connection dropped"; more than 1000 files gave `HM-X00`. `HM-R01` hardly ever appeared.
- **Status:** `keep, fix` (right cause)
- **Source:** `analysis/beam.md BEA-023`; SET-023; `P2C` C204, C333; `P2S` T303, T318; `ErrorCodesTests` (both)

### BEA-024 Own transit relay
- **Behaviour:** The setting `Relay` (`"host:port"`, default none, only by editing `settings.json`) replaces the public transit relay for files, codes, calls and streams.
- **Edge cases:** Both sides need the same value; nothing tells the other side. An unreadable value counts as none. Only public addresses are allowed (SET-025), so a relay in the home or company network is refused, also if only one of a name's addresses is private; the error says so. The connection stays the same plain one on any port: `host:443` reaches an own relay there, but it is not HTTPS and uses no proxy. What a foreign relay answers is never trusted: if it is written to the log, then only printable ASCII and at most 120 characters. It is not shown to the user.
- **Platform:** both.
- **Acceptance:** Given `relay.example.org:4001` on both sides, then transfers use it. Given `10.0.0.5:4001`, then nothing connects and the card says that this relay address is not allowed.
- **Old behaviour:** A refused address was tried again every 3 s and ended in "isn't available" or "expired".
- **Status:** `unnecessary?` (no switch for it, unknown to the other side; it is useful only to someone who runs an own relay)
- **Source:** `analysis/beam.md BEA-024`; `P2X` step 4 (BEA-024; it says the relay's text is shown, but in the code it only reaches the log, see `Holm.Core/Sharing/RelayLink.cs:120-133` and `Holm.Core/ErrorCodes.cs:61-66`); `P2T` S-091; `SharingSecurityHardeningTests.RelayLink_blocks_non_public_ips_and_sanitizes_relay_error_replies`

### BEA-025 Counting for achievements
- **Behaviour:** After a confirmed send (LAN, code, friend, own computer) the number of files and the whole MiB count for the achievements (HUB-024).
- **Edge cases:** Below 1 MiB per send only the files count. A folder counts as one file, with the size of its ZIP. Sends to a phone do not count.
- **Platform:** both.
- **Acceptance:** Given 3 files of 2 MiB in total are sent, then files +3 and MiB +2. Given the send was declined, then nothing counts.
- **Status:** `keep`
- **Source:** `analysis/beam.md BEA-025`; HUB-024 (its note that folders add no size is wrong: the ZIP is counted, `Holm.App/NotchWindow.Achievements.cs:44-55`)

### BEA-026 Space between offers to one friend
- **Behaviour:** The new app never sends one friend file offers faster than an old Holm accepts them: at least 15 s after the last offer, and on average one per 30 s, with streams and calls counted together. A second send within that time waits by itself; the card says so and has *Cancel*. After a no the next offer waits out the friend's pause (30 s, longer when repeated). A restart does not shorten these times.
- **Edge cases:** This is the Beam side of FRD-031, which has the full table. Repeated tries of a waiting send (BEA-019) obey the same rule. Own computers and LAN peers are exempt.
  The friend's Holm counts when the offers arrive, in whole seconds, so the sender leaves a second or two more than the limit. The user's other computers use up the same limit. A nearby send that switches to the friend's way (BEA-009) counts too.
- **Platform:** both.
- **Acceptance:** Given a friend on 2.10.1, when three sends are started one after another, each as soon as Holm is free, then the offers go out at 0, 15 and 30 s at the earliest, a fourth not before 60 s, all four are shown or answered, and a chat message sent afterwards still arrives.
- **Old behaviour:** Old Holm did not space its offers: quick sends were dropped unseen, and three such offers made the friend's Holm ignore this user completely for 5 minutes or more.
- **Status:** `keep, fix` (a new duty of the sender)
- **Source:** `analysis/beam.md BEA-012` and contract section 5 ("Spacing"), *Second verification* correction 2; FRD-031, CAL-017, CRY-022 to CRY-024

### BEA-027 Answer "are you there?" and "something is waiting"
- **Behaviour:** When a friend's Holm asks whether this Holm is running, or leaves the note that files wait, this Holm answers "I'm here". That is what makes the friend's waiting files go out, also from an old Holm. The user sees nothing until the usual question of BEA-010 appears.
- **Edge cases:** A question counts for 30 s, a "something is waiting" note for 24 hours, so it is answered even if it was left while this computer was off. At most one answer per friend every 10 s. Strangers get no answer. With Beam off nobody is answered.
- **Platform:** both.
- **Acceptance:**
  - Given a friend with 2.10.1 has a file waiting for this user, when the new app starts, then the user is asked to accept it within about a minute, without any action on either side.
  - Given a "something is waiting" note that is 25 hours old, or one from a stranger, then no answer is sent.
- **Status:** `keep`
- **Source:** `analysis/beam.md` contract section 5 ("Send later uses no message of its own"), *Second verification*; FRD-013, CHT-035; `P2C` C062, C112

### BEA-028 Transfers over the internet: the transit relay
- **Behaviour:** Sends to a friend, to an own computer and by code meet on a free public relay of the magic-wormhole project (`transit.magic-wormhole.io`, port 4001). It passes on encrypted data and stores nothing. Holm keeps trying until the wait is over (40 s for a friend, 25 s on the friend's side, 15 minutes for the sender of a code, 3 minutes for its receiver). **If the relay cannot be reached from this network, Holm says exactly that**, with `HM-R01`, on the side where it is blocked: this network blocks the connection that transfers need; try another network, or send to someone nearby.
- **Edge cases:**
  - Company, school and hotel networks often allow only HTTPS (port 443). There these transfers cannot work today, although friends, chat and presence do. Calls and streams use the same relay (CAL).
  - The send to a friend stays in the queue (BEA-019) and goes from another network later, but the text does not blame the friend.
  - Only one side is blocked: the other side cannot know and sees "not available".
  - The relay sees both internet addresses and the times, and can estimate the size of each single file; never names, content or codes.
  - The wait covers everything until the two have met: finding the server, connecting, waiting, pauses. It does not limit the transfer. Within it Holm tries again 3 s after every failure, a hang-up or an unexpected answer of the relay. Each address of the relay gets 5 s, IPv4 first, so a network that swallows IPv6 does not use up the wait.
  - Holm uses no proxy for this connection.
  - The relay belongs to others: it can be slow, limited or gone. Its published source (release 0.5.0 of 2026-03-02, read on 2026-12-24; which version the public server runs is not known, and nothing was tried against it) has no limit for waiting, size or speed, and says nothing while one side waits.
  - **Two connections meet when their token is the same and their `side` is different; any two.** After a change of network a lost connection of our own can still be waiting there, and a new try with a new `side` would meet it: "X's notch is open" with nobody there. So the new app keeps **one `side` for all tries of one meeting**, sets the connection's keep-alive to 60 s, and connects again when the network changes while it waits. What remains: the partner can meet our lost connection once. Then the relay hangs up on our waiting one, and both sides try again within the same wait, as long as neither side has written a message of the transfer. A receiver that hears nothing for 10 s after `ok` does the same instead of showing an error.
  - The relay holds back up to about 10 MB for a slow receiver. The sender's bar can be that far ahead and stand at 100 % for a while; this is no reason to give up (BEA-013).
  - When one side hangs up, the relay still delivers what it has, but it may leave the other connection open. Each side knows from the messages when a transfer is over and never waits for the hang-up.
  - Any new way must be announced so that an old Holm is not affected; an old Holm knows only port 4001 (CRY-038). Only extra fields in the offer, the friend's note or the nearby announcement are safe; any new or changed message in the transfer itself makes an old Holm end it with `HM-P01`. A code has no room for such a field.
- **Platform:** both.
- **Acceptance:**
  - Given port 4001 is blocked, when a file is sent to a friend who is online, then the card says that the relay cannot be reached from this network, not that the friend is away. The same holds for a code on either side, and for a friend's incoming file.
  - Given the relay is reachable and nobody comes, then the text is "isn't available" or "expired" as before.
  - Given a friend on 2.10.1 and an open port 4001 on both sides, then files go in both directions.
  - Given a relay that drops the first connection, then the send still succeeds within the same wait.
  - Given the sender of a code loses its network without a goodbye while it waits, when it is back and the receiver then uses the code, then the file arrives, and until then the sender's card never says that somebody is there. (Test relay that pairs like the published source.)
- **Old behaviour:** A blocked port looked like an absent partner: "Couldn't reach X right now", "The code expired", "No sender found". Every try used a new `side` (read in the code; what follows from it after a change of network was not tried).
- **Status:** `decide`
- **Source:** `analysis/beam.md BEA-023`, contract sections 4 and 8, *Network endpoints* ("Restricted company network"), *Unknowns*; `P2C` C191; `P2S` T318; `RelayTests.A_file_travels_through_the_public_relay_with_only_the_code_shared`

### BEA-029 The phone link is safe against others in the network
- **Behaviour:** The phone page is only for those who see the QR code. Its address holds a long random part; without it nothing is shown or saved. The page exists only on the computer's own network address, only while the QR code shows, and only for the files offered; a page for sending takes no uploads.
- **Edge cases:**
  - The connection is not encrypted, and the card says so. Someone who can read the traffic in the same Wi-Fi can see the files.
  - Another web page open in a browser cannot use the link, and files opened from the page cannot run scripts or be framed. A request that names another host than the link's own address is refused.
  - Every answer, errors included, tells the browser: do not store it, do not guess its type, do not pass the address on to other sites, do not show it inside another page.
  - Only the page and the offered files can be fetched, by their place in the list: no folder, no other path, no other file of this computer. A page for receiving gives out no file.
  - Silent, slow or many connections from one address do not stop the phone: they are limited and closed (old values: 5 s for a complete request, 16 connections in all, per address 4 before and 6 after the right address part).
  - The page, its script and its addresses are spoken only with this same Holm, so they may be designed anew.
- **Platform:** both.
- **Acceptance:**
  - Given a wrong address part, then nothing is shown and nothing saved. Given a request that a foreign web page started, then it is refused.
  - Given many idle connections from one device, when the phone opens the page, then it loads.
  - Given a link that offers files, when something is uploaded to it, then it is refused.
  - Given the right address part but another host name in the request, then it is refused.
  - Given one offered file, when a second one, `..` or a path of this computer is asked for, then the answer is "not found".
  - Given any answer of the page, also an error, then its headers forbid storing, type guessing, framing and passing on the address; an opened file's headers also forbid scripts.
  - Given `page.html` is offered, then there is only *Download*, and the browser saves it instead of showing it.
- **Status:** `keep`
- **Source:** `analysis/beam.md` contract section 7, *Limits and constants* (phone rows); `P2C` C287, C309; `P2T` N-020; `PhoneReceiveTests.Without_the_secret_part_of_the_address_nothing_is_saved`, `.Silent_pre_token_clients_from_one_address_are_capped`, `.A_link_that_offers_files_takes_none`, `SecurityRemediationTests.PhoneShare_pins_session_to_client_ip_and_caps_connections_per_ip`, `SharingSecurityHardeningTests.PhoneShare_enforces_headers_origin_manifest_csp_and_post_token_cap`

### BEA-030 The question warns about programs and unverified senders
- **Behaviour:** If an offer contains a program, script or other dangerous file (SET-024), the question says so before *Accept*, wherever in the list that file is. An offer from a LAN peer is marked "nearby, not verified".
- **Edge cases:** Only names are known before *Accept*, so a disguised program is found afterwards (BEA-015). With several files the card names the first and the number of the others; the warning names the dangerous one. The check code of BEA-009 stays visible.
- **Platform:** both.
- **Acceptance:** Given an offer of `photo.jpg` and `setup.exe`, when the question shows, then it says that a program is included. Given a LAN peer, then the question says it is not verified.
- **Old behaviour:** Promised in the changelog of 1.15.2; the question said less.
- **Status:** `restore?`
- **Source:** `P2C-003` (`P2C` C232; belongs to BEA-009, BEA-010); `P2F` step 3 (removed code)

### BEA-031 Holm cleans up only what it made itself
- **Behaviour:** ZIPs and texts that Holm makes for sending, and texts it receives, are deleted as soon as they are not needed. What is left over from a crash is deleted at the next start. The user's own files are never touched.
- **Edge cases:**
  - In `Later` only folders with a queue id (32 hex digits) that no waiting send names are deleted; any other folder is left alone. Nothing is deleted after a failed load of the settings (SET-021). Links are neither followed nor deleted.
  - A path outside Holm's own temp folder is never deleted, whatever a setting says.
  - If a ZIP or text cannot be moved into the queue, the user is told that it could not be kept; no empty row appears.
- **Platform:** both. The folders are private to the user (SET-020).
- **Acceptance:**
  - Given a folder `notes` that someone put into `Later`, when Holm starts, then it is still there; an unused folder with a queue id is gone.
  - Given Holm was killed while beaming or receiving a text, when it starts again, then no copy of that text is left in its temp folders.
- **Old behaviour:** The start-up clean-up deleted **every** folder in `Later` that no send named, without looking at its name. Left-over texts stayed in the temp folder, because only ZIPs were cleaned up. A file that could not be moved into the queue was lost silently.
- **Status:** `keep, fix` (check the id; clean up texts too; no silent loss)
- **Source:** `analysis/beam.md BEA-016, BEA-017, BEA-019`, *Persisted data and settings*, *Verification* correction 6; `P2X` step 4 (BEA-016); SET-020, SET-021; `FolderPackTests.Forgets_only_its_own_zips`, `SecurityStorageTests.Only_guids_name_a_queue_folder`

### BEA-032 Beam a text from the clipboard history
- **Behaviour:** Each text on the clipboard page has a button that beams it: the share view opens as in BEA-017.
- **Edge cases:** As BEA-017. Not on pictures. Hidden while Beam is off.
- **Platform:** both.
- **Acceptance:** Given a text from an hour ago in the clipboard history, when its Beam button and then a friend are clicked, then the friend is offered that text, and this computer's clipboard is unchanged.
- **Old behaviour:** Promised since 1.7.0 and present up to 1.12.11; missing since the move to the present interface (1.13.0).
- **Status:** `restore?`
- **Source:** `analysis/beam.md BEA-017` (`CHANGELOG.md:701`); old code `git:v1.12.11:WinNotch/MainWindow.Clipboard.cs:252`; page: TLA-019

## Cross-area behaviour

- Beam off also ends friends, presence, inbox, chat and calls: BEA-001 → HUB-017, FRD-008, FRD-013, CAL. A running stream was not ended by the old app: CAL-009.
- Settings page "Beam" with its switches, and the Beam tool in the tool bar: BEA-001, BEA-016, BEA-018, BEA-019 → HUB-017, OVL-034, TLA-001. `Beam`, `SendFolders`, `BeamText` and `SendLater` travel with the account, `Relay` and `SendQueue` do not: SET-018.
- Share view and phone view as states of the notch; a task card lies above both: BEA-002, BEA-020 → OVL-026, OVL-027.
- Shelf chip: BEA-002 → TLA-028. Screenshot card *Send*: BEA-003 → TLB-008. Chat "+": BEA-003 → CHT-032.
- One copied text is searched in a fixed order; the first code found wins: BEA-007 → FRD-030, TLA-016.
- Files, streams and calls share the two places for automatic declines, the spacing and the pause after a no: BEA-011, BEA-012, BEA-026 → CAL-014, CAL-017, CRY-022 to CRY-024, FRD-031.
- A pending friend request no longer makes Holm busy for incoming files: BEA-011 → FRD-030.
- A friend coming online starts waiting files; removing a friend drops them: BEA-019 → FRD-013, FRD-022. CHT-034 and CHT-035 describe the same queue; count it once, here.
- A new profile name is announced nearby: BEA-008 → FRD-016, ACC-013.
- Own computers in the share view: BEA-005 → FRD-019. Faces and initials: BEA-002 → FRD-028.
- Dangerous files, private temp folders, waiting files, error codes: BEA-014, BEA-015, BEA-023, BEA-031 → SET-020, SET-021, SET-023, SET-024.
- An offer shows during quiet hours and with muted pop-outs: BEA-010, BEA-022 → NTF-011, NTF-028.
- Sends count for achievements: BEA-025 → HUB-024. Winter ribbon on the bar: BEA-013 → DSN-029.
- All texts of this chapter are translated (SET-027). In the old app these stayed English in every language: "One friend is online.", "{n} files", "{n} folders", "Receiving X · n%" (phone), "Declined. Nothing was saved.", "a text", and the phone's pages.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| BEA-001 | The Beam switch also turns off friends, chat and calls. Should it stay one switch? | a) one switch, but its text says so clearly and it also closes a phone link; b) two switches: "send files" and "friends, chat and calls" | a |
| BEA-005 | When a send to the own second computer is repeated, may the receiver ignore the repetition? | a) yes; b) leave, some sends may end as "declined" | a |
| BEA-007 | Should "Receive with copied code" say that Holm is busy, instead of doing nothing? | a) yes; b) leave | a |
| BEA-008 | Which name should Holm show nearby while no profile name is set? | a) just "Holm" as long as no name is set; b) nearby starts only after the user gave a name; c) the account name | a |
| BEA-011 | A friend sends while you play in fullscreen or Holm is busy: Holm says no by itself. And with Beam off the sender gets no answer and waits 40 s. Is that right? | a) keep both, but tell you afterwards that someone tried; b) also give no answer when busy: the friend waits 40 s and their Holm tries again later; c) keep as it was, without telling you | a |
| BEA-013 | Should the receiver be told when the sender cancels in the middle? | a) yes (old Holm understands it); b) leave "connection dropped" | a |
| BEA-014 | When the disk is full, say so, and measure the drive that really receives the file? | a) yes; b) leave | a |
| BEA-015 | Check every received file before offering *Open*? | a) yes; b) as before | a |
| BEA-016 | Tell the sender when files or folders were left out? | a) yes; b) leave them out silently | a |
| BEA-017 | May copied text be sent even if received text should not go to the clipboard? | a) yes; b) one switch for both | a |
| BEA-018 | Put the switch for received text on the Beam settings page too? | a) both places; b) settings only; c) menu only, as before | a |
| BEA-019 | A waiting send is deleted when the friend's Holm says no, even if the friend was only busy. Keep it? | a) keep it with *Try again*, no automatic repeat; b) repeat by itself later (may pester someone who really said no); c) delete it, as before | a |
| BEA-020 | Let a running download to the phone finish after the 10 minutes? | a) yes, up to 30 minutes; b) cut it, as before | a |
| BEA-021 | The same for uploads from the phone, and keep the phone's question when another card covers it? | a) yes; b) leave | a |
| BEA-022 | Should the chime for incoming files be silent during quiet hours? Decided with NTF-028. | see NTF-028 | Decided by the planner: as today, see NTF-028: the chime also plays during quiet hours |
| BEA-023 | Correct error messages that name the wrong cause? Decided with SET-023. | see SET-023 | as there |
| BEA-024 | An own transit relay can be set only in the settings file, and both sides need it. Keep it? | a) keep it hidden for compatibility; b) add it to the settings; c) drop it | a |
| BEA-026 | May Holm hold back a quick second send for some seconds, so that old versions do not ignore you? | a) yes, and show it; b) send at once and risk silence | a (same question as FRD-031) |
| BEA-028 | Sending over the internet fails in many company networks, because it needs port 4001. The rule is: free, no own server, works over 443. What do we do? | a) keep port 4001 only for compatibility with old Holm; b) add a way over 443 between new apps later; c) show an honest network error | c from the first version, a for as long as old Holms are in use, b later as its own project (no free relay over 443 has been chosen yet) |
| BEA-030 | Should the question warn about programs and unverified senders? | a) yes; b) no | a |
| BEA-031 | Delete only left-overs that are surely Holm's own, and also left-over texts? | a) yes; b) leave | a |
| BEA-032 | Bring back the Beam button in the clipboard history? | a) yes; b) no, copying it again and using the menu is enough | a |

## Not carried over

- **Holm for Android and "your phone in the notch"** (2.3.0): removed in 2.4.0. There is no phone app protocol to be compatible with (`P2F` step 3).
- **Verified LAN peers:** the old code has a place for a nearby peer shown without "(LAN)" and without a check code, but nothing ever marks a peer as verified. A real version would be a new feature (CRY-040).
- **A second key-exchange routine for nearby** that nothing calls (`P2F` step 3).
- **Separate checks for dangerous files:** there is one for everything (BEA-015, SET-024).
- **"A silent nearby connection is dropped after 30 s"** (changelog 1.15.2): the code uses 20 s, which BEA-012 keeps.
- **15 s wait for a friend** (changelog 1.5.2): replaced by 40 s long ago (BEA-004).
