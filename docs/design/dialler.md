# Dialler

Conflicts for the planner:

1. Architecture 8.3 lets *fixed hosts* use any address "because the certificate protects them". CRY-026 asks that a
   card can never make Holm contact another address, and the relay is a fixed host. Both hold here: a card is accepted as
   the relay only when its host is `relay.holmnotch.ch` on port 443; any other host goes through the rule for own inbox
   servers (step 3).
2. Architecture 8.3 writes the entry as `dial(host, kind)`. Here the caller names the service and the table fixes the
   kind, so that no caller can pick a weaker rule.
3. Architecture 13 point 5 drops web covers through a proxy on Linux. The same reasoning applies to Focumon pictures,
   a user's own inbox server (`FriendsServer`) and ntfy.sh. This document treats them all alike (kind *named*, step 4);
   the planner confirms that this is the intended reach of point 5. Until then it is built as written here, because the
   address rule of CRY-026 cannot be kept through a proxy.
4. Architecture 8.2 point 4 says a development build does not contain the live address. `ci.md` (step B1) asks for a
   refusal instead; this document does the refusal (step 1), because the table is one constant in every build.

## Purpose

Every connection Holm opens to another computer goes through one place, the dialler. It finds the system proxy, checks
the address against the kind of host, opens the connection and checks the server's certificate against the system's
trust store. The user has updates, chat and the account also in company networks, and no card, song or picture can make
Holm contact an address the user did not choose.

## Features

| ID | Explained in |
| --- | --- |
| CRY-026 | *Steps* 3 and 4 (inbox servers, named hosts, public addresses) |
| SRV-032 | *State* (the table of services) and *Steps* 1 (a host outside the table is refused); *Tests* T1 to T3 |
| UPD-032 | *Steps* 2 and 5 (system proxy, private proxy and private address allowed for GitHub, certificate check) |

## State

**The table of services** is a constant in `holm-net`, built from the *Network inventory* of the servers chapter. It
covers every TCP connection Holm opens. The UDP search for nearby Holms and the two listening sockets (phone link,
Focumon extension) open no outgoing connection and have no row.

| Service | Host | Port | Transport | Kind | Refused with `SwitchedOff` when |
| --- | --- | --- | --- | --- | --- |
| `Relay` | `relay.holmnotch.ch` | 443 | TLS | *fixed* | `AirDrop` (Beam) is off |
| `OwnInbox` | host of `FriendsServer` | 443 | TLS | *named* | `AirDrop` off |
| `Ntfy` | `ntfy.sh` | 443 | TLS | *named* | `AirDrop` or `AllowLegacyNtfy` off |
| `Transit` | `transit.magic-wormhole.io` | 4001 | plain | *fixed*, public only, never a proxy | `AirDrop` off |
| `OwnTransit` | host of the setting `Relay` | port of `Relay` | plain | *addresses only*, never a proxy | `AirDrop` off |
| `Account` | `identitytoolkit.googleapis.com`, `securetoken.googleapis.com`, `firestore.googleapis.com` | 443 | TLS | *fixed* | never |
| `UpdateCheck` | `api.github.com` | 443 | TLS | *fixed* | never |
| `UpdateDownload` | `github.com`, `githubusercontent.com`, `*.githubusercontent.com` | 443 | TLS | *fixed* | never |
| `Copilot` | `api.github.com` | 443 | TLS | *fixed* | `AiUsage` off |
| `Cursor` | `api2.cursor.sh`, `cursor.com` | 443 | TLS | *fixed* | `AiUsage` off |
| `Anthropic` | `api.anthropic.com` | 443 | TLS | *fixed*, public only | `AiUsage` off |
| `Weather` | `geocoding-api.open-meteo.com`, `api.open-meteo.com` | 443 | TLS | *fixed* | `Weather` off |
| `GifSearch` | `api.giphy.com` | 443 | TLS | *fixed* | `AirDrop` off |
| `GifPicture` | `media.giphy.com`, `media0` to `media4.giphy.com`, `i.giphy.com`, `media.tenor.com`, `media1.tenor.com`, `media2.tenor.com`, `c.tenor.com` | 443 | TLS | *fixed*, public only | `AirDrop` off |
| `Lyrics` | `lrclib.net` | 443 | TLS | *fixed* | `Lyrics` off |
| `SpeedTest` | `speed.cloudflare.com` | 443 | TLS | *fixed* | never |
| `Cover` (Linux) | any host the music player names | any | TLS | *named* | `MediaControls` off |
| `FocumonPicture` | `focumon.com`, `*.focumon.com` | 443 | TLS | *named* | `Focumon` off |
| `Nearby` | address of a nearby Holm | its announced port | plain | *local* | `AirDrop` off |
| `Antigravity` | `127.0.0.1` | from the descriptor | plain | *local* | `AiUsage` off |

"Never" means no switch in the dialler: the request follows a click or a sign-in, or the owning area does the holding
back. This is so for the update check: its switch `CheckForUpdatesAutomatically` stops only the timer of `update.md`; a
check by hand and the download work with it off. Handy has no row: Holm opens its page in the browser (question 21).

*Public only* means: without a proxy, every address of the name must be public (*Limits*). These hosts are named by
others or by a feature rule (SET-025, AI-005, CHT-023, `formats-channel.md` 5.1), on the first request and on every
redirect. Through a proxy they are allowed, because the name itself is fixed.

The `OwnInbox` row is empty (`NotListed`) when `FriendsServer` is unset, fails the server check of
`formats-identity.md` 6.4 or counts as not set by `formats-relay.md` 7.1; its host is read as step 3 reads a card's.
A `Nearby` or `Antigravity` target is an IP address, never a name (else `NotLocal`).

Host and port of `OwnTransit` are read from `Relay` by `formats-channel.md` 5.1 step 1; a value that reads as none leaves
the row empty.

The rows `Transit`, `OwnTransit` and `Nearby` set TCP keep-alive with 60 s on the connection.

**Per program run** (lost at the end): the settings below and the proxy answers, kept 5 minutes per host and port. The
dialler keeps no connection pool; reuse of an open connection belongs to the caller (the relay socket, and for the
account client the `request` function below).

**On disk:** nothing. `storage.md` owns the settings.

## Inputs and outputs

The dialler is a value in `holm-net`, shared by the threads that open connections (relay thread, jobs, session threads,
nearby). It is not part of the core and it blocks. Its one entry is
`dial(service, target, deadline, cancel) -> Result<Connection, DialError>`, where `target` is `Host { host, port }` or, for an inbox,
the server text of a card, `Inbox(text)`, `deadline` is an
optional moment (a caller with a shorter total limit, such as LRCLIB's 8 s, gives it; reaching it is `Timeout`; it can
only shorten the limits of *Limits*, never extend them), and
`cancel` is a flag another thread can set. The caller of an inbox passes any of `Relay`, `OwnInbox` or `Ntfy`; step 3 picks
the row. A port that is not the port of the row is `NotListed`, so an `http` address (port 80) is refused.

Every name lookup, TCP connect, `CONNECT` exchange, TLS handshake and proxy question runs on a helper thread; `dial`
waits for its answer, looking at `cancel` and the time limits at least every 100 ms, and a late answer is dropped. So
`cancel` and the limits work also while a system call hangs. Nothing polls when no `dial` is running.

A `DialError` is one of the codes of *When something goes wrong*. `Connect` and `NoAddress` also carry the
`std::io::ErrorKind` of the failed lookup, connect or handshake, and `Timeout` counts as `TimedOut`, for the reason text
of `storage.md` S10.

The program builds the dialler with these parts, so `holm-net` needs no edge to `holm-platform`. `ProxyAnswer` and the
adapter entry are types of `holm-net`; the program converts what the backend returns. The backend's `ProxyAnswer` has
the same shape: `Direct`, or `Proxies` holding a list of `{ host, port, user: Option, password: Option }`:

| Part | Type | Meaning |
| --- | --- | --- |
| `proxy` | `Fn(url) -> ProxyAnswer` | blocking; calls the backend trait `Proxy` (architecture 6.1) |
| `interfaces` | `Fn() -> Vec<(address, mask)>` | the adapters of this computer (`crates.md`) |
| `wire` | name lookup and TCP connect | the system's; tests give a recording fake |
| `test roots` | extra trusted certificates | empty in the program; only a test in the source code can add one (no variable, file or setting reaches it) |
| `build` | `release` or `dev` | `ci.md` step B1 |
| `dev addresses` | at most one for each of `Relay`, `Ntfy`, `Account`, `Transit`, `Anthropic`, `Copilot`, `Cursor` | `http://host:port` or `https://host:port`, for `Transit` `host:port`; from `HOLM_DEV_RELAY`, `HOLM_DEV_NTFY`, `HOLM_DEV_ACCOUNT`, `HOLM_DEV_TRANSIT` (`storage.md` S2) or from a test; `dev` only. The one `Account` address stands for all three account hosts. The addresses for `Anthropic`, `Copilot` and `Cursor` come only from a test (no environment variable); the one `Cursor` address stands for both Cursor hosts. A target of one of these three services with a dev address connects to it, by the same rules as for `Relay` in step 1 of the connect steps |

| In | From | Meaning |
| --- | --- | --- |
| `dial` call | threads above | open one connection |
| `request` call | jobs of the program (account, update, AI usage) | one HTTP request through `dial`; see *`request`* below |
| effect `Net(NetSettings)` | core, at the start and when one of its members changes | `FriendsServer`, `Relay`, `AllowLegacyNtfy`, and the switches `AirDrop`, `AiUsage`, `Weather`, `Lyrics`, `MediaControls`, `Focumon`. The program converts it into the type of `holm-net` and applies it when it takes the effect from the list, before it hands on any later effect. Until the first one, every row with a switch gives `SwitchedOff` |
| `network_changed()` | program, when a backend sends `NetworkChanged`, `Adapters`, `Online` or `Resumed` | drop the proxy answers |

**`request`.** `request(service, method, url, headers, body, limits, cancel) -> Result<Response, RequestError>` is the
one HTTP function of `holm-net` (`crates.md` E1 rule 6). `url` is a full URL; its host and port are the target of the
`dial`, and the service is given by the caller, because a host such as `api.github.com` is in two rows. It is HTTPS, or
plain where the row is plain (`Antigravity`) or a dev address starts with `http://`. `limits` is `{ deadline, max answer
size }`; the values are the contract's of that service. `deadline` covers the `dial` and the whole answer. `Response`
is status, headers and body, in memory or written into a writer of the caller; a 3xx and any other status is a
`Response`, not an error. `RequestError` is `Dial(DialError)` (also `Cancelled` and `Timeout` after the connection is
open), `TooLarge` (the answer passes the size limit), `Broken(io::ErrorKind)` (the connection or the HTTP answer breaks
off or cannot be read) or `Writer(io::Error)` (the caller's writer failed). While `request` runs, it looks at `cancel` and
the deadline at least every 100 ms and shuts the socket through the `closer`, so a stalled read ends too. Only
`Account` (no switch) keeps an idle connection for its next request, dropped by `network_changed()`; every other
request makes its own `dial` and closes the connection afterwards, so a switched-off service is never reached over an old
connection.

| Out | To | Meaning |
| --- | --- | --- |
| `Connection` | caller | a byte stream (read, write, time limits), TLS or plain as the row says, with a `closer` that shuts the socket from any thread |
| `DialError` | caller | one of the codes in *When something goes wrong* |

The dialler sends no event: the caller puts the failure into its own answer and shows the text its feature already has
(UPD-001, CHT "Not sent", ACC errors). A `DialError` has no `HM-` code of its own: the caller takes the code of
`storage.md` S10 for what it was doing (the relay and the transit relay `HM-R01`, an inbox or another server `HM-I01`). HTTP uses `ureq` with a connector of our own that calls `dial`, with `ureq`'s own
proxy and redirect following switched off; each `ureq` agent belongs to one service. `ureq`'s automatic `User-Agent`, `Accept` and `Accept-Encoding` headers are switched off; a request carries only the headers its caller gives, plus `Host` and `Content-Length` (`formats-neighbours.md` 2.1). The WebSocket runs the `tungstenite` handshake on the `Connection`. Nothing
else in Holm opens a TCP connection. "Not through the guarded client" for Antigravity (`formats-neighbours.md` 2.1) means
no proxy, no cookies and no TLS: its HTTP exchange still runs on a `Connection` from `dial`.

## Steps

1. **Look up the row.** An `Inbox` target goes through step 3 first, which names the row, host and port. Then, in a
   `dev` build, a target whose service has a dev address and that names the live host and port or the dev address itself
   goes to the dev address (below) without the host and port check; a switched-off row still refuses it with
   `SwitchedOff`. For every other target a host or port
   that does not match the row of the named service is refused with `NotListed`, then a switched-off row with
   `SwitchedOff`. Hosts are compared in lower case with one trailing dot removed.
   In a `dev` build the hosts `relay.holmnotch.ch`, `ntfy.sh`, the three account hosts and `transit.magic-wormhole.io` are
   then refused with `LiveInDevBuild`, whichever service names them (`OwnTransit` too), before any lookup or proxy
   question. These are Holm's live services; the other hosts of the table (GitHub, GIPHY, Anthropic, weather and the
   like) are not, and a `dev` build reaches them. The dev address of `Relay`, `Ntfy`, `Account`,
   `Transit`, `Anthropic`, `Copilot` or `Cursor` is not refused. It must be this
   computer or its network (step 6 rules), is dialled like *local*, and is plain or TLS as its scheme says; TLS checks the
   certificate for the dev host. A `release` build has no such path.
2. **Ask for the proxy** (not for *local*, `Transit`, `OwnTransit`), for `https://host:port/`. The answer is `Direct` or
   an ordered list of HTTP proxies `{ host, port, optional user and password }`, reached without TLS and used with
   `CONNECT`. Entries of another kind (SOCKS, `https://`) are left out. A `DIRECT` entry of a script's answer means `Direct` when it
   is the first one and is left out after a proxy. An empty list after that is `ProxyRefused`;
   Holm never goes direct around a proxy it was told of for `https` addresses. A question not answered within 5 s (the dialler counts, not the
   backend) has told of none: this call goes `Direct` and the answer is not kept. The backends answer like this:
   - **Windows:** the user's WinHTTP proxy settings: automatic detection and configuration script for the address; if
     neither is set or both fail, the fixed proxy with its bypass list; else `Direct`. A fixed proxy text with no entry
     for `https` (only `http=` or `socks=`) names no proxy for these addresses and is `Direct`.
   - **Linux:** the first of `https_proxy`, `HTTPS_PROXY`, `all_proxy`, `ALL_PROXY` that is not empty and can be read
     decides and ends the search; form `[scheme://][user[:password]@]host[:port]`, anything from a `/` after the host
     ignored, port 80 if none, user and password percent-decoded. A value with no host or a port outside 1 to 65535 counts
     as not set; a scheme other than `http` is read and then left out as above.
     `no_proxy` or `NO_PROXY` is a comma list: `*` excludes everything; a name excludes itself and its subdomains (a
     leading dot is ignored); `name:port` only that port; address ranges are not understood. With no variable set, the
     manual proxy and exception list of GNOME or KDE is used; their automatic (script) modes count as `Direct`. Each entry
     of that list is read by the `no_proxy` rules above, a leading `*.` counting as a leading dot. With KDE's
     `ReversedException` set, the list names the only hosts that use the proxy.
3. **Inbox servers (CRY-026).** For `Inbox(text)`:
   1. trim white space, remove every trailing `/`, as `formats-identity.md` 6.3 step 7;
   2. apply the server check of `formats-identity.md` 6.4 (all its rules, the fork hosts included); in a `dev` build the
      `Relay` dev address is handed in as `dev_relay`;
   3. compare host and port, not text, in this order: `relay.holmnotch.ch` gives the row `Relay` (so `:443` written out
      is the relay too); `ntfy.sh` gives `Ntfy` if `AllowLegacyNtfy` is on and is else `Untrusted`, whatever
      `FriendsServer` says; the host and port of `FriendsServer`, read the same way, give `OwnInbox` (none when the row is
      empty, see *State*). The switch alone decides
      about ntfy.sh (CRY-026), also when `FriendsServer` names it, and also before the first relay connection. In a `dev` build the host and port of the `Relay` dev address
      give `Relay` too, with `http` allowed when that address says `http` (the `dev_relay` case of rule 2 in 6.4), so a card of the local
      test relay works.
   Anything else is `Untrusted`, and no request leaves the computer. `chat.md` calls this outcome `Blocked`. A card with
   no server or with ntfy.sh is reached on the relay; the sender passes the relay's address for it (`friends.md` S2, S6).
4. **Named hosts.** The host must be a DNS name with at least one dot, not `localhost` and not ending in `.local`,
   `.localhost`, `.lan`, `.internal`, `.home`, `.test` or `.invalid`; or a public IP address; else `PrivateAddress`.
   `OwnTransit` is checked by address only: the form of the
   host name is not checked (a name without a dot or ending in `.home` with a public address is allowed); every address
   must be public, else `PrivateAddress` (`formats-channel.md` 5.1). With a proxy in step 2:
   refuse with `ProxyNoCheck` (architecture 13 point 5). Else resolve once; no address is `NoAddress`; every address must
   be public (*Limits*), else `PrivateAddress`; then connect only to these addresses.
5. **Fixed hosts.** With a proxy: open TCP to the first proxy of the list (any address, also private or this computer),
   send `CONNECT host:port` (with Basic authentication if the answer has a user; a missing password is empty), require a 2xx answer. The request carries the headers `Host: host:port` and, with a user,
   `Proxy-Authorization`, no other; a reply head over 16 KiB counts as answering otherwise. The proxies share the time left as the addresses do below. A proxy that
   cannot be reached or answers otherwise leads to the next one; after the last, `ProxyRefused` if any of them answered,
   else `Connect` (or `Timeout`); a 407 ends
   at once with `ProxySignIn`. Without a proxy: resolve once and connect to any address the system gives; *public only*
   rows check all addresses first, as in step 4. `Transit` always takes the direct way (BEA-028); it is
   *public only*, the same as `OwnTransit`.
   **Connecting** tries the addresses one after another in the system's order, each with an equal share of the time left.
   The first TCP connection made is used: a failure of TLS on it ends the `dial`, without trying another address.
   For `Transit` and `OwnTransit`: IPv4 before IPv6, 5 s for each address and no limit for the whole dial; a lookup that
   hangs ends when the caller's wait sets `cancel` (`transfer.md` M3).
6. **Local.** Connect only to `127.0.0.1`, `::1`, `169.254/16`, `fe80::/10`, or an address inside the subnet of one of
   this computer's adapters, else `NotLocal`. Never through a proxy.
7. **TLS** (rows marked TLS). Start TLS with the host name as server name and check the certificate with
   `rustls-platform-verifier`, which uses the system's store and therefore the root certificates a company installs. A
   failed check is `Certificate`; there is no way to skip it. Any other failure of the handshake is `Connect`. Plain rows are `Transit`, `OwnTransit` and `Nearby`, whose
   protocols encrypt themselves, and `Antigravity`, which stays on this computer.
8. **Redirects** are the caller's: the dialler sees no HTTP status. Each target of a redirect is a new `dial` through
   steps 1 to 7; for GitHub the caller takes `UpdateCheck` for `api.github.com` and `UpdateDownload` for the other hosts.
   Callers allow the update check and download 5 (`formats-update.md` 2.3) and GIF pictures 3; anywhere else a 3xx is their failure.

There are no states with transitions here: every `dial` call runs these steps once and ends. A change of settings acts on
the next call; open connections are closed by their owners.

## When something goes wrong

| Step | Code | What fails | What the user sees | Kept | Tried again |
| --- | --- | --- | --- | --- | --- |
| 1 | `NotListed` | host or port not in the table | the feature's failure text | nothing | never |
| any | `Cancelled` | the caller set `cancel` | the caller's own cancel or retry | nothing | as the caller decides |
| 1 | `SwitchedOff` | feature switched off | nothing | nothing | when the switch is on |
| 1 | `LiveInDevBuild` | a `dev` build asks for a live service | as offline; a test fails | nothing | never |
| 3 | `Untrusted` | inbox server not trusted | chat: "Not sent" with that reason (CHT); the chat checks the card first (`friends.md` S2), so a relay job that gets it from `dial` has a fault (`relay.md`) | the message, unsent | never; the reason does not change by itself |
| 4 | `ProxyNoCheck` | named host through a proxy | the feature's empty state (no cover, no picture), or as offline | | by the caller's pace |
| 4, 5 | `NoAddress` | name gives no address | as offline; transit relay: a failed try (`formats-channel.md` 5.1) | | by the caller's pace |
| 4, 5 | `PrivateAddress` | a non-public address or name | as offline; transit relay, default or own: "this relay address is not allowed" (`transfer.md`) | | by the caller's pace; for `Transit` and `OwnTransit` never |
| 6 | `NotLocal` | address outside this network | as offline | | by the caller's pace |
| 4 to 7 | `Connect`, `Timeout` | refused or unreachable (also the proxy, or its name); limit of *Limits* over | the feature's offline text (UPD-001, relay reconnect, ACC) | | by the caller's pace |
| 5 | `ProxyRefused`, `ProxySignIn` | proxy says no, or wants a sign-in Holm cannot give (NTLM, Kerberos) | the feature's offline text | | by the caller's pace |
| 7 | `Certificate` | certificate not valid for the host | the feature's offline text; for the updater the check fails (UPD-032) | | by the caller's pace, never with a weaker check |

A dial never writes anything, so a crash between steps loses only the attempt. A connection cut by sleep ends as
`Connect` or `Timeout`. A network change or `Resumed` drops the proxy answers, because the proxy depends on the network.

## Limits

| What | Value | Why |
| --- | --- | --- |
| One `dial`: name lookup, TCP, `CONNECT`, TLS together, counted once the proxy answer is there; not for `Transit` and `OwnTransit`: 5 s for each address, every address in turn, lookup and connect bounded only by the wait of the use (`formats-channel.md` 5.1) | 15 s | as 2.10.1's guarded client |
| Transit, each address | 5 s | `transfer.md` M3 |
| Proxy answer kept | 5 minutes, dropped on network change | a configuration script is slow to run; networks change |
| Proxy question | 5 s, then `Direct` | a broken script must not stop Holm |
| Inbox server text | `formats-identity.md` 6.4 | CRY-026 |
| Request time limits and answer sizes | per service | `formats-relay.md` 3.2, 4.2 and 7.2, `formats-account.md` 4.1, `formats-update.md` 2.3, `formats-neighbours.md` 2.1, `formats-channel.md` |

**Public address.** IPv4 is refused in 0/8, 10/8, 100.64/10, 127/8, 169.254/16, 172.16/12,
192.0.0/24, 192.0.2/24, 192.168/16, 198.18/15, 198.51.100/24, 203.0.113/24 and 224/3 and above. IPv6 must lie in 2000::/3
and is refused in 2001:db8::/32, 2001::/32 and 2002::/16; an IPv4 address mapped into IPv6 is checked as IPv4.

## Windows and Linux

| | Windows | Linux |
| --- | --- | --- |
| Proxy source | WinHTTP settings (step 2) | environment, then GNOME or KDE manual settings (step 2) |
| Trust store | the Windows certificate store | the system bundle the verifier finds |
| Proxy sign-in with NTLM or Kerberos | not offered; `ProxySignIn` | not offered |
| `Cover` row | not used | used; empty behind a proxy (`ProxyNoCheck`) |

Nothing is hidden: every service works on both systems without a proxy. With a proxy that allows `CONNECT`, every *fixed*
service except the transit relay works.

## Tests

| Test | Proves |
| --- | --- |
| T1 | A test holds its own copy of the table's hosts and compares it with the constant; a second one searches the sources of all crates, without test code, and fails on a TCP connect (`TcpStream::connect` and `connect_timeout`, a `socket2` connect, the connect helpers of `ureq` and `tungstenite`) outside the dialler's module (listeners, UDP and Unix sockets do not count); a host outside the table gives `NotListed` (SRV-032, third line) |
| T2 | A test in the program crate runs the core with a simulated clock for one day of a fresh install, on a test data folder, and hands every effect with the target `Net` or `Job` to the code that carries it out in the program, all with one dialler: build `release`, proxy `Direct`, a recording `wire` that answers each lookup with a fixed public address without asking the system and refuses every connect. Only GitHub, Open-Meteo once a place is set, and on Linux a cover server are asked (SRV-032, first line) |
| T3 | Each switch off: `dial` for its rows gives `SwitchedOff`; with `CheckForUpdatesAutomatically` off the core starts no check by itself; the run of T2 with every switch of `NetSettings` off (`CheckForUpdatesAutomatically` stays on) records only GitHub (SRV-032, second line) |
| T4 | Card with `https://evil.example`: `Untrusted`, no lookup, no connect (CRY-026, first line); the relay written with `:443` is accepted |
| T5 | Own inbox server whose name resolves to `192.168.1.5`, `127.0.0.1`, `169.254.169.254`: `PrivateAddress`, no connect (CRY-026, second line); the same for a GIF picture host |
| T6 | Defaults, fresh install, build `release`, recording `wire`: no request to ntfy.sh (CRY-026, third line) |
| T7 | A proxy on `127.0.0.1` in CI, set as the system proxy, passes `api.github.com` to a local test double whose test root certificate is installed on the runner: check and download succeed (UPD-032, first line). Needs a real system per OS |
| T8 | The same double with a certificate for another name: `Certificate` (UPD-032, second line) |
| T9 | Proxy with Basic sign-in in CI: works; proxy that answers 407 with NTLM only: `ProxySignIn` |
| T10 | Address table: every range of *Limits*, one address inside and one just outside; local rule with a fake adapter list |
| T11 | `dev` build: each live host gives `LiveInDevBuild` with no lookup, also `Relay` set to `transit.magic-wormhole.io:4001`; with a dev address on loopback, passing the live name or the address connects there (SRV-028) |
| T12 | Proxy rules of step 2 for Linux from fixed environment values, `no_proxy` cases included; SOCKS only gives `ProxyRefused` |
| T13 | Fake `wire` whose lookup or connect never returns: `cancel` and each time limit end `dial`; the default transit relay resolving to a private address gives `PrivateAddress` |

T7 to T9 run on Windows and Linux runners; all others are pure tests. No test contacts a live service.

There is no dev address for `OwnInbox`. A test that needs a *named* service against a local server (`relay.md` T16,
`media.md` T27) uses a `wire` that answers the lookup with a public address and connects to the local server, with a test
root for TLS.

## Not in this document

- Request formats, headers, time limits and answer sizes: the `formats-*` contracts.
- Pacing and reconnecting of the relay: `relay.md`. Updater, checksum and signature: `update.md`.
- Which crates (`rustls`, `rustls-platform-verifier`, `ureq`): `crates.md`.
- The system calls with which a backend reads the proxy settings: the backend's choice; the rules are step 2.
- Proxies with Windows sign-in (NTLM, Kerberos) are left open: no maintained crate covers them, and whether 2.10.1 works
  there is not known (architecture risk 7). One tester in such a network decides it before the first public test version.
