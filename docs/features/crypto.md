# Cryptography, identity, invites, share codes, PeerGuard (CRY)

This area decides who you are to your friends, how a friend is added, and why nobody in between can read or fake anything. The user sees little of it: an invite code (`HOLM-…`), a Beam code (`WN-…`), a 6-digit check code for nearby transfers, a 60-digit safety number in a chat, *Block*, and the fact that friends and chats are still there after an update. A feature here is a security property or a service as the user or another device experiences it. The byte-exact constructions are **not** in this chapter: they are in `analysis/crypto.md` ("the contract" below, with its section numbers) and become specification documents in Phase 2.

Features: 40 (0 from the delta or the second pass). Owner decisions: 17.

The seven new features (CRY-034 to CRY-040) come from the owner's requirements (034 to 036) and from protocol limits that the analysis names only in passing (037 to 040). The delta changed nothing here: the code for friends, invites, chat and transfers is the same in 2.9.2 and 2.10.1. "Old Holm" means 2.9.2 to 2.10.1.

Words used here: a *note* is a small sealed message left in a friend's inbox. The *relay* is Holm's own server `relay.holmnotch.ch`. An *identity* is one private key plus one inbox name.

## Features

### CRY-001 Friend identity is made on first use
- **Behaviour:** The first action that needs an identity makes one key pair and an inbox name derived from it. There is no sign-up. With `Beam` on, opening *Add a friend* is already enough, because the page shows an invite code. Other triggers: copying the long friend code, adding or answering a friend, own devices, and every send (files, stream, call, wave, chat, reaction, edit, group). Stored in `FriendsKey` (sealed) and `FriendsTopic`, both null by default.
- **Edge cases:** Background work (connecting, presence, profile sync) never makes an identity. A new identity sets the catch-up times `FriendsSince` and `FriendsRelaySince` to now and clears seen notes and incoming requests. The friends list stays, but those friends do not know the new key. Renaming the profile keeps key and inbox. "No identity" means that both settings are empty; anything else is CRY-004.
- **Platform:** both.
- **Acceptance:**
  - Given no identity and `Beam` on, when the user opens *Add a friend*, then a sealed key is stored, `FriendsTopic` matches `^wnf-[a-z2-7]{26}$`, and a restart gives the same public key.
  - Given no identity, when Holm only runs in the background for an hour, then none is made.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-001`, contract 2 and 8; P2T S-111, S-112; `FriendInviteTests.A_new_inbox_is_named_after_its_read_token_and_an_old_one_keeps_its_token`

### CRY-002 An identity survives the switch to the new app (Windows)
- **Behaviour:** The private key is stored only in a form that the same Windows user can open. The new app opens what old Holm stored, without asking anything, and stores it so that old Holm can still open it.
- **Edge cases:** Settings copied to another PC or Windows account do not open there: CRY-004. The key inside may have been exported on Linux (through the Holm account); both shapes must be read.
- **Platform:** Windows (DPAPI, current user).
- **Acceptance:**
  - Given a `settings.json` written by old Holm under this Windows user, when the new app starts, then public key and inbox name are the same and nothing is asked.
  - Given an identity sealed by the new app, when old Holm opens the same settings, then it has the same public key.
  - Given a value sealed for another purpose, then it does not open.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-002`, contract 2 and 14; P2T S-112; P2C C028

### CRY-003 An identity survives the switch to the new app (Linux)
- **Behaviour:** A random 32-byte `secret.key` in Holm's data folder seals the secrets. Only the user can read file and folder (0600, 0700). No keyring is used, so whoever can read the user's files can open the secrets.
- **Edge cases:** The key file is refused when it is a link (also a dangling one), not a regular file, owned by someone else, readable by group or others, or not exactly 32 bytes. At start Holm first tightens the files in its data folder to 0600, so a key file that is only too widely readable is repaired then; the refusal catches what is wrong later or cannot be repaired. Two processes that create the file at once end with one key, also on file systems without hard links. Opening something never creates a key. On old kernels that cannot tell the owner, only the owner check is skipped. The key inside may have been exported on Windows (through the Holm account); both shapes must be read.
- **Platform:** Linux.
- **Acceptance:**
  - Given `settings.json` and `secret.key` of old Holm, when the new app starts, then it has the same public key and inbox, and the reverse.
  - Given a running Holm and a `secret.key` changed to 0644, when a secret is opened, then it is refused; after a restart the file is 0600 and opens.
  - Given a `secret.key` that is a link or has 31 bytes, then it is refused and not replaced.
  - Given 16 processes creating the key at once, then exactly one key is installed and no temporary file remains.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-003`, contract 4 and 14; `analysis/settings.md SET-001, SET-013` (tightening at start); `SecurityStorageTests.The_identity_key_is_created_private_and_opens_again`, `.Unix_identity_publication_is_atomic_without_the_in_process_lock`, `.Unix_identity_refuses_symlinked_wrong_mode_and_wrong_length_keys`, `.Unix_identity_refuses_a_key_that_is_not_a_regular_file`, `.Unprotect_without_any_key_does_not_create_one`; `ClientPlatformSecurityTests.UnixIdentityPlatform_roundtrips_secret_and_rejects_tampered_ciphertext`

### CRY-004 An identity that cannot be opened is never replaced silently
- **Behaviour:** If the stored identity cannot be opened, Holm keeps it, says so, and does nothing that needs an identity until the user decides. The user can try again, take the identity from the Holm account if signed in, or make a new one. When the key file is refused or the settings cannot be read, only *Try again* is offered, because nothing can be saved. The message says what a new one costs: friends must add the user again, and the old chat history cannot be read without the old key. Before a new identity is stored, the old sealed values and the old chat file are kept as a backup.
- **Edge cases:**
  - It counts as "cannot be opened" when the sealed key does not open or is no valid key, when only one of `FriendsKey` and `FriendsTopic` is there, and on Linux also when `secret.key` is missing or refused. A missing `secret.key` is not made anew while sealed values exist.
  - A failure may pass (the system was not ready). Holm tries again and does not remember the failure until the next start.
  - While undecided, `chats.json` stays untouched (CRY-021), and friends, chat, calls and sending to friends say why they do not work. The rest of Holm works.
  - Signed in: if the account's identity has the same inbox name as the stored one, it is the same identity and is restored without a question. If it differs and this computer has friends, the user is asked (CRY-005). A new identity never replaces the account's without a question.
  - A damaged `settings.json` leads to the same state: a sealed identity in the `.corrupt` copy is not forgotten.
- **Platform:** both.
- **Acceptance:**
  - Given a `FriendsKey` that cannot be opened, when the user opens *Add a friend*, then no identity is made, `FriendsKey` and `FriendsTopic` are unchanged on disk, and the page says what is wrong and offers the choices.
  - Given the user chooses a new identity, when it is stored, then a backup of the old sealed key, inbox name and `chats.json` exists. Given that backup cannot be written, then nothing is replaced.
  - Given the key fails to open once and opens a minute later, then the old identity is in use again without a restart.
- **Old behaviour:** The next action that needed an identity, even just opening *Add a friend*, silently made a new one and overwrote key and inbox name. No copy was kept, so friends were lost and the chat history became unreadable for good. The failure was remembered until the restart. Only a refused `secret.key` on Linux prevented the overwrite.
- **Status:** keep, fix (never replace an identity without the user's explicit decision and a backup)
- **Source:** `analysis/crypto.md CRY-004, CRY-021`; `analysis/settings.md SET-014`; `analysis/friends.md FRD-001`; P2S T162 (error text on the page); owner requirement

### CRY-005 One identity on several computers
- **Behaviour:** With a Holm account, private key and inbox name travel sealed between the user's computers, so all of them have one friend code. A computer uploads its own identity, takes the account's, or asks when both differ and it has friends.
- **Edge cases:** Same identity: nothing happens. No identity here, no friends here, or the one here equals the last synced one: the account's is taken. An invalid inbox name or a key of another type is refused. An unsafe server is dropped and the relay used. Ids of notes already handled are kept, so old notes do not show twice. Incoming requests are cleared. Holm then catches up 12 hours (ntfy) and 7 days (relay).
- **Platform:** both.
- **Acceptance:**
  - Given an account identity made by old Holm, when a new computer signs in, then its friend code has the same key and inbox as the other computer's.
  - Given an identity uploaded on Linux, when a Windows computer takes it, then it opens, and the reverse.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-005`, contract 14; owned by `account.md` ACC-016, ACC-017; `RelayInboxTests.Adopting_an_identity_keeps_seen_replay_ids`; `FriendsServiceSecurityHardeningTests.BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping`

### CRY-006 The same key always means the same person
- **Behaviour:** A public key can be written in several ways. Holm checks every key it gets and brings it into one form, so the same person is never listed, blocked or verified twice.
- **Edge cases:** Refused: empty, over 200 characters, damaged, extra bytes at the end, another curve, a compressed point, a point that is not on the curve. Duplicate friends in the settings are merged at start, the last one stays. A saved card whose key is invalid must not stop Holm from starting.
- **Platform:** both.
- **Acceptance:**
  - Given one key as base64url, padded base64url and base64, then all three give the same 122-character text and the same safety number.
  - Given a P-384, P-521, secp256k1 or RSA key, a compressed point, a point that is not on the curve, or random text, then it is refused without an error for the user.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-006`, contract 1 and 2; `SharingSecurityHardeningTests.Canonical_P256_keys_normalize_padding_and_base64_variants`; `SecurityRemediationTests.P256_spki_validation_accepts_nist_p256_and_rejects_other_curves_and_garbage`

### CRY-007 Only the owner can read an inbox
- **Behaviour:** The relay hands out an inbox only to someone who shows a read token that can be made only with the private key. New inboxes are named after that token, so nobody can claim one before its owner.
- **Edge cases:** An inbox with an older name keeps its name and its older kind of token; changing the name would cut off all friends. The owner of a new-style inbox can always take it back, and other followers are disconnected. An old-style inbox that has no notes and no token yet is refused by the relay (401) until a note arrives. How long Holm waits after a 401 is one rule for all chapters: SRV-027, for old-style inboxes SRV-031. The token is never sent to ntfy servers.
- **Platform:** both.
- **Acceptance:**
  - Given a new identity, then its inbox name equals the name derived from its read token.
  - Given an old settings file with an older inbox name, when Holm connects, then the name is unchanged and the older token is sent.
  - Given a wrong token, then the relay gives no notes.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-007`, contract 3 and 8; server side: `servers.md` SRV-007; P2C C292; `FriendInviteTests.A_new_inbox_is_named_after_its_read_token_and_an_old_one_keeps_its_token`

### CRY-008 Long friend code (`WNF1.`)
- **Behaviour:** One text with name, inbox, public key and server. It is recognised anywhere in pasted or copied text. The same text travels inside invites and friend requests, so the format stays even if the user no longer sees it.
- **Edge cases:** Text over 10,000 characters is ignored. A bad inbox name, key or server means "no code". The name is cleaned (CRY-027) and cut to 40 characters (UTF-16 units, as old Holm counts here) without cutting an emoji in half; an empty one becomes "Friend". The code is case-sensitive. It is not signed: who passes it on could change it, so the safety number (CRY-019) is the check. A code without a server means `https://ntfy.sh`, not the relay. The new app therefore always names the relay in its own code, also in the very first invite of a new identity.
- **Platform:** both.
- **Acceptance:**
  - Given a code made by old Holm, when it is read, then name, inbox, key and server are equal.
  - Given a code with an `http://`, private-network or port-8443 server, then it is refused and nothing is saved or contacted.
  - Given a fresh install that was never online, when its first invite is made, then the code inside names the relay, and old Holm accepts it.
- **Old behaviour:** A brand-new Holm left the server out of its first codes, so friends already on the relay refused them (read from code). A received name could be cut inside an emoji.
- **Status:** keep, fix (own codes always name the server)
- **Source:** `analysis/crypto.md CRY-008`, contract 9; `analysis/friends.md FRD-004, FRD-010`; P2T F-005; `SecurityRemediationTests.FriendIdentity_ParseFriendCode_rejects_unsafe_urls_and_non_p256_keys`; `FriendSecurityTests.Add_friend_boundaries_reject_non_p256_or_unsafe_cards_before_saving_or_networking`

### CRY-009 Make, renew and revoke an invite code
- **Behaviour:** *Add a friend* shows a code `HOLM-XXXX-XXXX-XXXX-XXXX`. The user's friend code lies on the relay for 12 hours, sealed so that only someone with the invite code can open it. The relay never learns the code. A code is shown again while it works for more than another hour. *Revoke and renew* makes a new one.
- **Edge cases:** Renewing cancels all older codes. This works on this computer only: the sealed card stays on the relay until it expires, but a request made with an old code is no longer accepted by itself and becomes a normal question. Expired codes are remembered 24 hours for late requests. Invites go to the relay only, never to ntfy. Live codes (`FriendInvites`) are plain text in `settings.json`, which only the user can read; they work at most 12 hours and once.
- **Platform:** both.
- **Acceptance:**
  - Given a code with 2 hours left, when the page opens again, then the same code shows.
  - Given *Revoke and renew*, when someone uses the old code, then they are not added without a question.
  - Given an invite of the new app, then old Holm can use it, and the reverse.
  - Given another code, an expired card or one changed character, then the card does not open.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-009`, contract 3, 4 and 11; UI in `friends.md` FRD-002; P2C C288; P2T S-122, F-003; `FriendSecurityTests.Renewing_an_invite_revokes_earlier_codes`; `FriendInviteTests.A_new_code_is_short_and_reads_back_as_itself`, `.Each_code_has_its_own_inbox_and_proof`, `.The_card_opens_with_its_code_only`, `.The_card_keeps_a_friends_own_server`

### CRY-010 Use someone's invite code
- **Behaviour:** The user types or pastes a code, or copies one and confirms the card in the notch. Holm fetches the sealed card, opens it with the code and sends a friend request that proves the code is known.
- **Edge cases:**
  - `O` is read as `0`, `I` and `L` as `1`, `U` is refused. Any letter case; dashes and spaces are optional. Only the first code in a text counts.
  - From the clipboard only text with the `HOLM` prefix counts. The offer ("Holm invite code copied", *Add*, *Not now*, 20 s) needs `Beam` on, comes once per code, and never for an own code.
  - The card is looked up at most twice, 2 s apart. Own code, already a friend and not found have their own messages. Without an answer in 25 s the request stays open.
  - *Cancel* while the invite is looked up really stops: no request goes out afterwards, and one already sent is withdrawn.
  - Codes of 10 characters (before 2.4.0) no longer work.
- **Platform:** both.
- **Acceptance:**
  - Given `holm 7kq2 x9xf 4m8p 2rtv`, then it is read as `HOLM-7KQ2-X9XF-4M8P-2RTV`.
  - Given a card that has expired, or that claims to be valid for more than 12 h 5 min from now, then it is refused.
  - Given `7KQ2X9XF4M8P2RTV` is copied without the prefix, then nothing is offered.
  - Given *Cancel* during the lookup, then no friendship comes about and the other side sees no open request.
- **Old behaviour:** *Cancel* only hid the result: the card said "Cancelled", but the request could already be out and the friend still be added.
- **Status:** keep, fix (*Cancel* cancels)
- **Source:** `analysis/crypto.md CRY-010`, contract 11; card and page in `friends.md` FRD-003; P2S-001, P2F-003, P2C-007; P2T N-014; `FriendInviteTests.A_code_is_found_however_it_was_typed_or_pasted`, `.Letters_people_mix_up_are_read_as_what_they_look_like`, `.Anything_else_is_no_code`, `.Copied_text_only_counts_with_the_holm_prefix`; `SharingSecurityHardeningTests.FriendInvite_rejects_far_future_expiry`; `BridgeBlockTests.Holynotch_and_bridge_legacy_invite_codes_are_rejected`

### CRY-011 Who has my live invite code is added without a question
- **Behaviour:** If a request proves that the sender knows one of the user's live codes, the sender becomes a friend at once and the code is used up.
- **Edge cases:** Arrival and sending time must both be at most 5 minutes after the expiry and at most 10 minutes apart, so a back-dated request does not help. The comparison takes the same time for right and wrong proofs. Wrong proofs are limited: 5 per sender in 10 minutes and 60 per minute in total, then they count as violations (CRY-024). Each also counts as a stranger's request (3 at once, then one per 200 s; CRY-022), so the 4th in quick succession is dropped already and counts as a violation. A request whose proof does not match becomes a normal question. If the acceptance cannot be sent, the user is asked instead.
- **Platform:** both.
- **Acceptance:**
  - Given one code used by two people, then only the first is added by itself and the second needs a yes.
  - Given a request that arrives long after the expiry with an earlier sending time, then the user is asked.
  - Given old Holm uses a code of the new app, then both lists contain the other, and the reverse.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-011`; `InviteAndReplaySecurityTests.Invite_is_single_use_and_revocation_prevents_auto_accept`, `.Backdated_dto_T_cannot_bypass_expired_invite_and_replayed_notes_are_dropped`; `FriendSecurityTests.Wrong_invite_proofs_are_throttled_per_sender_and_globally`; `FriendInviteTests.A_request_made_with_a_code_carries_its_proof`

### CRY-012 Sealed notes: only the friend can read them, and the sender is certain
- **Behaviour:** Everything small that friends exchange (requests, presence, chat, reactions, invitations to a transfer, stream or call) is one encrypted text of at most 4096 characters. Only the addressed inbox can open it. That it opens proves who sent it. The relay sees only ciphertext, the sender's public key and the inbox name.
- **Edge cases:** Notes to the user's own computers work the same way. **Every** note that is damaged, addressed to someone else, or carries an invalid sender key is "not for us": Holm ignores it and moves on to the next one. Old Holm also drops, without a word, a note whose content breaks its rules: for example a request or "added you" whose friend code holds another key than the sender's, an answer that carries a friend code, or a chat text over 2000 characters in its encoded form. The new app never sends such a note (rules per kind: contract 10). Limits that follow from the design: CRY-037 to CRY-039.
- **Platform:** both.
- **Acceptance:**
  - Given a note sealed by old Holm for this inbox, when it is opened, then sender and content match, and the reverse.
  - Given another inbox name, one changed byte or another sender key in front, then the note does not open.
  - Given an unreadable note of any kind (damaged, for someone else, invalid sender key) among valid ones, then the valid ones before and after it are all delivered.
  - Given one note of every kind made by the new app, then its sender key passes the check of CRY-006 and old Holm opens it.
- **Status:** `keep`
- **Source:** `analysis/crypto.md CRY-012`, contract 3, 4 and 10; P2C C028; `DevRankTests.A_profile_claiming_a_rank_without_a_listed_key_gets_none`; `VideoCallTests.A_call_note_opens_with_its_secret`, `.A_call_note_without_a_whole_secret_stays_unopened`; `OwnDevicesTests.Legacy_phone_note_is_silently_ignored`

### CRY-013 Old or repeated notes are ignored
- **Behaviour:** Each note carries its sending time and a random id inside the encryption. A note outside the time window (older than 7 days and 5 minutes, or more than 5 minutes ahead) or already handled is dropped, also after a restart.
- **Edge cases:** Notes without an id (older versions) or with an invalid one are recognised by a hash of their content, however they are written. Text that does not open never gets into the stored list, nor do refused kinds from strangers or notes of quarantined people. Stored ids without a time (older settings) count as "now". For file, stream and call offers the smaller of the age by the sender's clock and the age by the relay's clock counts, as long as the sender's clock is at most 10 min 45 s behind; beyond that only the sender's clock counts (FRD-012). At most 20,000 ids are kept, 1500 of them per sender.
- **Platform:** both.
- **Acceptance:**
  - Given a note handled once, when the relay delivers it again under another id, also after a restart, then nothing happens.
  - Given a file offer sent 2 hours ago and posted again now, then no offer shows.
  - Given 25 texts that do not open, then the stored list does not change.
  - Given a note 5 minutes ahead, then it is accepted; one second more, then not. The same at 7 days and 5 minutes back.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-013`, contract 10; P2C C352; `RelayInboxTests.Seen_note_retention_is_deduplicated_and_bounded`, `.Seen_entries_are_pruned_by_time_while_a_recent_replay_stays_blocked`, `.Legacy_seen_entries_without_times_are_retained_as_unknown_for_one_window`; `FriendInviteTests.New_notes_have_authenticated_nonces_and_old_notes_use_a_canonical_sealed_hash`, `.Sender_time_has_a_bounded_future_skew_and_retention_bounded_past`; `FriendsServiceSecurityHardeningTests.Unauthenticated_garbage_notes_never_enter_FriendsSeen_and_stale_reposted_offers_are_dropped`

### CRY-014 Notes of forks are ignored, unknown kinds are harmless
- **Behaviour:** Every note of Holm carries the marker `holm`. Notes with another marker, or with the traits of the HolyNotch fork, are not opened. A kind of note this version does not know is ignored without an error, so later versions can add kinds.
- **Edge cases:** A note without a marker is accepted, because older Holm did not write one. Notes of the former Android app are ignored. The marker is no security boundary: any program can write it.
- **Platform:** both.
- **Acceptance:** Given the marker `other`, then the note is dropped. Given no marker, then it is accepted. Given the kind `future`, then nothing happens and later notes arrive. Given any note of the new app, then it carries `holm`.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-014`, contract 10 and 15; P2T N-018, E-030; policy on forks: `friends.md` FRD-026; `BridgeBlockTests.Fork_only_note_markers_and_non_holm_client_markers_are_rejected`, `.Genuine_holm_notes_stamp_client_marker_and_strict_mode_rejects_unmarked_notes`; `OwnDevicesTests.Legacy_phone_note_is_silently_ignored`; `WaveTests.Kinds_from_a_newer_holm_are_left_unopened_without_failing`

### CRY-015 Beam code (`WN-`)
- **Behaviour:** *Send with a code* makes a random code and copies `Holm Beam code: WN-…`. Whoever has the code can fetch the file; nobody else can, not even the server where both sides meet, because the encryption key comes from the code.
- **Edge cases:** The code is found in any letter case in a text of up to 10,000 characters, but not when it is glued to other letters or digits. It has no checksum and no expiry inside: the sender waits 15 minutes, the receiver 3. Own codes and codes already offered are not offered again.
- **Platform:** both.
- **Acceptance:**
  - Given a code of old Holm, then the new app receives the file, and the reverse.
  - Given a lower-case code inside a sentence, then it is found.
  - Given a wrong code, then the two sides never meet and nothing is transferred.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-015`, contract 3 and 7; transfer in `beam.md` BEA-006, BEA-007; `ShareCodeTests` (all); `RelayTests.A_wrong_code_never_meets_the_sender`

### CRY-016 A dropped stream or call meets again
- **Behaviour:** After a lost connection both sides find each other again without a new invitation. Both work out the next meeting point and key from the first secret and the number of the attempt.
- **Edge cases:** The number is **never set back**, also not after a successful reconnect, and a failed try uses its number up. A side that starts again at 1 never meets the other after a second drop. Streams: at most 5 attempts per stream and viewer. Calls: at most 3 tries in a row, while the number keeps counting over the whole call. Each side counts for itself, so the waiting times of old Holm must be kept too. Who started the stream or call keeps that role. Stream and call never share a meeting point.
- **Platform:** both.
- **Acceptance:**
  - Given an old and a new Holm in a call, when the connection drops twice, then they meet again both times.
  - Given the same secret and attempts 1, 2, 4 and 10, then old and new app get the same meeting point and key.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-016` (corrected in both verifications), contract 3; behaviour in `calls.md` CAL-008, CAL-023; `ScreenStreamTests.ReconnectSecret_is_deterministic_32_bytes_and_unique_per_attempt_and_secret`; `VideoCallTests.Reconnect_secrets_are_per_attempt_and_differ_from_a_streams`

### CRY-017 Transfers, streams and calls run through one encrypted channel
- **Behaviour:** Every file, picture and sound between two Holms is encrypted from end to end. If anything on the way is changed, dropped, reordered, repeated or sent back, the connection ends at once and nothing of it is used.
- **Edge cases:** After such an error nothing more is sent or received on that connection. An impossible length is refused before memory is reserved for it. Two sends at the same time never damage each other. An interrupted read or write ends that direction. A message that is too large (over 1,048,576 bytes), or a send that is cancelled before it began, breaks nothing. An empty message is valid. Who speaks first is not always who started: in a file transfer the sender does, in a stream the viewer (also after every reconnect), in a call the person called (CAL-030). One secret serves one connection only; a reconnect uses a new one (CRY-016).
- **Platform:** both.
- **Acceptance:**
  - Given one changed byte, then receiving fails, and so does every later send or receive on that connection.
  - Given a frame sent twice, or sent back to its sender, then it is refused.
  - Given a length of 2 GB, then the connection ends without a rise in memory.
  - Given 64 sends at once, then all arrive intact.
  - Given a send that is refused as too large, then the next normal one arrives.
  - Given old and new Holm, then data flows in both directions in both roles.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-017`, contract 5; `SecureChannelTests` (all); `SharingSecurityHardeningTests.SecureChannel_fails_closed_after_tamper_and_serializes_concurrent_receives`; `SecurityRemediationTests.SecureChannel_serializes_concurrent_sends_without_nonce_reuse`

### CRY-018 Nearby transfer: fresh key and 6-digit check code
- **Behaviour:** Two Holms in one network agree on a fresh key for every connection. Both show the same 6 digits, so the users can see that nobody sits in between.
- **Edge cases:** The digits are the only protection against someone in between, and nothing forces the users to compare them (CRY-040). Leading zeros show. A bad key, or no valid offer within 20 s, ends that connection only; others are not affected.
- **Platform:** both.
- **Acceptance:**
  - Given an old and a new Holm in one network, when one sends to the other, then both show the same 6 digits and the file arrives, in both directions.
  - Given fixed test keys for both sides and for someone in between who forwards with keys of their own, then the two sides show different digits.
  - Given a connection with an invalid key, then it is closed and the next real sender gets through.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-018`, contract 6; card and texts in `beam.md` BEA-009; P2C C286

### CRY-019 Safety number of a chat
- **Behaviour:** The lock in a chat shows 60 digits in two lines, the same for both friends. Comparing them by phone or in person shows that both hold the right keys. *Copy* copies them, *Mark verified* stores them; the lock turns green and the dialog says since when.
- **Edge cases:** The number does not depend on who looks or how a key is written. If either key changes, the stored number no longer fits and the chat counts as unverified; there is no separate warning. The mark stays when a friend sends a new card with the same key. It is not copied to the user's other computers. Without an own identity the dialog shows no number.
- **Platform:** both.
- **Acceptance:**
  - Given friends on old and new Holm, then both see identical digits.
  - Given a chat marked verified in old Holm, when the new app starts with that data, then it is still verified.
  - Given the own identity changes, then the lock is no longer green.
  - Given Holm in German, then *Mark verified*, "Verified on …", "Safety number verified." and the line in the chat header are German.
- **Old behaviour:** "Mark verified", "Verified on {0}.", "Safety number verified." and "End-to-end encrypted · Safety number verified" were English in every language.
- **Status:** keep, fix (all texts translated)
- **Source:** `analysis/crypto.md CRY-019`, contract 12; `chat.md` CHT-031, `friends.md` FRD-024; P2C C347, C358; P2S T052, T055 and *In no catalogue*; `ChatTests.Safety_numbers_are_60_digits_and_symmetric`; `FriendsServiceSecurityHardeningTests.BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping`

### CRY-020 Safety number of a group
- **Behaviour:** A group has one number made from the group's id and the keys of all members, the user's own included. It can be shown and copied, but not marked as verified.
- **Edge cases:** The order of members and duplicates do not matter. Members with different member lists see different numbers.
- **Platform:** both.
- **Acceptance:** Given the same members in another order, then the number is the same. Given old and new Holm in one group with the same member list, then both show the same digits. Given one member more, then the number differs.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-020`, contract 12; `chat.md` CHT-031; P2S T055; `ChatTests.Safety_numbers_are_60_digits_and_symmetric`

### CRY-021 Chat history is encrypted on disk and never thrown away
- **Behaviour:** `chats.json` can be opened only with the user's identity. A plain file of an older version is encrypted at the first start with an identity. If the file cannot be used for any reason, it is kept.
- **Edge cases:**
  - No identity yet: a plain file stays plain. An encrypted one is locked and not touched; new messages are kept in memory and merged once the key is there.
  - The identity changes while Holm runs: the history is encrypted again with the new key. If Holm ends in the middle of that, the history must still open afterwards.
  - Not readable at the moment, not decryptable, or damaged inside: the file is kept aside and the user is told. A second such event does not overwrite the first copy.
- **Platform:** both.
- **Acceptance:**
  - Given `chats.json` and `settings.json` of old Holm, when the new app starts, then all conversations are there.
  - Given the key is missing, then the file on disk does not change; when the key returns, then old and new messages are both there.
  - Given a file that is locked by another program, or whose content is damaged, when a new message arrives and is saved, then the old file still exists unchanged under some name.
  - Given a saved chat, then its text is not readable in the file.
- **Old behaviour:** An undecryptable file was copied to `chats.json.corrupt`, replacing an earlier copy. A file that could not be read at start, or was damaged inside, was overwritten by the next save without any copy.
- **Status:** keep, fix (no history is overwritten without a copy)
- **Source:** `analysis/crypto.md CRY-021`, contract 3, 4 and 14; `chat.md` CHT-009, `settings.md` SET-016; `ChatTests.Chat_store_encrypts_at_rest_and_migrates_plaintext`, `.Locked_encrypted_chat_store_protects_file_until_identity_returns`, `.Chat_store_reencrypts_on_identity_change_and_backs_up_undecryptable_files`

### CRY-022 Nobody can flood the user
- **Behaviour:** Every friend and every stranger may send only so much of each kind (chat, reactions and edits, profile, offers, group lists, presence, requests). What a stranger sends over the limit is dropped. From friends, live offers over the limit are dropped; chat, reactions, edits, profiles and group notes are handled a little later, in order (FRD-025). The exact limits are in the analysis; the new app keeps its own sending below the limits of old Holm.
- **Edge cases:** All strangers together get 15 requests a minute. At most 512 people are tracked; the longest unseen go first, quarantined ones last. Nothing is stored, so a restart clears all counters. Own computers are exempt. A group's member list counts as **one** event however many parts it has. Answers to requests and "removed you" have no limit; waves have their own (friends chapter). To members with old Holm, sending a list of three or more parts slowly does not help; what they can receive is in CHT-013.
- **Platform:** both.
- **Acceptance:**
  - Given 13 chat messages in one second from a friend, then all 13 show in order and the friend is not silenced.
  - Given requests from many different strangers, then at most 15 a minute are looked at.
  - Given a new Holm that receives the list of a group with 16 members, then the group appears complete and the sender is not penalised.
- **Old behaviour:** Notes over the limit were dropped for friends too: of 11 chat messages in one second the 11th was lost, also when they had only waited on the relay. The parts of a group list were counted one by one with a burst of 2. By calculation (not run), lists of three or more parts never arrived, and a small group was already hit when two members were added within 20 minutes. Repeated lists put the sender in quarantine.
- **Status:** keep, fix (friends' notes are delayed instead of lost; limit per group list, not per part)
- **Source:** `analysis/crypto.md CRY-022` and *Limits*; `friends.md` FRD-025, `chat.md` CHT-007, CHT-013; P2C C357; P2T N-019; `SharingSecurityHardeningTests.PeerGuard_enforces_per_peer_rate_limits_and_escalates_quarantine`, `.PeerGuard_caps_global_stranger_requests_across_distinct_keys`, `.PeerGuard_bounds_tracked_peers_under_churn`

### CRY-023 Quiet after "Decline"
- **Behaviour:** After the user declines a friend's file, stream or call, further offers of that friend are ignored for 30 s, then 60, 120, 240 and 300 s for repeated declines within 10 minutes. Two offers need at least 15 s between them.
- **Edge cases:** Files, streams and calls share one budget. An ignored offer gets no answer. It counts as a violation, so three quick retries lead to CRY-024. An automatic "no" (busy, fullscreen) starts no pause.
- **Platform:** both.
- **Acceptance:** Given a decline at 0 s, then an offer at 25 s is dropped and one at 31 s is shown. Given a second decline within 10 minutes, then the pause is 60 s.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-023`; `beam.md` BEA-011, BEA-012, `calls.md` CAL-017; P2F *Described by at least one area* (shared budget); `SharingSecurityHardeningTests.PeerGuard_applies_offer_spacing_and_escalating_post_decline_cooldown`

### CRY-024 Automatic quarantine
- **Behaviour:** Three violations of any kind within 10 minutes silence a person for everything: for 5 minutes, then 30 minutes, then 24 hours. For friends, only real abuse counts: a full waiting line (FRD-025), or offers over the limit, less than 15 s apart or during the pause after "Decline" (CRY-023), not a burst of messages.
- **Edge cases:** The steps start again when the last quarantine began more than 24 hours ago. A part of a group's member list from someone who is neither a friend nor in that group is a violation at once. A restart lifts every quarantine. The log gets at most one line per minute, without a name or key. Notes that arrive meanwhile are lost.
- **Platform:** both.
- **Acceptance:** Given three violations, then notes of that person are dropped 4 minutes later and accepted 6 minutes later. Given a restart in between, then they are accepted at once. Given a friend who sends many messages at once, then no quarantine starts.
- **Old behaviour:** Any three notes over a limit silenced a friend too, chat included, and neither side was told.
- **Status:** decide (whether friends may be silenced at all)
- **Source:** `analysis/crypto.md CRY-024`; `friends.md` FRD-025; P2C C357; `SharingSecurityHardeningTests.PeerGuard_enforces_per_peer_rate_limits_and_escalates_quarantine`

### CRY-025 Block a person
- **Behaviour:** *Block friend…* in the chat list removes the friend, their open requests and the local conversation after a confirmation. From then on everything they send is dropped, also after a restart. They are not told. Kept in `BlockedKeys` (default empty).
- **Edge cases:** The own key cannot be blocked. The block is for the key: the same person with a new identity is not blocked. Invalid entries are removed at start. Blocks are not copied to the user's other computers. Only friends can be blocked, not a stranger who keeps sending requests. The list of blocked people with *Unblock* is described in FRD-023; unblocking also clears the person's counters (CRY-022), but does not make them a friend again.
- **Platform:** both.
- **Acceptance:**
  - Given a blocked person, when they send a message or a request, then nothing shows and nothing is stored, also after a restart.
  - Given a block list of old Holm, when the new app starts, then the same people are blocked.
  - Given Holm in German, then *Block friend…*, the question and its explanation are German.
  - Given a blocked person, when the user unblocks them, then a new request from them shows again.
- **Old behaviour:** There was no way to unblock; the code for it existed without a button. Adding a blocked person by code sent a request, but their answer was dropped silently (read from code). All block texts were English in every language.
- **Status:** decide (decided by the planner: a list with *Unblock* now, blocking strangers later)
- **Source:** `analysis/crypto.md CRY-025`; `friends.md` FRD-023; P2C C357, *Unblocking a friend* and *Contradictions*; P2S T042 and *In no catalogue*; P2T S-117; P2F *Dead code*; `Holm.Core/FriendsService.cs:1011-1036, 1418`; `FriendsServiceSecurityHardeningTests.BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping`

### CRY-026 Holm contacts only trusted inbox servers
- **Behaviour:** Notes go only to Holm's relay or to the user's own server (`FriendsServer`, default null; FRD-009). ntfy.sh is contacted only if the hidden switch `AllowLegacyNtfy` (default false) is on (FRD-011), also not before the first connection to the relay. A card that names ntfy.sh, or no server, is reached on the relay (FRD-032). No friend's card can make Holm contact another address.
- **Edge cases:** A server must be a public HTTPS address on port 443, without path, user name, query or fragment. Servers of the known fork are always refused. A friend's new card cannot move that friend to an untrusted server. The name is looked up once, every address found must be public, and Holm connects to exactly those addresses; redirects are not followed.
- **Platform:** both.
- **Acceptance:**
  - Given a card with `https://evil.example`, then no request leaves the computer.
  - Given a server name that points to `192.168.1.5`, `127.0.0.1` or `169.254.169.254`, then no connection is made.
  - Given the defaults, then ntfy.sh is never contacted, also not on a fresh install.
- **Old behaviour:** 2.10.1 also used ntfy.sh until its first connection to the relay.
- **Status:** `decide` (with FRD-011; the rule itself stays)
- **Source:** `analysis/crypto.md CRY-026`, contract 13; `friends.md` FRD-009, FRD-011; P2C C359; `SharingSecurityHardeningTests.SafeInboxServerUri_and_TrustedInboxServer_enforce_port_443_root_path_and_allowlist`; `FriendSecurityTests.Unsafe_friend_inbox_urls_and_reserved_tlds_are_rejected`, `.An_inbox_post_rejects_http_and_private_destinations_before_connecting`; `SecurityRemediationTests.IsPublicIp_classifies_addresses_strictly`, `.IsPublicIp_rejects_null`; `BridgeBlockTests.Saved_and_adopted_blocked_fork_inbox_servers_reset_to_holm_relay`

### CRY-027 Names and texts cannot fake the interface
- **Behaviour:** Control characters, characters that turn the reading direction and invisible characters are removed from names, statuses and messages. If a friend or a request uses the name of another friend, Holm warns: "Another friend already uses this name — verify before accepting", and "Duplicate name — check safety number" in the chat.
- **Edge cases:** Names are compared trimmed and without regard to case. Joined emoji stay whole. Flags built from invisible tag characters lose them. Chat text keeps its line breaks, at most 40.
- **Platform:** both.
- **Acceptance:** Given `U+202E` + `Alice` + `U+200B`, then `Alice` shows. Given a second person called ` alice`, then the warning shows on the request and in the chat. Given Holm in German, then the warnings are German.
- **Old behaviour:** The three warnings were English in every language.
- **Status:** keep, fix (warnings translated)
- **Source:** `analysis/crypto.md CRY-027`; `friends.md` FRD-005, FRD-024, `chat.md` CHT-002; P2C C358; P2S T052 and *In no catalogue*; P2F-002; `SharingSecurityHardeningTests.Strict_topic_color_and_text_sanitizers_block_newlines_bidi_and_unicode_tags`

### CRY-028 Developer badges cannot be faked
- **Behaviour:** Six keys built into the app (one *Admin*, five *Dev*) show a badge beside the name. A name or status cannot claim it.
- **Edge cases:** A developer with a new identity has no badge until a new version lists the new key.
- **Platform:** both.
- **Acceptance:** Given a friend named "Admin" whose key is not listed, then no badge shows. Given a note sealed by a listed key, then the badge shows. Every listed key is valid.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-028` (where the keys are); `friends.md` FRD-018; P2T N-017; `DevRankTests` (all)

### CRY-029 The user's own computers recognise each other
- **Behaviour:** Computers with the same identity share one inbox. A note sealed with the own key comes from one of the user's computers; a random `DeviceId` per computer tells them apart.
- **Edge cases:** Own notes without a valid device id, or with this computer's own, are skipped. Own notes are not subject to blocks and limits, but to the time window and the repeat check (CRY-013). `DeviceId` is never copied to another computer.
- **Platform:** both.
- **Acceptance:** Given two computers with one identity, when one sends a file to the other, then only the addressed one gets it. Given an old and a new Holm with one identity, then each lists the other.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-029`; owned by `friends.md` FRD-019 and `beam.md` BEA-005; `OwnDevicesTests.A_device_note_sealed_for_ourselves_opens_with_its_id_and_question`

### CRY-030 Password for the settings window
- **Behaviour:** An optional password asked each time the Holm window opens (`SettingsLockEnabled`, default false; `SettingsLockHash`, default null). Only a salted, slow hash is stored. It guards the window only: `settings.json` is not encrypted by it.
- **Edge cases:** From the 5th wrong try there is a wait: 5, 10, 20, 40, 80, 160, then 300 s. The same wait applies to the form that changes or disables the password. A restart does not clear it (HUB-010). Upper and lower case count. A damaged hash never fits, and neither does an empty password. Never copied to other computers. The bytes of the password are used as typed, so that stored hashes keep working.
- **Platform:** both.
- **Acceptance:**
  - Given a hash made by old Holm, then the same password unlocks, and the reverse.
  - Given 5 wrong tries, then the 6th is refused for 5 s, with a message in the user's language.
  - Given the same password set twice, then the two stored hashes differ and both work.
- **Old behaviour:** the text "Too many attempts. Try again in {n}s." was always English. A restart cleared the wait.
- **Status:** keep, fix (text translated, wait also on the change form and after a restart)
- **Source:** `analysis/crypto.md CRY-030`, contract 3 and 14; owned by `settings.md` SET-012; P2C C332, C362; P2S *In no catalogue*; `SettingsLockTests` (all); `ClientPlatformSecurityTests.ProgressiveLockoutDelay_escalates_after_5_failures_and_caps_at_300s`

### CRY-031 Holm account: the service cannot read the data
- **Behaviour:** From email and password Holm makes two keys. One is the sign-in secret that the account service gets, the other opens the data and never leaves the computer. Every synced section is sealed before upload.
- **Edge cases:** A forgotten password cannot be reset: the data in the account is then lost. Upper case and spaces around the email do not matter; an umlaut in the password works however the keyboard produces it. Spaces around the password count. The email is put into lower case letter by letter exactly as old Holm does it: `İ` stays as it is, and a capital sigma at the end of a word becomes `σ`, not `ς`. Any other rule gives other keys, and the user could not sign in. Sections cannot be swapped between accounts or with each other. A section that is damaged or in an unknown format is an error for the user, not "empty". The key made from the password is wiped from memory after use.
- **Platform:** both.
- **Acceptance:**
  - Given an account made with old Holm, when the user signs in on the new app with composed or decomposed umlauts, then all sections open, and the reverse.
  - Given an email with `İ` or with a capital sigma at the end of a word, then old and new app make the same two keys.
  - Given a section under another name or another account, a wrong password or one changed bit, then it does not open.
- **Status:** keep
- **Source:** `analysis/crypto.md CRY-031`, contract 3 and 4; owned by `account.md` ACC-004, ACC-005; `AccountVaultTests.Data_key_opens_only_with_the_right_password_and_account`, `.Sections_are_sealed_for_their_account_and_name`; `ClientPlatformSecurityTests.AccountKeys_Dispose_zeroes_VaultKey_and_FirebaseClient_validates_paths`

### CRY-032 Account sign-in and authenticator codes are protected the same way
- **Behaviour:** The account's sign-in token and data key (`account.json`) and the authenticator entries (`totp.json`) are sealed like the identity, each for its own purpose, so one cannot be passed off as the other.
- **Edge cases:** Authenticator entries are never written unprotected: if sealing fails, nothing is added. An unreadable `totp.json` is kept aside before a new one is written, also when an earlier copy exists. A read error that passes does not count as "unreadable".
- **Platform:** both.
- **Acceptance:**
  - Given `account.json` and `totp.json` of old Holm, then both open without a new sign-in, and the reverse.
  - Given a `totp.json` that does not open and an older kept copy, when an entry is added, then both unreadable files still exist.
- **Old behaviour:** If a kept copy already existed, the unreadable `totp.json` was overwritten.
- **Status:** keep, fix (a second unreadable file is kept too)
- **Source:** `analysis/crypto.md CRY-032`, contract 14; owned by the account chapter and `tools-b.md` TLB-021; `settings.md` SET-017; `TotpTests.Store_never_writes_plain_text_when_it_cannot_seal`, `.Store_sealed_for_another_user_is_not_opened`

### CRY-033 Updates are signed
- **Behaviour:** Before an update is installed, Holm compares its size and checksum with those GitHub publishes for the release file; a release without a published checksum is not installed. That protects against a damaged download, not against someone who can change the release itself. A signature of the maintainers does: from the first Rust release on, Holm also demands one (question 19, decided by the planner; UPD-031). Old Holm contains a check for such a signature, but nothing uses it and no release up to 2.10.1 is signed.
- **Edge cases:** Old Holm ignores further files of a release, so a signature can be added as a file of its own without locking out anyone, but not inside the update package (UPD-022). The new app refuses an unsigned or wrongly signed update. It knows two public keys; the second private key is kept offline, for the loss of the first.
- **Platform:** both (on Linux Holm only opens the release page).
- **Acceptance:** Given a file whose checksum or size differs, or a release without a checksum, then it is not installed. Given an update with a missing or wrong signature, then it is not installed and the user is told.
- **Status:** decide
- **Source:** `analysis/crypto.md CRY-033`, contract 16; `updates.md` UPD-006, UPD-007; P2C C361, *Contradictions* and dead-code list; P2X (functions without a caller); P2F *Dead code*; `ClientPlatformSecurityTests.UpdateService_VerifyDetachedSignature_accepts_valid_p256_and_rejects_tampering_or_other_curves`

### CRY-034 Only established cryptography
- **Behaviour:** The new app uses established, maintained crypto crates and the operating system's functions for every cipher, hash, key agreement, key derivation and random number. Holm contains no cryptography of its own; its code only puts the pieces together as the contract says.
- **Edge cases:** Where the contract needs something unusual (tag before ciphertext, one half of a key derivation), it is assembled from the crate's public functions, never by rewriting the algorithm. Keys, codes and ids come only from a cryptographic random source. Secrets and proofs are compared in constant time. Key material is wiped from memory after use where the crate allows it. Keys, codes, tokens and message texts never appear in logs or error messages.
- **Platform:** both.
- **Acceptance:**
  - Given the dependency list, then every crypto crate is named there with its purpose, and a check in CI fails on a known vulnerability or an unmaintained crate.
  - Given the source code, when it is reviewed, then it contains no implementation of a cipher, hash, curve or random generator.
  - Given a full test run with logging on, then no key, code or token of the test data is in the log.
- **Status:** keep
- **Source:** owner requirement; constructions: `analysis/crypto.md`, contract 3, 4 and 16

### CRY-035 Everything from outside is checked
- **Behaviour:** Whatever comes from the network, the clipboard or a file is treated as possibly hostile: length, form and range are checked before it is used, shown, stored or answered. Bad input is refused; it never ends Holm, blocks a queue or destroys stored data.
- **Edge cases:** Sizes are checked before memory is reserved. The new app may be stricter than old Holm, but never with something old Holm really writes. Files on disk are read more tolerantly than the network: a trailing newline, a byte order mark or unusual base64 must not make a good file "unreadable", because unreadable has consequences (CRY-004, CRY-021).
- **Platform:** both.
- **Acceptance:**
  - Given random and cut-off input to every reader of this area (codes, cards, notes, frames, handshake, sealed files), then none crashes, hangs or uses unbounded memory; this runs as a fuzz test in CI.
  - Given one bad item among good ones, then all good ones are handled.
  - Given `chats.json` or `totp.json` with a newline at the end, then it opens.
- **Status:** keep
- **Source:** owner requirement; `analysis/crypto.md`, contract 1, 10 and 13, vectors 39 to 46, 50 and 53; `settings.md` SET-024, SET-025

### CRY-036 Working together with old Holm is proven, not assumed
- **Behaviour:** For every format shared with old Holm there are reference vectors: fixed test inputs with the results of the old code. The new app must give the same results and open what the old code made, and the old code must open what the new app makes.
- **Edge cases:** The vectors come from the old code (2.9.2 and 2.10.1, the same in this area) and are made in GitHub Actions, on Windows and Linux where the systems may differ, with the .NET version old Holm ships with. Only throwaway keys and invented texts are used, never a person's data. What the analysis marks as seen on one system only counts as open until its vector exists. No test touches the real data folder or the live relay.
- **Platform:** both.
- **Acceptance:**
  - Given the vector table of `docs/design/crypto.md` (*Tests*), then each has a stored result and a test in the new app, or a written reason why not.
  - Given a complete data folder written by old Holm on each system, when the new app opens a copy, then identity, friends, chats, account and authenticator entries are there, and old Holm still opens the folder afterwards.
  - Given a full test run, then no file in the real Holm data folder was created or changed.
- **Status:** keep
- **Source:** owner requirement; `analysis/crypto.md`, *Unknowns*, *Verification* (vectors 1 to 34) and *Second verification* (35 to 54); `delta-2.10.1.md` ("Not touched in this range"); P2X-001 (tests never touch real data)

### CRY-037 Notes are not signed
- **Behaviour:** A note proves its sender to the receiver, but to nobody else: both friends share one key, so either could have written it. A chat can therefore not be used as proof towards others. In a group every member gets an own copy, so nothing proves that all members got the same text. Whoever has the user's private key can also write to the user in a friend's name.
- **Edge cases:** Old Holm neither sends nor expects signatures; an additional field would be ignored by it.
- **Platform:** both.
- **Acceptance:** Given an old and a new Holm, then notes work in both directions without a signature. If a stronger variant is added: given two new Holms, then it is used; given one old one, then the present form is used.
- **Status:** decide
- **Source:** `analysis/crypto.md CRY-012, CRY-008`, contract 10 and introduction ("no signature")

### CRY-038 Versions do not negotiate
- **Behaviour:** Two Holms do not tell each other which version or formats they know. Formats are told apart only by how they begin, and unknown kinds and fields are ignored. The new app must send the present formats to everyone, unless it knows that the other side understands more.
- **Edge cases:** The nearby handshake and the encrypted channel have no version field at all; there a change would simply fail. If the new app learns to announce its abilities, a missing announcement means "old Holm", and someone in between must not be able to talk two new Holms down to the old form unnoticed.
- **Platform:** both.
- **Acceptance:** Given a friend whose version is unknown, then only present formats are sent. Given an unknown field or kind, then it is ignored without an error.
- **Status:** decide
- **Source:** `analysis/crypto.md`, contract 5, 6, 10 and 15; CRY-014

### CRY-039 A stolen key opens recorded notes
- **Behaviour:** All notes between two friends use the same key for as long as both keep their identities. Whoever gets one of the two private keys can read every note of these two that was recorded earlier. Files, streams and calls to friends are affected as well, because their secret travels in a note. Nearby transfers use a fresh key each time and are not affected.
- **Edge cases:** The relay keeps notes for at most 7 days. There is no way to renew a key and keep the friends. The new identity of CRY-004 makes the user a new person to friends.
- **Platform:** both.
- **Acceptance:** Given an old and a new Holm, then notes work as before. If a stronger variant is added: given two new Holms and both private keys stolen later, then notes recorded before cannot be read.
- **Status:** decide
- **Source:** `analysis/crypto.md CRY-012` ("no forward secrecy"), contract 3 and 5

### CRY-040 The nearby check code
- **Behaviour:** The 6 digits of a nearby transfer (CRY-018) protect only if both users compare them. A stronger handshake can be added for connections between two new Holms.
- **Edge cases:** Old Holm knows only this handshake. A stronger one needs a way to recognise a new Holm nearby first (CRY-038). In the offer, old Holm marks an unverified sender only with `(LAN)` behind the name and shows the code; it does not say what that means.
- **Platform:** both.
- **Acceptance:** Given an old and a new Holm, then the present handshake and digits work. If a stronger variant is added: given two new Holms, then it is used, and digits that match prove the connection.
- **Status:** decide
- **Source:** `analysis/crypto.md CRY-018`, contract 6; `beam.md` BEA-009; P2C-003

## Cross-area behaviour

- **Start and data folder:** the folder's rights are tightened before a key is opened; a damaged `settings.json` can take the identity with it → SET-001, SET-002, SET-013, SET-014 (same defect as CRY-004).
- **Friends:** the *Add a friend* page, requests, "added you", moving an inbox to the relay and re-announcing it → FRD-001 to FRD-012; order of checks on an incoming note → FRD-012; a new app that makes its first invite must already use the relay → FRD-010.
- **Pasting a long code** into the entry field turned it into capitals and broke it in old Holm → FRD-004 (format: CRY-008).
- **Chat:** a changed identity encrypts the history again (CHT-009); groups that list the old key stop working (CHT-014); removing or blocking a friend deletes the chat (CHT-017).
- **Group lists** meet the limit of CRY-022 → CHT-013.
- **Beam and calls:** offers share the pause after "Decline" (CRY-023) → BEA-012, CAL-014, CAL-017; key and meeting point come from CRY-015 to CRY-018 → BEA-006, BEA-009, CAL-008, CAL-023.
- **Beam off** also stops invites, friends and offers after copying → BEA-001, HUB-017.
- **Clipboard:** one copied text is checked for an invite code, then a friend code, then a Beam code; the first match wins (P2F seam 4) → FRD-003, FRD-004, BEA-007.
- **Account:** which identity wins → ACC-016, ACC-017; it must know the "cannot be opened" state of CRY-004.
- **Relay:** which notes, cards, inbox names and tokens it accepts, and what it does to clients it distrusts → SRV-002, SRV-004, SRV-007, SRV-008, SRV-011. A malformed request can cost the user access, so CRY-036 is tested against a local relay only.
- **Update check:** checksum and installation → UPD-006, UPD-007; signature question → CRY-033.
- **AI usage** opens Cursor's sealed sign-in (new in 2.10.0, DLT-002) → AI chapter. It is not part of Holm's own formats, but it needs crypto functions of its own (one with AES-CBC), which fall under CRY-034 too.
- **Quiet hours and mute** do not stop friend requests and warnings (P2F-002) → FRD, NTF.
- **Website** still shows an invite code in the old, shorter form (P2F-010) → SRV-033.

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| CRY-004 | If your identity cannot be opened, may Holm ever make a new one by itself? | (a) Never: keep the old one, explain, let the user choose, back up first. (b) As before: replace silently | (a). If the account holds the same identity, restore it without a question |
| CRY-008 | New Holm always writes the relay into its friend code, so the first invite works. Agreed? Should the long friend code stay visible to users? | (a) Fix and keep the button. (b) Fix and hide the button; the format stays inside invites. (c) Leave as is | (a); the button itself is decided at FRD-004 |
| CRY-010 | Should *Cancel* while adding a friend really stop the request? | (a) Yes. (b) As before: only hides the card | (a) |
| CRY-019 | Translate the safety-number texts that were always English? | (a) Yes, in all languages. (b) Leave English | (a) |
| CRY-021 | Should Holm always keep a chat file it cannot use, instead of overwriting it? | (a) Yes, keep every one and tell the user. (b) As before: only some cases, one copy | (a) |
| CRY-022 | Delay a friend's surplus messages instead of losing them, and count a group's member list as one event so that large groups arrive? | (a) Yes, both. (b) As before | (a). Large groups can still fail on friends with old Holm |
| CRY-024 | A friend who sends far too much is silenced, and messages are lost without a word. Should that change? | (a) Keep it silent. (b) Same protection, but the chat says that messages of this friend were held back. (c) A burst of messages from a friend only slows them down: they show a little later | (c) for messages, as FRD-025; pestering with offers and strangers are still silenced |
| CRY-025 | A blocked friend can never be unblocked, and strangers cannot be blocked. What do you want? | (a) A list of blocked people with *Unblock*; adding a blocked person asks to unblock first. (b) As (a), plus *Block* on requests from strangers. (c) As before, blocking is final | (a) for the first version, strangers later (as FRD-023). Old entries hold only a key, so they show as a shortened key without a name |
| CRY-026 | Drop ntfy.sh? Decided with FRD-011. | see FRD-011 | as there. No friend needs a new code for it (FRD-032) |
| CRY-027 | Translate the warnings about duplicate names? | (a) Yes. (b) Leave English | (a) |
| CRY-030 | Show the "too many attempts" text in the user's language, with the same wait in the form for changing the password? | (a) Yes. (b) As before | (a) |
| CRY-032 | Keep every unreadable authenticator file, not only the first? | (a) Yes. (b) As before | (a) |
| CRY-033 | Should releases be signed, so that a hijacked GitHub account cannot push a false update? | (a) Checksum only, as before. (b) Sign releases; new Holm refuses unsigned ones. Needs a key that is kept safe outside GitHub | (b), before the first public release of the new app |
| CRY-037 | Messages are not signed (nobody can prove to others who wrote them). Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms | (a). Many messengers want it this way |
| CRY-038 | Holms do not tell each other their version. Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms: new Holms announce what they can | (b), later; it is needed for any other improvement |
| CRY-039 | Whoever steals a private key can read recorded older messages. Change that? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms, with an established protocol | (b), later, not in the first release |
| CRY-040 | Add a stronger variant of the 6-digit check code nearby? | (a) Keep it, so that old and new Holm understand each other. (b) Later, add a stronger variant between two new Holms | (b), later |

## Not carried over

- **Strict marker mode:** a switch in the code that would refuse notes without the `holm` marker. Never on, and it would lock out older Holm (P2T E-030; CRY-014).
- **A limit for "device questions":** defined but used by nothing (CRY-022; P2T N-019).
- **Revoking one invite, or all without making a new one:** functions without a button. *Revoke and renew* covers it (P2F *Dead code*).
- **A nearby key agreement without check code:** unused; every nearby connection has the digits (P2F *Dead code*).
- **Sealing helpers that only tests used,** for example notes without an id. The new app never writes such notes; the vector generator for CRY-036 may use the old code for them (P2F *Dead code*).
- **Invite codes of 10 characters (before 2.4.0)** and codes of the fork: refused, no replacement.
- **Notes of the former Android app:** the app was removed in 2.4.0; only ignoring its notes stays (CRY-014).
- **Unused translated texts** about invites ("New code", "The old code works until it expires.", "Valid until {0}. Only share with people you trust."): no code shows them (P2S *Dead catalogue keys*).
