# Services behind the desktop app (SRV)

The user never sees this area, but relies on it: friends' notes travel through Holm's own small relay, the account is stored sealed at Google's Firestore, a browser extension reports the Focumon session, and GitHub and the website are where Holm and its updates come from. Here a "feature" is something a server demands of the new desktop app, or a property of the whole system the user relies on. The most important point: the relay cuts off a network address silently and without expiry when an app behaves wrongly, so the new app must behave exactly right from its first request.

Features: 34 (9 new; 2 of these, SRV-032 and SRV-033, from the delta or the second pass, the others split out of the area analysis). Owner decisions: 19, plus 8 checks only the owner can do.

"Relay" always means `relay.holmnotch.ch` (small notes). The third-party "transit relay" for files, streams and calls is a different server (SRV-030). "Old Holm" means 2.10.1 and earlier. Versions 2.10.0 and 2.10.1 changed nothing on the server side. "Calculated" means worked out from the relay's rules, not tried.

## Features

### SRV-026 The servers stay as they are
- **Behaviour:** Relay, Firestore rules, Focumon extension and website stay as they are; the Rust client speaks their existing protocols. Users of old and new Holm keep reaching each other through the same relay, account and release page.
- **Edge cases:** No part of the relay depends on the programming language of the client, only on headers, inbox names, tokens and note format. A new note format or a new connection header would need a relay change first and is out of scope. The build and release workflows of the desktop app do change, because they build the old app; the workflows of relay and website do not.
- **Platform:** both.
- **Acceptance:**
  - Given an unchanged relay running locally, when old Holm 2.10.1 and new Holm exchange an invite, a request and chat messages, then both sides receive everything.
  - Given the finished rewrite, when `relay/`, `firebase/`, `extension/focumon/` and `website/` are compared with the start, then no change there was needed for the new app to work.
- **Status:** `decide` (decided by the planner, question 1: the servers are outside the rewrite)
- **Source:** `analysis/servers.md` *Scoping answer*; `delta-2.10.1.md` *Not touched in this range*

### SRV-027 The new app never sends a request the relay counts as a fault
- **Behaviour:** The relay gives points for every odd request. At 100 points it cuts the address off for good (SRV-011). For a Holm **one** fault can be enough. So the new app checks every request before it leaves, and stops instead of repeating when the relay refuses something.
- **Edge cases:**
  - Points halve every 24 hours, so a fault that repeats once in a while also adds up. A 35-point fault repeated every 14 hours or more often cuts off in the end (calculated).
  - Limits count per network address. Other computers of the household or office use up the same allowance, so a refusal can happen although this app counted correctly.
  - The relay does not say how long to wait: a refusal is status 429 with a sentence. It counts by arrival in the last 60 seconds or the last hour, not by clock minute. A refused note is not counted by the limit that refused it, but it can use up places in the limits per minute (SRV-009), and it is a fault.
  - A lively chat can pass 100 kept notes an hour to one friend. What is over the limit waits in Holm and is sent later; the user sees that it waits.
  - With more than 20 friends, a note to all of them at once can be refused in part: the first "are you there?" to everybody, a changed profile, the announcement of a new inbox (FRD-013, FRD-010). The relay lets one address touch 20 inboxes an hour that it does not know yet (SRV-009). This costs only 5 points each, at most 40 a day, but adds to other faults. Chat messages go before presence.
  - The address part of a friend's card is checked before it is used (acceptance 5).
- **Platform:** both.
- **Acceptance:** Given the new app and a local relay, when a full run of all friend features ends, then the relay has recorded no fault. In detail:
  1. **Headers.** Every request under an inbox name carries `User-Agent: Holm-Friends/<digits>`, today `Holm-Friends/1`, matching `^Holm-Friends/\d+(?:\.\d+)*$`, and `X-Holm-Client: holm/<digits>`, for example `holm/3.0.0`, matching `^holm/\d+(?:\.\d+)*$`. Upper and lower case count.
  2. Given the app's version is `3.0.0-beta.2` or `3.0.0+abc`, then the header says `holm/3.0.0`. If the version is unknown it says `holm/2`.
  3. No request carries `Origin`, `Referer`, `Cookie`, `Sec-CH-UA`, `Sec-Fetch-Site`, `Sec-Fetch-Dest` or a WebSocket subprotocol. Relay traffic never comes from a web view.
  4. No header contains `holynotch`, `elifox`, `holmbridge`, `holm-bridge`, `holm_bridge` or `holm bridge` in any case. One such request cuts off at once.
  5. **Paths.** Only `POST /<inbox>`, `GET /<inbox>/json?poll=1&since=…` and `GET /<inbox>/ws?since=…` are used. Given an inbox name that does not match `^wnf-[a-z2-7]{26}$` or `^holm-inv-[a-z2-7]{20}$`, then nothing is sent. `/robots.txt`, `/admin` and anything else are never requested.
  6. **Notes.** Given a note that does not match the relay's format (`wnf1 …` for people, `hinv1 …` for invites), has more than 4096 characters, or has a space or line break at either end, then it is not sent and the error shows at the sender.
  7. **Listening.** The app never sends a text or binary frame on the WebSocket. Keep-alive uses protocol pings only, every 30 s. Invites are polled, never followed.
  8. **Read token.** It is sent only to the inbox it belongs to. Given the relay answers 401 on the own inbox, then the app does not try again within 24 hours with the same token, except as SRV-031 allows, and tells the user that messages cannot be fetched. (Proposal: both the wait and the message are new.)
  9. **Amount.** From this app to one inbox go at most 20 notes a minute (kept and live-only together), 100 kept notes an hour and 180 live-only notes an hour, and at most 6 cards an hour to one invite. The relay accepts exactly these numbers and refuses the next note (the 21st, 101st, 181st, 7th). The app stays somewhat below them, as a reserve for other computers on the same address.
  10. Given the relay answers 429, then nothing more goes to that inbox for at least a minute; if the answer names kept or live notes, for at least an hour. If it says "too many new inboxes", then inboxes the app has not used yet wait an hour. If it names no single inbox (all notes, all requests or all connections of this address), then everything pauses for at least a minute. Nothing is repeated at once.
  11. **Connections.** The app opens one follower per computer. After a lost connection it waits 2 s, then longer, up to 2 min, and starts again at 2 s only after a connection that held for at least a minute.
- **Old behaviour:** The user was not told about limits and refusals.
- **Status:** `keep, fix` (limits, 429 and 401 are respected)
- **Source:** `analysis/servers.md` SRV-007 to SRV-011, *Limits and constants*, *Relay parts that depend on client quirks* 1 to 10; `relay/src/security.js` and `relay/src/ttc-rules.js` of 2.10.1 read again; `relay/test/ttc.test.mjs`

### SRV-028 No test and no unfinished build ever contacts the live relay
- **Behaviour:** No test, CI job, benchmark, screenshot run or unfinished build ever contacts `relay.holmnotch.ch`. Tests use the relay's own code running locally (port 8787) or a small fake server on the same computer.
- **Edge cases:** A fault of a test build can do harm beyond the computer it runs on. Never open an inbox address in a browser or with `curl` either: that is a fault as well. Be equally careful with the other live services: fakes stand in for the account, the transit relay, GIPHY and the rest. When a job runs old Holm to make reference data, the old tests marked *Online* or *Local* stay out.
- **Platform:** both; CI.
- **Acceptance:**
  - Given a build that is not marked as a release or an approved test build, when any friend feature runs, then a connection to `relay.holmnotch.ch` is refused inside the app and an address must be given explicitly.
  - Given a full test run with every outside connection blocked, then all tests pass.
  - Given the first build that may use the live relay, then the checks of SRV-027 have passed against a local relay and the owner has agreed (SRV-034).
- **Old behaviour:** One old test (*Online*) used the live relay and two used the public transit relay. CI left them out, but they could be started by hand.
- **Status:** `keep` (owner requirement)
- **Source:** owner requirement; `analysis/servers.md` *Rule for the rebuild*; P2X-001; `RelayWorkerTests.Notes_invites_presence_and_catching_up_work_on_the_Worker`, `FriendInviteOnlineTests`, `RelayTests`

### SRV-001 Relay banner
- **Behaviour:** `GET /` on the relay answers with one line of text, "Holm relay: inboxes for Holm's friend notes." It shows a person or a deployment check that the relay runs.
- **Edge cases:** The answer does not prove that this address is not cut off: a cut-off client gets the same line.
- **Platform:** server.
- **Acceptance:** Given a local relay, when `/` is fetched, then the text contains "Holm relay". Given the app runs for a day, then it never fetches `/`.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-001`; `relay/test/relay.test.mjs:105`

### SRV-002 Leave a note in a friend's inbox
- **Behaviour:** Holm sends a sealed note to the friend's inbox. The relay passes it on at once to every connected computer of the friend and keeps it for those who come later. The answer 200 repeats the note.
- **Edge cases:** Sending needs no token: whoever knows an inbox name can leave a note, so the receiver decides what to accept (FRD-025). 200 means "taken by the relay", not "read by the friend", and a cut-off client also gets 200 (SRV-012). A note may have at most 4096 characters.
- **Platform:** both.
- **Acceptance:** Given a valid note, when it is sent, then the answer is 200 and the owner of the inbox later reads exactly the same text.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-002`; `relay/test/relay.test.mjs:73`

### SRV-003 Live-only notes
- **Behaviour:** A note sent with the header `Cache: no` reaches only computers connected right now and is not stored. Presence and "this is my other computer" notes use it.
- **Edge cases:** If nobody listens the note is lost, and the sender still gets 200.
- **Platform:** both.
- **Acceptance:** Given a connected friend, when presence is sent, then it arrives. Given the friend connects a minute later, then it does not.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-003`; `relay/test/relay.test.mjs:99`; `RelayInboxTests.Presence_is_passed_on_but_not_kept`

### SRV-004 Invite cards
- **Behaviour:** An invite code leads to an inbox of its own, where a sealed card waits for 12 hours. The invited person fetches it once, without a token.
- **Edge cases:** Invites can only be polled, not followed. One address can leave 6 cards an hour in one invite; the inbox keeps the newest 20.
- **Platform:** both.
- **Acceptance:** Given a card was left, when the code is entered within 12 hours, then the card is found; after 12 hours it is not.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-004`; `relay/test/relay.test.mjs:91,370`

### SRV-005 Fetch waiting notes by polling
- **Behaviour:** The relay can also hand out the kept notes in one answer, oldest first, one per line. Holm uses this for invites only; its own inbox is followed live (SRV-006).
- **Edge cases:** Without a valid start time the answer is empty.
- **Platform:** both.
- **Acceptance:** Given two kept notes, when everything is polled with the right token, then both come in the order they were left.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-005`; `relay/test/relay.test.mjs:65,73`

### SRV-006 Follow the own inbox live
- **Behaviour:** One WebSocket brings first an "open" message, then the notes kept since the last time, then every new note at once.
- **Edge cases:**
  - The last note of the previous connection comes again, so Holm remembers which it has handled.
  - At most 8 computers can follow one inbox; the ninth is refused.
  - The relay sends no sign of life by itself, so Holm asks every 30 s. How long Cloudflare keeps a quiet connection is unknown.
  - The fields of a message can come in any order; unknown kinds of event are ignored.
  - The relay renews what it knows about an inbox only when a computer connects. Holm therefore makes a new connection at least every 14 days, also when the old one still stands.
- **Platform:** both.
- **Acceptance:**
  - Given one kept note, when Holm connects, then it handles the kept note and then a note left afterwards, each once.
  - Given a line that has been quiet for 75 seconds, then it is still the same connection.
  - Given a connection that has held for 14 days, then Holm replaces it with a new one without losing a kept note.
- **Status:** `keep, fix` (a very long connection is renewed)
- **Source:** `analysis/servers.md SRV-006, SRV-007`; `relay/test/relay.test.mjs:134,150,163,282`; `RelayWorkerTests.Notes_invites_presence_and_catching_up_work_on_the_Worker`

### SRV-007 Only the owner reads an inbox
- **Behaviour:** Reading a personal inbox needs a token that only the owner's key can produce. The name of a new-style inbox follows from its token, so the true owner always gets in and strangers are thrown out.
- **Edge cases:** Close code 4001 means that the inbox was taken back by its owner; Holm, if it is the owner, just connects again. Old-style inboxes: SRV-031.
- **Platform:** both.
- **Acceptance:** Given a stranger's token was stored for a new-style inbox, when the owner connects, then the owner reads the notes and the stranger's connection closes with 4001.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-007`; P2C C292; client side CRY-007; `relay/test/relay.test.mjs:304,344`

### SRV-008 The relay serves Holm only
- **Behaviour:** Every request carries Holm's client name. Without it the relay answers 403 "Holm clients only".
- **Edge cases:** A **missing** `X-Holm-Client` is accepted today, but a server setting can make it required; a **wrong** one is always refused. So the new app always sends both headers in the exact form of SRV-027.
- **Platform:** both.
- **Acceptance:** Given `Holm-Friends/1` and `holm/3.0.0`, when a note is sent, then it is accepted. Given `reqwest/0.12` or `holm/3.0.0-beta` on a local relay, then 403.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-008`; `relay/test/relay.test.mjs:388`

### SRV-009 Limits on sending and reading
- **Behaviour:** The relay limits how much one network address and one inbox may do. Over the limit it answers 429 with a plain sentence. The user notices only that something is sent later.
- **Edge cases:** Everybody behind one router shares these limits:

  | What | Limit (this many are accepted, the next is refused) |
  | --- | --- |
  | notes from one address to one inbox | 20 a minute, kept and live-only together; 100 kept an hour (6 to an invite); 180 live-only an hour |
  | notes to one inbox from everybody | 60 a minute |
  | notes from one address in all | 120 a minute |
  | reads and connections from one address | 60 a minute, of these 30 WebSockets |
  | all requests from one address | 300 a minute |
  | inboxes new to the relay, per address, reading and writing | 20 an hour |
  | computers following one inbox | 8 |

  - The relay treats an inbox as known for 24 hours after anybody last used it.
  - The relay can be unable to answer for the rest of a day (until 00:00 UTC). The app is not to blame then and waits as it does when a connection is lost.

- **Platform:** both.
- **Acceptance:** Given 20 notes went to one inbox within a minute, when the 21st is due, then the app holds it back by itself and sends it later. Given the relay still refuses one, then the app waits as in SRV-027 and the note is not lost (a file, stream or call offer refused by the relay ends with its error instead, BEA-023).
- **Status:** `keep` (what the client does is SRV-027)
- **Source:** `analysis/servers.md SRV-009` and *Limits and constants*; `relay/test/relay.test.mjs:175,196,238,409`

### SRV-010 How long notes wait
- **Behaviour:** Notes wait 7 days, invite cards 12 hours. An inbox keeps the newest 300 notes, of these at most 60 from one network address.
- **Edge cases:** A friend who is away longer than 7 days loses notes, and nobody is told. If one address leaves more than 60, its own oldest go first; other people's notes stay.
- **Platform:** server; seen on both.
- **Acceptance:** Given a friend was offline for six days, when they start Holm, then the messages arrive. Given every text in Holm that names the waiting time, then it says 7 days.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-010`; P2C C246; P2F-010 (the website says "about 12 hours")

### SRV-011 The relay cuts off an address after faults
- **Behaviour:** Every refused or odd request adds points to "this address, Holm" or "this address, something else". At 100 points that client is cut off. The cut-off is silent and does not expire. Correct clients stay at 0 points. The app is built as if a single fault were enough: in some situations it is, and the app cannot tell from inside whether it is in one.
- **Edge cases:**
  - What each fault costs. "At most" is the most this kind can add in one day (UTC):

    | Fault | Points |
    | --- | --- |
    | wrong or malformed read token (401) | 35 |
    | too many notes from this address to one inbox (429) | 35 |
    | data sent on the listening connection | 35 |
    | a header only browsers send | 35, at most 70 |
    | reading a second unknown, empty personal inbox on the same day, without a token or with an old-style token | 30, for each inbox at most once a day |
    | wrong client name (403) | 25 |
    | malformed note (400) | 20 |
    | wrong operator key | 20 |
    | note over 8,192 bytes | 15, at most 45 |
    | wrong method, no WebSocket request, other malformed request | 5, at most 30 |
    | any other limit of SRV-009 (429) | 5, at most 40 |
    | reading an unknown, empty personal inbox without a token or with an old-style token | 3, once per inbox and day, at most 9; in some cases 30, for each inbox at most once a day |
    | well-formed note that is too long | 2, at most 10 |
    | unknown address | 2, at most 60 |
    | address that scanners try, the decoy named in `robots.txt`, a fork's name in a header | cut off at once |

  - **Three 35-point faults close together** are enough, in any mix ("close" means about 1.7 hours apart or less). Four wrong client names, or five malformed notes, are enough only at practically the same moment; otherwise it takes one more (calculated).
  - A wrong `User-Agent` counts against "something else" at the address. A wrong `X-Holm-Client` beside the right `User-Agent` counts against Holm.
  - The cut-off ends when the operator lets the client out, signs in to the console from that address, changes the server secret `TTC_KEY`, or when there are more than 50,000 cut-offs and this client has been away the longest. A client with a new network address starts fresh. An IPv6 `/64` counts as one address.
- **Platform:** server; affects both.
- **Acceptance:** Given the new app in normal use against a local relay, when days of use are played through, then its score is 0.
- **Status:** `keep`
- **Source:** `analysis/servers.md` *Verification* (a) and SRV-011; P2C C363; `relay/test/ttc.test.mjs`

### SRV-012 Holm notices when the relay has cut it off
- **Behaviour:** A cut-off client gets answers that look normal but are false: notes are "accepted" and thrown away, and reading brings invented notes that cannot be opened. Proposal: the new app recognises this state by its connection and tells the user that messages do not get through at the moment, instead of showing them as sent.
- **Edge cases:**
  - The sign: the relay closes the connection with code 1000 and the reason `idle` about 60 s after it was opened. The relay does that only to cut-off clients. One such close can be chance; two in a row count.
  - Notes that cannot be opened are no proof alone, because strangers can send rubbish.
  - Answers can take up to 9 s. More than 2 connections at the same time, or more than 30 requests a minute, are refused with 429.
  - Reconnecting often does not help. The app then connects at most once an hour and sends nothing by itself.
  - Only the operator can end the state, so the message names a way to reach them.
- **Platform:** both.
- **Acceptance:**
  - Given a local relay that has cut off the app, when two connections in a row end with `idle` after about a minute, then the friends page says that messages do not get through, and new messages show as not sent.
  - Given an ordinary lost connection, then this message does not appear.
  - Given the operator has let the app out, when it connects next, then the message goes away and waiting messages are sent. (After *Let out* it can take about a minute until the relay answers normally.)
- **Old behaviour:** The user saw nothing: messages looked sent and friends simply never answered.
- **Status:** `decide`
- **Source:** `analysis/servers.md SRV-012`; `relay/src/index.js:54,236-261,386-428`; `relay/test/ttc.test.mjs:312,725`

### SRV-013 Anonymous counts on the relay
- **Behaviour:** The relay counts requests, connections, countries and Holm versions for the operator. Inboxes appear only as a short hash.
- **Edge cases:** The version is recognised only as `holm/` with one to three groups of at most three digits, so the new app's version numbers must fit that. Anything else is counted as "1.x". These are the only numbers about running Holms that exist today; besides them there are only download numbers (SRV-033).
- **Platform:** server.
- **Acceptance:** Given the new app is version 3.0.0, when it connects to a local relay, then "3.0.0" is counted.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-013`; `relay/test/insights.test.mjs`

### SRV-014 Operator console "Holm Watch"
- **Behaviour:** A web page behind the operator's key shows what the relay sees: a live world map with replay, every request, flagged, cut-off and trusted clients, a graph, and a log that cannot be changed unnoticed. Here the operator lets a cut-off client out, cuts one off, or takes back trust.
- **Edge cases:** Sign-in lasts 8 hours and only in that tab. Signing in also makes the operator's own address trusted for 7 days and ends a cut-off there. The desktop app never opens the console.
- **Platform:** browser.
- **Acceptance:** Given a tester is cut off, when the operator clicks *Let out*, then the tester's requests are answered normally within about a minute. Given no key, then no data is shown.
- **Status:** `keep` (stays with the relay; nothing to build)
- **Source:** `analysis/servers.md SRV-014`; P2F-008; `relay/test/relay.test.mjs:419`; `relay/test/ttc.test.mjs:423,467,517,587`

### SRV-015 Security contact and decoy
- **Behaviour:** `/.well-known/security.txt` names the contact for security reports. `/robots.txt` names a decoy that cuts off whoever opens it.
- **Edge cases:** The decoy exists only if a server secret is set. Nobody working on Holm opens it, not even out of curiosity.
- **Platform:** server.
- **Acceptance:** Given the new app, when all its requests are recorded, then neither address appears.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-015`; P2C C363; `relay/test/ttc.test.mjs:40,381`

### SRV-016 The relay is published by hand
- **Behaviour:** Changes to the relay are tested automatically but go live only when somebody publishes them by hand, with the workflow or from a terminal with access to Cloudflare. Work on the desktop app never changes the live relay.
- **Edge cases:** The live relay can therefore be older than the code in the repository (SRV-034). If the new app ever moves to another repository, `relay/` and its workflow move together.
- **Platform:** CI.
- **Acceptance:** Given a push to `main` or `dev`, or a pull request, that touches `relay/`, then only its tests run and nothing is published. Given a push that changes only the desktop app, then nothing of the relay is published.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-016`

### SRV-029 The relay can see who writes to whom
- **Behaviour:** The content of notes is sealed. But every note carries the sender's permanent public key in clear text beside the receiver's inbox name. Whoever runs the relay can see who writes to whom, when and how much. Stored notes keep the sender's key for up to 7 days. The new app keeps this format, because old Holm cannot read another one, and its texts do not promise more than is true.
- **Edge cases:** The relay also sees the network address, country and Holm version. It stores a keyed hash of the address with each kept note. For clients with fault points it keeps country, network and client name for 30 days; for cut-off ones also the approximate place (city) and details of the connection. It does not see content, kind of note, names, pictures, invite codes, or files, streams and calls. Invite cards do not show the sender.
- **Platform:** both.
- **Acceptance:** Given every text in the app, the relay's README and the website that describes the relay, then none says that it sees "only ciphertext" or cannot know who writes to whom.
- **Old behaviour:** The relay's README says "Sees only ciphertext".
- **Status:** `decide`
- **Source:** `analysis/servers.md` *What the relay can and cannot see* and *Verification* (d)

### SRV-030 Files, streams and calls use a third-party relay on port 4001
- **Behaviour:** Anything bigger than a note goes from Holm to Holm through the public transit relay `transit.magic-wormhole.io`, plain TCP on port 4001, encrypted by Holm. Friends, own computers and Beam codes all use it; only transfers in the same local network go directly.
- **Edge cases:** Company networks that allow only HTTPS (port 443) block it: chat works there, files, streams and calls do not. The server belongs to strangers and can disappear or be overloaded; it sees both network addresses, time and amount. The setting `Relay` can name another server of the same kind, but both sides must use the same one. What Holm does and says when the port is blocked is described in BEA-028; the clear message there is a proposal.
- **Platform:** both.
- **Acceptance:** Given two new Holms or one new and one 2.10.1, when a file is sent to a friend, then both meet at the transit relay. Given port 4001 is blocked, then the user reads that the relay cannot be reached from this network, not that the friend is away (texts and code: BEA-028).
- **Old behaviour:** A blocked port usually looked as if the friend were away.
- **Status:** `decide` (the transport itself is decided in the Beam chapter, BEA-028)
- **Source:** BEA-028; `analysis/servers.md` *Verification* (c) and *Port note*; `analysis/beam.md` BEA-006, BEA-023, BEA-024 and *Network endpoints*; P2C C013, C191

### SRV-031 Old kinds of inbox
- **Behaviour:** Two old variants still exist. **Old-style inboxes** on the relay: people whose friend identity was made before 2.4.2 may still have an inbox whose name does not follow from its token. The new app keeps reading it with the old kind of token, so their friends still reach them. **ntfy.sh:** the public server used before Holm had its own relay (since 1.18). A friend's Holm can be reached only from version 2.4.0 on (FRD-011, FRD-032): 1.18 to 2.3 listens on the relay and on ntfy.sh, but shows no read token and is refused by the relay, so only ntfy.sh still works there; older ones know only ntfy.sh.
- **Edge cases:**
  - An old-style inbox with no notes and no stored token, for example after a month away, is refused with 401 until somebody leaves a note. The answer looks the same as for a wrong token.
  - Waiting 24 hours after each refusal (SRV-027) is safe, but the first new note could then arrive up to a day late; old Holm got it within 2 minutes.
  - Proposal (try it on a local relay first): the app puts one kept note into its own inbox and only then reads for the first time. The relay then accepts the old token.
  - Moving to a new inbox would need every friend to take the new card.
- **Platform:** both.
- **Acceptance:**
  - Given settings of old Holm with an old-style inbox, when the new app connects to a local relay, then waiting notes arrive and the inbox name is unchanged.
  - Given such an inbox is empty and unknown to the relay, when the new app starts and runs for a week, then the relay never comes near cutting it off, and the first note a friend leaves arrives within 2 minutes (within a day, if the test of the proposal above fails).
  - Given default settings, then the new app never contacts ntfy.sh.
- **Old behaviour:** 2.10.1 listened on ntfy.sh until its first connection to the relay; 1.18 to 2.9.1 always listened on both.
- **Status:** `decide`
- **Source:** `analysis/servers.md` *Unknowns* and SRV-007; CRY-007, CRY-026, FRD-010, FRD-011, FRD-032; P2C C359, C292, C247, C246; `relay/test/ttc.test.mjs`

### SRV-017 Focumon extension
- **Behaviour:** A small extension for Chromium browsers reads the running session on `focumon.com` (phase, clock, own monster and its picture) and tells Holm when something changes. It looks every second. A message holds the phase (`focus`, `break`, or `gone` when the page closes or no timer runs), the seconds left, the monster's name (at most 40 characters) and the address of its picture, if there is one. In a room with several people it finds the user's own monster by the label above it. The existing extension 1.0.13 works with the new app without a change.
- **Edge cases:** It is installed by hand, not from a store. It depends on the layout of a foreign site and can fail after a redesign. A clock that stands still sends nothing, so Holm's display goes away after 150 s (SRV-018). It reads a clock with two parts as hours and minutes, while Holm's own tests read minutes and seconds: "24:13" becomes more than 24 hours and Holm rejects it. Which reading is right can only be seen on a running session.
- **Platform:** Chromium browsers on both systems. The app also accepts Firefox extensions, but none is made.
- **Acceptance:** Given the unchanged extension 1.0.13, when a session runs, then the new Holm shows monster and clock. Given nothing changes on the page, then nothing is sent.
- **Status:** `decide` (with TLB-026; serves one website, must be installed by hand)
- **Source:** `analysis/servers.md SRV-017`; `analysis/tools-b.md` TLB-026; P2F-005

### SRV-018 Holm listens for the Focumon extension
- **Behaviour:** Holm accepts the session status only on this computer, at `127.0.0.1:47631`, and only from a browser extension. A web page or another computer cannot set it.
- **Edge cases:** When another program has the port, the feature stays off and nothing is shown. The display goes away when 150 s passed without news. The form of a message:
  - `POST /focumon` with the host exactly `127.0.0.1:47631` or `localhost:47631`, the origin of a Chromium or Firefox extension, the header `X-Holm-Focumon: 1` and a stated length. The body has at most 4,096 bytes, the head at most 8 KB; at most 8 connections at once, 5 s each.
  - Format version 1, a known phase, and 0 to 86,400 seconds (seconds are not needed when the session is over). The name is cleaned and cut to 40 characters. A picture address that is not one of Focumon's monster pictures is dropped; the rest still counts.
  - Answers have no content: 204 taken, 400 malformed, 403 not allowed, 405 wrong method, 413 too large. More in TLB-024.
- **Platform:** both.
- **Acceptance:** Given a request from a web page, when it reaches the port, then it is refused with 403 and the notch does not change. Given a valid message from the extension, then the answer is 204 and the notch shows it.
- **Status:** `decide` (with TLB-024: on by default, and for whom; stands or falls with SRV-017)
- **Source:** `analysis/servers.md SRV-018`; TLB-024; P2C C131; all of `FocumonTests`, for example `The_extension_tells_and_Holm_hears`, `A_web_page_is_not_let_in`, `A_second_Holm_does_not_crash_on_a_busy_port`

### SRV-019 Rules for the stored account
- **Behaviour:** Everybody can read and write only their own account data, and only in the sealed form Holm produces. Lists of users or data cannot be read.
- **Edge cases:** The stored key packet can never be overwritten, only deleted and created again. Each part has a size limit in characters: identity 4,096; achievements 65,536; settings and profile 131,072 each; friends 524,288. An unknown field or another format is refused.
  - The key packet has 83 to 200 characters. There are exactly these five parts, each with one single text field of at least 42 characters. Everything starts with `v1.`, followed by letters, digits, `-` and `_`; the `v1.` counts towards the size.
  - A user record without a key packet (a sign-up that was interrupted) can be completed once.
  - The rules do **not** stop two computers from overwriting each other: they allow every change of a part by its owner. The app must send the condition "unchanged since I read it", or "does not exist yet", with every write, as old Holm does (ACC-010).
  - An old Holm on the same account needs the same five parts, field, format and conditions. A new kind of synced data needs new rules first (ACC-021).
- **Platform:** both.
- **Acceptance:** Given the unchanged rules in a local Firestore emulator, when the new app creates an account, syncs all five parts and deletes the account, then nothing is refused. Given an existing key packet, when it is overwritten, then the write is refused and the packet is unchanged. Given two computers that change the same part at the same time, then the second write is refused and that computer reads and merges again. Given a part over its limit, then the app does not send it and says so (proposal, ACC-018).
- **Old behaviour:** A part that was too large was sent and refused, and the user read a general text that did not name the reason (ACC-018).
- **Status:** `keep, fix` (a part that is too large is named)
- **Source:** `analysis/servers.md SRV-019`; P2C C365; ACC chapter; `website/tests/site.test.mjs:370` (compares only the text of the rules)

### SRV-020 Website
- **Behaviour:** holmnotch.ch offers the download, the guide, the changelog and the privacy page. Downloads and release notes come from GitHub, so a new release appears without work on the page.
- **Edge cases:** The page finds a release only in the repository `ademerci/Holm` and only if it holds a file named exactly `Holm.exe`; prereleases do not count. If GitHub does not answer, saved data and a hint show. Details such as theme, guide search and winter decoration are in P2F-009. The desktop app never contacts the website. What the page says wrongly about the app is SRV-033.
- **Platform:** web.
- **Acceptance:** Given a release of the new app in the format of SRV-021, when the page loads, then its download button leads to that release.
- **Status:** `keep` (outside the rewrite)
- **Source:** `analysis/servers.md SRV-020`; P2F-009

### SRV-021 Releases that old Holm accepts as an update
- **Behaviour:** Old Holm looks for the newest release on GitHub and offers it; on Windows it installs it after a click. A release of the new app in exactly this format reaches all existing Windows users that way.
- **Edge cases:** The full list of conditions is in the updates chapter. The ones decided outside the app:
  - The release stays in the repository `ademerci/Holm`; after a move or rename old Holm finds nothing.
  - Tag `v<x.y.z>`, higher than 2.10.1 and than anything released until then, not a prerelease.
  - The files `Holm.exe`, `Holm-<x.y.z>-win-x64.zip` and `Holm-<x.y.z>-linux-x64.tar.gz`. The ZIP holds one single program, `Holm.exe`, and otherwise only text files; a second program or DLL makes old Holm refuse it.
  - `Holm.exe` states the product name `Holm` and the file version `<x.y.z>.0`, is a window program (no console), and is still running 5 seconds after its start; otherwise the old version comes back.
- **Platform:** Windows installs; Linux opens the release page.
- **Acceptance:** Given Holm 2.10.1 and a test release of the new app in this format, when the user clicks *Update*, then the new Holm starts in its place and stays.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-021`; `analysis/updates.md` *Acceptance list* and UPD-003 to UPD-008; DLT-013; signatures: CRY-033

### SRV-032 Holm contacts only the servers on one list
- **Behaviour:** The new app talks to the hosts in the *Network inventory* below and to no other. Each is tied to one feature: with the feature switched off, its host is not contacted.
- **Edge cases:** Two entries are not fixed hosts. On Linux the music player names the server for the cover picture (any public HTTPS address). A user can name an own transfer server in the settings file. New in 2.10: Cursor's servers and GitHub's Copilot address, both with the sign-in of another program, and the approximate location on Linux, which comes from a system service (GeoClue). Traffic the operating system makes for Holm (location, notifications) is not in the list. A redirect is followed only for the update check and downloads from GitHub (at most five times, only over HTTPS to GitHub's own hosts in the list) and for GIF pictures (at most three times, only to allowed picture servers, CHT-023); everywhere else it counts as an error, as in 2.10.1.
- **Platform:** both; differences are in the table.
- **Acceptance:**
  - Given a fresh install without friends, account or AI tools, when it runs for a day in an isolated network that records requests, then only GitHub (update check) and Open-Meteo (weather, once a place is known) are asked, plus the local-network search for nearby Holms. On Linux the cover server of a playing track may be added.
  - Given a feature of the table is switched off, then its host does not appear.
  - Given a new host is added to the code, then a test fails until the list is extended.
- **Status:** `keep`
- **Source:** `analysis/servers.md` *Network endpoints*; DLT-001, DLT-002, DLT-004, DLT-010; *Network endpoints* of all area files; P2T *what runs when idle*

### SRV-033 The website describes the app truthfully
- **Behaviour:** The privacy page names every kind of data the app sends, and nothing the app does not do.
- **Edge cases:**
  - **Usage counter:** the page says Holm sends a random installation number, its version and the source (GitHub or Store) to a counter at most once a day, on by default, with a switch in *Calls and privacy*. Neither the code nor the switch exists in 2.10.1 or in any branch that was searched. The address `stats.holmnotch.ch` is used only by the website itself, for download numbers.
  - The page does not mention the Holm account at Google.
  - The home page and changelog show invite codes in an old, shorter form. The chat page says messages wait "about 12 hours"; it is 7 days.
- **Platform:** web, both.
- **Acceptance:** Given the privacy page and the *Network inventory*, when they are compared, then every entry on one side has its counterpart on the other. Given the owner does not choose the counter, then the new app contains no such request and no such switch.
- **Old behaviour:** The page describes a counter that is not in the app.
- **Status:** `decide`
- **Source:** P2F-010; `analysis/servers.md SRV-020`; `analysis/account.md` *Privacy texts*; SET chapter, *Not carried over*

### SRV-034 The live services are checked before the new app first uses them
- **Behaviour:** The code in the repository does not prove what is running. Before the first build of the new app contacts the live relay or account service, the owner has answered the checks listed under *Owner decisions*.
- **Edge cases:** If the live relay differs from the repository, the local relay used for tests is not a valid stand-in until the same state is used. A home address that is already cut off makes a correct app look broken.
- **Platform:** operations.
- **Acceptance:** Given the first test build for people, when it is approved, then every check has an answer with a date, and the first live test starts with one tester while the owner watches the console.
- **Status:** `decide`
- **Source:** `analysis/servers.md` *Unknowns* and *Only the deployed services can settle*

### SRV-022 Icon font
- **Behaviour:** Holm's symbols come from the font file `HolmIcons.ttf`, built from Microsoft's Fluent icons (MIT licence). The finished file is taken over; the script that builds it is needed only for new symbols.
- **Edge cases:** A symbol missing from the font would show as an empty box.
- **Platform:** build time.
- **Acceptance:** Given every symbol the new app uses, when the build checks the font, then each is in it.
- **Status:** `unnecessary?` (only the build script; the font stays)
- **Source:** `analysis/servers.md SRV-022`; DSN chapter

### SRV-023 Picture comparison between Windows and Linux
- **Behaviour:** After the self-test on both systems a script compares the pictures and stops the build if more than 1 % of the points differ clearly.
- **Edge cases:** A point differs clearly from a difference of 24 (of 255) in one colour. Pictures of different size, or a missing one, fail too. It works on picture files and does not depend on the old code.
- **Platform:** CI, both.
- **Acceptance:** Given equal pictures from both systems, then the check passes; given a button at another place, then it fails.
- **Status:** `keep`
- **Source:** `analysis/servers.md SRV-023`; OVL-046

### SRV-024 Measuring memory and processor use
- **Behaviour:** One script measures how much memory and processor time an idle Holm needs on Windows, so that old and new can be compared. Another draws the app icon.
- **Edge cases:** The finished icon file is taken over, so the drawing script is not needed.
- **Platform:** Windows.
- **Acceptance:** Given old and new Holm on the same CI machine, when both are measured, then the numbers can be compared directly.
- **Status:** `unnecessary?` (only the icon script; the measuring script stays)
- **Source:** `analysis/servers.md SRV-024`

### SRV-025 Leftovers stay behind
- **Behaviour:** Generated and outdated folders (`WinNotch/`, `WinNotch.Tests/`, `graphify-out/`, `out/`, notes on the finished move to Linux) are not taken over. The user notices nothing.
- **Edge cases:** The old name "WinNotch" is still part of two protocols (finding nearby Holms and the key for friends' notes) and must stay there letter for letter (BEA-008, CRY-012). `docs/cross-platform/dev-release-version.txt` still triggers prereleases (UPD-018).
- **Platform:** none.
- **Acceptance:** Given the new source tree, then none of these folders is in it. Given old and new Holm in one network, then they find each other.
- **Status:** `unnecessary?` (dead files)
- **Source:** `analysis/servers.md SRV-025`

## Network inventory

Every place the app contacts by itself, as of 2.10.1. "Sent" leaves out what every request shows: the network address and the time. All are HTTPS on port 443 unless stated.

### Internet

| Host | Purpose | Feature | On by default? When and how often | What is sent |
| --- | --- | --- | --- | --- |
| `relay.holmnotch.ch` (HTTPS and WebSocket) | friends' notes, chat, presence, invites, own computers | FRD-007, FRD-008, FRD-019, SRV-002 to SRV-006 | Beam is on, but only once a friend identity exists: one lasting connection (ping every 30 s), one request per note and receiver. Old Holm also sent an "I'm here" every 4 min; new only with a second own computer | sealed note, sender's public key, receiver's inbox name, read token for the own inbox, Holm version |
| `ntfy.sh` | old inbox server | FRD-011, SRV-031 | old Holm: until its first relay connection, or with the hidden switch `AllowLegacyNtfy`; new: never, if the default is confirmed | the same sealed notes, no token |
| server named in `FriendsServer` | own inbox server | FRD-009 | only if entered in the settings file | the same sealed notes |
| `transit.magic-wormhole.io`, **TCP port 4001**, or the server in the setting `Relay` | files, streams, calls | BEA-006, BEA-024, BEA-028, CAL, SRV-030 | only during a transfer, stream or call | meeting token, then encrypted data |
| `identitytoolkit.googleapis.com`, `securetoken.googleapis.com` | sign in to the Holm account, stay signed in, delete it | ACC-004 to ACC-008 | only with an account: at sign-in and when the sign-in is renewed | email address, a secret derived from the password (never the password), sign-in tokens |
| `firestore.googleapis.com` | account data | ACC-009 to ACC-016 | only when signed in: hourly, after changes and on *Sync now*; 5 reads a round in 2.10.1 (**proposal:** 6 in the new app, because it reads the key packet first, ACC-007), again after a collision (ACC-010), and one write per changed part | sealed data, account number, sign-in token |
| `api.github.com` (`/repos/ademerci/Holm/releases/latest`) | update check | UPD-001, UPD-002 | on: 20 s after the start, every 2 hours, and by hand | nothing personal |
| `github.com`, `*.githubusercontent.com` | download of an update | UPD-006 | Windows, after a click | nothing personal |
| `api.github.com` (`/repos/cjpais/Handy/…`), `github.com`, `*.githubusercontent.com` | download of the dictation app Handy | TLB-015 | not at all as decided (question 21: Holm opens the page in the browser); with answer 21a on Windows, only on *Get Handy* | nothing personal |
| `api.github.com` (`/copilot_internal/user`), **new in 2.10.0** | GitHub Copilot quotas | AI-019 | on (`AiUsage`), if a Copilot sign-in is found: at most every 5 min | **the Copilot sign-in token of the user's editor** |
| `api2.cursor.sh`, **new in 2.10.0** | Cursor usage | AI-017, AI-018 | on (`AiUsage`), if Cursor is installed and signed in: at most every 5 min | **Cursor's sign-in token** |
| `cursor.com`, **new in 2.10.0** | the same, second way | AI-017 | in the same round, if the first gave no numbers and was not a 429 | **Cursor's sign-in token and account number** |
| `api.anthropic.com` | Claude usage limits | AI-004, AI-005 | on (`AiUsage`), if Claude Code is signed in: at most every 5 min, one more after a refusal | **Claude Code's sign-in token**, Holm version |
| `geocoding-api.open-meteo.com` | search for a weather place | TLB-003 | while typing a place | the typed text |
| `api.open-meteo.com` | weather | TLB-001, TLB-005 | on, once a place is known: every 30 min (old Holm in practice about hourly) | coordinates: 4 decimals for a chosen city, 1 decimal (about 10 km) for an automatic position |
| `api.giphy.com` | GIF search | CHT-021 | when the GIF picker opens and after each pause in typing | search words, Holm's or the user's GIPHY key |
| `media.giphy.com`, `media0` to `media4.giphy.com`, `i.giphy.com`, `media.tenor.com`, `media1.tenor.com`, `media2.tenor.com`, `c.tenor.com` | GIF pictures | CHT-020, CHT-022, CHT-023 | once per GIF; also for received GIFs, without a click | which GIF |
| `lrclib.net` | song lyrics | MED-022, MED-023 | **off**; when on, once or twice per new track | title, artist, album, length |
| any public HTTPS host the music player names | cover picture | MED-005, LNX-017 | **Linux only**, once per track, no switch | nothing but the request |
| `speed.cloudflare.com` | speed test | NTF-026 | only on *Start*; up to about 600 MB | test data without meaning |
| `focumon.com`, `*.focumon.com` | monster picture | TLB-025 | on, but only while the extension reports a session | nothing personal |

### This computer and the local network

| Place | Purpose | Feature | When | What is sent |
| --- | --- | --- | --- | --- |
| `127.0.0.1:47631`, TCP, incoming | Focumon extension | SRV-018, TLB-024 | on; always listening | an empty answer |
| `127.0.0.1`, port of the Antigravity app | Antigravity quota | AI-007 | on (`AiUsage`), if that app runs: every 5 min, sooner after a failure | that app's own local token |
| program `agy` | the same, second way | AI-008 | if installed and the first way gives nothing | what the program sends itself is unknown |
| UDP broadcast, 47811, both directions | find nearby Holms | BEA-008 | on with Beam: every 30 s | a name, a random number and a port, **readable for everybody in the network** |
| random TCP port, in and out | transfer to a nearby Holm | BEA-009 | on with Beam | encrypted transfer |
| random TCP port, incoming | share a file with a phone | BEA-020, BEA-021 | only while a phone link is open | the files, **unencrypted in the local network** |
| GeoClue (system service), **new on Linux in 2.10.1** | approximate position | TLB-004, LNX | on, once per start while no place is saved | a request for city accuracy; what the service contacts itself is outside Holm |

### Opened in the browser only

On a click, and Holm sends nothing itself: the five AI sites (AI-015), the search engine with the typed query (TLB-027), web versions of messengers (NTF), `focumon.com/app` (TLB-023), Handy's release page (TLB-015), and on Linux the Holm release page (UPD-010).

The app never contacts `holmnotch.ch` and `stats.holmnotch.ch`.

## Cross-area behaviour

- Sending faster than the relay allows is prevented here (SRV-027); sending faster than an old friend accepts is FRD-031. The stricter limit of the two applies: FRD-031 alone would allow more than the 20 notes a minute that the relay accepts for one inbox.
- "I'm here" notes of the own computers and presence count against the live-only limit (FRD-013, FRD-019, SRV-009).
- Copies of own messages for the user's other computers all go to one inbox, the own one, and share its 100 kept notes an hour (FRD-020, SRV-009).
- A message that waits because of a relay limit, or cannot be sent because the relay has cut Holm off, must show that state in the chat (CHT, SRV-012).
- The inbox name in a friend's card is checked before it is ever used (CRY-008, FRD-004), see SRV-027.
- The wait after a 401 of an old-style inbox is defined here (SRV-027, SRV-031) and seen in CRY-007.
- Reference data from the old app and tests with both apps run against a local relay (CRY-036, SRV-028); tests never touch real data (SET-029).
- The Holm version the relay counts is the version of UPD-014 without any suffix (SRV-013, SRV-027).
- Reading other programs' sign-ins and sending them to their makers is decided in the AI chapter (AI-004, AI-017 to AI-019), not here.
- Whether files, streams and calls get a way over port 443 is decided in the Beam chapter (BEA-028, SRV-030).
- The chat header and the website must both say that messages wait 7 days (CHT-005, SRV-010, SRV-033).

## Owner decisions

| ID | Question | Options | Planner's default |
| --- | --- | --- | --- |
| SRV-026 | Do relay, account rules, Focumon extension and website stay as they are, so that only the desktop app is rewritten? | a) yes; b) the relay is rewritten too, later and separately | a |
| SRV-027 | May Holm hold messages back for a while when the relay's limit is reached, and show that they wait? | a) yes; b) send at once and risk being cut off (old) | a |
| SRV-027 | When the relay does not give out the user's own notes: should Holm tell the user, and try again only after a day? | a) yes; b) wait without telling; c) as before | a |
| SRV-006 | May Holm renew its connection to the relay every two weeks, so that the inbox keeps working reliably? | a) yes, no user will notice; b) no (old) | a |
| SRV-012 | Should Holm tell the user when the relay has cut it off? | a) yes, a message on the friends page and unsent messages stay visible; b) say nothing (old) | a |
| SRV-029 | The relay's README says it sees only sealed content, but it can see who writes to whom. Correct the text? | a) yes, now; b) leave it | a |
| SRV-029 | Should a later version hide the sender from the relay? This needs a new note format that old Holm cannot read. | a) not in the first version, then among new Holms only; b) never; c) now | a |
| SRV-030 | Files, streams and calls depend on a stranger's server on port 4001, which company networks often block. Keep it? (Decided in the Beam chapter.) | a) keep it for the first version, with a clear message when it is blocked, and look for a free way over port 443 later; b) build another way now, with the old one as fallback | a |
| SRV-031 | Some users may still have an inbox from before 2.4.2. How long should Holm read it? | a) keep reading it; b) move these users to a new inbox, their friends must add them again | a. How many there are is unknown |
| SRV-031 | An old inbox that stayed empty for long is no longer opened by the relay. What should Holm do? | a) first put a note to itself there, which makes the relay open it (needs a test before); b) one try a day, so the first message can be a day late; c) as before | a; if the test fails, b |
| SRV-031 | Stop using ntfy.sh completely? Decided with FRD-011. | see FRD-011 | as there |
| SRV-019 | If one part of the account data becomes too large: may Holm name that part instead of showing a general error? (Decided in the account chapter, ACC-018.) | a) yes; b) general text (old) | a |
| SRV-033 | The privacy page describes a daily usage counter that is on by default, but the app has none. What is right? | a) correct the page, no counter; b) build the counter, off until the user agrees; c) build it as described, on by default | a. If the counter exists somewhere outside this repository, please say where |
| SRV-034 | Who carries out the checks below, and when? | a) the owner, before the first test build contacts the live relay; b) skip them and accept the risk | a |
| SRV-017 | Keep the Focumon feature with its extension that must be installed by hand? The clock and the browser stores are decided with TLB-026. | a) keep it; b) drop it, with TLB-023 to TLB-026 and SRV-018 | a |
| SRV-018 | If Focumon stays: may Holm always listen for the extension? Decided with TLB-024. | see TLB-024 | as there |
| SRV-022 | Keep the script that builds the icon font? | a) yes, for new symbols; b) no, only the finished font | a |
| SRV-024 | Drop the script that draws the app icon? | a) yes, the finished icon stays; b) keep it | a |
| SRV-025 | May the leftover folders stay behind? | a) yes; b) keep some of them | a |

### Checks only the owner can do

Nobody else may contact the live services. The answers cannot be found in the repository.

1. **Which version of the relay is live?** The last change to `relay/` in the repository is commit `8d7ad1c` of 2026-12-12. Compare with the last run of the *Relay* workflow and with Cloudflare.
2. **Is your own network address, or a tester's, already cut off?** Look under *Clients* in the console. Signing in from an address also ends a cut-off there, so look at the list first if you want to know.
3. **In total, how many addresses are cut off, and do ordinary Holm users belong to them?**
4. **Cloudflare settings:** is `TTC_KEY` set (decoy active), and is `REQUIRE_CLIENT_HEADER` set to `1` (the second header required)? Only yes or no, never the values.
5. **Are the live Firestore rules the same as `firebase/firestore.rules`?** No workflow publishes them. Compare in the Firebase console.
6. **How long does Cloudflare keep a quiet connection open?** Old Holm asks every 30 s; without an answer the new app does the same.
7. **How many users still have an old-style inbox, or a Holm before 2.4.0?** The console's version numbers cannot tell: they count only accepted connections, and every Holm before 2.9.0 appears as "1.x". Look under *Clients* for entries about reading without a token.
8. **Where does `stats.holmnotch.ch` come from, and does it receive anything from the app?** Its source is not in this repository.

## Not carried over

- The operator console, the banner, `security.txt`, `robots.txt` and the counts are part of the relay. They are described so that nothing is missing, but the new app contains nothing for them.
- The rules the relay uses only against other programs (groups of foreign clients, matching of TLS handshakes, the daily scoring budget): they do not touch a Holm with the correct headers.
- The world map's country data in the relay: it only draws the console's map and blocks no country.
- Reading the own inbox by polling: Holm follows it live; polling stays for invites (SRV-005).
- Sending the read token as `Authorization: Bearer` or the live-only mark as `X-Cache`: the relay understands them, Holm never needed them.
- The old tests that used live servers (*Online*): replaced by local ones (SRV-028).
- The old app's own build workflows: new ones are written with the updates chapter (UPD-017, UPD-018).
- A usage counter in the app: it never existed (SRV-033), unless the owner decides otherwise.
