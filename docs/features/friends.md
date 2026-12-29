# Friends (FRD)

Two people who have exchanged a code see each other in the notch: who is online, what they are doing, their picture, status and colour. From a friend's row the user can wave, chat, send files, stream, call, remove or block. There is no friend account: a friend is a public key plus an inbox on Holm's relay, and everything between friends starts with a small sealed note left in that inbox. The user's own computers, signed in to one Holm account, share one identity and one inbox, so they find each other too.

Features: 32 (5 from the delta or the second pass). Owner decisions: 28.

Everything here needs the **Beam** switch (default on, stored as `AirDrop`). "Both" under *Platform* means no difference and nothing hidden. "Old Holm" means 2.10.1 and earlier; 2.10.0 and 2.10.1 changed nothing in this area.

## Features

### FRD-001 Friend identity made on first use
- **Behaviour:** Nothing exists until it is needed: opening *Add a friend*, copying the long code, or the first send. Then Holm makes a key pair and an inbox name derived from it, stores the private key protected, and starts listening to the inbox. The name friends see is the profile name, or the computer account's name if that is empty. Stored in `FriendsKey` and `FriendsTopic`.
- **Edge cases:** Background work never makes an identity. Changing the name keeps key and inbox. If the stored key can't be opened (settings copied from another computer or user), Holm says so, keeps the stored key untouched and makes a new identity only after the user agrees, because every friend must then add the user again. The old sealed key and the chats are backed up first (CRY-004). If the user is signed in and the account holds the same identity, it is restored without a question. The friend list stays either way. A new identity clears incoming requests and the list of handled notes.
- **Platform:** both; the key is protected by the Windows user account, on Linux by the file `secret.key` next to the settings, which must move together with `settings.json`.
- **Acceptance:**
  - Given fresh settings and Beam on, when *Add a friend* opens, then an inbox name of the form `wnf-` plus 26 letters or digits is saved, and a restart shows the same friend code.
  - Given settings of old Holm with an identity, when the new app starts, then key and inbox name are unchanged.
  - Given a stored key that can't be opened, when Holm starts, then the user is told and the stored key is still in the file.
- **Old behaviour:** An unreadable key was silently replaced by a new identity; the user only noticed that friends no longer answered.
- **Status:** `keep, fix` (no silent replacement of an unreadable identity)
- **Source:** `analysis/friends.md FRD-001`, `analysis/crypto.md CRY-001, CRY-002`; `FriendInviteTests.A_new_inbox_is_named_after_its_read_token_and_an_old_one_keeps_its_token`

### FRD-002 Invite code to give away
- **Behaviour:** *Add a friend* shows a code `HOLM-XXXX-XXXX-XXXX-XXXX`. It works for 12 hours and adds one friend without a question. Buttons: *Copy code*; *Copy invite message*, which copies a sentence with the code and the download address in the user's language; *Revoke and renew*. A note under the code says until when it works ("tomorrow, " plus the time if it outlives today) and that it adds one person. Stored in `FriendInvites`.
- **Edge cases:**
  - The same code is shown again while it has more than 1 hour left, otherwise a new one is made.
  - *Revoke and renew* first publishes the new code, then forgets all older ones. The old card stays on the relay until it expires; whoever still uses it causes a normal question instead of an automatic friendship.
  - If the code is used or runs out while the page is open, the page stops offering it and shows a new one.
  - "Code copied", "Message copied: paste it into any chat" or "The clipboard is busy, try again" replaces the note for 3 s, then the note returns, also after several copies in a row.
  - No connection: "No code yet", the reason, copy buttons off, *Revoke and renew* reads *Try again*. Beam off: the page asks to turn on Beam.
  - Expired codes are remembered for 24 hours, so a request made in time but read later is still judged correctly.
- **Platform:** both.
- **Acceptance:**
  - Given a code with 2 h left, when the page is opened again, then the same code is shown.
  - Given *Revoke and renew* was clicked, when someone uses the old code, then the user is asked instead of getting a friend automatically.
  - Given a code is shown, when *Copy invite message* is clicked twice within 3 s, then the clipboard holds the sentence with this code and 3 s later the note about the validity is back.
  - Given the page is open, when someone uses the code, then the used code can no longer be copied.
- **Old behaviour:** A used code stayed on the open page and could still be copied (read from code). A second copy within 3 s left "Code copied" standing. The message pointed to `github.com/ademerci/Holm`, written into all five translations.
- **Status:** `keep, fix` (used code stays visible, stuck feedback, download address)
- **Source:** `analysis/friends.md FRD-002`, `P2S-003`; `analysis/crypto.md CRY-009`; `FriendSecurityTests.Renewing_an_invite_revokes_earlier_codes`, `InviteAndReplaySecurityTests.Invite_is_single_use_and_revocation_prevents_auto_accept`, `RelayInboxTests.An_invite_needs_one_server`; old page checked at `Holm.App/AddFriendPage.cs:149-219`

### FRD-003 Add a friend with an invite code
- **Behaviour:** The user types or pastes a friend's code, alone or inside other text, and presses *Add friend* or Enter. Holm looks up the friend's card, sends a request that proves knowledge of the code, and waits up to 25 s. If the friend's Holm runs, both are friends at once and exchange profiles. If not, the user reads "Sent to {name}. You'll be friends as soon as their Holm is on." and it completes later.
- **Edge cases:**
  - The field has the focus when the page opens. The button is active from 10 characters and while nothing is being added. Small letters, missing dashes and look-alike characters in an invite code are accepted. The result stands under the field; the field is emptied only on success.
  - Own results for: own code, already friends (nothing changes), unknown or expired code, declined, no connection.
  - A code made a moment ago may not be there yet: Holm looks a second time after 2 s.
  - A code works for one person. A second person with the same code causes a normal question.
  - If the inviter's automatic "yes" can't be delivered, the inviter is asked by hand instead.
  - A proof is only valid if the request was both sent and received no later than 5 min after the code's end, and the two times differ by at most 10 min.
  - Wrong proofs are limited (5 per sender in 10 min, 60 per minute in total, and never more than a stranger's 3 requests in a burst); above that they are dropped. So the 4th wrong proof in quick succession is already lost. Old Holm enforces the same numbers. A request with a right proof counts against no limit.
- **Platform:** both.
- **Acceptance:**
  - Given A shows a code and is online, when B enters it, then within 25 s each has the other in the list and A's code is used up.
  - Given C uses the same code later, then A is asked.
  - Given 9 characters in the field, then the button is off and Enter does nothing.
  - Given A declines within the 25 s, when B is waiting, then B reads that A declined.
- **Old behaviour:** A decline during the 25 s was shown as "Sent to {name}…" (read from code).
- **Status:** `keep, fix` (a decline is reported as a decline)
- **Source:** `analysis/friends.md FRD-003`, `P2S-003`; `analysis/crypto.md CRY-010, CRY-011`; `InviteAndReplaySecurityTests` (both), `FriendSecurityTests.Wrong_invite_proofs_are_throttled_per_sender_and_globally`, `FriendInviteTests.A_request_made_with_a_code_carries_its_proof`, `FriendInviteOnlineTests.A_friend_finds_the_card_behind_a_code_on_the_server`; `Holm.Core/FriendsService.cs:626`

### FRD-004 Add a friend with a long friend code
- **Behaviour:** *Copy my long friend code* copies a text starting with `WNF1.`. Whoever enters or copies it can send a request, which the owner must accept. The code never expires.
- **Edge cases:** The text is case-sensitive: the entry field must leave a pasted long code exactly as it is and may only turn invite codes into capitals. Own code, existing friend, damaged text ("That isn't a Holm code") and a code naming a server Holm doesn't trust ("That code isn't valid.") each have their own answer. Holm before 2.4.0 can't read its inbox on the relay (FRD-032), so a long code does not connect such a friend.
- **Platform:** both.
- **Acceptance:**
  - Given a valid long code, when it is pasted into the field, then it is recognised unchanged and a request is sent.
  - Given `holm 7kq2 x9xf 4m8p 2rtv` in small letters, then it is still recognised as an invite code.
- **Old behaviour:** The field turned everything into capitals and so destroyed every pasted long code: "That isn't a Holm code". Only the offer after copying (FRD-030) worked. The page recommended the code "for Holm 1.9.5 or earlier".
- **Status:** `keep, fix` (field damages long codes)
- **Source:** `analysis/friends.md FRD-004`, `P2S-003`; `FriendSecurityTests.Add_friend_boundaries_reject_non_p256_or_unsafe_cards_before_saving_or_networking`

### FRD-005 Friend requests: list, accept, decline, withdraw, resend
- **Behaviour:** An incoming request appears in the notch (FRD-029) and stays on *Add a friend* with *Accept* and *Decline*; the sidebar entry shows how many wait. The user's own open requests stand there too ("joins as soon as their Holm is on" or "still has to accept your request") with *Withdraw*. Requests survive a restart and leave the list after 2 days.
- **Edge cases:**
  - A "yes" counts whenever it arrives. Holm therefore remembers an unanswered request longer than it lists it: at least 11 days (2 days to arrive, 2 days in the other list, 7 days the answer can wait on the relay). Only the person who was asked can answer.
  - Asking again repeats the same request, so an older *Accept* button still works and the other side sees one entry. After a withdrawal a new request needs a new id: old Holm ignores a withdrawn one until its restart.
  - Withdrawing after the other side accepted ends the friendship on both sides, but only for that request and that sender. If the withdrawal can't be delivered, the user is told.
  - An answer that can't be sent leaves the request in the list and shows the reason.
  - A request from someone who is already a friend is accepted without asking and refreshes their card; this repairs friendships known to one side only.
  - An asker on old Holm forgets an open request older than 2 days at its next start, or when it makes an invite code, and then ignores a "yes" without a sign. The user then has a friend who doesn't have the user. It is repaired when that person asks again; Holm can't notice it by itself.
  - A request older than 2 days by either the sender's or the relay's clock is ignored. At most 32 requests wait; more are ignored, except that one with a valid invite code replaces the oldest.
  - If another friend has the same name, the request warns about it.
- **Platform:** both.
- **Acceptance:**
  - Given a request sent twice without an answer, when the receiver accepts the first card, then both are friends.
  - Given A asked B, B accepts after 3 days, and A restarted Holm in between, when B's answer arrives, then both are friends and A is told.
  - Given a request older than 2 days, when it arrives, then nothing is shown.
  - Given a waiting request, when the receiver restarts Holm and the sender withdraws, then the entry disappears.
- **Old behaviour:** Own requests older than 2 days were deleted at the next start or when a code was made; a later "yes" was ignored, so one side had a friend and the other didn't. A withdrawal that couldn't be delivered was only logged.
- **Status:** `keep, fix` (late acceptance is lost; failed withdrawal is silent)
- **Source:** `analysis/friends.md FRD-005`, `P2S-002`; `RelayInboxTests.Resending_a_request_keeps_the_original_accept_button_working`, `.An_unanswered_request_survives_a_settings_reload_and_can_be_withdrawn`, `.Live_file_offers_tolerate_sender_clock_skew_and_45_second_patience_while_requests_stay_strict`, `FriendsServiceSecurityHardeningTests.BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping`, `.Repair_friend_request_replies_to_updated_relay_card_when_legacy_ntfy_disabled`

### FRD-006 "Added you" and add back
- **Behaviour:** Old Holm sends an "added you" note in two cases only: when its inbox moves to the relay, and when it takes over an account's identity. *Add back* sends none. From a stranger it shows "{name} added you as a friend" with *Add back* and *Not now* for 30 s (a short line if the notch is busy) and stays on *Add a friend*. *Add back* adds the person at once, without another question. From a friend it silently refreshes that friend's saved card. The new app sends the note in the same two cases, to friends who may still hold an old card without a server (FRD-010), and after *Keep this computer's* friend code (ACC-017).
- **Edge cases:** A card naming a server Holm doesn't trust, or the user's own inbox, is ignored. A friend's card can never move from the relay to another host this way. At most 32 offers wait. If another friend has the same name, the card says "Another friend already uses this name — verify before adding". The offer survives a restart (kept in the new app's own file `holm3.json`).
- **Platform:** both.
- **Acceptance:**
  - Given friend B, when B's note names `https://evil.example` as server, then B's saved card is unchanged.
  - Given a stranger's note arrived, when Holm is restarted, then *Add back* is still offered on the page.
- **Old behaviour:** Offers were kept in memory only and were gone after a restart, although the note counted as handled.
- **Status:** `keep, fix` (offers lost on restart)
- **Source:** `analysis/friends.md FRD-006`, `P2F-002`; `FriendsServiceSecurityHardeningTests.Stranger_GroupInvite_and_untrusted_server_switch_are_rejected`

### FRD-007 Reaching friends through inboxes
- **Behaviour:** Every note goes by HTTPS to the friend's inbox on Holm's relay. Notes never take a local or direct route; files, streams and calls then use their own connection (BEA, CAL). Notes are sealed for the friend: the relay sees only sender, receiver, time and size.
- **Edge cases:** Holm contacts only servers it trusts (FRD-009, FRD-011, FRD-032); others are refused before a connection is made. A failed send is never hidden: chat shows *Failed* with a retry, files and calls show the reason. An accepted note isn't proof of delivery either if the relay has cut this address off (SRV-012). If a send to a nearby device fails and its name matches exactly one friend, the files go to that friend instead; with two friends of that name, or none, they don't.
- **Platform:** both.
- **Acceptance:**
  - Given the relay answers with an error, when a chat message is sent, then it is shown as failed and no other server receives it.
  - Given two friends named "Alex", when a nearby send to "Alex" fails, then nothing is sent to either friend.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-007`, `analysis/crypto.md CRY-026`; `RelayInboxTests.A_note_the_relay_refuses_goes_to_ntfy` (asserts the opposite of its name by default), `.A_note_for_ntfy_doesnt_go_to_the_relay`, `OwnDevicesTests.Unique_friend_fallback_matches_only_unambiguous_names`

### FRD-008 Following the own inbox
- **Behaviour:** While Beam is on and an identity exists, Holm keeps one connection to the relay open. Notes arrive at once; notes left while Holm was closed (up to 7 days) arrive at the next start.
- **Edge cases:** A lost connection is retried after 2 s, then ever more slowly up to 2 min, and from 2 s again only after a connection that held for at least a minute. If the relay refuses the inbox (401), Holm does not go on trying: each wrong token is a serious fault there (SRV-027; old-style inboxes SRV-031). A silent connection is noticed within about a minute (question every 30 s, 30 s to answer). A note that arrives twice is shown once. The place up to which the inbox was read moves on only when a note was handled, so notes that still wait inside Holm (FRD-025) aren't lost when Holm ends. The age of a note is measured by the relay's clock, so a wrong clock on this computer doesn't hide it. In company networks the connection must also work through the system's proxy, including a proxy with a private address; the rule "public addresses only" applies to the relay, not to the proxy.
- **Platform:** both.
- **Acceptance:**
  - Given Holm was closed for an hour while a chat message was sent, when it starts, then the message appears exactly once.
  - Given the network drops for a minute, when it is back, then notes arrive again without a restart.
  - Given a system proxy at `10.0.0.5`, when Holm starts, then the inbox connects through it.
  - Given a local relay that answers 401, when Holm runs for an hour, then it has asked with that token only once.
- **Old behaviour:** Holm refused every connection to a private address and so probably also a private company proxy (read from code, not tested). It repeated a refused connection every 2 min at the latest, and started again at 2 s after every connection, however short.
- **Status:** `keep, fix` (company proxies)
- **Source:** `analysis/friends.md FRD-008` and *Unknowns*; `RelayInboxTests.An_inbox_moves_to_the_relay_and_friends_on_older_Holm_keep_reaching_it` (catch-up part), `RelayWorkerTests.Notes_invites_presence_and_catching_up_work_on_the_Worker`

### FRD-009 Own inbox server
- **Behaviour:** `FriendsServer` (default empty, only by editing the settings file) replaces the relay with one ntfy-compatible server of the user's own. The friend code then names it.
- **Edge cases:** Unsafe, local or blocked addresses are removed at start and Holm uses the relay again. Such a user can only exchange notes with friends who configured the same server, because nobody else trusts it.
- **Platform:** both.
- **Acceptance:** Given `FriendsServer` is set to a valid address, when Holm starts, then it listens only there and never contacts the relay for its inbox.
- **Status:** `decide` (kept hidden, as in 2.10.1)
- **Source:** `analysis/friends.md FRD-009`; `RelayInboxTests.An_inbox_on_a_server_of_ones_own_stays_there`, `BridgeBlockTests.Saved_and_adopted_blocked_fork_inbox_servers_reset_to_holm_relay`

### FRD-010 Taking over an inbox from before the relay
- **Behaviour:** The relay is the inbox from the first start on; there is no "not moved yet" state for new users. If settings of old Holm say that the inbox hasn't moved (`FriendsRelay` false), the new app keeps key and inbox name, uses the relay, and tells **every** friend the new address once with an "added you" note (FRD-006). If the inbox had already moved (`FriendsRelay` true), only the friends whose saved card names no server get this note, also once: old Holm never told them, so theirs may still hold a card without a server and then can't answer.
- **Edge cases:** Friends whose saved card names no server are told too, through the relay (FRD-032). The announcement happens once, also if Holm is closed in the middle: whoever wasn't told is told next time. It counts against the friend's limits (FRD-031). The relay takes notes for only 20 inboxes an hour per address that are new to it (SRV-009), so with more friends the rest follows later. An invite code taken over from such settings is still honoured but not shown again: its card may name ntfy.sh, so the page makes a new one.
- **Platform:** both.
- **Acceptance:**
  - Given old settings with `FriendsRelay` false and two friends, one with a card that names no server, when the new app starts, then key and inbox name are unchanged, the friend code names the relay, and both friends get exactly one note.
  - Given the relay can't be reached at first, when it can later, then the announcement goes out then.
  - Given old settings with `FriendsRelay` true and a friend on 2.10.1, each with a card of the other that names no server, when the new app has started, then a chat message arrives in both directions.
  - Given 50 friends to tell and a local relay that knows none of their inboxes, then all are told within a few hours and the relay has refused nothing.
- **Old behaviour:** Friends with a card that named no server weren't told and couldn't be reached any more, because ntfy.sh lost its trust in the same moment. New users started in the "not moved yet" state too, see FRD-032.
- **Status:** `keep, fix` (friends lost during the move)
- **Source:** `analysis/friends.md FRD-010`; `RelayInboxTests.An_inbox_moves_to_the_relay_and_friends_on_older_Holm_keep_reaching_it`, `FriendsServiceSecurityHardeningTests.MoveToRelay_stops_following_ntfy_by_default`

### FRD-011 Legacy ntfy.sh
- **Behaviour:** `AllowLegacyNtfy` (default off, only by editing the settings file) makes Holm also listen on the public server ntfy.sh, send to friends there, and use it if the relay fails. It serves friends on Holm before 2.4.0: versions before 1.18 know only ntfy.sh, and 1.18 to 2.3 listen on both but are refused by the relay today, because they show no read token (FRD-032, SRV-031).
- **Edge cases:** Requests, answers, files, streams and calls never fall back to ntfy.sh. It keeps notes about 12 hours and limits how many an address may send per day. The server sends a sign of life every 45 s; a connection that brings nothing for 100 s counts as dead and is made anew.
- **Platform:** both.
- **Acceptance:** Given the default, when Holm runs, then it never connects to ntfy.sh, also not on a fresh install.
- **Old behaviour:** 2.10.1 also listened on ntfy.sh until its first connection to the relay; 1.18 to 2.9.1 always listened on both.
- **Status:** `decide` (kept hidden and off by default, as in 2.10.1)
- **Source:** `analysis/friends.md FRD-011`; `RelayInboxTests.An_invite_goes_to_the_relay_only_and_legacy_ntfy_lookup_is_opt_in`

### FRD-012 Checking and sorting incoming notes
- **Behaviour:** Holm acts only on notes that were sealed for this user, come from a known sender, are fresh enough for their purpose, and weren't handled before. From strangers only requests, answers, withdrawals and "added you" count, plus group notes of a group they belong to.
- **Edge cases:** Everything a blocked person sends is dropped. Sender times more than 7 days and 5 min back or 5 min ahead are refused. For live offers the smaller of "age by the sender's clock" and "age by the relay's clock" counts, as long as the sender's clock is at most 10 min 45 s behind; so a wrong clock doesn't swallow a file offer. Unknown kinds from newer versions are ignored without a message. A repeated note is ignored, also after a restart and also if it came through two servers. Unreadable notes and strangers' spam never cause a file write. The handled notes remembered by old Holm are taken over, so nothing shows a second time; entries without a time are kept for another 7 days.
- **Platform:** both.
- **Acceptance:**
  - Given the same sealed chat message arrives twice under two ids, then one message shows, also after a restart.
  - Given a file offer from a sender whose clock is 10 min behind and which just arrived, then it is shown; given one that is 120 s old by both clocks, then it isn't.
  - Given 25 strangers send chat messages, pings and file offers, then nothing shows and the settings file isn't written.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-012`; `RelayInboxTests.A_mirrored_note_is_replayed_once_even_after_settings_are_reloaded`, `.An_authenticated_note_outside_the_sender_time_bounds_is_ignored`, `.Seen_note_retention_is_deduplicated_and_bounded`, `FriendsServiceSecurityHardeningTests.Rotating_strangers_cannot_pollute_FriendsSeen_or_leak_seenBySender_and_pruning_compacts`

### FRD-013 Who is online
- **Behaviour:** A friend counts as online for 2 minutes after their Holm last showed life. Holm sends no constant "I'm here": it asks only when it matters, namely the first 8 friends when the share view opens or files are dragged over the notch, the friends on *Active now* while that page is open, and a friend for whom something waits (BEA-019, CHT-037). The other Holm answers within a second or two. Only friends get an answer.
- **Edge cases:**
  - Signs of life: a question, an answer, a wave, a stream or call offer; and a chat message, reaction, edit, group note or "files are waiting" note that is at most 30 s old. File offers, profiles, requests, answers to requests and removals don't count.
  - Nobody is asked more than once a minute or answered more than every 10 s. On *Active now* a friend is asked again before the 2 minutes run out, and friends after the 30th are asked in turn. These are rules of the asking and answering Holm; what an old receiver and the relay accept is in FRD-031. With more than 20 friends the relay may refuse part of the first round, so it is spread out and chat goes first (SRV-027).
  - A failed send marks a friend offline. A friend coming online starts files that wait for them (BEA-019).
  - Nothing of this is saved.
  - **Privacy:** a friend sees that the user is online even if *Share my activity* is off. Only turning Beam off hides it.
- **Platform:** both.
- **Acceptance:**
  - Given both run Holm, when A opens the share view, then B shows as online within seconds; when B quits, then B shows as offline 2 min after the last sign of life.
  - Given *Active now* is open and B's Holm runs quietly for 10 min, then B never flips to offline.
  - Given a stranger asks whether the user is online, then no answer is sent.
- **Old behaviour:** *Active now* asked only every 3 min, so quiet friends showed as offline for up to a minute each round; friends after the 30th were never asked there.
- **Status:** `decide` (should online status be visible with activity sharing off?)
- **Source:** `analysis/friends.md FRD-013`, `analysis/hub.md HUB-027`; `RelayInboxTests.Presence_is_passed_on_but_not_kept`

### FRD-014 Share my activity
- **Behaviour:** With *Settings › Friends › Share my activity* on (`ShareActivity`, default on) friends see one activity, the first that applies: streaming (in 2.10.1 also to whom; whether names are shown is decided with CAL-010), in a call (which app), a full-screen game, playing music (title, artist or player), a running timer (time left). The number of unlocked achievements goes along. It is sent only when a friend's Holm asks or answers (FRD-013).
- **Edge cases:** Off: friends see only that the user is online. Browsers and video players are not games. Paused music and timers don't count. The start time stays while the activity stays the same. Texts are cut at 80 characters. The fixed words are written in the sender's language. An unknown activity from a newer Holm shows the friend as just online. Activity disappears when the friend goes offline; the achievement count stays until Holm is closed. Neither is saved.
- **Platform:** both; which activities are found depends on music, full-screen and call detection there.
- **Acceptance:**
  - Given sharing is off, when a friend asks, then the answer holds neither activity nor achievement count.
  - Given music plays and a call starts, then friends see the call.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-014`, `analysis/hub.md HUB-025, HUB-026`

### FRD-015 Active now page
- **Behaviour:** The hub page lists friends as *Active now* (picture, name, badge, achievements, status, activity and since when), *Online* and *Offline*, each sorted by name, with *Message*, *Wave* and *Stream to*. On top it says what friends see of the user. It is refreshed every minute and on every change.
- **Edge cases:** No friends: a text and *Add a friend*. Nobody online: a hint that it refreshes. *Stream to* is missing for a friend who is streaming. Beam off: nobody is asked. A friend's face always belongs to that friend, never to someone with the same name (FRD-028).
- **Platform:** both; streaming and calls follow CAL.
- **Acceptance:**
  - Given a friend has listened to music for 12 minutes, when the page opens, then title, artist and "for 12 min" show within seconds.
  - Given the page is closed, then it causes no more questions.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-015`, `analysis/hub.md HUB-027`; exact texts: HUB-027

### FRD-016 Profile
- **Behaviour:** The user sets a name, a status, one of 6 colours for the initials, and a picture. A click on the round picture or *Choose picture…* opens the file picker (`.jpg`, `.jpeg`, `.png`, `.bmp`, `.gif`, `.webp`, or all files); Holm takes the middle square and makes it small enough for friends. *Remove picture* takes it off. A click on the chosen colour again returns to the colour the name gives. Everything previews at once; it is saved and sent only with *Apply* or Enter. Every friend then gets the new profile, offline friends when they are back. Stored in `ProfileName`, `ProfileStatus`, `ProfileColor`, `ProfilePicture`.
- **Edge cases:**
  - Name at most 40 characters, status 60; an emoji counts as one. Old Holm also cuts every received name at 40 UTF-16 units (a simple emoji takes 2, a joined one more), so the new app sends a name that fits, cut between whole characters. Empty name: the computer account's name. Friends keep the last name if none arrives, but an empty status, colour or picture is cleared on their side.
  - **A friend only takes a JPEG or PNG of at most 1500 bytes.** Holm shrinks and compresses the picture until it fits. A larger picture saved by old Holm is shrunk before it is sent. If it can't be made to fit, the editor says that friends won't see it.
  - A source over 8 MB or with a side over 8192 px is refused with a message that names the size; a file that is no picture with "Holm can't read this picture. Try a JPEG or PNG." An animated GIF becomes a still picture.
  - Quick edits: friends always end up with the last version (FRD-031).
  - A version counts as delivered only if the relay took it. A new friend gets the profile right away.
- **Platform:** both.
- **Acceptance:**
  - Given a normal photo is chosen and applied, when a friend on 2.10.1 receives the profile, then they see the picture.
  - Given three edits within a minute, then every friend ends with the last one.
  - Given a 300 x 200 photo, when it is chosen, then the preview shows its middle square.
  - Given blue is chosen, when blue is clicked again, then the initials have the colour of the name.
  - Given the page is left with *Discard*, then the old profile stays.
- **Old behaviour:** Pictures were saved as 64 x 64 PNG of any size; one over 1500 bytes, as most photos are, was silently left out and even removed the picture friends had. The third edit in a short time was refused by the friend's Holm but counted as delivered. A too large source got the "can't read" text.
- **Status:** `keep, fix` (pictures that never arrive, lost edits, misleading message)
- **Source:** `analysis/friends.md FRD-016`, `P2S-013`; the promise "under 1.5 KB" in the 1.8.0 changelog (`second-pass-changelog.md` C136) is not kept by `Holm.App/ProfileEditor.cs:217-253`

### FRD-017 Waves
- **Behaviour:** *Wave* greets a friend. Their notch shows "{name} waves at you" with *Wave back* and *OK* for 12 s (a 4 s line if busy). The sender reads "You waved at {name}". *Settings › Friends › Waves from friends* (`Waves`, default on) hides incoming waves; sending still works.
- **Edge cases:** Once per friend in 30 s and 20 per hour in total, counted separately for sending and showing; too early shows "You just waved at {name}, again in {n} s". A wave older than 2 min or from a stranger isn't shown. A clock set back doesn't block waving. If the wave couldn't be delivered, the user is told and may try again at once. The sender doesn't learn whether it was seen.
- **Platform:** both.
- **Acceptance:**
  - Given a wave 10 s ago, when *Wave* is clicked again, then nothing is sent and the waiting time shows.
  - Given no connection, when *Wave* is clicked, then the user reads that it couldn't be delivered.
- **Old behaviour:** "You waved at {name}" also showed when nothing was sent.
- **Status:** `keep, fix` (success shown for an undelivered wave)
- **Source:** `analysis/friends.md FRD-017` and *Friend cards without a server*, `analysis/hub.md HUB-028`; `WaveTests` (all)

### FRD-018 Developer badge
- **Behaviour:** Friends whose key is in a list built into the app carry an *Admin* or *Dev* badge beside their name.
- **Edge cases:** Only the key counts; a name or status claiming a rank gives no badge.
- **Platform:** both.
- **Acceptance:** Given a friend named "Admin" whose key isn't in the list, then no badge shows.
- **Status:** `unnecessary?` (decoration)
- **Source:** `analysis/friends.md FRD-018`, `analysis/crypto.md CRY-028`; `DevRankTests` (all)

### FRD-019 Own devices
- **Behaviour:** Computers signed in to the same Holm account find each other and appear as send targets under their computer name. Files between them are accepted without a question, except dangerous files and files without an extension (BEA-005).
- **Edge cases:**
  - When a signed-in computer connects, it asks once who else is there. **It repeats "I'm here" every 4 min only while another own computer is known.** With one computer, or without an account, nothing is repeated and no file is written while Holm is idle.
  - A computer is listed until 30 min after its last word. Opening the share view asks again, at most once a minute. Any own computer that asks gets an answer, at most every 10 s.
  - Control and text-direction characters are removed from the computer's name; an empty one becomes `Holm`. The same name with a new id replaces the old entry (reinstalled computer). At most 32 are listed.
  - A failed send removes the computer from the list until it reports again.
  - Files name their target; the other own computers ignore them. A repeated offer for the same send is not a second offer (BEA-005).
  - The computer's id (`DeviceId`) is never synced. The relay allows 8 connections per inbox, so at most 8 own computers can be online at once.
- **Platform:** both.
- **Acceptance:**
  - Given an identity but no account, when Holm idles for an hour, then it sends no such note and doesn't write `settings.json`.
  - Given two computers on one account, when the second starts, then each lists the other within seconds; both idle for an hour, then they are still listed. This also holds if one of them runs 2.10.1.
  - Given a send to an own computer fails, then it leaves the list until it speaks again.
- **Old behaviour:** The 4-minute repeat ran for everyone with an identity, even with one computer and no account: about 360 notes and 360 writes of the settings file a day. A failed send left the computer in the list (the code for removing it is never called).
- **Status:** `keep, fix` (repeat without a second computer; stale entry after a failed send)
- **Source:** `analysis/friends.md FRD-019`, `P2T-002`, `second-pass-tests.md` (sentence for FRD-019), `second-pass-coverage.md` (*Dead code*: forgetting a device); `OwnDevicesTests.Devices_count_while_they_spoke_lately`, `.The_same_device_under_a_new_id_replaces_the_old_one`, `.Names_are_cleaned_and_a_failed_send_forgets_the_device`

### FRD-020 Chats copied to the own other computers
- **Behaviour:** What the user writes, reacts, edits or changes in a group on one computer also shows on the user's other computers. Incoming messages reach all of them anyway.
- **Edge cases:** The copy is kept 7 days, so a computer that is off gets it later. It is sent only if the user is signed in to an account or another own computer was heard from. It is ignored if the partner isn't a friend there. A copy that couldn't be delivered is tried again later, also after a restart (CHT-011); it never affects the message itself. All copies go to the one own inbox and share its relay limits, 20 a minute and 100 an hour, over all chats together; what is over them waits.
- **Platform:** both.
- **Acceptance:**
  - Given two computers on one account, when computer 1 writes to Lena, then computer 2 shows the message as the user's own and not as unread, also if computer 2 starts an hour later.
  - Given no account and no other own computer, when a message is sent, then exactly one note leaves the computer.
- **Old behaviour:** The copy was always sent, so each message used two notes of the relay's allowance even with one computer. It was tried only once, for 20 s; if that failed, the message was missing on the other computer without a sign.
- **Status:** `keep, fix` (copies without a reader)
- **Source:** `analysis/friends.md FRD-020`, `analysis/chat.md CHT-011`; `OwnDevicesTests.A_message_and_reaction_sent_from_another_PC_sync_into_this_PCs_chat`, `.Own_chat_and_reaction_sync_notes_round_trip`

### FRD-021 Taking over the account's identity and friends
- **Behaviour:** Signing in to a Holm account unites the friend lists of all computers (the latest add or remove wins) and gives all of them one identity. If both sides have different identities and this computer has friends, the user chooses (ACC-017). After taking the account's identity, Holm fetches the last 7 days of notes, and friends known only here get an "added you" note (FRD-006). If the user keeps this computer's identity instead, friends known only to the account get the note (ACC-017).
- **Edge cases:** Notes already handled aren't shown again. Incoming requests to the old identity are cleared. A damaged identity or friend entry from the account is refused. The verified mark (FRD-024) and block list (FRD-023) aren't synced. The "added you" note and the profile together use up a friend's limit (FRD-031), so nothing else of that kind follows for some minutes.
- **Platform:** both.
- **Acceptance:** Given an account with identity A and a fresh computer, when the user signs in, then this computer has identity A and the account's friends, and shows no message twice.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-021`, `analysis/account.md ACC-015, ACC-016, ACC-017`; `RelayInboxTests.Adopting_an_identity_keeps_seen_replay_ids`

### FRD-022 Remove a friend
- **Behaviour:** A right-click on a friend in the chat list or header offers *Remove friend…*. After a confirmation the friend and the local conversation are gone, and the friend's Holm is told; it removes the user from its list without asking. What happens to the conversation of the person who was removed is decided in CHT-017.
- **Edge cases:** If the friend can't be told, they stay removed here and a dialog says "Couldn't notify {name}. They may still have you as a friend." A removal note from a stranger is ignored.
- **Platform:** both.
- **Acceptance:**
  - Given A removes B, when B's Holm gets the note, then A is gone from B's list.
  - Given no connection, when A removes B, then B is gone from A's list and A reads that B couldn't be told.
- **Status:** `decide` (the conversation of the person who was removed, with CHT-017)
- **Source:** `analysis/friends.md FRD-022`, `P2S-002`, `analysis/chat.md CHT-017`

### FRD-023 Block a friend
- **Behaviour:** *Block friend…* in the same menu, after a confirmation, removes the friend, their requests and the local conversation. From then on nothing from that person shows or is stored, group messages included. The other side isn't told. Stored in `BlockedKeys`. *Settings › Friends* lists blocked people with *Unblock*; unblocking doesn't make them a friend again.
- **Edge cases:** The user can't block themselves. A person who makes a new identity is no longer blocked. The name is kept beside the key in `holm3.json`; entries taken over from old Holm have none and show a short form of the key. Blocks apply to this computer only: on the user's other computers the person can still send requests.
- **Platform:** both.
- **Acceptance:**
  - Given B is blocked, when B writes or asks again, then nothing shows and nothing is written to disk, also after a restart.
  - Given B is unblocked, when B sends a request, then it shows as from a stranger.
  - Given B is blocked, when the user enters B's code, then Holm asks to unblock B first and sends nothing before that.
  - Given Holm in German, then the menu entry, the question and its explanation are German.
- **Old behaviour:** There was no way to unblock, and no list. Only friends could be blocked, not strangers who keep asking. Adding a blocked person sent a request, but their answer was dropped without a word. The block texts were English in every language.
- **Status:** `decide` (unblock list, blocking strangers, syncing blocks)
- **Source:** `analysis/friends.md FRD-023`, `analysis/crypto.md CRY-025`, `P2S` T042, `second-pass-changelog.md` (*dead code candidates*, 2.9.2), `second-pass-coverage.md` (*Dead code*); `FriendsServiceSecurityHardeningTests.BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping`

### FRD-024 Verify a friend
- **Behaviour:** The lock in the chat header shows a safety number that is the same on both sides (CHT-031). After comparing it, *Mark verified* stores this with the date and turns the lock green.
- **Edge cases:** The mark is valid only for the current pair of keys; a new own identity voids it. It survives a refresh of the friend's card and is taken over from old Holm. It isn't synced to the user's other computers. A friend who has the same name as another friend shows "Duplicate name — check safety number" in the header.
- **Platform:** both.
- **Acceptance:** Given a verified friend, when the user's own identity changes, then the friend shows as not verified.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-024`, `analysis/crypto.md CRY-019`

### FRD-025 Protection against spam and abuse
- **Behaviour:** Holm limits how much one sender can make it do. Strangers above their limits are dropped and, when they go on, silenced for 5 min, then 30 min, then 24 h (three drops within 10 min; the steps start again when the last silence began more than 24 h ago). **From friends nothing is lost silently:** chat messages, reactions, edits, profiles and group notes above the limit are handled a little later, in order. Live offers (files, stream, call) above the limit are dropped, and a friend who keeps sending them, or overfills the waiting line, is silenced like a stranger (CRY-024). After a declined offer the same sender is not heard with a new one for 30 s, then 60, 120, 240 and 300 s.
- **Edge cases:** The waiting line per friend has an upper bound, so a friend can't fill memory; reaching it counts as abuse. Messages that waited on the relay arrive all at once after a pause; that is normal and not abuse. A group's member list counts as one event, however many parts it has. All strangers together get at most 15 requests a minute. Own computers have no limits. Old, unreadable or repeated notes, waves, and strangers' notes of a kind only friends may send don't count as abuse; part of a group's member list from a stranger outside that group does. A request with a valid invite code counts against no limit. A restart forgets who was silenced.
- **Platform:** both.
- **Acceptance:**
  - Given a friend sends 13 messages within a second, then all 13 show in order and the friend isn't silenced.
  - Given 30 messages from a friend waited while Holm was closed, when it starts, then all 30 show once and in order, also if Holm is ended and started again in the middle.
  - Given a stranger sends requests without pause, each with a new id, then 3 are listed, the rest cause nothing, and the stranger is silenced for 5 minutes.
- **Old behaviour:** Everything above a limit was dropped for friends too, the sender still read "Sent", and three such notes in 10 min silenced the friend. After an offline phase only about the first 10 messages per friend arrived; the rest was lost for good, because the inbox counted as read up to there.
- **Status:** `keep, fix` (friends' messages lost silently)
- **Source:** `analysis/friends.md FRD-025`, `analysis/crypto.md CRY-022`, `analysis/chat.md CHT-005`; `SharingSecurityHardeningTests.PeerGuard_*`

### FRD-026 Fork blocking
- **Behaviour:** Holm refuses friend codes, groups and sends that name servers of the fork "HolyNotch", and doesn't open notes with that fork's marks.
- **Edge cases:** Applies to host names containing `holynotch`, and to `elifox.ch` and `62-83-85-236.sslip.io` with their subdomains. Holm's own notes must not carry those marks, or old Holm refuses them.
- **Platform:** both.
- **Acceptance:** Given a friend code naming such a host, when it is entered, then it is refused before any connection is made.
- **Status:** `decide` (a policy, not a technical need; the trusted-server rule already refuses foreign hosts)
- **Source:** `analysis/friends.md FRD-026`; `BridgeBlockTests` (all)

### FRD-027 Clean-up of saved friends at start
- **Behaviour:** At start Holm removes empty and double friend entries (the last one stays), the user's own card, requests above 32, expired codes and requests, and old marks of handled notes.
- **Edge cases:** Entries from very old versions are understood, including two spellings of the same key. A damaged entry never stops Holm from starting. A friend entry whose key is invalid stays in the file and is not used. Block list entries that are no valid key are removed. Requests that left the list are remembered as FRD-005 says.
- **Platform:** both.
- **Acceptance:**
  - Given settings with the same friend twice in two spellings of the key, when Holm starts, then one entry is left.
  - Given a friend entry with an invalid key, when Holm starts, then it runs, all other friends work, and the entry is still in the file.
- **Status:** `keep`
- **Source:** `analysis/friends.md FRD-027`; `RelayInboxTests.Seen_entries_are_pruned_by_time_while_a_recent_replay_stays_blocked`, `.Legacy_seen_entries_without_times_are_retained_as_unknown_for_one_window`

### FRD-028 Default face: initials and colour
- **Behaviour:** A person without a picture gets a circle with initials: the first letter of the first and of the last word of the name, as capitals; one word gives one letter, an empty name `?`. The circle shows, in this order: the friend's picture, the colour the friend chose, a colour worked out from the name. A new group gets its colour from its name by the same rule and all members receive it.
- **Edge cases:** A letter is a whole character, so an emoji or accented letter isn't cut. The colour rule: start with 0; for each UTF-16 unit of the name, multiply by 31 and add it (32 bits, wrapping); drop the sign bit; the remainder of dividing by 6 picks from `#FF7A59 #34C759 #5E5CE6 #FF2D55 #32ADE6 #FF9F0A`. Pictures belong to a friend's key: strangers, people nearby and requests always get initials and the name colour, even if they use a friend's name. In chat a group carries a small "people" badge and an online friend a green dot, both lower right.
- **Platform:** both.
- **Acceptance:**
  - Given the name "Lena Hoffmann" without picture or colour, then the circle shows "LH" in the same colour as in old Holm. Given an empty name, then it shows "?".
  - Given a friend "Lena" with a picture, when a stranger named "Lena" sends a request, then the request shows initials, in the notch and on *Add a friend*.
- **Status:** `keep, fix` (a picture belongs to the key)
- **Source:** `P2F-001`, `analysis/friends.md FRD-015`

### FRD-029 Friend events in the notch
- **Behaviour:** The notch tells the user about friendships:

  | Event | Text | Shown |
  | --- | --- | --- |
  | request arrives | "{name} wants to be your friend / Accept to add each other to your lists", *Accept*, *Decline* | card, 30 s |
  | the same while the notch is busy | "{name} wants to be your friend" | line, 4 s |
  | sender withdrew | "{name} cancelled the friend request" | line, 4 s |
  | user accepted or declined | "You and {name} are now friends" or "Declined {name}'s request" | line, 4 s |
  | answer couldn't be sent | "Couldn't answer friend request" and the reason | line, 5 s, red |
  | own invite code was used | "{name} is now your friend / They used your invite code" | line, 5 s |
  | late yes to an own request | "You and {name} are now friends / They accepted your request" | line, 5 s |
  | late no | "{name} declined your request" | line, 4 s, red |
  | *Add back* | "{name} is now a friend" or "{name} is already your friend" | line, 4 s |
  | a friend removed the user | "{name} removed you" | line, 4 s |

- **Edge cases:**
  - After an answer or a withdrawal the next waiting request opens by itself. A request that arrived while a card, a transfer or a full-screen app was in the way opens once the notch is free. A request whose card ran out isn't shown again; it stays on *Add a friend* with the badge.
  - A withdrawn request closes its own card.
  - If another friend has the same name: "Another friend already uses this name — verify before accepting".
  - Quiet hours and *Mute pop-outs* do not hold friend events back, as in 2.10.1 (NTF-028).
  - All texts are translated.
- **Platform:** both.
- **Acceptance:**
  - Given two waiting requests, when the first is answered in the notch, then the second opens as a card.
  - Given an open request card, when the sender withdraws, then the card closes and the line says so.
  - Given a request arrives during a file transfer, when the transfer ends, then the card opens.
  - Given quiet hours, when a request arrives, then it pops out as at any other time.
- **Old behaviour:** Friend events ignored quiet hours and *Mute pop-outs*. A request hidden by another card was never brought up. The second lines "They used your invite code" and "They accepted your request" stayed English.
- **Status:** `decide` (quiet hours, with NTF-028; "{name} removed you")
- **Source:** `P2F-002`, `P2S-002`, `second-pass-coverage.md` seams 2 and 3 and the table of quiet hours; `analysis/friends.md FRD-003, FRD-005, FRD-006, FRD-022`

### FRD-030 Offer after copying a friend's code
- **Behaviour:** Copying any text that holds an invite code makes the notch ask "Holm invite code copied / Add the friend who sent it?" with *Add* and *Not now* for 20 s. *Add* shows "Adding your friend… / Looking up the invite" with *Cancel*, then the result as in FRD-003. Copying a long friend code asks "Add {name} as a friend? / Then you can beam each other files, anywhere"; *Add* sends the request and shows "Asking {name}… / Waiting for them to accept or decline" for up to 2 minutes, then friends, declined, or "Request sent to {name} / You'll be friends as soon as they accept".
- **Edge cases:**
  - Order for one copied text: invite code, long friend code, Beam code (BEA); the first match wins. An invite code counts only with its `HOLM` prefix. A text over 10,000 characters is not searched. Content marked private by a password manager is never read.
  - Own codes, existing friends (long codes), a long code of a blocked person and the code offered last are skipped silently; an invite code that turns out to be a blocked person's closes the card and sends nothing; the last one is remembered until Holm closes.
  - Nothing is offered while Beam is off, the notch is busy, a card shows, or the notch is hidden or in full screen; the offer isn't made later.
  - ***Cancel* really cancels**, on both cards: a request that already went out is withdrawn (FRD-005), so no friendship comes about, or it is undone on both sides.
  - **Waiting for the answer blocks nothing:** files, streams and calls from friends are offered as usual and take the card's place; the request goes on in the background and its result shows as in FRD-029.
  - Names with a full stop ("Dr. Ben") are shown whole. All texts are translated.
- **Platform:** both; the marks for private content differ.
- **Acceptance:**
  - Given a chat text with a friend's invite code, when it is copied, then the offer shows once; copied again, then nothing shows. Given the user's own code, or 16 characters without `HOLM`, then nothing shows.
  - Given "Adding your friend…" shows, when *Cancel* is clicked, then a minute later neither side has the other as a friend.
  - Given "Asking {name}…" shows, when another friend sends a file or calls, then the user gets the usual question.
- **Old behaviour:** *Cancel* on "Adding your friend…" only hid the result: the card said "Cancelled" but the friend could still be added. While either card waited (up to 2 min), files and streams were declined and calls answered "busy". The result was cut at the first full stop in the name.
- **Status:** `keep, fix` (Cancel that doesn't cancel; blocking other offers; cut names)
- **Source:** `P2S-001`, `P2C-007`, `P2F-003`, `second-pass-coverage.md` seam 1, `analysis/friends.md FRD-004`, `analysis/crypto.md CRY-010`; `FriendInviteTests.Copied_text_only_counts_with_the_holm_prefix`

### FRD-031 Paced sending: an old friend never silences this Holm
- **Behaviour:** Old Holm drops what comes too fast, doesn't tell the sender, and after three such notes in 10 minutes ignores the sender completely for 5 min, then 30 min, then 24 h. The new app therefore keeps its own sending below these limits towards every friend, because it can't tell which version a friend runs. The relay's own limits apply on top; the stricter one counts. What must wait is sent later by itself or the user is told how long. The holding back is new: only the limits themselves exist today.
- **Edge cases:** What an old receiver accepts from one sender (enforced in the friend's Holm; what is over it is dropped there):

  | What | At once | Then |
  | --- | --- | --- |
  | offers: files, stream and call together | 1, the next after at least 15 s | on average one per 30 s: at 0, 15, 30 and 60 s at the earliest |
  | a new offer after a decline | none for 30 s, then 60, 120, 240, 300 s | starts again at 30 s after 10 min without a decline |
  | profile, "added you", request to an existing friend, together | 2 | one per 200 s |
  | questions, answers and "files are waiting" notes | 4 | one per 5 s |
  | requests, "added you" and withdrawals that match nothing, to someone who isn't a friend, together | 3 | one per 200 s |
  | chat messages; reactions, edits and leaving a group, together; group messages | 10; 15; 12 | 20; 30; 30 per minute (CHT-037) |
  | group member lists | 2 parts | one per 20 min (CHT-013) |

  - Each kind has its own allowance, but drops of all kinds count together towards the silence, and during it everything is lost, answers and removals too. Answers to requests and removals have no limit; waves have their own (FRD-017).
  - What the relay accepts from one internet address (enforced there, all kinds together): to one inbox 20 notes a minute, 100 kept and 180 live ones an hour; 120 notes a minute in all; 20 inboxes new to it an hour. It keeps the newest 60 from one address in an inbox. **A refusal is a fault:** too many notes to one inbox, three times close together, cut the address off for good (SRV-011, SRV-027). So Holm stays below these limits and never tries for them.
  - The receiver counts whole seconds from the moment a note arrives, so the sender leaves some reserve: 15 s apart when sent can be 14 s apart on arrival.
  - **Notes wait on the relay and reach an offline friend all at once.** Spacing them in time is not enough: for profiles and "added you" at most 2, both kinds together, may be on their way to a friend who hasn't been heard from since. The newest version is held back until that friend is next heard from.
  - **When the friend is back, what was held back doesn't go in one burst:** the notes that waited have just used up the allowance. The rest goes at the pace of the column *Then*: chat messages one per 3 s, a profile after 200 s.
  - "Files are waiting" notes: one per friend every 6 h, however many files wait, and never more than 4 within 24 h, because those of the last 24 h count together when the friend returns (older ones are ignored). Four use up the whole allowance shared with questions and answers, so after the friend's return the next question or answer waits 5 s. Offers, questions and answers that are too old on arrival count for nothing.
  - Profile edits: only the newest version is sent; versions in between are skipped.
  - A second file send within the pause waits by itself and says so. For a stream or call the user is told when to try again.
  - An automatic "no" (friend busy or in full screen) starts no pause at the receiver (CRY-023). For files and streams the sender can't tell it from a real one, so the sender waits after every "no". A call answers "busy" differently from a refusal: after "busy" only the 15 s hold (CAL-031).
  - The times of what was sent and the last "no" survive a restart (`holm3.json`, last 24 h), because the receiver goes on counting.
  - The user's other computers share the same key and so the same limits; each stays well below them.
  - Own computers have no such limits at the receiver; the relay's limits hold for the own inbox too.
- **Platform:** both.
- **Acceptance:**
  - Given a friend on 2.10.1, when the user sends two files 5 s apart, then both offers arrive, the second at least 15 s after the first.
  - Given a friend on 2.10.1, when the profile is changed ten times in five minutes, then the friend ends with the last version and still receives a chat message sent right afterwards.
  - Given a friend on 2.10.1 is offline for a day and the profile is changed five times, an hour apart, when the friend comes back, then nothing is refused, by their Holm or the relay, and within 10 minutes of the friend's return they have the last version.
  - Given five files wait for a friend on 2.10.1 who is offline for two days, when the friend comes back, then their Holm drops no "files are waiting" note.
  - Given the friend declined, when the user sends again at once, then no offer goes out before the pause is over and the user sees that.
- **Old behaviour:** Old Holm didn't pace its sending: repeated sends, quick profile edits or a longer burst of messages were lost and could silence the sender. It left a "files are waiting" note for every waiting file, so three files were enough to get silenced after a day (read from code).
- **Status:** `keep, fix` (a new rule for sending; protects against the old receiver's silent loss)
- **Source:** `analysis/friends.md FRD-025, FRD-016` and *Limits and constants*, `analysis/crypto.md CRY-022, CRY-023`; `SharingSecurityHardeningTests.PeerGuard_*` give the time lines for a test

### FRD-032 Friend codes always name the relay; old cards without a server still work
- **Behaviour:** Every card the new app gives away (invite code, long code, request, "added you", group member list) names `https://relay.holmnotch.ch`, from the very first one on. In the old format a card without a server means ntfy.sh. The new app still accepts such a card and reaches its owner on the relay under the same inbox name, because it is the same inbox: Holm listens on the relay since 1.18 and shows the read token the relay demands today since 2.4.0. **No new code is needed**, and `https://ntfy.sh` written out in a card means the same as no server.
- **Edge cases:**
  - Old Holm on the relay drops a request or "added you" note whose card names no server, without any sign to the sender. That is why the server may never be missing.
  - The first invite code of a freshly installed old Holm, and the first request of a fresh old Holm, name no server. The new app accepts both and answers on the relay.
  - Friends saved without a server are treated the same way in everything: chat, files, waves, presence, profile.
  - The condition is that the friend runs Holm 2.4.0 or later; a card doesn't tell. An older one knows only ntfy.sh (before 1.18), or listens on both but is refused by the relay for lack of a token (1.18 to 2.3): the note waits on the relay and is never read. A new code doesn't help there, only an update of the friend's Holm. A request then stays "sent" and leaves the list after 2 days.
  - The inbox name must have the relay's form (`wnf-` and 26 letters or digits), which every inbox made by Holm has. For a saved friend with another name nothing is sent and the user is told that this friend must send a new code.
  - The other direction needs the friend's Holm to know the relay address of this user: a friend on old Holm who still has a card without a server can't answer until an "added you" note or a request names the relay (FRD-010). Entering the code again doesn't repair it there ("already your friend").
  - A card naming any other server is refused, unless it is the user's own (FRD-009).
- **Platform:** both.
- **Acceptance:**
  - Given a fresh install that has never been connected, when the first invite code or long code is made, then its card names the relay.
  - Given a fresh new Holm uses a copied invite code as its very first action, when the inviter runs 2.10.1 on the relay, then both become friends.
  - Given a freshly installed 2.10.1 shows its first invite code, when the new app enters it, then both become friends.
  - Given a saved friend without a server who runs 2.10.1, when the user sends a chat message, then it arrives.
  - Given a saved friend whose inbox name is `wnf-ok`, when the user writes to them, then no request leaves the computer and the user reads why.
- **Old behaviour:** The first card of a fresh install named no server, so others on the relay refused the code ("That code isn't valid.") or silently dropped the request. Friends saved without a server could no longer be reached; waves to them even reported success, and presence, profile and group notes were skipped without a sign.
- **Status:** `keep, fix` (fresh installs couldn't befriend others)
- **Source:** `analysis/friends.md FRD-010` and *Friend cards without a server*, `analysis/crypto.md` (friend code without `s`); `FriendInviteTests.The_card_keeps_a_friends_own_server`

## Messages between friends

All notes go from one Holm to the receiver's inbox. "Kept": waits on the relay for up to 7 days. "Live": only passed on to a Holm that is connected now. The exact format is in `analysis/friends.md`, *Compatibility contract*.

| Kind | From, to | Purpose | Delivery | Counts for |
| --- | --- | --- | --- | --- |
| `request` | anyone to anyone | ask to become friends, with or without an invite code | kept | 2 days |
| `response` | asked person to asker | yes or no | kept | 7 days, see FRD-005 |
| `cancel-request` | asker to asked person | withdraw the request, or undo the friendship it made | kept | 7 days |
| `added` | anyone to anyone | here is my new card, or: I have you as a friend | kept | 7 days |
| `removed` | friend to friend | friendship ended | kept | 7 days |
| `ping` | friend to friend | are you there? With own activity | live | 30 s |
| `here` | friend to friend | yes, with own activity | live | 30 s |
| `waiting` | friend to friend | files wait for you, say when you are there | kept | 24 h |
| `wave` | friend to friend | greeting | kept | 2 min |
| `profile` | friend to friend | name, status, colour, picture | kept | 7 days |
| `files` | friend to friend, or own computer to own computer | offer of files or text (BEA) | kept | 45 s |
| `stream` | friend to friend | invitation to watch (CAL) | kept | 60 s |
| `video-call` | friend to friend | incoming call (CAL) | kept | 30 s |
| `chat`, `react`, `chat-edit` | friend to friend | message, reaction, edit (CHT) | kept | 7 days |
| `group-invite`, `group-chat`, `group-react`, `group-chat-edit`, `group-leave` | group member to each member | group list, message, reaction, edit, leaving (CHT) | kept | 7 days |
| `device` | own computer to own inbox | this computer is here; who else? | live | 30 s |
| `chat`, `react`, `chat-edit` and the group kinds, as own copies | own computer to own inbox | show on the other own computers what was sent here (FRD-020) | kept | 7 days |

A kind the receiver doesn't know is ignored without an answer, so new kinds can be added, but the sender never learns that a friend's Holm is too old. Old Holm drops a note that breaks its format just as silently (CRY-012, CRY-014). An answer repeats the request's id exactly as it came.

## Cross-area behaviour

- Beam off ends inbox, presence, chat, offers and calls together (BEA-001, HUB-017); the friends pages then ask to turn it on.
- A copied text is checked for screenshots, passwords, friend codes, Beam codes and 2FA keys in a fixed order (TLA-016, TLA-018, TLB-009, TLB-019, BEA); this chapter owns only the friend codes (FRD-030).
- Pop-outs of friend events need the one common rule for quiet hours, mute and full screen (NTF-010, NTF-011, OVL-022, OVL-024), see FRD-029.
- A request that waits for an answer must not make the notch "busy" for files, streams and calls (BEA-011, CAL-002, CAL-014), see FRD-030.
- A friend coming online starts files and messages that wait for them (BEA-019, CHT-035, CHT-037); the 6-hour "waiting" note counts against FRD-031.
- Limits, pauses, silencing and blocking are described from the security side in CRY-022 to CRY-025; the user-visible rules are FRD-023, FRD-025 and FRD-031.
- Files, streams and calls share one offer limit and one pause after a decline (CRY-023, CAL-014), see FRD-031.
- Chat must respect the burst limits of FRD-031, also for messages that pile up while a friend on old Holm is offline (CHT-037).
- Group member lists in more than 2 parts, from about 13 members on, can't be received by old Holm (CHT-013), see FRD-031.
- Removing or blocking a friend deletes the conversation. What happens to the conversation of the person who was removed is decided in CHT-017.
- A new profile name also restarts discovery nearby (BEA-008); a profile from the account is passed on to friends (ACC-013).
- A sign-in can bring a new identity, friends and profile (ACC-013, ACC-015 to ACC-017); chats are then encrypted anew (CHT-009).
- Friends, picture and waves count for achievements (HUB-024); the number is shown to friends (HUB-025).
- Copies of own messages, their retry and the original time are described in CHT-011; when copies are sent at all is FRD-020.
- *Active now*, activity and waves are also described from the page's side in HUB-026, HUB-027 and HUB-028; limits and notes are defined here.
- The chat header says messages wait "about 12 hours"; on the relay it is 7 days (CHT-005).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| FRD-001 | The stored friend identity can't be opened on this computer. What now? | a) tell the user and ask before making a new one; b) silently make a new one (old) | a |
| FRD-002 | Which download address goes into the invite message, and may the used code disappear from the open page? | a) `holmnotch.ch` and show a new code; b) keep the GitHub address | a |
| FRD-003 | Should someone whose request is declined while they wait read "declined"? | a) yes; b) "Sent" (old) | a |
| FRD-004 | Keep the button *Copy my long friend code*? Codes that people paste stay readable either way. | a) keep it, without the claim about Holm 1.9.5; b) remove the button | a |
| FRD-005 | May a "yes" that comes days later still make friends? | a) yes, remember requests for at least 11 days; b) no after 2 days (old) | a |
| FRD-006 | Should "added you" offers survive a restart? | a) yes; b) no (old) | a |
| FRD-008 | Should friends work behind a company proxy with a private address? | a) yes; b) no (probably the old state) | a |
| FRD-009 | Keep the hidden setting for an own inbox server? | a) drop it: such users move to the relay and their friends are told; b) keep it as a hidden setting; c) offer it in the settings | Decided by the planner: b. Its users would lose their inbox; keeping the hidden setting costs little |
| FRD-010 | Should friends with very old cards be told when the inbox moves? | a) yes, all friends; b) only those with a new card (old) | a |
| FRD-011 | Keep the hidden switch for ntfy.sh? Also decides CRY-026 and SRV-031. | a) drop it, friends on Holm before 2.4.0 must update; b) keep it hidden | Decided by the planner: b, off by default as in 2.10.1. Nothing that works is dropped without the owner |
| FRD-013 | Friends see that you are online even if you don't share your activity. Is that right? | a) keep it and say so beside the switch; b) add a switch "Show when I'm online"; c) activity off also hides online. With b and c, files waiting for a hidden person don't start by themselves | a |
| FRD-013 | Ask more often on *Active now*, so quiet friends don't flip to offline? | a) yes; b) every 3 min (old) | a |
| FRD-016 | Friends can only receive pictures up to 1500 bytes. What about larger ones? | a) shrink automatically and tell the user if it doesn't fit; b) leave them out silently (old) | a |
| FRD-017 | Tell the user when a wave couldn't be delivered? | a) yes; b) no (old) | a |
| FRD-018 | Keep the *Admin* and *Dev* badges? | a) keep; b) drop | a |
| FRD-019 | Stop the "I'm here" note every 4 min when there is no second computer? | a) yes; b) keep it for everyone (old) | a |
| FRD-020 | Send copies of own messages only if there can be a second computer? | a) yes; b) always (old) | a |
| FRD-022 | What happens to the conversation on the side of the person who was removed? Decided with CHT-017. | see CHT-017 | as there |
| FRD-023 | Blocking can't be undone today. Add a list of blocked people with *Unblock*? | a) yes; b) no | a |
| FRD-023 | Should strangers who keep asking be blockable, and should blocks apply on all own computers? | a) both; b) only blocking strangers; c) neither (old) | c for the first version, a later |
| FRD-025 | What happens when a friend sends very much at once? | a) show everything, a little later; b) drop it and silence the friend (old) | a |
| FRD-026 | Keep refusing the fork HolyNotch by name? | a) keep; b) drop, other foreign servers are refused anyway | a |
| FRD-028 | Should a picture belong strictly to the person's key? | a) yes; b) as before | a |
| FRD-029 | Should friend requests and friend news respect quiet hours and *Mute pop-outs*? Decided with NTF-028. | see NTF-028 | Decided by the planner: as today, see NTF-028: requests also pop out during quiet hours |
| FRD-029 | Tell the user "{name} removed you"? | a) yes (old); b) remove silently | a |
| FRD-030 | Should *Cancel* withdraw the request, and other offers get through while it waits? | a) yes, both; b) as before | a |
| FRD-031 | May Holm hold back sends for some seconds so that friends on old versions don't ignore the user? | a) yes, and show it; b) send at once and risk silence | a |
| FRD-032 | Reach friends with old cards through the relay instead of ntfy.sh? | a) yes; b) treat them as unreachable (old) | a |

## Not carried over

- Revoking an invite code without making a new one: code existed, no button ever called it; *Revoke and renew* covers it.
- Adding someone directly and notifying them ("added you" as a way to add a friend): no caller; adding always goes through a request, and *Add back* sends nothing.
- A strict mode that refuses notes without Holm's client mark: never switched on, only tests use it.
- A separate limit for "who else is there?" questions between devices: defined, never used, own computers have no limits.
- The state "inbox not moved to the relay yet" with listening on ntfy.sh: replaced by FRD-010 and FRD-032.
- The recommendation of long codes "for Holm 1.9.5 or earlier": such versions can't be reached without ntfy.sh (FRD-011).
- Holm for Android ("your phone in the notch"): removed on purpose in 2.4.0. Old Holm still refuses its device notes, so the new app must not send a device note marked as a phone.
