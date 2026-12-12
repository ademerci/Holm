// TTC (Track, Trap, Catch): the rules in Node, then the whole thing against a local wrangler dev, the way a scanner,
// a prober, a real Holm and the admin meet it. `npm test` in relay/.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHmac } from "node:crypto";
import http from "node:http";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  BLOOM_BITS, GENESIS, SIGNALS, TRAP_SCORE, blockText, bloomAdd, bloomHas, cleanName, decay, escalate, isBait,
  networkKind, pointsFor, rawPathnameOf, robotsTxt, securityTxt, hasBrowserMarks, sha256Hex, signalFor, uaClass, verifyChain,
} from "../src/ttc-rules.js";
import { P256_SPKI_PREFIX, inboxFor } from "../src/notes.js";

// ───────────── Rules ─────────────

test("bait catches scanners, pre-normalization traversal, double slashes, percent encoding, and /.well-known abuse", () => {
  for (const p of ["/.env", "/.git/config", "/wp-login.php", "/wp-admin/", "//wp-admin/", "//graphql", "//backup/",
                   "//internal/keys", "/%77p-admin", "/phpmyadmin/", "/cgi-bin/luci", "/actuator/health",
                   "/backup/", "/internal/keys", "/x/../../etc/passwd", "/%2e%2e/etc", "/config.json", "/index.php",
                   "/db.sql", "/.aws/credentials", "/.well-known/.env", "/.well-known/shell.php", "/.well-known/../../etc/passwd",
                   "/etc/passwd", "/package.json", "/wrangler.toml"]) {
    assert.ok(isBait(p), p);
  }
  // Pre-normalization traversal check catches ".." even after WHATWG URL.pathname collapses it to "/etc/passwd" or "/wnf-...".
  const raw = rawPathnameOf("https://relay.holmnotch.ch/a/../b/../../foo?q=1");
  assert.equal(raw, "/a/../b/../../foo");
  assert.ok(isBait("/foo", raw), "pre-normalization traversal caught via rawPathnameOf");
  assert.ok(isBait("/wnf-abcdefghijklmnopqrstuvwxyz", rawPathnameOf("https://relay.holmnotch.ch/x/../wnf-abcdefghijklmnopqrstuvwxyz")), "collapsed inbox traversal still caught via rawPathnameOf");

  for (const p of ["/", "/favicon.ico", "/robots.txt", "/.well-known/security.txt", "/admin", "/admin/stats", "/admin/ttc",
                   "/wnf-abcdefghijklmnopqrstuvwxyz", "/wnf-abcdefghijklmnopqrstuvwxyz/ws", "/holm-inv-abcdefghijklmnopqrst/json"]) {
    assert.ok(!isBait(p), p);
  }
});

test("robots.txt names decoys only when TTC_KEY decoy is provided, and security.txt is valid RFC 9116", () => {
  const txt = robotsTxt("wnf-decoy");
  assert.match(txt, /Disallow: \/wnf-decoy\//);
  assert.match(txt, /Disallow: \/backup\//);
  assert.ok(isBait("/backup/") && isBait("/internal/"));

  // Without TTC_KEY, decoy is null so no ADMIN_KEY-derived decoy is emitted.
  const withoutDecoy = robotsTxt(null);
  assert.ok(!/Disallow: \/wnf-/.test(withoutDecoy), "no decoy inbox emitted when TTC_KEY is unset");
  assert.match(withoutDecoy, /Disallow: \/backup\//);
  assert.match(securityTxt(), /Contact: mailto:/);
});

test("statuses become signals, distinguishing missing token (unauth) from wrong token (bad_token) and inbox_flood", () => {
  const s = (o) => signalFor({ method: "GET", path: "/x", topic: "", ...o });
  assert.equal(s({ status: 200 }), null);
  assert.equal(s({ status: 404 }), "stray");
  assert.equal(s({ status: 404, path: "/favicon.ico" }), null);
  assert.equal(s({ status: 404, path: "/.well-known/security.txt" }), null);
  assert.equal(s({ status: 404, path: "/.well-known/anything-else" }), "stray");
  assert.equal(s({ status: 401, topic: "wnf-a" }), "unauth");
  assert.equal(s({ status: 401, topic: "wnf-a", reason: "bad_token" }), "bad_token");
  assert.equal(s({ status: 403, topic: "wnf-a" }), "foreign");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "POST" }), "forged");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "POST", reason: "long" }), "long");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "GET" }), "method");
  assert.equal(s({ status: 413, topic: "wnf-a" }), "oversize");
  assert.equal(s({ status: 429, topic: "wnf-a" }), "flood");
  assert.equal(s({ status: 429, topic: "wnf-a", reason: "inbox_flood" }), "inbox_flood");
});

test("points: hard traps at once, caps and distinct subjects keep real Holms out, bad_token & inbox_flood can trap", () => {
  assert.equal(pointsFor("bait"), TRAP_SCORE);
  assert.equal(pointsFor("unauth", { seen: true }), 0, "an old Holm reading its own inbox without a token counts once a day");
  assert.equal(pointsFor("unauth", { points: 8 }), 1, "capped");
  assert.equal(pointsFor("bad_token", { seen: true }), 35, "wrong read token is not capped per inbox");
  assert.equal(pointsFor("inbox_flood"), 35);
  assert.equal(pointsFor("flood", { points: 40 }), 0);
  assert.equal(pointsFor("probe"), 30);
  assert.equal(escalate("unauth", 0), "unauth");
  assert.equal(escalate("unauth", 1), "probe", "a token tried on a second inbox");
  for (const [name, rule] of Object.entries(SIGNALS)) if (!rule.hard && rule.cap != null) assert.ok(rule.cap < TRAP_SCORE, `${name} alone never traps`);
});

test("points fade by half a day", () => {
  assert.equal(decay(80, 0, 86_400), 40);
  assert.equal(decay(80, 100, 100), 80);
});

test("user agents require exact Holm-Friends/<ver> pattern for holm class", () => {
  assert.equal(uaClass("Holm-Friends/1"), "holm");
  assert.equal(uaClass("Holm-Friends/2.9.2"), "holm");
  assert.equal(uaClass("Holm-Friends/evil"), "other", "malformed Holm-Friends UA is NOT holm");
  assert.equal(uaClass("curl/8.5.0"), "cli");
  assert.equal(uaClass("python-requests/2.31"), "python");
  assert.equal(uaClass("Mozilla/5.0 (Windows NT 10.0) Chrome/120"), "browser");
  assert.equal(uaClass("HolyNotch/2.5"), "fork");
  assert.equal(uaClass(""), "none");
});

test("networks that rent out machines are told from the ones people live on, and place names keep their letters", () => {
  for (const org of ["DigitalOcean, LLC", "Hetzner Online GmbH", "Amazon.com, Inc.", "OVH SAS", "Google LLC", "Censys, Inc.", "Contabo GmbH"]) assert.equal(networkKind(org), "hosting", org);
  for (const org of ["Deutsche Telekom AG", "Swisscom (Schweiz) AG", "Colombia Movil", "Rostelecom", "Comcast Cable Communications, LLC"]) assert.equal(networkKind(org), "isp", org);
  assert.equal(networkKind(""), "");
  assert.equal(cleanName("Zürich"), "Zürich");
  assert.equal(cleanName("São Paulo\u0000‮<b>"), "São Paulob");
  assert.equal(cleanName(null), "");
});

test("the Bloom filter never misses a trapped client and rarely names an innocent one", () => {
  const bits = new Uint8Array(BLOOM_BITS / 8);
  const hex = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), (b) => b.toString(16).padStart(2, "0")).join("");
  const trapped = Array.from({ length: 20_000 }, hex);
  for (const t of trapped) bloomAdd(bits, t);
  assert.ok(trapped.every((t) => bloomHas(bits, t)));
  let wrong = 0;
  for (let i = 0; i < 20_000; i++) if (bloomHas(bits, hex())) wrong++;
  assert.ok(wrong < 20, `${wrong} of 20,000 innocent clients would need one more check`);
});

test("the ledger's chain shows a changed or missing row", async () => {
  const rows = [];
  let prev = GENESIS;
  for (let seq = 1; seq <= 5; seq++) {
    const row = { seq, time: 1_700_000_000 + seq, tag: "a".repeat(24), signal: "bait", points: 100, score: 100, verdict: "trap", detail: `GET /.env ${seq}` };
    const hash = await sha256Hex(blockText(row, prev));
    rows.push({ ...row, prev, hash });
    prev = hash;
  }
  assert.deepEqual(await verifyChain(rows), { ok: true, checked: 5, brokenAt: null });
  assert.equal((await verifyChain([...rows.slice(0, 2), ...rows.slice(3)])).brokenAt, 4, "a removed row");
  const changed = rows.map((r) => ({ ...r }));
  changed[2].detail = "nothing to see";
  assert.equal((await verifyChain(changed)).brokenAt, 3, "a changed row");
  assert.equal((await verifyChain(rows.slice(2), rows[1].hash)).ok, true, "checkable from an anchor after old rows went");
});

// ───────────── The relay, locally ─────────────

const PORT = 8798;
const BASE = `http://127.0.0.1:${PORT}`;
const KEY = "ttc-admin-key";
const TTC_KEY = "ttc-dedicated-secret-key";
const HOLM = { "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2" };
const letters = "abcdefghijklmnopqrstuvwxyz234567";
const inbox = () => "wnf-" + Array.from(crypto.getRandomValues(new Uint8Array(26)), (b) => letters[b & 31]).join("");
const invite = () => "holm-inv-" + Array.from(crypto.getRandomValues(new Uint8Array(20)), (b) => letters[b & 31]).join("");
const FAKE_P256_SPKI = P256_SPKI_PREFIX + "A".repeat(86);
const note = (body = "B".repeat(60)) => `wnf1 ${FAKE_P256_SPKI} ${body}`;
const TOKEN = "t".repeat(43);
const net = () => `10.${77}.${Math.floor(Math.random() * 250)}.${Math.floor(Math.random() * 250)}`;
/** The tag TTC gives a normalized address and family (matches sentinel.js keyMaterial("ttc:" + TTC_KEY)). */
const tagOf = (family, ip) => createHmac("sha256", `ttc:${TTC_KEY}`).update(`client|${family}|${ip}`).digest("hex").slice(0, 24);
let dev;

const post = (t, text, ip, headers = HOLM) => fetch(`${BASE}/${t}`, { method: "POST", body: text, headers: { ...headers, "cf-connecting-ip": ip } });
const poll = async (t, ip, token = TOKEN) => (await (await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM, "x-holm-read-token": token, "cf-connecting-ip": ip } })).text())
  .split("\n").filter(Boolean).map((l) => JSON.parse(l));
const data = async (ip = net()) => {
  const r = await fetch(`${BASE}/admin/ttc/data`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": ip } });
  assert.equal(r.status, 200);
  return r.json();
};
const settle = () => new Promise((r) => setTimeout(r, 350));
const isTrapped = (d, tag) => d.trapped.some((c) => c.tag === tag);

let state;
async function startDev(extraVars = `--var TTC_KEY:${TTC_KEY}`, tarpitMs = 0) {
  dev = spawn(`npx wrangler dev --port ${PORT} --ip 127.0.0.1 --show-interactive-dev-session=false --persist-to "${state}" --var ADMIN_KEY:${KEY} ${extraVars} --var TTC_SEND_EVERY:0 --var TTC_TARPIT_MS:${tarpitMs} --var TTC_MAP_EVERY:0`,
              { cwd: fileURLToPath(new URL("..", import.meta.url)), shell: true, stdio: ["ignore", "pipe", "pipe"], detached: process.platform !== "win32" });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("wrangler dev didn't start")), 60_000);
    const look = (d) => { if (/Ready on/.test(String(d))) { clearTimeout(timer); resolve(); } };
    dev.stdout.on("data", look);
    dev.stderr.on("data", look);
  });
}
function stopDev() {
  return new Promise((resolve) => {
    if (!dev || dev.exitCode != null || dev.signalCode != null) return resolve();
    dev.once("exit", () => setTimeout(resolve, 500));
    if (process.platform === "win32") spawn("taskkill", ["/pid", String(dev.pid), "/t", "/f"]);
    else process.kill(-dev.pid, "SIGTERM");
  });
}

before(async () => {
  state = mkdtempSync(join(tmpdir(), "holm-ttc-"));
  await startDev();
});

after(() => stopDev());

test("single-inbox wrong read-token brute force traps in 3 attempts via bad_token, while legacy v1 empty-inbox reconnects stay unauth", async () => {
  const ownerTok = "q".repeat(43);
  const t = await inboxFor(ownerTok);
  await post(t, note("T".repeat(40)), net());
  assert.equal((await poll(t, net(), ownerTok)).length, 1);

  const attackerIp = net();
  for (let i = 0; i < 3; i++) {
    const r = await fetch(`${BASE}/${t}/json?poll=1&since=all`, {
      headers: { ...HOLM, "x-holm-read-token": `wrongtoken_${i}_${"x".repeat(30)}`, "cf-connecting-ip": attackerIp },
    });
    assert.equal(r.status, 401);
    assert.equal(r.headers.get("x-auth-reason"), null, "internal auth reason header never leaks to client");
    await settle();
  }
  const d = await data();
  const caught = d.trapped.find((c) => c.tag === tagOf("holm", attackerIp));
  assert.ok(caught, "3 wrong tokens on ONE inbox trapped the attacker");
  assert.equal(caught.reason, "score:bad_token");
  // Once trapped, subsequent guesses receive honeypot notes (200) instead of real inbox data.
  const honey = await poll(t, attackerIp, `wrongtoken_4_${"x".repeat(30)}`);
  assert.ok(honey.length >= 2 && !honey.some((n) => n.message === note("T".repeat(40))));

  // Legacy v1 Holm user (1.18-2.4.1) reconnecting with their v1 token to their own empty/expired inbox is NEVER auto-trapped.
  const legacyIp = net();
  const legacyTopic = inbox(); // not derived from legacyTok, empty DO (e.g. after 30d idle expiry)
  const legacyTok = "L".repeat(43);
  for (let i = 0; i < 6; i++) {
    const r = await fetch(`${BASE}/${legacyTopic}/json?poll=1&since=all`, {
      headers: { ...HOLM, "x-holm-read-token": legacyTok, "cf-connecting-ip": legacyIp },
    });
    assert.equal(r.status, 401);
    assert.equal(r.headers.get("x-auth-reason"), null);
    await settle();
  }
  const dLegacy = await data();
  assert.ok(!isTrapped(dLegacy, tagOf("holm", legacyIp)), "legacy v1 empty-inbox reconnect is never trapped");
  assert.ok((dLegacy.watch.find((c) => c.tag === tagOf("holm", legacyIp))?.score ?? 0) <= 9, "scored only as distinct unauth");
});

test("raw unnormalized path traversal (.. before URL collapse) traps via shadow without touching real Inbox DO", async () => {
  const sendRaw = (rawPath, ip, method = "GET", body = null, headers = { "user-agent": "curl/8.5.0" }) => new Promise((resolve, reject) => {
    const req = http.request({
      host: "127.0.0.1", port: PORT, path: rawPath, method,
      headers: { ...headers, "cf-connecting-ip": ip, ...(body ? { "content-length": String(Buffer.byteLength(body)) } : {}) },
    }, (res) => {
      res.resume();
      res.on("end", () => resolve(res.statusCode));
    });
    req.on("error", reject);
    if (body) req.write(body);
    req.end();
  });
  const ip1 = net(), ip2 = net(), ip3 = net(), ip4 = net();
  assert.equal(await sendRaw("/x/../../etc/passwd", ip1), 404);
  assert.equal(await sendRaw("//wp-admin/", ip2), 404);

  // Critical regression: hard traps (encoded traversal bait and fork marker) MUST route through shadow() and NEVER touch real Inbox DO.
  const victimTok = "p".repeat(43);
  const victim = await inboxFor(victimTok);
  // Note: Miniflare's local HTTP proxy normalizes raw ".."/"%2e%2e" before the Worker sees request.url, while double-encoded
  // "%252e%252e" reaches the Worker verbatim (raw ".." is unit-tested via rawPathnameOf + isBait above).
  assert.equal(await sendRaw(`/x/%252e%252e/${victim}`, ip3, "POST", note("E".repeat(40)), HOLM), 404);
  assert.equal(await sendRaw(`/${victim}`, ip4, "POST", note("F".repeat(40)), { ...HOLM, origin: "https://holynotch.62-83-85-236.sslip.io" }), 403);
  await settle();
  const d = await data();
  assert.equal(d.trapped.find((c) => c.tag === tagOf("other", ip1))?.reason, "bait");
  assert.equal(d.trapped.find((c) => c.tag === tagOf("other", ip2))?.reason, "bait");
  assert.equal(d.trapped.find((c) => c.tag === tagOf("holm", ip3))?.reason, "bait");
  assert.equal(d.trapped.find((c) => c.tag === tagOf("holm", ip4))?.reason, "fork");
  assert.deepEqual(await poll(victim, net(), victimTok), [], "hard traps NEVER delivered notes to real victim inbox");
});

test("a scanner walks into bait unnoticed, benign Holm behind same IP is untouched, but anomalous Holm escalates cross-family", async () => {
  const ip = net();
  const scanner = { "user-agent": "curl/8.5.0" };
  const bait = await fetch(`${BASE}/.env`, { headers: { ...scanner, "cf-connecting-ip": ip } });
  assert.equal(bait.status, 404, "the same answer as before: no sign of a trap");
  assert.equal((await bait.json()).error, "no such inbox");
  await settle();
  const d = await data();
  assert.ok(isTrapped(d, tagOf("other", ip)));
  assert.equal(d.trapped.find((c) => c.tag === tagOf("other", ip)).reason, "bait");

  // Benign Holm user behind the same IP (e.g. CGNAT/VPN) is untouched.
  const t = inbox();
  assert.equal((await post(t, note("H".repeat(40)), ip)).status, 200);
  assert.equal((await poll(t, net())).length, 1, "the Holm user's note arrived");
  assert.ok(!isTrapped(await data(), tagOf("holm", ip)));

  // If that trapped attacker switches UA to Holm-Friends/1 and sends an anomalous forged note, cross-family traps at once!
  assert.equal((await post(t, "not-a-note", ip)).status, 400);
  await settle();
  const d2 = await data();
  const xfam = d2.trapped.find((c) => c.tag === tagOf("holm", ip));
  assert.ok(xfam, "UA-switching attacker trapped on first anomalous Holm signal");
  assert.equal(xfam.reason, "cross_family");
});

test("IPv6 /64 rotation cannot evade traps: all interface IDs share one client tag", async () => {
  const prefix = "2001:db8:aaaa:bbbb";
  await fetch(`${BASE}/.env`, { headers: { "user-agent": "curl/8.5.0", "cf-connecting-ip": `${prefix}::1` } });
  await settle();
  const d = await data();
  assert.ok(isTrapped(d, tagOf("other", `${prefix}::/64`)));

  // Next request from a rotated interface ID in the same /64 gets trapped shadow handling (fake 200 on bait/decoy or shadow).
  const t = inbox();
  await fetch(`${BASE}/.env`, { headers: { ...HOLM, "cf-connecting-ip": `${prefix}::2` } });
  await settle();
  assert.ok(isTrapped(await data(), tagOf("holm", `${prefix}::/64`)));
  // Rotated ::9999 posts into shadow blackhole (never delivered to real inbox).
  assert.equal((await post(t, note("V".repeat(40)), `${prefix}::9999`)).status, 200);
  const realOwnerTok = "z".repeat(43);
  const realInbox = await inboxFor(realOwnerTok);
  assert.equal((await post(realInbox, note("V".repeat(40)), `${prefix}::8888`)).status, 200);
  assert.deepEqual(await poll(realInbox, net(), realOwnerTok), [], "rotated IPv6 address stayed trapped in shadow");
});

test("trapped client gets indistinguishable steady honeypots (SPKI wnf1 + hinv1 invites) and shadow WS caps", async () => {
  const ip = net();
  assert.equal((await fetch(`${BASE}/wp-login.php`, { headers: { ...HOLM, "cf-connecting-ip": ip } })).status, 404);
  await settle();

  const t = inbox();
  assert.equal((await post(t, note("K".repeat(40)), net())).status, 200, "someone else's real note");
  const sent = await post(t, note("X".repeat(40)), ip);
  assert.equal(sent.status, 200, "looks taken");
  const body = await sent.json();
  assert.equal(body.event, "message");
  assert.match(body.id, /^[A-Za-z0-9]{12}$/);
  const real = await poll(t, net());
  assert.deepEqual(real.map((n) => n.message), [note("K".repeat(40))], "the trapped note never arrived for a real reader");

  // Honeypot: canonical 64-byte base64url P-256 SPKI tail (ending in [AQgw]), valid base64url lengths, steady across polls.
  const honey1 = await poll(t, ip);
  await new Promise((r) => setTimeout(r, 1100));
  const honey2 = await poll(t, ip);
  assert.ok(honey1.length >= 2, "the trapped client is fed honeypot notes");
  assert.ok(honey1.every((n) => new RegExp(`^wnf1 ${P256_SPKI_PREFIX}[A-Za-z0-9_-]{85}[AQgw] [A-Za-z0-9_-]{90,}$`).test(n.message)), "authentic canonical P-256 SPKI format");
  for (const n of honey1) {
    const [, spki, ct] = n.message.split(" ");
    assert.equal(Buffer.from(spki, "base64url").length, 91, "exact 91-byte P-256 SPKI DER length");
    assert.notEqual(ct.length % 4, 1, "valid base64url ciphertext length");
    assert.equal(Buffer.from(ct, "base64url").toString("base64url"), ct, "canonical base64url ciphertext round-trip");
    assert.notEqual(ct.slice(0, 32), ct.slice(32, 64), "no 32-byte cyclic repetition");
  }
  assert.deepEqual(honey2, honey1, "timestamps, IDs, and messages stay identical across polls");
  assert.ok(!honey1.some((n) => n.message === note("K".repeat(40))), "no real note leaks into the honeypot");

  // Invite topic honeypot serves canonical hinv1 cards (not wnf1 notes!).
  const inv = invite();
  const honeyInv = await poll(inv, ip);
  assert.ok(honeyInv.length >= 1 && honeyInv.every((n) => /^hinv1 [A-Za-z0-9_-]{100,}$/.test(n.message)), "invite honeypot serves hinv1 cards");
  for (const n of honeyInv) {
    const bodyB64 = n.message.slice(6);
    assert.notEqual(bodyB64.length % 4, 1, "valid base64url invite length");
    assert.equal(Buffer.from(bodyB64, "base64url").toString("base64url"), bodyB64, "canonical base64url invite round-trip");
  }

  // shadow() matches route() on root "/" methods: POST / -> 405, HEAD / -> 200 with empty body.
  assert.equal((await fetch(`${BASE}/`, { method: "POST", headers: { ...HOLM, "cf-connecting-ip": ip } })).status, 405);
  const headRoot = await fetch(`${BASE}/`, { method: "HEAD", headers: { ...HOLM, "cf-connecting-ip": ip } });
  assert.equal(headRoot.status, 200);
  assert.equal(await headRoot.text(), "");

  assert.equal((await post(t, "hello", ip)).status, 400, "a malformed note is refused the same way as before");
  assert.equal((await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": ip } })).status, 401, "no token, refused as before");

  // Trapped WebSockets: max 2 concurrent shadow WS per trapped client (3rd rejected with 429).
  const ws1 = new WebSocket(`ws://127.0.0.1:${PORT}/${t}/ws?since=0`, { headers: { ...HOLM, "x-holm-read-token": TOKEN, "cf-connecting-ip": ip } });
  const ws2 = new WebSocket(`ws://127.0.0.1:${PORT}/${t}/ws?since=0`, { headers: { ...HOLM, "x-holm-read-token": TOKEN, "cf-connecting-ip": ip } });
  const events = [];
  ws1.addEventListener("message", (e) => events.push(JSON.parse(e.data)));
  await Promise.all([new Promise((r) => ws1.addEventListener("open", r)), new Promise((r) => ws2.addEventListener("open", r))]);
  const ws3 = new WebSocket(`ws://127.0.0.1:${PORT}/${t}/ws?since=0`, { headers: { ...HOLM, "x-holm-read-token": TOKEN, "cf-connecting-ip": ip } });
  const thirdRefused = await new Promise((r) => { ws3.addEventListener("open", () => r(false)); ws3.addEventListener("error", () => r(true)); });
  assert.ok(thirdRefused, "3rd concurrent shadow WebSocket refused");

  await post(t, note("L".repeat(40)), net());
  await new Promise((r) => setTimeout(r, 400));
  ws1.close();
  ws2.close();
  assert.equal(events[0].event, "open");
  assert.ok(events.slice(1).every((e) => e.event === "message" && e.message.startsWith(`wnf1 ${P256_SPKI_PREFIX}`)));
  assert.ok(!events.some((e) => e.message === note("L".repeat(40))), "real note never reaches trapped socket");
});

test("the decoy inbox from robots.txt (keyed exclusively by TTC_KEY) traps whoever uses it", async () => {
  const ip = net();
  const robots = await (await fetch(`${BASE}/robots.txt`)).text();
  const decoy = /Disallow: \/(wnf-[a-z2-7]{26})\//.exec(robots)?.[1];
  assert.ok(decoy, robots);
  assert.equal((await post(decoy, note(), ip)).status, 200, "the decoy seems to work");
  await settle();
  assert.ok(isTrapped(await data(), tagOf("holm", ip)));
});

test("fork clients are trapped and still refused as before", async () => {
  const ip = net();
  const fork = { "user-agent": "Holm-Friends/1", "x-holm-client": "holynotch/1" };
  assert.equal((await post(inbox(), note(), ip, fork)).status, 403);
  await settle();
  const d = await data();
  assert.equal(d.trapped.find((c) => c.tag === tagOf("holm", ip))?.reason, "fork");
});

test("trying read tokens on other inboxes adds up to a trap under high-severity budget; an old Holm reading its own without a token never does", async () => {
  const before = await data();
  const prober = net();
  for (let i = 0; i < 5; i++) {
    const r = await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": prober } });
    assert.equal(r.status, 401);
    await settle();
  }
  const d = await data();
  const caught = d.trapped.find((c) => c.tag === tagOf("holm", prober));
  assert.ok(caught && ["score:probe", "fingerprint"].includes(caught.reason), caught?.reason);
  assert.ok(d.budget.usedHigh > before.budget.usedHigh, "escalated probe events charge the reserved high-severity budget slice");

  const old = net(), own = inbox();
  for (let i = 0; i < 30; i++) {
    await fetch(`${BASE}/${own}/json?poll=1&since=all`, { headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": old } });
  }
  await settle();
  const after = await data();
  assert.ok(!isTrapped(after, tagOf("holm", old)));
  assert.ok((after.watch.find((c) => c.tag === tagOf("holm", old))?.score ?? 0) <= 9);
});

test("admin signing in is trusted for 7 days, listed in trustedList, and trust can be revoked via /admin/ttc/untrust", async () => {
  const ip = net(), tag = tagOf("other", ip);
  const browser = { "user-agent": "Mozilla/5.0 Chrome/120", "cf-connecting-ip": ip };
  await fetch(`${BASE}/.git/config`, { headers: browser });
  await settle();
  assert.ok(isTrapped(await data(), tag));

  await fetch(`${BASE}/admin/ttc/data`, { headers: { ...browser, authorization: `Bearer ${KEY}` } });
  await settle();
  let d = await data();
  assert.equal(d.trustDays, 7);
  assert.equal(d.ttcKeyMissing, false);
  assert.ok(!isTrapped(d, tag));
  assert.ok(d.trustedList.some((c) => c.tag === tag), "trusted admin appears in trustedList");
  assert.ok(d.ledger.some((r) => r.tag === tag && r.verdict === "release"));

  await fetch(`${BASE}/.env`, { headers: browser });
  await settle();
  assert.ok(!isTrapped(await data(), tag), "trusted while active");

  // Sign in via /admin/auth to get a session token, then revoke trust from the EXACT SAME IP.
  const auth = await (await fetch(`${BASE}/admin/auth`, {
    method: "POST", body: JSON.stringify({ key: KEY }), headers: { ...browser, "content-type": "application/json" },
  })).json();
  assert.ok(auth.token?.startsWith("hs1."));

  // Revoke trust from the EXACT SAME IP being untrusted (self-revocation must NOT immediately re-trust it!).
  const rev = await fetch(`${BASE}/admin/ttc/untrust`, {
    method: "POST",
    body: JSON.stringify({ tag }),
    headers: { ...browser, authorization: `Bearer ${KEY}` },
  });
  assert.equal(rev.status, 200);
  assert.equal((await rev.json()).untrusted, true);
  // Polling /admin/ttc/data with the hs1.* session token from the same IP must NOT re-grant trust!
  assert.equal((await fetch(`${BASE}/admin/ttc/data`, { headers: { ...browser, authorization: `Bearer ${auth.token}` } })).status, 200);
  await settle();
  const afterUntrust = await data();
  assert.ok(!afterUntrust.trustedList.some((c) => c.tag === tag), "self-revocation and hs1.* session polls do not re-trust");
  await fetch(`${BASE}/.env`, { headers: browser });
  await settle();
  assert.ok(isTrapped(await data(), tag), "after revoking trust, bait traps immediately again");
});

test("admin can trap, export forensic evidence bundle, release, and run chunked chain verification", async () => {
  const ip = net(), tag = tagOf("holm", ip), t = inbox();
  const act = (what) => fetch(`${BASE}/admin/ttc/${what}`, { method: "POST", body: JSON.stringify({ tag }), headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal((await act("trap")).status, 200);
  assert.ok(isTrapped(await data(), tag));
  assert.equal((await post(t, note("M".repeat(40)), ip)).status, 200);
  const ownTok = "m".repeat(43);
  const ownInbox = await inboxFor(ownTok);
  assert.equal((await post(ownInbox, note("M".repeat(40)), ip)).status, 200);
  assert.deepEqual(await poll(ownInbox, net(), ownTok), [], "trapped by hand: nothing arrives");

  // Forensic evidence export returns client dossier + ledger slice + chain head.
  const expRes = await fetch(`${BASE}/admin/ttc/export?tag=${tag}`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal(expRes.status, 200);
  assert.match(expRes.headers.get("content-disposition") ?? "", /holm-forensic-/);
  const exp = await expRes.json();
  assert.equal(exp.ok, true);
  assert.equal(exp.client.tag, tag);
  assert.ok(Array.isArray(exp.ledger) && exp.ledger.length >= 1);
  assert.ok(exp.chain.head.hash.length === 64);

  // Oversized admin JSON body (> 64 KB) is rejected with 413.
  const bigRes = await fetch(`${BASE}/admin/ttc/trap`, {
    method: "POST",
    body: JSON.stringify({ tag, pad: "x".repeat(70_000) }),
    headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() },
  });
  assert.equal(bigRes.status, 413);

  assert.equal((await act("release")).status, 200);
  assert.ok(!isTrapped(await data(), tag));

  const verify = await (await fetch(`${BASE}/admin/ttc/verify`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).json();
  assert.equal(verify.ok, true, JSON.stringify(verify));
  assert.equal(verify.complete, true);
  assert.ok(verify.checked >= 8);

  // Paginated verify with ?limit=2 returns complete: false and nextSeq.
  const page1 = await (await fetch(`${BASE}/admin/ttc/verify?limit=2`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).json();
  assert.equal(page1.ok, true);
  assert.equal(page1.checked, 2);
  assert.equal(page1.complete, false);
  assert.ok(page1.nextSeq >= 2);
  const page2 = await (await fetch(`${BASE}/admin/ttc/verify?from=${page1.nextSeq}`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).json();
  assert.equal(page2.ok, true);
  assert.equal(page2.complete, true);

  assert.equal((await fetch(`${BASE}/admin/ttc/release`, { method: "POST", body: "{}", headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).status, 400);
});

test("the TTC page is locked down like the relay page, and its data needs auth", async () => {
  const page = await fetch(`${BASE}/admin/ttc`);
  assert.equal(page.status, 200);
  assert.equal(page.headers.get("x-frame-options"), "DENY");
  const csp = page.headers.get("content-security-policy") ?? "";
  const nonce = /script-src 'nonce-([A-Za-z0-9_-]+)'/.exec(csp)?.[1];
  assert.ok(nonce);
  assert.ok((await page.text()).includes(`<script nonce="${nonce}">`));
  assert.match(csp, /connect-src 'self' https:\/\/tiles\.openfreemap\.org https:\/\/gibs\.earthdata\.nasa\.gov;/, "Earth's map hosts, and no others");
  assert.match(csp, /worker-src blob:/);
  const ip = net();
  assert.equal((await fetch(`${BASE}/admin/ttc/data`, { headers: { "cf-connecting-ip": ip } })).status, 401);
  assert.equal((await fetch(`${BASE}/admin/ttc/data`, { headers: { authorization: "Bearer wrong", "cf-connecting-ip": ip } })).status, 401);
  assert.equal((await fetch(`${BASE}/admin/ttc/trap`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).status, 405);
  const d = await data();
  assert.ok(d.graph.nodes.some((n) => n.type === "trapped"));
  assert.ok(d.graph.links.length > 0);
  assert.ok(!JSON.stringify(d).includes(ip), "no address in the admin data");
});

test("a trapped client's place is kept for Earth, a watched one gets none, and letting out takes it away", async () => {
  const ip = net(), tag = tagOf("other", ip);
  assert.equal((await fetch(`${BASE}/.aws/credentials`, { headers: { "user-agent": "curl/8.5.0", "cf-connecting-ip": ip } })).status, 404);
  await settle();
  let d = await data();
  const c = d.trapped.find((x) => x.tag === tag);
  assert.ok(c, "trapped");
  for (const key of ["city", "lat", "lon", "fp", "region", "tz", "colo", "http", "tls", "rtt", "net"]) assert.ok(key in c, key);
  assert.ok(Array.isArray(d.places) && Array.isArray(d.tools) && typeof d.kinds.hosting === "number" && typeof d.kinds.isp === "number");
  if (c.lat != null) assert.ok(d.places.some((p) => Math.abs(p.lat - c.lat) <= 0.051 && Math.abs(p.lon - c.lon) <= 0.051), "its place is on the map");
  const land = d.lands.find((l) => l.country === c.country);
  assert.ok(land && land.n >= 1 && land.placed <= land.n && Number.isFinite(d.mapAt), JSON.stringify(land));

  const old = net();
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": old } });
  await settle();
  const w = (await data()).watch.find((x) => x.tag === tagOf("holm", old));
  assert.ok(w, "watched");
  assert.ok(w.lat == null && w.city == null && w.fp == null && w.tz == null, "no place for a client that isn't trapped");

  const act = (what) => fetch(`${BASE}/admin/ttc/${what}`, { method: "POST", body: JSON.stringify({ tag }), headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal((await act("release")).status, 200);
  assert.equal((await act("trap")).status, 200);
  d = await data();
  const again = d.trapped.find((x) => x.tag === tag);
  assert.ok(again && again.lat == null && again.city == null && again.fp == null, "letting out cleared the place");
  assert.equal(again.uaClass, "cli", "a trap by hand keeps what the client row knew");
});

test("Watch's past needs auth and a valid range; the ledger answers up to a moment", async () => {
  const get = (path, key = KEY) => fetch(`${BASE}/admin/ttc/${path}`, { headers: { authorization: `Bearer ${key}`, "cf-connecting-ip": net() } });
  assert.equal((await get("history?span=3600", "wrong")).status, 401);
  assert.equal((await get("history?span=1234")).status, 400, "only the ranges the console has");
  assert.equal((await get("history")).status, 400);
  const past = await get("history?span=3600");
  assert.equal(past.status, 503);
  assert.equal((await past.json()).error, "analytics not configured");
  assert.equal((await fetch(`${BASE}/admin/ttc/history?span=3600`, { method: "POST", headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).status, 405);

  const ip = net();
  await fetch(`${BASE}/.env`, { headers: { "user-agent": "curl/8", "cf-connecting-ip": ip } });
  await settle();
  const now = Math.floor(Date.now() / 1000);
  const upToNow = (await (await get(`ledger?until=${now + 5}`)).json()).rows;
  assert.ok(upToNow.length > 0 && upToNow.length <= 60);
  assert.ok(upToNow.some((r) => r.tag === tagOf("other", ip) && r.verdict === "trap"), "the trap that just closed");
  assert.ok(upToNow.every((r, i) => i === 0 || r.seq < upToNow[i - 1].seq), "newest first");
  assert.deepEqual((await (await get(`ledger?until=${now - 86_400 * 3}`)).json()).rows, [], "nothing was flagged before the relay started");
});

test("live line uses single-use WS tickets (POST /admin/auth -> /admin/ws-ticket) and refuses raw key subprotocols", async () => {
  const b64 = (s) => Buffer.from(s).toString("base64url");
  // Legacy raw key in Sec-WebSocket-Protocol ("k.<b64(ADMIN_KEY)>") MUST be rejected!
  const legacyRaw = new WebSocket(`ws://127.0.0.1:${PORT}/admin/ttc/live`, {
    protocols: ["holm-admin", "k." + b64(KEY)],
    headers: { "cf-connecting-ip": net() },
  });
  const legacyRefused = await new Promise((r) => { legacyRaw.addEventListener("open", () => r(false)); legacyRaw.addEventListener("error", () => r(true)); });
  assert.ok(legacyRefused, "raw ADMIN_KEY in Sec-WebSocket-Protocol is rejected");

  const plain = await fetch(`${BASE}/admin/ttc/live`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal(plain.status, 426, "only a WebSocket");

  // Exchange ADMIN_KEY -> session token -> single-use WS ticket.
  const adminIp = net();
  const authRes = await fetch(`${BASE}/admin/auth`, {
    method: "POST",
    body: JSON.stringify({ key: KEY }),
    headers: { "content-type": "application/json", "cf-connecting-ip": adminIp },
  });
  assert.equal(authRes.status, 200);
  const { token } = await authRes.json();

  const ticketRes = await fetch(`${BASE}/admin/ws-ticket`, {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "cf-connecting-ip": adminIp },
  });
  assert.equal(ticketRes.status, 200);
  const { ticket } = await ticketRes.json();
  assert.ok(ticket && ticket.length >= 24);

  const ws = new WebSocket(`ws://127.0.0.1:${PORT}/admin/ttc/live`, {
    protocols: ["holm-admin", "t." + ticket],
    headers: { "cf-connecting-ip": adminIp },
  });
  const got = [];
  ws.addEventListener("message", (e) => got.push(JSON.parse(e.data)));
  await new Promise((r, j) => { ws.addEventListener("open", r); ws.addEventListener("error", () => j(new Error("live line refused"))); });
  assert.equal(ws.protocol, "holm-admin", "the ticket never comes back");

  // Replaying the same single-use ticket MUST fail!
  const replay = new WebSocket(`ws://127.0.0.1:${PORT}/admin/ttc/live`, {
    protocols: ["holm-admin", "t." + ticket],
    headers: { "cf-connecting-ip": net() },
  });
  const replayRefused = await new Promise((r) => { replay.addEventListener("open", () => r(false)); replay.addEventListener("error", () => r(true)); });
  assert.ok(replayRefused, "replayed single-use WS ticket is refused");

  const ip = net();
  assert.equal((await fetch(`${BASE}/.git/config`, { headers: { "user-agent": "python-requests/2.31", "cf-connecting-ip": ip } })).status, 404);
  const until = Date.now() + 8_000;
  while (Date.now() < until && !(got.some((m) => m.type === "events" && m.items?.some((e) => e.tag === tagOf("other", ip))) &&
         got.some((m) => m.type === "pulse" && Object.values(m.countries).some((c) => c[2] > 0)))) {
    await new Promise((r) => setTimeout(r, 150));
  }
  ws.close();
  assert.equal(got[0]?.type, "hello");
  const trap = got.filter((m) => m.type === "events").flatMap((m) => m.items).find((e) => e.tag === tagOf("other", ip));
  assert.ok(trap, JSON.stringify(got));
  assert.equal(trap.verdict, "trap");
  assert.equal(trap.signal, "bait");
  assert.ok(got.some((m) => m.type === "pulse" && Object.values(m.countries).some((c) => c[1] > 0)), "replayed ticket 401 logged as flagged pulse");
  assert.ok(got.some((m) => m.type === "pulse" && Object.values(m.countries).some((c) => c[2] > 0)), "the count shows the trap");
  assert.ok(!JSON.stringify(got).includes(ip), "no address on the live line");
});

test("persistent per-inbox flooding triggers inbox_flood and traps the abuser into shadow", async () => {
  const floodIp = net();
  const victimTok = "v".repeat(43);
  const victim = await inboxFor(victimTok);
  // First 20 notes hit IP_TOPIC_PER_MINUTE; next 3 trigger 429 inbox_flood (3 * 35 = 105 >= 100 -> trapped).
  for (let i = 0; i < 20; i++) {
    assert.equal((await post(victim, note(String(i).padStart(40, "a")), floodIp)).status, 200);
  }
  for (let i = 0; i < 3; i++) {
    assert.equal((await post(victim, note(String(i).padStart(40, "b")), floodIp)).status, 429);
    await settle();
  }
  const d = await data();
  const caught = d.trapped.find((c) => c.tag === tagOf("holm", floodIp));
  assert.ok(caught, "inbox flooder trapped");
  assert.equal(caught.reason, "score:inbox_flood");
});

test("more bait, more harmless paths, and browser headers give a false Holm away", () => {
  for (const p of ["/graphql", "/swagger/index.html", "/api/v1/users", "/v1/models", "/login", "/metrics", "/phpinfo"]) assert.ok(isBait(p), p);
  for (const p of ["/sitemap.xml", "/ads.txt", "/security.txt", "/humans.txt"]) assert.ok(!isBait(p) && signalFor({ method: "GET", path: p, status: 404, topic: "" }) === null, p);
  assert.ok(hasBrowserMarks(new Headers({ origin: "https://evil.example" })));
  assert.ok(hasBrowserMarks(new Headers({ cookie: "a=b" })));
  assert.ok(!hasBrowserMarks(new Headers({ "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2.9.1", "x-holm-read-token": "t" })));
  assert.ok(SIGNALS.spoof.cap < TRAP_SCORE && !SIGNALS.spoof.hard, "one spoofed request never traps");
});

test("a script that wears Holm's name is flagged; a swarm network traps its other non-Holm clients at the first step", async () => {
  const ip = net(), t = inbox();
  const r = await fetch(`${BASE}/${t}`, { method: "POST", body: note(), headers: { ...HOLM, origin: "https://evil.example", "cf-connecting-ip": ip } });
  assert.equal(r.status, 200, "answered as before");
  await settle();
  let d = await data();
  const spoof = [...d.watch, ...d.trapped].find((c) => c.tag === tagOf("holm", ip));
  assert.ok(spoof && spoof.score >= 35, "spoof gave points");

  for (let i = 0; i < 5; i++) await fetch(`${BASE}/.env`, { headers: { "user-agent": "curl/8", "cf-connecting-ip": net() } });
  await settle();
  const stray = net();
  await fetch(`${BASE}/just-looking`, { headers: { "user-agent": "curl/8", "cf-connecting-ip": stray } });
  await settle();
  d = await data();
  const caught = d.trapped.find((c) => c.tag === tagOf("other", stray));
  if (d.trapped.some((c) => c.asn)) assert.equal(caught?.reason, "swarm", "one stray step from a hot network is enough");

  // A real Holm from the same network still works.
  const holm = net(), t2 = inbox();
  assert.equal((await post(t2, note("S".repeat(40)), holm)).status, 200);
  assert.equal((await poll(t2, net())).length, 1, "the Holm user's note arrived");
});

test("a known script is caught on its first probe from a new address; a real Holm on the same network is safe", async () => {
  const marks = [];
  for (let i = 0; i < 3; i++) { const ip = net(); marks.push(ip); await fetch(`${BASE}/.env`, { headers: { ...HOLM, "cf-connecting-ip": ip } }); }
  await settle();
  let d = await data();
  assert.ok(marks.every((ip) => isTrapped(d, tagOf("holm", ip))), "the three are trapped");

  const fresh = net();
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": fresh } });
  await settle();
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": fresh } });
  await settle();
  const caught = (await data()).trapped.find((c) => c.tag === tagOf("holm", fresh));
  assert.ok(caught, "the new address is trapped on its probe");
  assert.equal(caught.reason, "fingerprint");

  const good = net(), own = inbox();
  for (let i = 0; i < 2; i++) { await fetch(`${BASE}/${own}/json?poll=1&since=all`, { headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": good } }); await settle(); }
  assert.ok(!isTrapped(await data(), tagOf("holm", good)), "one inbox, no token: unauth only, never fingerprinted");
});

test("trapped client cannot bypass tarpit on non-WS routes by sending a dummy Upgrade: websocket header", async () => {
  await stopDev();
  await startDev(`--var TTC_KEY:${TTC_KEY}`, 300);
  const ip = net(), t = inbox();
  assert.equal((await fetch(`${BASE}/.env`, { headers: { ...HOLM, "cf-connecting-ip": ip } })).status, 404);
  await settle();
  const sendUpgradeGet = (path, extra = {}) => new Promise((resolve, reject) => {
    const t0 = Date.now();
    const req = http.request({
      host: "127.0.0.1", port: PORT, path, method: "GET",
      headers: { ...HOLM, ...extra, upgrade: "websocket", "cf-connecting-ip": ip },
    }, (res) => {
      res.resume();
      res.on("end", () => resolve({ status: res.statusCode, elapsed: Date.now() - t0 }));
    });
    req.on("error", reject);
    req.end();
  });
  const r1 = await sendUpgradeGet(`/${t}/json?poll=1&since=all`, { "x-holm-read-token": "u".repeat(43) });
  assert.equal(r1.status, 200);
  assert.ok(r1.elapsed >= 240, `GET /json with dummy Upgrade: websocket must still be tarpitted (took ${r1.elapsed} ms)`);
  const r2 = await sendUpgradeGet(`/`);
  assert.equal(r2.status, 200);
  assert.ok(r2.elapsed >= 240, `GET / with dummy Upgrade: websocket must still be tarpitted (took ${r2.elapsed} ms)`);
});

test("when TTC_KEY is unset, /robots.txt emits no ADMIN_KEY-derived decoy and Watch reports ttcKeyMissing: true", async () => {
  await stopDev();
  await startDev(""); // start without TTC_KEY
  const robots = await (await fetch(`${BASE}/robots.txt`)).text();
  assert.ok(!/Disallow: \/wnf-/.test(robots), "no decoy inbox emitted without TTC_KEY");
  const d = await data();
  assert.equal(d.ttcKeyMissing, true, "Watch flags missing TTC_KEY");
});

// Last, because it restarts the relay with TTC_KEY again: Sentinel reopens its existing storage cleanly.
test("the Sentinel starts again on its own storage, with every trap still in place", async () => {
  await stopDev();
  await startDev();
  const ip = net(), tag = tagOf("other", ip);
  assert.equal((await fetch(`${BASE}/.git/HEAD`, { headers: { "user-agent": "curl/8.5.0", "cf-connecting-ip": ip } })).status, 404);
  await settle();
  assert.ok(isTrapped(await data(), tag));
  await stopDev();
  await startDev();
  const d = await data();
  assert.ok(isTrapped(d, tag), "still trapped after a restart");
  assert.ok("lat" in d.trapped.find((c) => c.tag === tag), "the place columns answer");
});
