# Holm relay

Holm's own inbox server for friend notes (invites, friend requests, chat, presence, file and stream offers): a
Cloudflare Worker with one Durable Object (SQLite) per inbox, on the Workers Free plan. It replaces ntfy.sh, whose
free tier allows about 250 notes a day per address, which Holm outgrew (`ntfy.sh refused the note (429)`).

## What it does

- Speaks the part of the ntfy protocol Holm uses: `POST /<topic>` and `GET /<topic>/json?poll=1&since=…`. So every
  Holm version can leave notes here; nothing else (no ntfy streaming, no other topics).
- `GET /<topic>/ws?since=…`: Holm 1.18+ follows its inbox with a hibernatable WebSocket. The Durable Object sleeps
  between notes (no duration billed); WebSocket pings keep the line and are free.
- Takes only Holm notes (`wnf1 …` for inboxes `wnf-…`, `hinv1 …` for invite codes `holm-inv-…`), 4 KB at most.
- Keeps an inbox's last 300 notes for 7 days (invite cards: 20, 12 hours). An alarm deletes expired notes; an empty
  inbox is deleted entirely. `Cache: no` (presence) is passed on live and never stored.
- Limits: 60 notes a minute per inbox, 120 a minute per address (Cloudflare's rate limiter, approximate).
- Sees only ciphertext: notes are sealed end to end by Holm (`Friends.cs`, `FriendInvite.cs`).

## Admin page

`https://relay.holmnotch.ch/admin` shows anonymous counts: about how many Holms are online, active inboxes per day,
week and month, notes per day and how much of the Free plan's daily quota is used. Each request writes one Analytics
Engine data point (its kind and 12 hex characters of the inbox's SHA-256; no address, no note, kept 3 months), and a
second one with nothing but its country and verdict (no inbox, no client): that is what *Watch* looks back on.

Two secrets, set once in your own terminal (`relay/`), each asks for the value:
- `npx wrangler secret put ADMIN_KEY`: a long password of your choice; the page asks for it.
- `npx wrangler secret put CF_API_TOKEN`: an API token (dash.cloudflare.com › My Profile › API Tokens › Create
  Custom Token) with *Account › Account Analytics › Read* for this account, so the Worker can read the counts.

## TTC: Track, Trap, Catch

The relay defends itself without any change to the Holm app (`src/ttc-rules.js`, `src/sentinel.js`, `src/ttc-admin.js`).

- **Track.** Every request passes a checkpoint on its way in and out. Each one is counted in Analytics Engine with a
  client tag that changes every day, a verdict and a signal. What no genuine Holm ever does is a *signal* with points:
  a wrong read token on a second inbox, a non-Holm client on an inbox, a malformed note, unknown paths, rate limits,
  wrong admin keys, data sent on a listen-only WebSocket. Points fade by half every day.
- **Trap.** Scanner bait (`/.env`, `/wp-login.php`, `/.git/…`, path traversal …), the decoys in `/robots.txt` (two
  paths and a decoy inbox no Holm will ever have) and fork clients (HolyNotch, bridges) trap a client at once;
  100 points trap it too. A trapped client gets answers that look like the real relay: a note is "taken" (200), and
  requests that were refused before are refused the same way. Nothing it sends arrives anywhere, nothing it reads is
  real, and it is never told. Two things waste its time without giving the trap away:
  - **Honeypot.** When it reads an inbox (with a token, so it passed the token check), it gets a handful of notes
    that look exactly like real Holm notes (`wnf1 …`) but are random bytes with no key behind them: they never
    decrypt to anything, carry no real data and do no harm. The same inbox shows the same notes every time, so it
    looks like a steady inbox and the attacker spends its time on noise.
  - **Tarpit.** Every answer to a trapped client waits a few seconds first (`TTC_TARPIT_MS`, 2 to 6 s by default; a
    WebSocket handshake stays quick, because a slow handshake is the one thing a client notices). Long enough to cut
    its throughput, short enough to pass for a slow, loaded server, so the script keeps running instead of being
    rewritten.

  It stays trapped until the admin lets it out.
- **Catch.** *Holm Watch*, the operations console at `https://relay.holmnotch.ch/admin` (also `/admin/ttc`, same
  admin key), has five views:
  - **Watch**: a live world map (every request comes in as a light from its country to the relay, by verdict: clean,
    flagged, trap, trapped visit), an event feed, a threat level and counts with sparklines, all of it also for the
    past (see below). The map zooms (mouse wheel or the `+`/`-` buttons) and pans (drag); a double click resets it.
    *Grid* is the dot map; *Earth* is a real map (see below). Under it, the places and tools behind traps, and the
    relay's own counts, which were a view of their own (*Relay*) before: world map of connections, notes, Free plan,
    versions, refusals.
  - **Packets**: every request as one row while the console is open (time, verdict, method, kind, status, country,
    network, client, app, target), with filter, pause, kinds, top talkers and status codes. At most 40 rows per
    Worker copy every 5 s, never stored. A clean request shows a tag that changes daily and never its inbox.
  - **Clients**: trapped and watched clients with search; each opens a panel with its details and what it did, and
    can be trapped or let out by hand. A trapped client's panel also shows its origin (place, local time, Cloudflare
    edge, HTTP and TLS, round trip, TLS fingerprint), how many other trapped clients share its network or tool, and
    links to the network at bgp.he.net and RIPEstat.
  - **Graph**: what flagged clients touched (inboxes as hashes, paths, networks), lit up when they act.
  - **Ledger**: the hash chain of every event, checked from its anchor to its head.
  
  Alerts for the operators: a trap or a spike shows as a message on the console, in its alert list and, when switched
  on, as a sound and a desktop notification. The trapped client is never told. The console's live line is a WebSocket
  (`/admin/ttc/live`, key sent as a subprotocol); while it is open, each Worker copy sends its request counts by
  country every 5 s (at most 15,000 a day; these messages are not stored). A console in a background tab keeps the
  alerts but asks for no counts. `?demo` shows the console with made-up data, on a development host only (localhost);
  on the live relay there is no demo, so without the admin key only the login shows.
  The **Watch** view is a stage: every country on the map takes the colour of its status (steel for clean traffic,
  sand for flagged requests and watched clients, orange while a trap closes, red where trapped clients are held), with
  the numbers on it, the held clients beside it, and under it a replay bar and a countries × time matrix.
  Watch looks back as far as the relay keeps its counts: the range is the last hour, 24 hours, 7, 30 or 90 days,
  always in 360 steps (10 s to 6 h), and the replay bar, the matrix, the map's colours, the numbers and the feed all
  follow the moment on show. A country with clean traffic stays lit for the whole range; flags and traps colour it
  only while they are fresh (the last 30 steps). A fresh tab is filled at once: `/admin/ttc/history` reads the counts by country and
  verdict from Analytics Engine, and the feed starts with the ledger's newest rows; further back it reads the ledger
  up to the moment on show (`/admin/ttc/ledger?until=`). What is newer than the last read comes from the live line.
  In replay, held and watched clients are those the moment already knew (of the clients on the lists today; one let
  out since is not shown), and the threat level stays about now. Limits: 3 months, because Analytics Engine keeps no
  more; from before requests were counted by country (10 December 2026) only connections have a country; a country with fewer than 5 clean requests in the range is summed in Other, as
  on the map of connections, while a flagged country keeps its name. The typeface is Allo by Josh Puckett (SIL Open Font License 1.1, `src/allo-OFL.txt`), a Latin subset
  served by the relay at `/admin/allo.woff2`, so no font host sees the console.

  **Earth** shows where trapped clients come from: a globe with NASA's night lights that turns into streets and, close
  in, 3D buildings. Every trapped client is on it, also the ones gone quiet: each place with trapped clients glows red
  (bigger where there are more), a client whose place isn't known (trapped before places were kept, or not seen
  since) stands as a ring in the middle of its country, and each draws its way to the relay; live lights run the
  great circles. *Grid* shows the same: every country with trapped clients in red, with a line to the relay. The
  trapped markers pulse like a beacon on both maps, so the quiet ones stay visible (a static glow with reduced
  motion). A click
  on a place or ring lists who was trapped there; *Follow* (the crosshair)
  flies to every new trap, at most every 15 s, and rings 25 km around it, because a place is Cloudflare's estimate
  from the address: about the city, never the street. A trapped client's panel has *Show on Earth*. Places come only
  for trapped clients (never for watched ones, which can be a real Holm with a few points), 0.1° apart; the counts
  by country and place are read from all trapped clients at most every 5 minutes, and a new trap shows at once from
  the live line. The console's clocks show the PC's own time. Earth is picked by hand and remembered in the browser: only then the page loads MapLibre GL
  5.24.1 (BSD-3-Clause) from jsDelivr, pinned by its SHA-256 and the page's nonce, vector tiles and fonts from
  OpenFreeMap (OpenStreetMap data, free, no key) and the night lights from NASA GIBS. Those three hosts see the
  admin's address and the part of the map on show; with *Grid*, nothing leaves the relay. If the map can't load
  (blocked, offline, no WebGL), the console says so and stays on Grid.

More traps:
- **Spoof.** Holm is a desktop app and never sends what only a browser sends (`Origin`, `Referer`, `Cookie`,
  `Sec-CH-UA`, `Sec-Fetch-Site`, `Sec-Fetch-Dest`). A client that says it is Holm on an inbox and sends one gets 35
  points (70 a day at most, so it needs one more wrong step to be trapped).
- **Swarm.** When a network (AS number) has 5 or more clients trapped in one day, every other client from it that
  is not Holm is trapped on its first flagged step. A real Holm on that network is another client and is not touched.
- **Siege.** When 4 or more different clients try to read the same inbox on one day without its token, each gets 30
  points for it and the console shows an alert for that inbox.
- **Fingerprint.** When 3 or more clients of one profile (same network and same client kind) are trapped in a day,
  that profile is a known script. Its next address is trapped on its first probe (read token tried on a second
  inbox) or siege step, before it reaches 100 points. A genuine Holm only reads its own inbox, so it never probes or
  sieges and is never caught this way, even on the same network.
- More bait paths (GraphQL, Swagger, login pages, API guesses, metrics, dumps); `sitemap.xml`, `ads.txt`,
  `humans.txt` and `security.txt` are harmless and give no points.

Safety, so the traps never hit real users and the relay never goes down for them:
- A client is a keyed hash of its address *and* whether it says it is Holm. A scanner and a real Holm behind the same
  VPN or mobile address are two clients: the scanner's trap never touches the Holm.
- Soft signals have daily caps below 100. A Holm older than 2.4 reading its own inbox without a token, or a chat note
  that is too long, can never add up to a trap.
- Signing in to `/admin` or `/admin/ttc` trusts that address for 30 days and lets it out of any trap, so testing a
  trap from your own PC never locks you out.
- The Sentinel (one Durable Object) writes only for flagged clients, within a daily budget (2,000 full events, then
  3,000 traps only, then traps in memory only). A flood of scanners can't use up the Free plan's rows.
- Every check fails open: if the Sentinel doesn't answer, requests go through as before.
- Trapped clients reach every Worker copy within a minute as a 128 KB Bloom filter; a "maybe" is checked exactly.

What is kept: no address, ever. For every request, apart from any inbox or client: its country and verdict, as a
count (3 months, Analytics Engine). For flagged clients only: the tag, country, network (AS number and name), user agent,
points, and the inbox hashes and paths they touched. For trapped clients only, from Cloudflare's view of the request:
the place (city, region, coordinates to 0.01°, all a city-level estimate), time zone, Cloudflare edge, HTTP and TLS
version, cipher, round trip and a 12-hex fingerprint of the TLS handshake. That goes when the client is let out, and
the place 30 days after its last visit. Watched clients and graph lines go after 30 days, ledger rows after 90 days
(the chain stays checkable from an anchor), traps when let out (at most 50,000 kept). A client trapped before the
place was kept gets one at its next visit (at most 2,000 such writes a day while the budget keeps traps only).

One more secret, once, in your own terminal (`relay/`): `npx wrangler secret put TTC_KEY` (a long random value). It
keys the client tags and the decoy inbox. Without it the admin key stands in. Changing it later gives every client a
new tag, which lets everyone out of their traps.

## Test locally

```
cd relay
npm install
npm test              # starts wrangler dev and checks the protocol and TTC
npm run dev           # then, in another terminal, Holm's client against it:
$env:HOLM_RELAY_URL = "http://127.0.0.1:8787"; dotnet test Holm.Tests -c Release --filter "FullyQualifiedName~RelayWorkerTests"
```

## Set up (once, by someone with access to the Cloudflare account that has holmnotch.ch)

1. In your own terminal: `cd relay`, `npm install`, `npx wrangler login` (opens the browser to sign in to Cloudflare).
2. `npx wrangler deploy`. It creates the Worker `holm-relay`, the Durable Object class `Inbox` (SQLite) and the
   custom domain `relay.holmnotch.ch` (DNS record and certificate), all from `wrangler.toml`.
   If the deploy refuses the `[[ratelimits]]` block on the Free plan, delete it: the Worker works without it.
3. Check: `curl https://relay.holmnotch.ch/` answers "Holm relay…".
4. In the dashboard (Workers & Pages › holm-relay › Settings) leave the route on *fail closed*: over the daily limit
   Holm then gets an error and sends to ntfy instead.

Without step 2 nothing changes for users: Holm can't reach the relay and keeps using ntfy as before.

## Deploy (each time `relay/` changed on `main`)

A merge does not publish the relay: someone decides. Two ways, the same result:

- **From GitHub:** *Actions › Relay › Run workflow* on `main` with *deploy* on. It runs the tests, then
  `wrangler deploy`, checks that `https://relay.holmnotch.ch/` answers and posts the result in the dev Discord.
  The optional *note* is added to that message.
- **From your terminal:** `cd relay`, `npm ci`, `npx wrangler deploy` (after `npx wrangler login`).

The GitHub way needs two repository secrets (*Settings › Secrets and variables › Actions*), set once:

| Secret | What |
| --- | --- |
| `CLOUDFLARE_API_TOKEN` | dash.cloudflare.com › My Profile › API Tokens › Create Token › template *Edit Cloudflare Workers*, limited to the account and the zone `holmnotch.ch`. Without it the deploy job stops with an error. |
| `DISCORD_DEV_WEBHOOK` | Optional. Discord › the dev channel › Edit channel › Integrations › Webhooks › New webhook › Copy URL. Without it the deploy works and no message is sent. |

The Worker's own secrets (`ADMIN_KEY`, `CF_API_TOKEN`, `TTC_KEY`) stay on Cloudflare; a deploy does not change them.
A bad deploy is taken back with `npx wrangler rollback` (or *Deployments › Rollback* in the dashboard).

## Free plan budget (per day, reset 00:00 UTC)

| Limit | Free | One note costs |
| --- | --- | --- |
| Worker requests | 100,000 | 1 per note, 1 per inbox connection, 1 per invite lookup |
| Durable Object requests | 100,000 | the same again |
| DO rows written | 100,000 | 2 per kept note (insert, later delete); 0 for presence |
| DO rows read | 5,000,000 | up to 300 per inbox connection (catching up) |
| DO storage | 5 GB | at most ~1.2 MB per inbox (300 × 4 KB), mostly far less |
| Analytics Engine data points | 100,000 | 2 per request (its kind; its country and verdict), 1 more per connection and per country a note reaches |

Over any limit the Free plan doesn't charge, it fails: Holm then sends to ntfy as before.
