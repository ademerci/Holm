# Dialler

Conflicts for the planner:

1. `events-and-effects.md` is not written yet. The event and effect names in *Inputs and outputs* are proposals of this
   document; that document settles the final names and moves them there.
2. Architecture 8.3 lets *fixed hosts* use any address "because the certificate protects them". CRY-026 asks that a
   card can never make Holm contact another address, and the relay is a fixed host. Both hold here: the relay is
   fixed only as the exact text `relay.holmnotch.ch`; a card naming any other server goes through the inbox rule (step 3).
3. The servers chapter says a redirect is followed only for GitHub downloads; `formats-neighbours.md` 2.1 also
   follows up to 3 redirects for GIF pictures and 5 for the Handy release. This document follows the contracts, because
   they describe 2.10.1 field by field; the servers chapter needs the same two exceptions.
4. Architecture 13 point 5 drops web covers through a proxy on Linux. The same reasoning applies to Focumon pictures,
   GIF pictures outside the fixed GIF list, and a user's own inbox server (`FriendsServer`). This document treats them
   all alike (kind *named*, step 4); the planner confirms that this is the intended reach of point 5.

## Purpose

Every connection Holm opens to another computer goes through one place, the dialler. It finds the system proxy, checks
the address against the kind of host, opens the connection and checks the server's certificate against the system's
trust store. The user has updates, chat and the account also in company networks, and no card, song or picture can make
Holm contact an address the user did not choose.

## Features

| ID | Explained in |
| --- | --- |
| CRY-026 | *Steps* 3 and 4 (inbox servers, named hosts, public addresses); *Limits* (list of trusted inbox servers) |
| SRV-032 | *State* (the table of services) and *Steps* 1 (a host outside the table is refused); *Tests* T1 to T3 |
| UPD-032 | *Steps* 2 and 5 (system proxy, private proxy and private address allowed for fixed hosts, certificate check) |

## State

**The table of services** is a constant in the code, built from the *Network inventory* of the servers chapter. Each
row: service name, host or host rule, port, transport, kind, owning feature and the switch that must be on. The kinds:

| Kind | Hosts | Address rule | Through a proxy |
| --- | --- | --- | --- |
| *fixed* | exact names written in the code: `relay.holmnotch.ch`, `identitytoolkit.googleapis.com`, `securetoken.googleapis.com`, `firestore.googleapis.com`, `api.github.com`, `github.com`, `githubusercontent.com` and `*.githubusercontent.com`, `api.anthropic.com`, `api2.cursor.sh`, `cursor.com`, `geocoding-api.open-meteo.com`, `api.open-meteo.com`, `api.giphy.com`, the GIF picture hosts of the inventory, `lrclib.net`, `speed.cloudflare.com`, `transit.magic-wormhole.io` (TCP 4001) | any address, also private | yes, except `transit.magic-wormhole.io`: never (BEA-028, "Holm uses no proxy for this connection") |
| *named* | a host somebody else or a file names: the user's own inbox server (`FriendsServer`), the user's own transfer server (setting `Relay`), the Linux cover address, the Focumon picture address on `focumon.com` or `*.focumon.com`, `ntfy.sh` with the hidden switch | resolve once, every address public, connect to exactly these | no (step 4) |
| *local* | nearby Holms, phone link, Focumon extension, Antigravity | only addresses of this computer or this network | never |

`ntfy.sh` is named, not fixed, because it is reached only through the hidden switch `AllowLegacyNtfy` (FRD-011) and
only as an inbox server.

**Per program run** (lost at the end): the proxy answer of the backend, kept 5 minutes per scheme and host (*Limits*);
nothing else. The dialler keeps no connection pool of its own; reuse of an open connection belongs to the caller
(the relay socket, the account client).

**On disk:** nothing. The settings `FriendsServer`, `Relay` and `AllowLegacyNtfy` are owned by `storage.md`; the dialler
reads them through the settings snapshot it is given.

## Inputs and outputs

The dialler is a library function in the network worker, not a part of the core. Its one entry:
`dial(target, kind) -> Result<Connection, DialError>`, where `target` is scheme, host and port.

| In | From | Meaning |
| --- | --- | --- |
| `dial` call | relay worker, account worker, update worker, web reader (`formats-neighbours.md` 2.1), transfer worker | open one connection |
| proxy answer | the backend trait `Proxy` (architecture 11) | `Direct`, or a list of `host:port` proxies, for one address |
| settings snapshot | core, effect `NetworkSettingsChanged` (proposal) | the three settings above and the switches of the table |

| Out | To | Meaning |
| --- | --- | --- |
| `Connection` | caller | a TLS stream (or a plain TCP stream for *local* and the transit relay, which encrypt themselves) |
| `DialError` | caller, then as event `NetFailed { service, error }` (proposal) to the core | one of the codes in *When something goes wrong* |

The callers turn a `DialError` into the text their feature already shows (UPD-001, CHT "Not sent", ACC errors); the
dialler shows nothing itself.

## Steps

1. **Look up the row.** The caller names the service; the dialler takes its row of the table. A host that matches no
   row is refused with `NotListed` before anything else. A row whose switch is off is refused with `SwitchedOff`.
   The host text is compared after lower case and one trailing dot removed.
2. **Ask for the proxy** (not for *local*). The backend answers for the full address: Windows asks the system's
   WinHTTP settings, including the configuration script and automatic detection; Linux reads the environment
   (`https_proxy`, `HTTPS_PROXY`, `all_proxy`, `no_proxy`) and then the desktop's proxy settings. The answer is kept
   5 minutes. An answer with a user name and password in it is used as given (Basic authentication on `CONNECT`).
3. **Inbox servers (CRY-026).** If the service is an inbox (notes), the server text must first pass, in this order:
   1. trimmed, one trailing `/` removed, at most 200 characters;
   2. absolute `https` address, no white space or control characters, no `@`, `?` or `#`, path empty or `/`, port 443;
   3. not a server of the known fork (the list is in `formats-relay.md`);
   4. equal (case ignored) to `https://relay.holmnotch.ch`, or to `FriendsServer`, or to `https://ntfy.sh` with the
      hidden switch on and only after the first relay connection.
   A card naming ntfy.sh or no server is sent to the relay (FRD-032). Any other text: `Untrusted`, and no request leaves
   the computer. Only the exact relay text is *fixed*; `FriendsServer` and ntfy.sh are *named*.
4. **Named hosts.** The host must be a DNS name with at least one dot and not end in `.local`, `.localhost`, `.lan`,
   `.internal`, `.home`, `.test` or `.invalid`; or an IP address. With a proxy in step 2: refuse with `ProxyNoCheck`
   (architecture 13 point 5), except for the GIF picture hosts, which are fixed. Without a proxy: resolve the name
   once; no address is `NoAddress`; every address must be public (*Limits*), else `PrivateAddress`; then connect only
   to these addresses, in the order the system gave, the first that answers wins.
5. **Fixed hosts.** The transit relay `transit.magic-wormhole.io` skips step 2 and is always dialled without a proxy (BEA-028). With a proxy: open TCP to the proxy (any address, also private or this computer), send
   `CONNECT host:port`, require a 2xx answer, else `ProxyRefused` (with 407: `ProxySignIn`). Without a proxy: resolve and
   connect to any address the system gives.
6. **Local.** Connect only to `127.0.0.1`, `::1`, or an address inside a network of this computer's own interfaces
   (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10). Never through a proxy.
7. **TLS** (not for *local* and the transit relay). Start TLS with the host name as server name and check the
   certificate with `rustls-platform-verifier`, which uses the system's store and therefore the root certificates a
   company installs. A failed check is `Certificate`; there is no way to skip it.
8. **Redirects** are the caller's: a redirect target is a new `dial` and goes through steps 1 to 7 again. Allowed only
   where the contract says so (GitHub downloads 5, GIF pictures 3, Handy 5); elsewhere a 3xx is `Redirect`.

There are no states with transitions here: every `dial` call runs these steps once and ends.

## When something goes wrong

| Step | Code | What fails | What the user sees | Kept | Tried again |
| --- | --- | --- | --- | --- | --- |
| 1 | `NotListed` | host not in the table | nothing; a test fails (SRV-032) | nothing | never |
| 1 | `SwitchedOff` | feature switched off | nothing | nothing | when the switch is on |
| 2 | `ProxyUnknown` | backend gives no answer in 5 s | treated as `Direct` | | next call |
| 3 | `Untrusted` | inbox server not trusted | chat: "Not sent" with that reason (CHT) | the message, unsent | never; the reason does not change by itself |
| 4 | `ProxyNoCheck` | named host through a proxy | the feature's empty state (no cover, no picture) | | next track or picture |
| 4 | `NoAddress`, `PrivateAddress` | name gives no or a non-public address | as `Offline` of the feature | | by the caller's own pace |
| 4, 5 | `Connect`, `Timeout` | no TCP connection in 15 s | the feature's offline text (UPD-001, relay reconnect, ACC) | | by the caller's pace |
| 5 | `ProxyRefused`, `ProxySignIn` | proxy says no, or wants a sign-in Holm cannot give (NTLM, Kerberos) | the feature's offline text | | by the caller's pace |
| 7 | `Certificate` | certificate not valid for the host | the feature's offline text; for the updater the check fails (UPD-032) | | by the caller's pace, never with a weaker check |
| 8 | `Redirect` | redirect where none is allowed, or too many | the feature's failure text | | by the caller's pace |

A dial never writes anything, so a crash or sleep between steps loses only the attempt. After sleep or a network change
the 5 minute proxy answers are dropped (event `NetworkChanged`, proposal), because the proxy often depends on the network.

## Limits

| What | Value | Why |
| --- | --- | --- |
| TCP connect | 15 s per `dial` | as 2.10.1's guarded client |
| Proxy answer kept | 5 minutes, dropped on network change | a configuration script is slow to run; networks change |
| Proxy question | 5 s, then `Direct` | a broken script must not stop Holm |
| Inbox server text | 200 characters, port 443, path `/` | CRY-026, `formats-relay.md` |
| Redirects | 5 GitHub, 3 GIF, 5 Handy, else 0 | `formats-update.md` 2.3, `formats-neighbours.md` 2.1 |
| Request time limits and answer sizes | per service | `formats-relay.md` 2.10, `formats-account.md` 4.1, `formats-update.md` 2.3, `formats-neighbours.md` 2.1, `formats-channel.md` |

**Public address** (for *named* hosts). IPv4 is refused in 0/8, 10/8, 100.64/10, 127/8, 169.254/16, 172.16/12,
192.0.0/24, 192.0.2/24, 192.168/16, 198.18/15, 198.51.100/24, 203.0.113/24 and 224/3 and above. IPv6 must lie in 2000::/3
and is refused in 2001:db8::/32, 2001::/32 and 2002::/16; an IPv4 address mapped into IPv6 is checked as IPv4.

## Windows and Linux

| | Windows | Linux |
| --- | --- | --- |
| Proxy source | WinHTTP settings: fixed proxy, configuration script, automatic detection | environment, then the desktop's settings (GNOME, KDE) |
| Trust store | the Windows certificate store | the system bundle the verifier finds |
| Proxy sign-in with NTLM or Kerberos | not offered; `ProxySignIn` | not offered |
| Named hosts through a proxy | `ProxyNoCheck` | `ProxyNoCheck`; this is why Linux covers stay empty behind a proxy |

Nothing is hidden: every service works on both systems without a proxy, and with a proxy that allows `CONNECT`.

## Tests

| Test | Proves |
| --- | --- |
| T1 | A unit test walks every outgoing call of the code base through `dial` and compares the host set with the table; a host added without a row fails (SRV-032, third line) |
| T2 | With a recording fake network, a fresh install for one simulated day asks only GitHub, Open-Meteo once a place is set, and the local search (SRV-032, first line) |
| T3 | Each switch of the table off: its host is never asked (SRV-032, second line) |
| T4 | Card with `https://evil.example`: `Untrusted`, zero packets (CRY-026, first line) |
| T5 | Own server whose name resolves to `192.168.1.5`, `127.0.0.1`, `169.254.169.254`: `PrivateAddress`, no connection (CRY-026, second line) |
| T6 | Defaults, fresh install: no request to ntfy.sh (CRY-026, third line) |
| T7 | A proxy on `127.0.0.1` in CI that passes `api.github.com` to a local test double with a test root certificate installed: check and download succeed (UPD-032, first line). Needs a real system per OS |
| T8 | The same double with a certificate for another name: `Certificate` (UPD-032, second line) |
| T9 | Proxy with Basic sign-in in CI: works; proxy that answers 407 with NTLM only: `ProxySignIn` |
| T10 | Address table: every range of *Limits*, one address inside and one just outside |

T7 to T9 run on Windows and Linux runners; all others are pure tests. No test contacts a live service.

## Not in this document

- Request formats, headers, time limits and answer sizes: the `formats-*` contracts.
- Pacing and reconnecting of the relay: `relay.md`. Updater, checksum and signature: `update.md`.
- Which crates (`rustls`, `rustls-platform-verifier`, `ureq`): `crates.md`.
- The backend calls behind `Proxy`: `platform-windows.md`, `platform-linux.md`.
- Proxies with Windows sign-in (NTLM, Kerberos) are left open: no maintained crate covers them, and whether 2.10.1 works
  there is not known (architecture risk 7). One tester in such a network decides it before the first public test version.
