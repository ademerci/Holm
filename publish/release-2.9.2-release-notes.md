Holm 2.9.2 — Chausey is a comprehensive security hardening release across the relay Security System (Sentinel, TTC and Watch), peer-to-peer sharing (PeerGuard), Windows and Linux clients, updater, Firebase rules and holmnotch.ch.

## Download

| File | How to run |
| --- | --- |
| **Holm-2.9.2-win-x64.zip** | Unzip and run `Holm.exe`. Holm’s updater also uses this file. |
| **Holm.exe** | Run the self-contained app directly. |
| **Holm-2.9.2-linux-x64.tar.gz** | Unpack and run `./Holm`. |

Requires Windows 10 (2004 or newer) or Windows 11, x64, or Linux x64 with X11 (Wayland through XWayland). No .NET installation is required.

Holm is unsigned. Windows SmartScreen may warn on first launch, and Smart App Control may block unsigned apps.

### Security

- **Relay, Sentinel and Watch hardening.** The relay normalizes IPv6 `/64` addresses and bounds rate, topic and seen-client caches with LRU eviction. Sentinel reserves high-severity ledger capacity, clusters non-Holm TLS fingerprints, separates decoys strictly onto `TTC_KEY`, routes hard traps through shadow responses, and runs paginated chain verification in Watch. Inboxes enforce v2 ownership reclaim, per-sender ring-buffer fairness, flood detection, and distinct unbound vs bad-token checks; Watch uses session tokens with canonical constant-time HMAC checks and single-use WebSocket tickets; and `/.well-known/security.txt` is now served.
- **P2P sharing, PeerGuard, crypto, streams and LAN.** Added PeerGuard per-peer and stranger rate limits, offer spacing, decline backoff, escalating auto-quarantine and persistent blocked keys with chat blocking, safety-number pinning and name-collision warnings. Isolated unauthenticated transport deduplication from persistent replay history with per-sender fairness and debounced saves, disabled legacy unauthenticated ntfy fallback by default, canonicalized P-256 keys, restricted inbox servers to trusted HTTPS on port 443, made `SecureChannel` fail closed with counter caps, added `RelayLink` public-IP checks, bounded stream and call frame decoding, added magic-byte and symlink inspection to Beam, and hardened nearby, phone-share, file-transfer, folder-pack, group-chat and own-device handling.
- **Client, platform, updater, media and account hardening.** Hardened OS shell, URI and AppId launching across Windows and Linux, expanded dangerous received-file checks (42 extensions plus extensionless, symlink and magic-byte inspection), moved temp files into private directories and bounded badge and logo caches. The updater and Handy bridge enforce manual HTTPS:443 GitHub redirect validation, Authenticode signature verification, link re-checks and PowerShell TOCTOU guards. Firebase document paths reject percent-encoded traversal, profile pictures enforce JPEG/WebP dimension caps, `FriendsSync` validates topics and canonical P-256 keys, and GIF/Focumon decoders, Linux platform helpers, design imports and Settings lock backoff are hardened.
- **Firebase and website hardening.** Tightened Firestore security rules on `users/{uid}` and sync sections with exact per-section size caps, strict single-field base64url ciphertext validation, no collection listing and vault overwrite protection. Hardened `holmnotch.ch` security headers (HSTS, `Permissions-Policy`, COOP, CORP, `object-src 'none'`, `upgrade-insecure-requests`), replaced `innerHTML` release rendering with pure DOM construction, locked down official release URLs and pagination, and hardened the website dev server and build scripts against path and symlink traversal.
