# Security Policy

## Supported versions
Only the latest release of Holm gets security fixes.
Please update to the latest version before you report a problem.

## Report a vulnerability
Do not open a public issue for a security problem.
Report it privately using one of these channels:

- Email: `djordje.mojsilovic@avtoris.studio`
- GitHub Private Vulnerability Reporting: use the **Security → Advisories → Report a vulnerability** flow on this repository
- Machine-readable policy: `https://relay.holmnotch.ch/.well-known/security.txt`

Please include:
- the Holm version and operating system (Windows or Linux, including version/desktop environment)
- the component affected (desktop app, relay server, website, or sync rules)
- the steps to repeat the problem
- the impact you see
- a proof of concept, if you have one

## What to expect
- We confirm that we got your report within 14 days.
- We tell you our plan within 25 days.
- We fix confirmed problems as fast as we can.
- We credit you in the release notes, if you want.

## Scope
In scope:
- friend codes, invite codes, and friend requests
- Beam file transfer (direct, code-based, QR code, Nearby LAN, and PhoneShare)
- end-to-end encryption of notes, 1:1 chats, group chats, screen streaming, and video calls
- the Holm relay server (`relay.holmnotch.ch`) and its Security System (Sentinel / TTC / Watch)
- Account Sync encryption and Firebase Firestore security rules
- the auto-updater and local dictation/OS integrations
- the handling of untrusted data from peers and third-party services

Out of scope:
- problems inside third-party services themselves (e.g. Cloudflare, Firebase, GIPHY, GitHub)
- attacks that already require full administrative/user-account control of the victim's PC
- social engineering or denial-of-service flooding against live production infrastructure

## Safe harbor
We will not act against you if you test in good faith,
test only your own installation (or local `wrangler dev` instance of the relay),
do not access or disrupt data of other people, and report the problem to us privately.
