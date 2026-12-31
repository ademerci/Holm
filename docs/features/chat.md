# Chat, group chat, reactions, GIFs, emoji, send later (CHT)

Private text chat with friends inside the Holm window: conversations with one friend and groups of up to 16, emoji reactions, edits, GIFs, an unread count and a card in the notch. There is no chat server: every message is a sealed note left in the other person's inbox, and the history exists only on the users' own computers. "Send later" is something else: a queue for **files and beamed text** (not chat messages) that waits until the friend is online.

Features: 40 (5 new, from the second pass and the defects found; CHT-036 is only a kept number). Owner decisions: 25.

Words used below. *Old Holm*: 2.10.1 or earlier; the chat did not change between 2.9.2 and 2.10.1. *Note*: one sealed message in an inbox. *Friend* in a group also means a member who is not on the user's own friends list, unless said otherwise. What is marked *(from reading)* was concluded from the old code and never observed in a running app. Exact formats are in `analysis/chat.md` (*Compatibility contract*).

## Features

### CHT-001 Send a text message to a friend
- **Behaviour:** Enter or the send button sends the text. The bubble appears at once, paler and with "Sending…". It changes to "Sent" once the friend's inbox server has taken the message. The message then also shows on the user's own other computers (CHT-011). Each message, and each part of a split one, counts for the message achievements.
- **Edge cases:** Text of white space only is ignored. A text that is nothing but a GIF link goes as a GIF (CHT-020). One try lasts at most 30 s, then "Not sent" (CHT-006). Needs *Beam* on (`Beam`, stored as `AirDrop`, default on).
- **Platform:** both.
- **Acceptance:**
  - Given a friend and a reachable inbox, when I press Enter on "hello", then the bubble shows "Sending…" and then "Sent", and the friend sees "hello" once.
  - Given only spaces in the box, when I press Enter, then nothing is sent.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-001`; P2S T060

### CHT-002 Text is cleaned
- **Behaviour:** Every text is cleaned the same way when it is sent and when it arrives: line breaks are made uniform, control characters and invisible or direction-changing characters are removed, blanks at both ends are cut. Joined emoji (families, professions) survive.
- **Edge cases:** Tabs disappear, so the words around one may join. The flags of England, Scotland and Wales turn into a plain black flag. A single incoming note is not shown if nothing is left after cleaning, or if it has more than 1500 bytes or more than 40 line breaks.
- **Platform:** both.
- **Acceptance:**
  - Given a text with a hidden character that reverses the reading direction, when it arrives, then it is shown without that character.
  - Given a family emoji and a line break, when the message arrives, then both are as typed.
  - Given one note with 41 line breaks, when it arrives, then it is not shown.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-002`, contract 3; CRY-027; `ChatTests.Control_characters_go_but_line_breaks_stay`, `.Emoji_and_line_breaks_arrive_as_typed`, `.A_note_with_a_bad_id_or_too_much_text_is_left_unopened`; `SharingSecurityHardeningTests.Strict_topic_color_and_text_sanitizers_block_newlines_bidi_and_unicode_tags`

### CHT-003 Long texts are split
- **Behaviour:** A text over 1500 bytes or 40 line breaks goes as several messages, cut between whole characters and preferably at a space. While typing, the box shows "{n} messages" from 2 on. The parts arrive in the order they were written.
- **Edge cases:** The cut is made at a space only if that lies past the middle of the piece; a piece that is full because of its 40 line breaks is cut right there. A single character longer than a whole message (a letter with thousands of accents) is cut inside, and Holm does not hang on it. There is no upper limit on the number of parts; more than 10 are sent spaced out (CHT-037).
- **Platform:** both.
- **Acceptance:**
  - Given 3200 letters in words, when I send, then each part has at most 1500 bytes, no word is cut, and the friend sees the parts in order.
  - Given 200 family emoji, when I send, then no emoji is cut and the parts together are the original text.
  - Given one letter followed by 2000 accents, when I send, then it is split and Holm stays usable.
- **Old behaviour:** All parts were posted at the same moment, so their order on the other side was not guaranteed *(from reading)*, and from the 11th part on they were lost (CHT-037).
- **Status:** `keep, fix` (order of the parts)
- **Source:** `analysis/chat.md CHT-003`; P2C C308; P2S T044; `ChatTests.A_long_text_is_split_between_words_and_whole_characters`, `.Splitting_ends_on_one_character_longer_than_a_message`, `.The_largest_message_still_fits_one_inbox_message`

### CHT-004 Receive a message
- **Behaviour:** A message from a friend is added to the conversation in order of time, once. It raises the unread count unless that chat is in front (CHT-029), and shows in the notch (CHT-027).
- **Edge cases:**
  - Not shown, and nobody is told: a repeat, a note that cannot be opened, a blocked sender, a sender who is no friend (in a group: no member), a friend whose server is blocked, a sending time more than 7 days and 5 minutes old or more than 5 minutes ahead (FRD-012).
  - The time shown is the sender's, but at most 10 minutes before and never after the arrival at the server. If the server reports a negative age, it counts as 0.
  - A message whose clock is far behind is still kept when the history is full (CHT-008).
  - A message at most 30 s old also marks the friend as online.
  - The identity of a message or group is kept and sent back exactly as it came, letter for letter. Old Holm compares it literally, so a retry, edit or reaction with a changed one (for example other upper and lower case) finds nothing there.
  - The diagnostic log says only that a message came, never its text.
- **Platform:** both. Needs *Beam* on, else the inbox is not followed.
- **Acceptance:**
  - Given the same note arrives twice, then one message shows.
  - Given a sender whose clock runs a day slow, when the note arrives, then it shows 10 minutes before its arrival time.
  - Given a message sent 50 s "in the future", then it shows its arrival time.
  - Given logging is on, when a message arrives, then its text is not in the log.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-004`; P2X sentence for CHT-004; P2C C304, P2C-017; `ChatTests.Chat_and_own_sync_clamp_timestamps_to_server_arrival_and_use_live_age_for_presence`, `.A_message_from_a_slow_clock_is_kept_when_the_history_is_full`, `.The_store_keeps_order_drops_repeats_and_counts_unread`

### CHT-005 Messages while the friend is offline
- **Behaviour:** The inbox server keeps a message for **7 days**. When the friend's Holm starts or reconnects, it fetches everything that came since and shows all of it, in order. Wherever Holm or its website says how long messages wait, it says 7 days.
- **Edge cases:** The relay keeps at most 300 notes per inbox and **60 per sending internet address** (everyone in one home or office shares an address; reactions and edits count too). A further one pushes out that address's own oldest, although it was accepted. The sender's side therefore holds back in time (CHT-037). After 7 days away, older messages are gone. If Holm is ended while it catches up, nothing is skipped at the next start.
- **Platform:** both.
- **Acceptance:**
  - Given my new Holm was off for 3 days and one friend sent 30 messages meanwhile, when I start it, then all 30 show once and in order, and the friend is not silenced.
  - Given a friend is offline, then the chat header speaks of 7 days, not of 12 hours.
- **Old behaviour:** The header (and the website's chat page) said "about 12 hours"; that was true only for ntfy.sh, the server used before 1.18. During catch-up everything counted as sent at once: about 10 messages per friend showed, the rest was dropped silently, and from the 13th on the friend was silenced for 5 minutes *(from reading)*.
- **Status:** `keep, fix` (messages lost while catching up; wrong waiting time)
- **Source:** `analysis/chat.md CHT-005`, T1; P2C C246 and *Contradictions* (1.18.0); P2S T052; P2F-010 (website); SRV-009, SRV-010; FRD-025

### CHT-006 Failed messages and trying again
- **Behaviour:** A message that was not accepted shows "Not sent · Click to try again" in red. A click sends the same message again; the friend gets it once even if the first try had arrived after all. A message that was still being sent when Holm ended is shown as "Not sent" at the next start and can be sent again.
- **Edge cases:** Holm does not retry by itself after a failed try. A refusal because of too many notes is no failure: the message then waits and goes by itself (CHT-037, SRV-027). A friend whose inbox lies on a server Holm does not trust cannot be written to (CRY-026): the message says "Not sent" and names that reason, because trying again cannot help. A retry within 7 days keeps the message's identity and its original time. A retry later than that goes as a new message with the present time, because the friend's Holm refuses anything older. In a group the message keeps its identity, because other members already have it; only the note to the members still missing takes the present time.
- **Platform:** both.
- **Acceptance:**
  - Given no network, when I send, then the bubble says "Not sent" within 30 s; when the network is back and I click it, then it says "Sent" and the friend has it once.
  - Given Holm was killed while sending, when it starts again, then the message offers "try again".
  - Given a message that failed 8 days ago, when I click it, then the friend sees it.
- **Old behaviour:** A message caught by the end of the program stayed at "Sending…" for ever, without a way to retry. A retry after 7 days said "Sent", but the friend never saw it.
- **Status:** `keep, fix` (stuck at "Sending…"; retry after 7 days)
- **Source:** `analysis/chat.md CHT-006`, T4; P2C C194; P2S T060, I086; P2T N-016; `ChatTests.The_history_survives_a_restart`

### CHT-007 Protection against flooding
- **Behaviour:** Holm limits how much one sender can make it do, **without losing a friend's messages**: what comes too fast is shown a little later, in order. Messages that waited on the server do not count as a flood. Only a sender who goes on far beyond that is silenced for a while: 5 minutes, then 30 minutes, then 24 hours.
- **Edge cases:** The waiting line per sender has an upper bound, so nobody can fill the memory. The limits belong to the person, not to the conversation: one allowance per kind of note, and the one for group messages covers all shared groups. Live offers (files, stream, call) above their limit are dropped, not delayed (FRD-025). While someone is silenced, everything from them is ignored. After 24 hours without a new incident the next silence starts at 5 minutes again. A restart clears it. The user's own computers are exempt.
- **Platform:** both.
- **Acceptance:**
  - Given 13 messages from one friend within a second, when they arrive, then all 13 show in order and the friend is not silenced.
  - Given one sender floods without end, then memory stays bounded, Holm stays usable, and other friends' messages still arrive.
- **Old behaviour:** Per sender it accepted 10 messages at once and then one per 3 s; 12 group messages and then one per 2 s; 15 reactions, edits and leavings together and then one per 2 s; 2 parts of group lists and then one per 20 minutes. Each kind had its own allowance, but the drops of all kinds counted together. Everything above was dropped without a word, for friends too; what was dropped during a silence did not make it longer. The third drop within 10 minutes (the 13th message of a burst) silenced the sender. Old receivers still do this, see CHT-037.
- **Status:** `keep, fix` (friends' messages were dropped silently)
- **Source:** `analysis/chat.md CHT-007`, T1, contract 10; FRD-025, CRY-022, CRY-024; `SharingSecurityHardeningTests.PeerGuard_enforces_per_peer_rate_limits_and_escalates_quarantine` (time lines of the old receiver)

### CHT-008 Conversation history
- **Behaviour:** All conversations and groups are kept in one file, `chats.json`. Each conversation keeps its newest 300 messages. A change is saved within a second and when Holm ends; leaving a group and removing a friend are saved at once.
- **Edge cases:** When the history is full, the oldest message goes before the new one is placed, so a late message is not lost at once. Messages of the same second keep the order in which they arrived. If saving fails (disk full), the user is told. There is no search inside messages, no export and no deleting of a single message.
- **Platform:** both; the file is readable only for the user.
- **Acceptance:**
  - Given 300 messages, when one more arrives, then there are 300 and the oldest is gone.
  - Given 40 messages of the same second, then they stand in the order of arrival.
  - Given a message was sent, when Holm is quit at once and started again, then the message is there.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-008`; P2C C141, C304; P2T T-017; SET-032; `ChatTests.The_store_keeps_the_last_messages_only`, `.Messages_of_the_same_second_keep_their_order`, `.The_history_survives_a_restart`

### CHT-009 The history is encrypted and never overwritten when it cannot be read
- **Behaviour:** The file is encrypted with a key that comes from the user's friend identity. A plain file of an older version is read and encrypted. When the identity changes (signing in to an account), the history is encrypted again. **If Holm cannot read or understand the file for any reason, it keeps it, says so, and never saves over it.**
- **Edge cases:**
  - Encrypted, but the identity is not there yet: the file is not touched. New messages are kept meanwhile and merged in once it opens: nothing twice, unread counts added, groups the user left stay left.
  - All of these keep the original bytes: file in use or no rights, wrong key, damaged, cut off, invalid content, an unknown message state, a value of the wrong type. A second such case does not replace the copy of the first.
  - Missing or empty (`null`) lists count as empty lists; Holm does not crash on them.
  - Changed line ends or a line break at the end of the file do not make it unreadable.
  - If Holm is killed while the identity changes, the history still opens at the next start.
  - If only one message in the file has something unknown in it, the other messages show, and the original is kept.
- **Platform:** both.
- **Acceptance:**
  - Given another program locks the file at the start, when messages arrive and Holm saves, then the old history still exists byte for byte and shows once the file is free.
  - Given a file with an unknown name as message state, or with a number as the text of a message, when Holm runs and quits, then the original bytes still exist and the user was told.
  - Given two different damaged files one after the other, then both still exist.
  - Given a file in which the list of groups is `null`, then Holm starts and shows the conversations.
  - Given a saved chat, then its text cannot be read in the file.
- **Old behaviour:** A file that could not be read, or was invalid inside, gave an empty history without a copy, and the next save overwrote it. The one copy that was made in other cases, `chats.json.corrupt`, was replaced each time.
- **Status:** `keep, fix` (the whole history could be lost)
- **Source:** `analysis/chat.md CHT-009`, T3, contract 7; SET-016, SET-033, CRY-021; P2C C346; `ChatTests.Chat_store_encrypts_at_rest_and_migrates_plaintext`, `.Locked_encrypted_chat_store_protects_file_until_identity_returns`, `.Chat_store_reencrypts_on_identity_change_and_backs_up_undecryptable_files`; **not** to be ported as it is: `.A_damaged_history_file_starts_empty` (pins the defect)

### CHT-010 Edit a sent message
- **Behaviour:** *Edit* on one of my own sent texts puts it into the message box under a bar "Editing message". Enter saves, Esc or the cross cancels. Both sides then show "Edited".
- **Edge cases:**
  - Only own messages that were sent, never GIFs. No time limit. Saving the same text changes nothing.
  - An edit is not split. Over 1500 bytes the box says "Too long"; over 40 line breaks it says so too.
  - The change shows here at once and is sent up to twice. If both tries fail, the message says that the friend still has the old text, and it can be tried again, also after a restart.
  - An edit for a message the friend does not have is ignored there. In a group only the author can edit, whoever else claims it.
- **Platform:** both. Holm older than 2.9.0 ignores edits.
- **Acceptance:**
  - Given a sent "helo", when I edit it to "hello", then both sides show "hello" and "Edited".
  - Given an edit from another group member for my message, then my message does not change.
  - Given no network, when I edit, then I can see that the friend did not get the change.
  - Given a text with 41 line breaks, when I press Enter while editing, then a reason shows and the text stays in the box.
- **Old behaviour:** After two failed tries both sides kept different texts without a sign. Too many line breaks did nothing and gave no reason.
- **Status:** `keep, fix` (failed edits were silent)
- **Source:** `analysis/chat.md CHT-010`; P2C C321; P2S T040, T044, T059; P2T T-048; `ChatTests.Chat_edit_checks_authorship_ignores_gifs_and_persists_edited_flag`, `.Chat_edit_and_group_edit_notes_round_trip_and_sync_across_own_PCs`

### CHT-011 My messages on my other computers
- **Behaviour:** Messages, GIFs, reactions, edits, new groups, added members and leaving that I do on one computer also show on my other computers with the same identity. Received messages reach every computer anyway.
- **Edge cases:** A copy that could not be delivered is tried again later, also after a restart. A copy for someone who is no friend on that computer is ignored. A copy keeps the time of the original however late it arrives; only a time after its arrival is set back. All copies go to one inbox, my own, so they share its relay limits (CHT-037) over all chats together; what is over them waits. Not carried over: what is read or unread, failed messages, drafts, and the history from before a computer joined. At most 8 computers can follow one inbox. A computer that is off gets at most the 60 newest copies sent from one address (CHT-005).
- **Platform:** both.
- **Acceptance:**
  - Given two computers with one identity, when I write on A, then B shows it as mine and not as unread.
  - Given B was off for a day and 50 messages I wrote on A were sent, when B starts, then all 50 are there with their original times.
- **Old behaviour:** The copy was tried once for 20 s; if that failed, the message was missing on the other computer without a sign.
- **Status:** `keep, fix` (copies lost silently)
- **Source:** `analysis/chat.md CHT-011`; FRD-020 (when copies are sent at all); P2C C322; `OwnDevicesTests.Own_chat_and_reaction_sync_notes_round_trip`, `.A_message_and_reaction_sent_from_another_PC_sync_into_this_PCs_chat`

### CHT-012 Create a group
- **Behaviour:** The button *New group chat* above the list opens a small form: a name (at most 40 characters) and the friends to tick, with "{n} / 12 members" (2.10.1: 16; question 12, see CHT-013). *Create group* makes the group, tells everyone in it and opens it. The people added are not asked; they see "Added to group …" in the notch for 5 s.
- **Edge cases:**
  - A name and at least one friend are needed. Without friends the form says "Add friends first to create a group." and the button stays off. Once the group is full, the names not ticked cannot be chosen any more.
  - With 64 groups no more can be made, and Holm says so. The same holds when someone adds me to a 65th.
  - If someone could not be told, Holm tries again later and shows who is still missing.
  - The colour comes from the name by a fixed rule and is **sent to all members**, so it must be the same as in old Holm: a running number starts at 0 and becomes *number × 31 + character code* for each UTF-16 unit (32 bits, wrapping); its lowest 31 bits modulo 6 choose from `#FF7A59 #34C759 #5E5CE6 #FF2D55 #32ADE6 #FF9F0A`.
  - "Added to group …" does not show with *Chat pop-outs* off, nor for a group made on another own computer.
- **Platform:** both.
- **Acceptance:**
  - Given two friends, when I create "Trip", then both see the group with three members and the same colour as if old Holm had made it.
  - Given one of them cannot be reached at that moment, when they can be again, then they get the group without any action of mine.
  - Given 64 groups, when I create one more, then a message says why it does not work.
- **Old behaviour:** A list that could not be delivered was never sent again, so that person never saw the group. The 65th group was refused without a word.
- **Status:** `keep, fix` (undelivered invitations, silent refusal)
- **Source:** `analysis/chat.md CHT-012`; P2S-004 (form), T047, T167; P2F-001 (colour rule); P2T S-094; P2C C320

### CHT-013 Group member lists and the size of a group
- **Behaviour:** A group has at most 16 members. **For now the new app makes groups of at most 12 and adds nobody beyond 12** (question 12 in `docs/open-decisions.md`, decided by the planner), because friends on old Holm never receive a larger one; groups of 13 to 16 that exist already stay and work on. When a group is made or someone is added, every member gets the list of members. The new app must deliver it so that **old Holm receives it completely**, and must warn the user when that takes time or cannot work.
- **Edge cases:**
  - *What old receivers accept (enforced there, not by the relay):* from one sender, for **all** groups together, 2 parts of lists at once and then one every 20 minutes. All parts of a list must arrive within 10 minutes. A part has at most 1600 bytes and holds 6 to 7 members (5, at worst 4, with very long names). An emoji in a name takes 12 bytes there instead of 4, so names full of emoji leave room for fewer still *(calculated)*. The number of parts decides, not the number of people.
  - *What follows:* a list in one or two parts arrives: groups up to **12** members, up to 14 if all names are very short (7 bytes on average), only 8 to 10 if they are very long. A list in three parts, usually **from 13 members**, never becomes complete there: the third part is dropped, and a place for it comes free only after the first two were forgotten. Members who already have the group keep it as it was; someone new never sees it.
  - Adding people counts too: create a group, add one person, add another within 20 minutes, and the third list is lost. Two-part lists use up both places, so the next change has to wait 40 minutes. The fifth part in quick succession (five small lists, or a list of three parts sent twice) silences the sender for 5 minutes, chat included.
  - Because every list holds all members, a later complete list repairs a lost one. For a member who never got the group this works only if the list comes from one of their friends (CHT-014). Changes made quickly after each other are therefore sent as one list.
  - For a member who is offline, spacing does not help: all waiting parts count at the moment they come back. Rule for the new app as sender: at most 2 parts are on their way to someone who has not been heard from since; the newest list is held back until then, and further parts follow one per 20 minutes. Who still lacks a list is remembered over a restart.
  - The new app itself receives groups of 16 at once, in any order of the parts. Parts that never become complete are forgotten after 10 minutes; at most 4 unfinished lists per sender and 32 in all are kept. One invalid member makes a part invalid.
- **Platform:** both.
- **Acceptance:**
  - Given a group of 12 with ordinary names and members on 2.10.1, when it is created, then all have it with 12 members.
  - Given a member on 2.10.1, when I create a group and add two people within 5 minutes, then that member ends up with the complete list, no chat message from me is lost, and I can see that the update is still on its way.
  - Given a group of 16 made by an old Holm, when its list arrives in any order of the parts, then the group is here with 16 members, and chat, leaving and removing work in it.
  - Given 12 members are chosen, then the form takes no further one and says that 12 are the most for now.
  - Given very long names, so that even fewer fit into two parts, then the form says so before the group is made.
- **Old behaviour:** It offered 16 members, but by calculation (never run) groups from about 13 members never appeared for the others, and quick additions were lost without a sign.
- **Status:** `decide`
- **Source:** `analysis/chat.md CHT-013`, T2, contract 6 and 10; FRD-025, FRD-031, CRY-022; `ChatTests.Group_invite_of_16_members_splits_under_4KB_and_reassembles_out_of_order` (passes without the limit, so it proved too little); `SharingSecurityHardeningTests.GroupRules_blocks_version_freeze_prefers_local_friends_and_ChatStore_caps_groups`; `BridgeBlockTests.Add_friend_and_group_chat_reject_blocked_fork_servers`

### CHT-014 Who may change a group
- **Behaviour:** A group has no owner. Every member may add their own friends. A new group is accepted only from a friend (or an own computer), a change only from someone who is in the group (or an own computer). A list from others can only add people, never remove anyone.
- **Edge cases:**
  - Two people adding at the same time: both additions are kept. Name and colour follow the newest version; a version that jumps by more than 100 is ignored, so nobody can freeze a group.
  - A list in which I or its sender is missing is ignored; old Holm does the same, so every list the new app sends contains its receiver and its sender.
  - What I know about my own friends (name, inbox) wins over what a list says.
  - Someone who left cannot be brought back, neither by an old list nor by adding them again (CHT-016).
  - Nobody passes lists on, so members can have different lists. A message from someone missing in my list is not shown.
  - If my friend identity changes, my old groups know only the old one. Holm says so in those groups, instead of going on as if everything worked; a member who is my friend can add me again.
- **Platform:** both.
- **Acceptance:**
  - Given a list from a stranger, then no group appears. Given a friend who is not in an existing group sends a list for it, then nothing changes.
  - Given a list in which a present member is missing, then that member stays.
  - Given my identity changed, when I open an old group, then I read that I have to be added again.
- **Old behaviour:** After a change of identity old groups stopped working without a word *(from reading)*.
- **Status:** `keep, fix` (groups that die silently after an identity change)
- **Source:** `analysis/chat.md CHT-014`, contract 6; `ChatTests.Group_rules_enforce_membership_authorization_and_leave_tombstones`; `SharingSecurityHardeningTests.GroupRules_blocks_version_freeze_prefers_local_friends_and_ChatStore_caps_groups`; `FriendsServiceSecurityHardeningTests.Stranger_GroupInvite_and_untrusted_server_switch_are_rejected`

### CHT-015 Group messages
- **Behaviour:** A message goes to every other member separately, also to members who are not my friends. The sender's name stands above their bubbles; my own name for a friend wins. Everything else is as in a chat with one friend. If some members could not be reached, the message says how many and who, and *try again* sends it only to them, also after a restart.
- **Edge cases:**
  - "Not sent" only if nobody got it. In a group in which nobody else is left, nothing can be sent.
  - Members whose inbox lies on a server Holm does not trust cannot be reached; they are named like the others.
  - The relay takes about 120 notes a minute from one address. In a full group that is about 7 messages a minute (fewer if several people share the address); further ones wait their turn instead of failing. It also takes notes for only 20 inboxes an hour that it has not seen for a day, so the first message to several large groups can have to wait for some members.
  - A message for a group this computer does not know yet, because the list came late, is kept for a short time and shows when the list is there, also if Holm is restarted in between. Old Holm drops such a message; so the new app sends a member no messages of a group before that member's list has gone out.
- **Platform:** both.
- **Acceptance:**
  - Given a group of three with one unreachable member, when I write, then the other one gets it and I can see who did not; when I try again, then the first does not get it twice.
  - Given a group of 16, when I send 10 short messages within a minute, then all 15 others get all 10, the last ones after that minute.
- **Old behaviour:** "Sent" as soon as one single member had it, or when nobody was left; failures and untrusted servers showed nowhere. A retry was offered only if all had failed. Messages that came before the list were dropped.
- **Status:** `keep, fix` (partial failures were silent)
- **Source:** `analysis/chat.md CHT-015`, *Network endpoints*; CRY-026, SRV-009; `ChatTests.FriendsService_handles_group_notes_clamps_clock_skew_and_syncs_own_devices`, `.Group_chat_gif_and_reaction_notes_round_trip_and_validate_gif_hosts`

### CHT-016 Leave a group
- **Behaviour:** *Leave group…* (right-click on the group, or in the members panel) asks once, tells the others, and deletes the group with its history here and on the own other computers.
- **Edge cases:** The group goes from the list at once, also without network; the others are told as soon as that is possible, also after a restart. The group does not come back through an old list (the last 500 left groups are remembered). For the others I can never be added again. They see no line that I left.
- **Platform:** both.
- **Acceptance:**
  - Given I left, when a member sends an old list, then the group does not come back, also after a restart.
  - Given no network, when I leave and the network comes back later, then the others no longer list me.
- **Old behaviour:** Telling the others was tried once, for up to 15 s; if that failed, they went on writing to me.
- **Status:** `keep, fix` (leaving was lost without network)
- **Source:** `analysis/chat.md CHT-016`; P2C C320; P2S T046, I081; `ChatTests.Group_rules_enforce_membership_authorization_and_leave_tombstones`

### CHT-017 Removing or blocking a friend deletes the chat
- **Behaviour:** *Remove friend…* and *Block friend…* delete the whole conversation with that friend on this computer, after a question that says so. If the **friend** removes me, my copy of the conversation stays, can be read, but not continued.
- **Edge cases:** Groups we share stay. In them a blocked person's messages do not show.
- **Platform:** both.
- **Acceptance:**
  - Given a chat, when I remove the friend, then the conversation is gone, also after a restart.
  - Given a friend removes me, then I can still read our conversation and delete it myself.
- **Status:** `decide`
- **Source:** `analysis/chat.md CHT-017`; P2S-002 (being removed), T042; FRD-022, FRD-023

### CHT-018 Reactions
- **Behaviour:** Each person can put one emoji on a message; a new one replaces it. A double click gives ❤️ or takes it away. The smiley beside the bubble, or *React…* in the menu, opens a bar with 6 quick reactions and "+" for more. Reactions stand in a pill below the bubble, with the number from 2 on and the names in the tooltip. A click on the pill takes back one's own.
- **Edge cases:** An emoji in the bar or the picker grows to 1.22 times its size under the mouse, in 180 ms and with a slight overshoot, and shrinks back the same way. Choosing the same emoji again takes it away. The reaction shows here at once and is sent up to twice; if both fail, that is visible and can be tried again, also after a restart. A reaction to a message the friend no longer has is ignored there. At most 16 people per group message. What counts as one emoji follows the exact rule of old Holm, which also lets single signs such as `!` and `+` through, and the flags of England, Scotland and Wales, although these turn black in texts (CHT-002).
- **Platform:** both. Reactions exist since 1.9.2, in groups since 2.9.0.
- **Acceptance:**
  - Given a received message, when I double click it, then both sides show ❤️; again, and it is gone on both.
  - Given two members react with 🔥, then the pill shows 🔥 2 and the tooltip both names.
  - Given no network, when I react, then I can see that it did not arrive.
- **Old behaviour:** A reaction that could not be sent stayed visible here as if the friend had it.
- **Status:** `keep, fix` (failed reactions were silent)
- **Source:** `analysis/chat.md CHT-018`, contract 4; P2C C152; P2S T034, T058, I082, I085, I090; P2T T-048; `ChatTests.Group_chat_gif_and_reaction_notes_round_trip_and_validate_gif_hosts`

### CHT-019 Emoji picker and own quick reactions
- **Behaviour:** "+" shows a fixed list of 64 emoji. *Customize reactions* lets the user choose one of the six places and then its emoji; *Reset* brings back ❤️ 😂 😮 😢 😡 👍. The choice is saved at once (`QuickReactions`) and goes along with the Holm account.
- **Edge cases:** An emoji that already has a place swaps with it. Invalid or repeated saved values are replaced by the defaults. There is no search, no categories, no skin tones, no recent emoji. The picker is only for reactions; for writing, the system's emoji picker works.
- **Platform:** both; how emoji look depends on the system's font.
- **Acceptance:**
  - Given the default bar, when I put 👍 on place 1, then ❤️ takes the last place.
  - Given a changed bar, when I press *Reset*, then the six defaults are back.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-019`; P2C C153; P2S T034, I091; P2T S-095

### CHT-020 Send a GIF
- **Behaviour:** The *GIF* button opens a picker (CHT-021); a click on a GIF sends it. A pasted link to a GIF on GIPHY or Tenor, alone in the message, goes as a GIF too. The link of a GIPHY page is turned into the link of its picture.
- **Edge cases:** Only the link travels, never the picture. Links of more than 600 characters, to any other server, without `https`, with a port other than 443, a user name or a number instead of a server name go as plain text. The same check is made on received GIFs; if it fails, the link shows as plain text and nothing is loaded. Tenor page links (`tenor.com/view/…`) are not recognised. The last 24 GIFs, sent and received, are remembered on this computer (`RecentGifs`).
- **Platform:** both.
- **Acceptance:**
  - Given `https://giphy.com/gifs/cat-typing-JIX9t2j0ZTN9S`, when I send it, then the friend sees the GIF `https://media.giphy.com/media/JIX9t2j0ZTN9S/giphy.gif`.
  - Given `https://media.giphy.com.evil.example/a.gif`, `http://media.giphy.com/…`, `https://media.giphy.com:8443/…` or `https://127.0.0.1/a.gif` as a received GIF, then Holm contacts none of them.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-020`, contract 5; P2C C154; P2T S-096; P2S I092; `SecurityRemediationTests.ChatGif_Clean_enforces_https_and_trusted_cdn_hosts`, `.ChatGif_FromTyped_rewrites_giphy_pages_and_rejects_arbitrary_hosts`

### CHT-021 GIF search
- **Behaviour:** The picker shows *RECENT* and *TRENDING*; typing searches GIPHY 400 ms after the last key. Up to 24 results, rated at most PG-13. A preview moves only under the mouse. "Powered by GIPHY" stands below.
- **Edge cases:** Without any key the picker asks for a free GIPHY key and shows the recent GIFs. The user's own key (`GifSearchKey`) is used before the built-in one. If GIPHY refuses the key, the user's key is removed and the form for a key shows, in every language. Offline, no answer within 12 s and other errors show one line and the recent GIFs. GIPHY sees the internet address and the search words.
- **Platform:** both.
- **Acceptance:**
  - Given a valid key, when I type "cat", then after a short pause up to 24 GIFs show.
  - Given GIPHY refuses the key and Holm runs in German, then the form for a key appears.
  - Given no network, then one line says that GIPHY cannot be reached.
- **Old behaviour:** The refused key was recognised by the word "key" in the translated message, so in German (and any language whose text lacks that word) the bad key stayed and no form came.
- **Status:** `keep, fix` (refused key in other languages)
- **Source:** `analysis/chat.md CHT-021`, *Network endpoints*; P2C C154, C157, C158, C190; P2S T035, T036, T063, I093; P2T S-097, E-027, T-050

### CHT-022 GIFs in the conversation
- **Behaviour:** GIFs are 220 wide with fitting height. They move only while they are visible, the Holm window is the active one and *Animations* is on. "GIF" stands there while loading, "GIF unavailable" if it fails.
- **Edge cases:** At most 25 pictures a second. Pictures with no real delay (10 ms or less) stand for 100 ms. Very long GIFs lose pictures but keep their length. A received GIF is loaded as soon as it shows in the chat, in the list or on the card in the notch, so GIPHY or Tenor learns the receiver's internet address and which GIF it is.
  - A new switch, "Load GIFs by themselves" (on, *Settings › Friends*; decided by the planner), lets the user stop that. Off: a received GIF that is not stored here yet shows "GIF" and "Click to load", and a click loads this one; in the list and on the card it is only the word "GIF". The GIF picker is not affected, and GIFs already stored here show at once.
  - The switch belongs to this computer and does not sync: old Holm would drop it from `settings.json`, and the account rules allow no new field (ACC-021). It is kept in `holm3.json`.
- **Platform:** both.
- **Acceptance:**
  - Given the switch is off, when a friend sends a GIF and the chat is opened, then no request goes to GIPHY or Tenor until the GIF is clicked.
  - Given a chat with a GIF, when another window becomes active, then the GIF stops and Holm uses no processor time for it.
  - Given *Animations* off, then the first picture stands still.
- **Status:** `decide`
- **Source:** `analysis/chat.md CHT-022`; P2C C155, C162, C190; P2S T062; P2T S-002, T-050

### CHT-023 GIF safety check and GIF store
- **Behaviour:** A GIF from the internet is untrusted. Holm checks its whole structure **before** any picture decoder sees it, and gives the decoder only what passed. Loaded GIFs are stored on the computer so that they need not be loaded again.
- **Edge cases:**
  - *Accepted:* real GIF files of at most 10 MB, at most 1024 pixels wide and high, with at least one good picture. If the end is damaged or too much, the good pictures before it are used.
  - *Refused or cut off:* other file types, larger sides (also of a single picture inside), pictures that reach beyond 1024 pixels to the right or below, no usable picture, more than 1000 pictures, more than 40 million pixels of work in all. A file that gives its size as 0 is judged by its real size.
  - Loading: at most 3 redirects, each only to an allowed server again; private and local network addresses are refused. No answer within 25 s, or a download that stalls, ends as "GIF unavailable".
  - Memory has fixed upper limits (24 GIFs and 96 MB, 16 MB for one), also while a GIF is taken apart, and is given back when the Holm window closes.
  - On disk the newest 150 files are kept, checked again each time, readable only for the user, and **sealed with the key of the chats** (CRY-021; decided by the planner). Without that key nothing is stored, and a GIF is loaded again each time. A file that does not open with it, for example after a change of identity, is deleted and the GIF loaded again.
  - Folder and names stay those of 2.10.1: `gifs/`, the first 32 hex digits (capitals) of the SHA-256 of the address, `.gif`. So someone who already has an address can still tell that this GIF was here. The plain files that 2.10.1 left are checked and sealed in place, one after the other, once the new Holm has started well; one that is not a good GIF is deleted.
  - After going back by hand, 2.10.1 takes a sealed file for damaged, deletes it and loads the GIF again. They stay when a conversation is deleted, until 150 newer ones push them out.
- **Platform:** both.
- **Acceptance:**
  - Given a GIF 1025 pixels wide, then it is not decoded and "GIF unavailable" shows.
  - Given a GIF that claims size 0 and holds 60 full pictures of 1024 × 1024, then at most 38 are decoded.
  - Given a GIF cut off in the middle, then the pictures before the cut show.
  - Given a GIF was shown, when its file is read outside Holm, then it does not begin with `GIF8` and no picture program opens it. Given plain files of 2.10.1, when the new Holm has run for a minute, then all of them are sealed and still show without a network.
  - Given an allowed address that redirects to another server or into the local network, then nothing is loaded from there.
- **Old behaviour:** The stored GIFs are not encrypted although the chats are, so they show which GIFs were seen. They stay when a conversation is deleted.
- **Status:** `decide`
- **Source:** `analysis/chat.md CHT-023`, contract 9; P2X sentence for CHT-023; P2C C155, C162, C174, C289; SET-025; `ClientPlatformSecurityTests.GifInspector_blocks_oversized_canvas_and_zero_header_subframe_work_bypass`, `.GifDecoder_ComputeLastRequiredFrames_tracks_last_consumer_for_eviction`

### CHT-024 Message box
- **Behaviour:** One box with "Message…" that grows with the text up to 120 px. Enter sends, Shift+Enter makes a new line, Esc cancels an edit. *Send files* stands on the left (only with one friend), *GIF* and *Send* on the right. The cursor is in the box when a chat opens. Each conversation has its own draft.
- **Edge cases:** Starting an edit sets the draft aside; ending it brings the draft back. Shift+Enter replaces selected text. Pasted text keeps its line breaks. Enter that only confirms a Chinese or Japanese input does not send. Pasting or dropping files and pictures into the box is not offered.
- **Platform:** both.
- **Acceptance:**
  - Given a draft for Anna, when I open Ben's chat, then the box is empty; back at Anna the draft is there.
  - Given a draft, when I edit an older message and cancel, then the draft is back.
  - Given two lines on the clipboard, when I paste and send, then the friend sees two lines.
- **Old behaviour:** An unsent text stayed in the box when the conversation was changed and could go to the wrong person. An edit destroyed the draft. How pasted lines and Asian input behaved is not known.
- **Status:** `keep, fix` (a draft could go to the wrong person)
- **Source:** `analysis/chat.md CHT-024`, T5, *Unknowns*; P2S T039, I079

### CHT-025 Conversation view
- **Behaviour:** Own bubbles stand on the right, others on the left with their face. Messages of one side within 3 minutes join. A time stands after a pause of 15 minutes and on a new day ("Today", "Yesterday", date). The newest 80 messages show; "Show earlier messages" adds 160 and keeps the place. One to three emoji alone show big, without a bubble. Text can be selected; the tooltip has the full time.
- **Edge cases:**
  - A bubble is at most 380 px wide; its text wraps, and a word or link that is too long breaks inside.
  - A new message scrolls down only if the view was at the end; otherwise nothing moves.
  - "Sent" stands only under my message when it is the last one of the conversation; it goes when the friend answers.
  - An empty chat says that messages are sealed and offers "Say hi 👋", which sends 👋 as a message.
  - Links are plain text: not clickable, no preview. No bold or other formatting.
- **Platform:** both.
- **Acceptance:**
  - Given 300 messages, when the chat opens, then the newest 80 show, scrolled to the end; when one arrives while I read further up, then the view does not move.
  - Given a message of 200 letters without a space, then every letter is inside the bubble.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-025`; P2C-013, C159, C160, C189, C229; P2S T054, T056, T057, I084, I088, I089

### CHT-026 Conversation list
- **Behaviour:** Friends and groups stand in one list, newest first, then by name, with the last text ("You: …"), its time and the number of unread messages. A search field filters by name. The page opens on the chat that was asked for, else on the one with the most unread, else on the newest. Without friends and groups the page says "No friends yet" with a short explanation and the button *Add a friend*.
- **Edge cases:** Today shows the time, the last 7 days the weekday, older the date. The number stops at "99+". Nothing found: "No chat called …". A conversation without messages shows "Active now", "Say hi 👋" or, for a group, the number of members. A group face has a small people badge, an online friend a green dot. If the last friend goes while the page is open, the page changes to "No friends yet".
- **Platform:** both.
- **Acceptance:**
  - Given a new message from Ben, when it arrives, then Ben is on top with the number 1.
  - Given no friends and no groups, when I open *Chat*, then I see the text, and the button leads to *Add a friend*.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-026`; P2S-004, T037, T041, T045, T049, T050; P2F-001 (badge, dot); P2C C159

### CHT-027 Message card in the notch
- **Behaviour:** A new message shows for 10 s as a card with face, name and its first 80 characters, or "Sent a GIF" with the moving GIF. *Reply* opens the chat. The first two quick reactions stand on the card: a click closes it, sends the reaction and shows "Reacted {emoji}" for 2 s. A click on the GIF opens the chat. For groups the card shows the group's name and "{name}: …", without a moving GIF, and has *Reply* and *Dismiss*. Switch: *Chat pop-outs* (`ChatPopups`, default on).
- **Edge cases:**
  - No card if that chat is open in the active, unlocked Holm window.
  - If the notch is busy or shows another card: only one line, "Message from …" (groups: "{group} · {name}"), for 4 s. If the notch is open, hidden or a fullscreen app runs, not even that; the unread count remains.
  - The card stays while the mouse is on it. If the GIF cannot be loaded, the face stays. With *Animations* off the GIF stands still.
  - "Reacted …" is not claimed if the reaction could not be sent.
  - No sound, no notification of the system. The text is readable for anyone who sees the screen.
- **Platform:** both.
- **Acceptance:**
  - Given a closed notch, when Ben writes, then the card shows his text and *Reply* opens his chat.
  - Given a card with a GIF, when I click the picture, then the chat with the sender opens.
  - Given a card, when I click ❤️, then the card closes, "Reacted ❤️" shows for 2 s, and Ben sees the heart.
  - Given *Chat pop-outs* off, when Ben writes, then nothing pops out and the count goes up.
- **Old behaviour:** *Quiet hours* and *Mute pop-outs* did not apply to Holm's own chat, and nothing said so. "Reacted …" showed even when sending failed.
- **Status:** `decide`
- **Source:** `analysis/chat.md CHT-027`; P2S-007, T165, T166, T168, I046; P2C C142, C153, C155; P2T S-094; P2F table of quiet hours; NTF-028

### CHT-028 "Reacted to your message" in the notch
- **Behaviour:** "{name} reacted {emoji}" shows for 3 s when a friend reacts to something I wrote.
- **Edge cases:** Not when a reaction is taken back, not while I read that chat, not in groups, not with *Chat pop-outs* off. It does not count as unread. It follows the same rule for quiet hours as CHT-027.
- **Platform:** both.
- **Acceptance:**
  - Given I wrote a message, when the friend reacts with 🔥, then the notch says so.
  - Given a friend reacts to their own message, then nothing shows.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-028`; P2S-007, T166; P2T S-094

### CHT-029 Unread count
- **Behaviour:** Each conversation counts its unread messages; the sum is a red badge beside *Chat* in the Holm window. Opening a conversation clears its count.
- **Edge cases:** While the Holm window is in the background or locked, new messages count until it comes forward. The counts survive a restart and are not shared between computers. There is no "mark as unread".
- **Platform:** both.
- **Acceptance:** Given the chat is open behind another window, when a message arrives, then the count is 1; when I bring the window forward, then it is 0.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-029`; P2C C142; P2F seam (HUB-010); `ChatTests.The_store_keeps_order_drops_repeats_and_counts_unread`

### CHT-030 Chat header
- **Behaviour:** For a friend: face with online dot, name, "Active now" or how long messages wait, status, and buttons for safety number, wave, video call and screen sharing. For a group: its members' names, "End-to-end encrypted · Click to verify" and the members button (CHT-038). A right-click on the friend offers *Remove friend…* and *Block friend…*.
- **Edge cases:** Call and screen sharing show only where they work. If another friend has the same name, the header says "Duplicate name — check safety number".
- **Platform:** both; call and screen sharing as in their chapter.
- **Acceptance:**
  - Given two friends called "Ben", when I open one, then the warning shows.
  - Given an offline friend, then the header says that messages wait 7 days (CHT-005).
- **Status:** `keep` (the wrong "12 hours" is corrected under CHT-005)
- **Source:** `analysis/chat.md CHT-030`; P2S T042, T051, T052, T053, I080; P2C C358; FRD-024

### CHT-031 Safety number
- **Behaviour:** The lock opens a window with 60 digits, the same on both sides, to compare over another channel. *Copy* copies them; with one friend *Mark verified* turns the lock green and keeps the date. A group has one number over all its members, which can be copied but not marked.
- **Edge cases:** The number of a group differs as long as the members' lists differ (CHT-013). The mark counts only for the present pair of identities.
- **Platform:** both.
- **Acceptance:**
  - Given an old and a new Holm as friends, then both show the same digits, in two lines of six groups of five.
  - Given two members with the same list in another order, then both see the same group number.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-031`, contract 8; CRY-019, CRY-020, FRD-024; P2C C347; P2S T055, I087; `ChatTests.Safety_numbers_are_60_digits_and_symmetric`

### CHT-032 Send files from the chat
- **Behaviour:** The "+" button opens the system's file dialog (several files possible). The files go to the friend over Beam: the friend is asked, and nothing of it stands in the conversation. If the friend is offline, they wait (CHT-034).
- **Edge cases:** Not offered in groups. With Beam off: "Turn on Beam to send files". While another transfer runs: "Wait until the current task finishes"; the choice is not kept. Folders cannot be chosen here.
- **Platform:** both.
- **Acceptance:**
  - Given Beam is on, when I choose two files, then the friend is asked to accept two files.
  - Given a group chat, then there is no "+" button.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-032`; P2C C163; P2S T039, T161; BEA-004

### CHT-033 Open the chat
- **Behaviour:** Three ways: *Chats* among the tools of the open notch, *Reply* on a message card, and *Chat* in the Holm window. The notch's right-click menu also has *Friends and chat…*.
- **Edge cases:** The *Chats* tool can be hidden on the start page. If the Holm window is locked, the chat opens after unlocking.
- **Platform:** both.
- **Acceptance:** Given the open notch, when I click *Chats*, then the Holm window shows the chat page.
- **Status:** `keep`
- **Source:** `analysis/chat.md CHT-033`; P2C C180; P2S I013; OVL-032, OVL-037, HUB-010

### CHT-034 Send later: the queue
- **Behaviour:** If a friend cannot be reached when **files or beamed text** are sent, these wait: "It goes once you're both online", with *Don't send* for 8 s. The open notch lists what waits ("For {name}: …", "Goes when their Holm is back"), each with *Don't send*. Switch: *Send later when a friend is offline* (`SendLater`, default on).
- **Edge cases:** Chat messages never use this queue, and nothing can be sent at a chosen time. Not for own computers, codes or people nearby. The user's files are not copied: a file changed meanwhile goes in its new form. What Holm made itself (packed folders, beamed text) is kept in its data folder. The queue survives a restart. Switched off, it pauses ("Paused (Send later is off)") and nothing is deleted.
- **Platform:** both.
- **Acceptance:**
  - Given an offline friend, when I send a file and restart Holm, then it is still listed.
  - Given a waiting file, when I press *Don't send*, then it is gone from the list and my file is untouched.
- **Status:** `keep` (one implementation together with BEA-019)
- **Source:** `analysis/chat.md CHT-034`; BEA-019, SET-021; P2C C114, C373; P2T S-101, S-102; `SecurityStorageTests.Queued_files_live_in_the_private_data_folder_not_in_a_temp_folder`

### CHT-035 Send later: delivery
- **Behaviour:** Holm asks the friend's Holm whether it is there: every 15 minutes for 2 hours, then every hour. It also leaves a note that something waits, a few seconds after queueing and then every 6 hours, one note per friend however much waits (FRD-031). When the friend is online, the first item goes, the next ones after it. After 7 days Holm gives up and says so.
- **Edge cases:** Both must be online at the same time; nothing is stored on a server. If the notch is busy, it tries again after 30 s; with Beam off it waits. Files that are gone are left out and the user is told which; if all are gone, the item ends with a line. If the person is no longer a friend, it ends with a line. If the friend declines, the item stays and says so, with *Try again* and *Don't send* (BEA-019). A clock set back makes Holm ask at once.
- **Platform:** both.
- **Acceptance:**
  - Given a waiting file, when the friend starts Holm, then they are asked to accept it without any action of mine.
  - Given 7 days have passed, then the item is gone and a line said why.
- **Old behaviour:** Every "no" removed the item, also when the friend's Holm declined by itself because it was busy or in fullscreen (question in BEA-019).
- **Status:** `keep` (one implementation together with BEA-019)
- **Source:** `analysis/chat.md CHT-035`; BEA-019; P2C C112, C114; P2T F-002, T-019, T-020

### CHT-036 (number kept, no feature) Things old Holm never had
- **Behaviour:** **Do not build anything for this number.** It was a scope note in the analysis and is kept only so that references stay valid. The list of what never existed is under *Not carried over*. If the owner wants something from it, that becomes a new feature with a new number.
- **Edge cases:** none.
- **Platform:** both.
- **Acceptance:** none; there is nothing to build or to test. The rule for functions old Holm does not know is CHT-040.
- **Status:** `decide` (is any of it wanted; never existed in old Holm)
- **Source:** `analysis/chat.md CHT-036`

### CHT-037 Spaced sending, so that friends on old Holm lose nothing
- **Behaviour:** Old Holm silently drops messages that come too fast and then ignores the sender (CHT-007). The new app therefore sends no faster than an old receiver accepts and the relay allows. Old Holm itself never slowed down its sending; the waiting is a new rule for the new app. Messages that must wait show that they wait, go by themselves in order, and survive a restart. Holm cannot see which version a friend runs, so this applies to every friend.
- **Edge cases:**
  - *What an old receiver accepts from one sender (enforced in the friend's Holm):*

    | Kind | At once | Then |
    | --- | --- | --- |
    | messages to one person | 10 | one per 3 s |
    | group messages, all shared groups together | 12 | one per 2 s |
    | reactions, edits and leaving a group, together | 15 | one per 2 s |
    | parts of group lists, all groups together | 2 | one per 20 min (CHT-013) |

    Each kind has its own allowance, but drops of all kinds count together: the third within 10 minutes silences. So the 11th message is dropped, and the 13th of a burst silences the sender for 5 minutes, next time for 30 minutes, then for 24 hours, for everything including calls and files.
  - *What the relay accepts (enforced there):* from one internet address for one inbox 20 notes a minute and 100 an hour, all kinds of note together, and it keeps the newest 60; from everybody 60 a minute for one inbox. In the first minute of a burst this is stricter than the receiver. Holm stays below it (SRV-027) and lets the rest wait, because every refusal counts as a serious fault: three close together cut the address off for good (SRV-011).
  - *A friend who is offline (rule for the new app as sender):* spacing does not help, because old Holm counts everything that waited as sent at the moment it comes back. Not more than 10 messages (12 for groups, 15 reactions and edits) may be waiting in the inbox of someone who has not been heard from since. Further ones wait on this computer until the friend is heard from. A group member who is not a friend counts as heard from when any note of theirs arrives that did not wait on the server. At most 250 messages wait per conversation; beyond that "Too many messages are still waiting." shows and the text stays in the box. They then go only while both are online, and **not in one burst**: what waited in the inbox has used up the friend's allowance, so after 10 waiting messages the next go one per 3 s (group messages, reactions and edits one per 2 s).
  - Old Holm does not announce that it is back. Holm finds out by asking, as for waiting files (CHT-035, FRD-013).
  - A message that waited more than 7 days goes with the present time, as in CHT-006; otherwise old Holm refuses it.
  - Parts of a split text, GIFs and retries count like messages. My other computers share the limits, because old Holm counts per person.
  - Waiting messages can be cancelled. Quitting Holm does not lose them.
- **Platform:** both.
- **Acceptance:**
  - Given a friend on 2.10.1 who is online, when I send 30 short messages in a row or paste a text of 30 parts, then all 30 show there in order, the relay has refused none, and the friend's Holm still accepts a call from me afterwards.
  - Given a friend on 2.10.1 who is offline, when I send 15 messages and the friend then starts Holm, then 10 show at once, the other 5 follow while both are online, none is missing and I am not silenced.
  - Given messages are waiting, when I look at the chat, then they do not say "Sent"; when I restart Holm, then they are still there and still go.
  - Given a friend who is online and has had nothing from me for a minute, when I write 10 messages, then none of them waits.
- **Old behaviour:** Everything was posted at once and said "Sent". What the receiver dropped was lost, unless another computer of the friend was on and took it. (After a restart of the receiver, notes of the very last second could come again.) The limits are pinned by a test; the loss itself was concluded *(from reading)*.
- **Status:** `keep, fix` (messages lost silently; new rule for sending)
- **Source:** new; `analysis/chat.md` T1, contract 10, *Limits and constants*; FRD-031 (the same rule for all other notes), FRD-025, CRY-022, SRV-009, SRV-010; `SharingSecurityHardeningTests.PeerGuard_enforces_per_peer_rate_limits_and_escalates_quarantine`

### CHT-038 Members of a group
- **Behaviour:** The members button in the header of a group opens a panel: "{name} ({count})", then every member: myself as "{name} (You)", my friends in normal colour, others dimmed as "{name} (not a friend)". Below, under "ADD FRIEND", stands one button "+ {name}" for each friend who is not in the group; a click adds them at once. At the bottom *Leave group* in red, which asks first (CHT-016).
- **Edge cases:** Friends who left the group are not offered. The part for adding is missing when nobody can be added or the group is full. If the new list has not reached everyone yet, the panel says so (CHT-013).
- **Platform:** both.
- **Acceptance:**
  - Given a group with someone who is not my friend, when I open the panel, then that person is dimmed and marked.
  - Given a friend who left the group, then "ADD FRIEND" does not list them.
  - Given I add a friend while another member cannot be reached, then the panel shows that this member is not up to date.
- **Old behaviour:** An addition that did not reach the others was not shown anywhere.
- **Status:** `keep, fix` (undelivered additions were silent)
- **Source:** P2S-005, T048 (new; completes `analysis/chat.md CHT-014, CHT-030`)

### CHT-039 Menu and buttons on a message
- **Behaviour:** A right-click on a message opens *React…*, *Edit* (own sent texts only) and *Copy*. *Copy* takes the whole message. For a GIF the entry is *Copy GIF link* and copies its address. With the mouse on a message, small buttons for reacting and, on own sent texts, editing appear beside it.
- **Edge cases:** If the clipboard is busy, Holm says that nothing was copied. There is no *Delete*, *Forward* or *Reply to*.
- **Platform:** both.
- **Acceptance:**
  - Given a GIF message, when I choose *Copy GIF link*, then the clipboard holds its address.
  - Given a friend's text, then the menu has no *Edit*.
  - Given another program holds the clipboard, when I choose *Copy*, then I see that it did not work.
- **Old behaviour:** Copying gave no sign when it failed.
- **Status:** `keep, fix` (copying failed silently)
- **Source:** P2S-006, T059, I083, I084 (new; completes `analysis/chat.md CHT-010, CHT-018, CHT-025`)

### CHT-040 What "Sent" promises
- **Behaviour:** Holm never says more than it knows. "Sent" means: the friend's inbox server has taken the message. It does not mean that the message was shown or read, and the tooltip under "Sent" says so in one sentence. A message that still waits on this computer says that it waits (CHT-037); in a group the message names who was not reached (CHT-015).
- **Edge cases:** Old Holm never reports back whether a message arrived. If the new app ever gets a real "Delivered", it must show it only for friends whose Holm reports it, and everyone else must not look as if delivery had failed. If Holm notices that the relay has cut it off, new messages say "Not sent", although the server seems to accept them (SRV-012). The same goes for any other new function that old Holm does not know: old Holm ignores it without an answer, so the new app must not claim that it worked.
- **Platform:** both.
- **Acceptance:**
  - Given a message was accepted by the server and the friend is offline, then it says "Sent", and nothing on screen says that the friend has it.
  - Given a function that 2.10.1 does not know, when it is used with a friend on 2.10.1, then the new app does not say that it worked there.
- **Old behaviour:** "Sent" had the same meaning, but nothing explained it, and a message the friend's Holm dropped looked exactly like one that arrived.
- **Status:** `decide`
- **Source:** new; `analysis/chat.md` T1, CHT-005, CHT-036; P2S T060

### CHT-041 The history moves over from old Holm, and back
- **Behaviour:** The first start of the new app shows everything old Holm had: all conversations, texts, GIFs, reactions, edits, unread counts, groups, and the groups that were left. If the user goes back to old Holm, it can still open the file, with what was written in the new app.
- **Edge cases:**
  - The new app writes only what old Holm understands: the message states `Sending`, `Sent`, `Failed` and `Received`, the known types, and lists that are never `null`. One unknown state would make old Holm drop the **whole** history. When reading, the states count in any mix of upper and lower case and also as the numbers 0 to 3 (in the order `Sending`, `Sent`, `Failed`, `Received`), as in old Holm. In a group my own reaction stands in two places, among the reactions of all (`GroupReactions`) and as `MyReaction`; both are written. Anything new is an additional field, or kept in a file of its own, and nothing important may depend on it, because old Holm deletes unknown fields at its next save.
  - A message that waits (CHT-037) is stored so that old Holm shows "Not sent · Click to try again" for it, never "Sending…" or "Sent".
  - No more than 300 messages per conversation, 64 groups and 500 left groups are written; old Holm cuts off the rest.
  - The Microsoft Store version 2.4.2 has the file unencrypted; it is taken over as well.
  - Messages that old Holm left at "Sending…" can be sent again (CHT-006).
- **Platform:** both.
- **Acceptance:**
  - Given an encrypted and a plain `chats.json` made by old Holm with all states, reactions, edits, GIFs and groups, when the new app starts, then nothing is missing or different.
  - Given the new app has added messages, groups, waiting messages and partly delivered group messages, when 2.10.1 opens the same file, then it shows the complete history.
  - Given an encrypted file and a new app that never saved a change, then the file is byte for byte as before (a plain one is encrypted once the start has succeeded, CHT-009, SET-034).
- **Status:** `keep` (new requirement)
- **Source:** owner requirement; `analysis/chat.md` contract 7, T3; `analysis/settings.md` *chats.json* (Store version); SET-016, SET-031, SET-034, UPD-008; P2C C219

## Cross-area behaviour

- Every message is a sealed note in the friend's inbox; servers, catching up and trust are FRD-007, FRD-008, FRD-012, CRY-012, CRY-026, SRV-002, SRV-010.
- Spaced sending is one mechanism for all notes: chat numbers in CHT-037, everything else in FRD-031. Receiving too much: CHT-007, FRD-025, CRY-022 and CRY-024 must state one common rule.
- *Beam* off also ends the chat: nothing is received and nothing can be sent (BEA-001, HUB-017).
- Removing or blocking a friend deletes the conversation; being removed by a friend does not, unless the owner decides otherwise (CHT-017, FRD-022, FRD-023); the notice "{name} removed you" is FRD-029.
- A new or adopted identity encrypts the history again and cuts the user off from old groups (CHT-009, CHT-014, ACC-016, ACC-017, FRD-021).
- Loading, backing up and saving the file follow SET-016 and SET-031 to SET-034; the encryption is CRY-021.
- Quiet hours, *Mute pop-outs* and fullscreen for chat cards are one rule for all areas (NTF-028); card behaviour in general is OVL-022, OVL-024.
- The Holm window locked: chats count as unread and open after unlocking (HUB-010). Closing it frees the GIF memory (HUB-008).
- Message, own copy and reaction share the relay's limits per address with everything else Holm sends (SRV-009); own copies are FRD-020.
- Files from the chat are ordinary Beam transfers (CHT-032, BEA-004); *Send later* is described in CHT-034 and CHT-035 and in BEA-019 and built once.
- A friend seen online starts waiting files and waiting messages (FRD-013, BEA-019, CHT-037).
- Wave, video call and screen sharing in the header belong to FRD-017, CAL-012 and CAL-001; the *Verified* mark to FRD-024.
- Messages count for achievements (HUB-024). *Animations* off stops GIFs (OVL-019).
- `QuickReactions`, `ChatPopups` and `SendLater` go along with the account; `RecentGifs`, `GifSearchKey`, `SendQueue` and the chats do not (ACC-011, ACC-023).
- The log never holds message text (OVL-048).
- Faces without a picture use the rule of FRD-028; the group colour by the same rule is part of the exchange with old Holm (CHT-012).
- All texts of this area must be translatable (OVL-044). In old Holm these stayed English in every language: "Message…", "{0} (not a friend)", "Duplicate name — check safety number", "Safety number verified", "Mark verified", "Block friend…" with its question, "GIPHY answered …", the text of the question before removing a friend, and "React" in the reaction bar.
- The website's chat page repeats the wrong 12 hours (SRV-033).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| CHT-003 | Send the parts of a long text one after the other, so their order is safe? It takes a moment longer. | a) yes; b) all at once (old) | a |
| CHT-005 | After a long absence, show everything that waited on the server, however much it is? | a) yes; b) only about 10 per friend (old) | a |
| CHT-006 | Make messages that were stuck at "Sending…" when Holm ended sendable again, and send a retry after more than 7 days as a new message? | a) yes, both; b) no (old) | a |
| CHT-007 | What happens when a friend writes very much at once? (Same question as FRD-025.) | a) show everything, a little later; b) drop it and silence the friend (old) | a |
| CHT-009 | If the chat history cannot be read, keep the file and tell the user instead of starting empty and overwriting it? | a) yes; b) no (old) | a |
| CHT-010 | Show when the friend did not get an edit? | a) yes, with *try again*; b) no (old) | a |
| CHT-011 | Try again when a message could not be copied to my other computers? | a) yes; b) one try (old) | a |
| CHT-012 | Keep trying to deliver a group invitation, and show who is still missing? | a) yes; b) one try, no sign (old) | a |
| CHT-013 | Friends on old Holm can't receive groups from about 13 members on, nor quick additions one after the other. What do we do? | a) allow at most 12 members for now; b) keep 16 and deliver large lists slowly in small complete lists (up to an hour, must first be proven against 2.10.1); c) keep 16, warn, and accept that old Holm doesn't see such groups | a for new groups until b is proven in a test, with quick additions bundled and spaced; groups that are already larger stay as they are |
| CHT-014 | After my identity changed, tell me that old groups need to add me again? | a) yes; b) say nothing (old) | a |
| CHT-015 | Show in a group who did not get a message, and send it again only to them? | a) yes; b) "Sent" as soon as one person has it (old) | a |
| CHT-016 | Tell the others later if I leave a group without network? | a) yes; b) one try (old) | a |
| CHT-017 | Should my copy of a conversation go when the friend removes me? | a) no, it stays until I delete it; b) yes | a |
| CHT-018 | Show when a reaction could not be sent? | a) yes; b) no (old) | a |
| CHT-021 | Ask for a new GIPHY key in every language when the key is refused? | a) yes; b) only where the text happens to contain "key" (old) | a |
| CHT-022 | A received GIF is loaded at once, so GIPHY or Tenor sees my internet address. | a) load at once (old); b) a switch "Load GIFs by themselves", on; c) always load on click only | b |
| CHT-023 | The stored GIFs are not encrypted and stay when a chat is deleted. | a) leave it (old); b) encrypt them like the chats; c) don't encrypt, but delete them with the conversation; d) keep them in memory only and load them again each time | b |
| CHT-024 | Keep a separate unsent draft for each conversation? | a) yes; b) one box for all (old, a text can go to the wrong person) | a |
| CHT-027 | Should quiet hours and *Mute pop-outs* also silence Holm's own chat? (Decided once for all areas in NTF-028.) | a) no, as today, but say so beside the switch; b) yes, messages only count | as decided in NTF-028; a until then |
| CHT-036 | Old Holm never had unsending, "typing…", read receipts, replies, pictures in the chat or group admins (full list under *Not carried over*). Is any of it needed in the first version? | a) no; b) name what is wanted | a |
| CHT-037 | May Holm hold messages back for some seconds so that friends on old versions lose nothing? (Same question as FRD-031.) | a) yes, and show it; b) send at once and risk that the friend never sees them | a |
| CHT-037 | A friend on old Holm is offline and I write more than 10 messages. What happens to the 11th? | a) it waits on my computer until we are both online; b) it is sent, but the friend's old Holm will probably drop it; c) Holm refuses it and says why | a |
| CHT-038 | Show in the members panel who doesn't have the newest list yet? | a) yes; b) no (old) | a |
| CHT-039 | Say so when copying failed? | a) yes; b) no (old) | a |
| CHT-040 | What should stand under a message? | a) "Sent", with an honest explanation; b) other words, such as "On the server"; c) also a real "Delivered", which works only between new versions | a for the first version, c later |

## Not carried over

- **CHT-036** is a note, not a feature. It lists what **never existed** in old Holm and is therefore no loss: deleting or unsending a message, a "typing…" sign, delivery and read receipts, replies and quotes, pictures or files inside the chat, link previews, messages at a chosen time, muting a single chat, renaming or recolouring a group, removing members or group admins, a common group key (each group message is sealed for each member separately).
- An emoji picker for writing: never existed; the picker is for reactions only (CHT-019).
- Chat messages in the *Send later* queue: never existed; it is for files and beamed text only (CHT-034).
- Chat in Holm for Android: removed on purpose in 2.4.0.
- `chats.json.corrupt` as the one copy that is replaced each time: replaced by CHT-009 and SET-033. An existing one is kept and backed up.
- Moving waiting files out of the temp folder of very old versions: described in SET-021, no feature of its own here.
- Posting a chat message to ntfy.sh when the relay refused it (hidden switch `AllowLegacyNtfy`): decided in FRD-011.
