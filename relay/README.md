# Holm relay

Holm's own inbox server for friend notes (invites, friend requests, chat, presence, file and stream offers): a
Cloudflare Worker with one Durable Object (SQLite) per inbox, on the Workers Free plan. It replaces ntfy.sh, whose
free tier allows about 250 notes a day per address, which Holm outgrew (`ntfy.sh refused the note (429)`).

## What it does

- Speaks the part of the ntfy protocol Holm uses: `POST /<topic>` and `GET /<topic>/json?poll=1&since=…`. So every
  Holm version can leave notes here; nothing else (no ntfy streaming, no other topics).
- `GET /<topic>/ws?since=…`: Holm 1.18+ follows its inbox with a hibernatable WebSocket. The Durable Object sleeps
  between notes (no duration billed); WebSocket pings keep the line and are free.
- Takes only Holm notes (`wnf1 <122-char P-256 SPKI> <ciphertext>` for inboxes `wnf-…`, `hinv1 …` for invite codes `holm-inv-…`), 4 KB at most.
- Keeps an inbox's last 300 notes for 7 days (invite cards: 20, 12 hours), with per-sender fairness caps (20% of slots) so one sender can never evict other friends' messages. An alarm deletes expired notes; an empty inbox is deleted entirely. `Cache: no` (presence) is passed on live with its own hourly cap and never stored.
- Limits: 60 notes a minute per inbox, 20 a minute per sender per inbox, 120 a minute per normalized address (IPv6 normalized to `/64`, LRU-bounded so random floods never lock out legitimate users).
- Serves `/.well-known/security.txt` and enforces strict security headers (`nosniff`, `no-store`, HSTS) across all API and admin routes.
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

- **Track.** Every request passes a checkpoint on its way in and out (with IPv6 normalized to `/64` so interface-ID rotation cannot bypass limits or traps). Each one is counted in Analytics Engine with a daily client tag, a verdict and a signal. Signals cover wrong/malformed read tokens (`bad_token`, traps in 3 tries even on one inbox), legacy tokenless reads (`unauth`, capped at 9 pts so older Holms never trap), probing a second inbox (`probe`), non-Holm clients (`foreign`), malformed notes (`forged`), per-inbox flooding (`inbox_flood`), browser header spoofing (`spoof`), unknown paths (`stray`), wrong admin keys (`adminkey`), and data sent on listen-only sockets (`chatter`, socket closed immediately). Points fade by half every day.
- **Trap.** Scanner bait (`/.env`, `/wp-login.php`, `/.git/…`, pre-normalization path traversal `..`, double-slash & percent-encoded probes), the decoys in `/robots.txt` (derived exclusively from `TTC_KEY`, never `ADMIN_KEY`), and fork clients trap at once; 100 points, cross-family escalation (anomalous Holm traffic from a hard-trapped address), or cross-network TLS tool fingerprint clusters (`fp_cluster`) trap too. A trapped client gets realistic answers without reaching any real inbox, capped with dedicated trapped-client RPS and shadow WebSocket limits so it cannot exhaust quotas:
  - **Honeypot.** Trapped readers get indistinguishable 6-hour-anchored notes with deterministic IDs, counter-mode SHA-256 non-repeating bytes, authentic 122-char P-256 SPKI-prefixed `wnf1` notes, and authentic `hinv1` cards on invite topics.
  - **Progressive Tarpit.** Responses scale smoothly by visit tier (`0.5–1.2 s` → `1.5–3.5 s` → `3–6 s` → `5–9 s` with jitter, or `TTC_TARPIT_MS` in tests), while excessive trapped floods shed cleanly at 429 without burning Analytics Engine quota.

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
  
  Alerts for the operators: a trap, admin auth failure, inbox flood, cluster, or spike shows as a message on the console, in its alert list and, when switched on, as a sound and a desktop notification. The trapped client is never told. The console exchanges `ADMIN_KEY` at `POST /admin/auth` for a short-lived HMAC-signed session token and requests a single-use 30 s WebSocket ticket at `POST /admin/ws-ticket` before opening `/admin/ttc/live` (raw `ADMIN_KEY` is never sent in `Sec-WebSocket-Protocol`). Trapped/watched client dossiers include a one-click **Export evidence** JSON bundle (dossier + graph edges + verifiable ledger slice), and trusted admin addresses (7-day TTL) can be inspected and revoked at any time in **Clients › Trusted**. `?demo` shows the console with made-up data on localhost only; on the live relay only the login shows.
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
- Signing in to `/admin` or `/admin/ttc` trusts that address for 7 days (revocable anytime via Watch › Clients › Trusted) and lets it out of any trap, so testing a trap from your own PC never locks you out.
- The Sentinel (one Durable Object) writes only for flagged clients, suppressing ledger writes on capped 0-point repeats and reserving a dedicated daily slice for high-severity events (`2,000` normal + `2,000` high-severity/traps + `1,000` emergency traps, then capped in-memory volatile traps). A flood of 404 scanners can never blind admin/inbox protection or use up the Free plan's rows.
- Every check fails open: if the Sentinel doesn't answer, requests go through as before.
- Trapped clients reach every Worker copy within a minute as a 128 KB Bloom filter; incremental adds immediately override stale local negative caches.

What is kept: no address, ever. For every request, apart from any inbox or client: its country and verdict, as a
count (3 months, Analytics Engine). For flagged clients only: the tag, country, network (AS number and name), user agent,
points, and the inbox hashes and paths they touched. For trapped clients only, from Cloudflare's view of the request:
the place (city, region, coordinates to 0.01°, all a city-level estimate), time zone, Cloudflare edge, HTTP and TLS
version, cipher, round trip and a 12-hex fingerprint of the TLS handshake. That goes when the client is let out, and
the place 30 days after its last visit. Watched clients and graph lines go after 30 days, ledger rows after 90 days
(the chain stays checkable from an anchor), traps when let out (at most 50,000 kept). A client trapped before the
place was kept gets one at its next visit (at most 2,000 such writes a day while the budget keeps traps only).

One more secret, once, in your own terminal (`relay/`): `npx wrangler secret put TTC_KEY` (a long random value). It
keys the client tags and the `/robots.txt` decoy inbox. Never rely on `ADMIN_KEY` standing in: if `TTC_KEY` is unset,
the static `/robots.txt` decoy is disabled so `ADMIN_KEY` is never exposed to offline cracking, and Watch displays a
warning banner. Changing `TTC_KEY` later gives every client a new tag, which lets everyone out of their traps.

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
