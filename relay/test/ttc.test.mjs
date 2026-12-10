// TTC (Track, Trap, Catch): the rules in Node, then the whole thing against a local wrangler dev, the way a scanner,
// a prober, a real Holm and the admin meet it. `npm test` in relay/.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHmac } from "node:crypto";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  BLOOM_BITS, GENESIS, SIGNALS, TRAP_SCORE, blockText, bloomAdd, bloomHas, cleanName, decay, escalate, isBait, networkKind, pointsFor, robotsTxt,
  hasBrowserMarks, sha256Hex, signalFor, uaClass, verifyChain,
} from "../src/ttc-rules.js";

// ───────────── Rules ─────────────

test("bait is what scanners try and Holm never asks for", () => {
  for (const p of ["/.env", "/.git/config", "/wp-login.php", "/wp-admin/", "/phpmyadmin/", "/cgi-bin/luci", "/actuator/health",
                   "/backup/", "/internal/keys", "/x/../../etc/passwd", "/%2e%2e/etc", "/config.json", "/index.php", "/db.sql", "/.aws/credentials"]) {
    assert.ok(isBait(p), p);
  }
  for (const p of ["/", "/favicon.ico", "/robots.txt", "/.well-known/security.txt", "/admin", "/admin/stats", "/admin/ttc",
                   "/wnf-abcdefghijklmnopqrstuvwxyz", "/wnf-abcdefghijklmnopqrstuvwxyz/ws", "/holm-inv-abcdefghijklmnopqrst/json"]) {
    assert.ok(!isBait(p), p);
  }
});

test("robots.txt names the decoys", () => {
  const txt = robotsTxt("wnf-decoy");
  assert.match(txt, /Disallow: \/wnf-decoy\//);
  assert.match(txt, /Disallow: \/backup\//);
  assert.ok(isBait("/backup/") && isBait("/internal/"));
});

test("statuses become signals, harmless misses don't", () => {
  const s = (o) => signalFor({ method: "GET", path: "/x", topic: "", ...o });
  assert.equal(s({ status: 200 }), null);
  assert.equal(s({ status: 404 }), "stray");
  assert.equal(s({ status: 404, path: "/favicon.ico" }), null);
  assert.equal(s({ status: 401, topic: "wnf-a" }), "unauth");
  assert.equal(s({ status: 403, topic: "wnf-a" }), "foreign");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "POST" }), "forged");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "POST", reason: "long" }), "long");
  assert.equal(s({ status: 400, topic: "wnf-a", method: "GET" }), "method");
  assert.equal(s({ status: 413, topic: "wnf-a" }), "oversize");
  assert.equal(s({ status: 429, topic: "wnf-a" }), "flood");
});

test("points: hard traps at once, caps and distinct subjects keep real Holms out", () => {
  assert.equal(pointsFor("bait"), TRAP_SCORE);
  assert.equal(pointsFor("unauth", { seen: true }), 0, "an old Holm reading its own inbox without a token counts once a day");
  assert.equal(pointsFor("unauth", { points: 8 }), 1, "capped");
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

test("user agents become classes", () => {
  assert.equal(uaClass("Holm-Friends/1"), "holm");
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
const HOLM = { "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2" };
const letters = "abcdefghijklmnopqrstuvwxyz234567";
const inbox = () => "wnf-" + Array.from(crypto.getRandomValues(new Uint8Array(26)), (b) => letters[b & 31]).join("");
const note = (body = "B".repeat(60)) => `wnf1 ${"A".repeat(91)} ${body}`;
const TOKEN = "t".repeat(43);
const net = () => `10.${77}.${Math.floor(Math.random() * 250)}.${Math.floor(Math.random() * 250)}`;
/** The tag TTC gives an address and family: as sentinel.js makes it, with the admin key standing in for TTC_KEY. */
const tagOf = (family, ip) => createHmac("sha256", KEY).update(`client|${family}|${ip}`).digest("hex").slice(0, 24);
let dev;

const post = (t, text, ip, headers = HOLM) => fetch(`${BASE}/${t}`, { method: "POST", body: text, headers: { ...headers, "cf-connecting-ip": ip } });
const poll = async (t, ip, token = TOKEN) => (await (await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM, "x-holm-read-token": token, "cf-connecting-ip": ip } })).text())
  .split("\n").filter(Boolean).map((l) => JSON.parse(l));
// The admin pages take 10 requests a minute per address: each admin request here comes from an address of its own.
const data = async (ip = net()) => {
  const r = await fetch(`${BASE}/admin/ttc/data`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": ip } });
  assert.equal(r.status, 200);
  return r.json();
};
const settle = () => new Promise((r) => setTimeout(r, 300)); // reports go in the background (waitUntil)
const isTrapped = (d, tag) => d.trapped.some((c) => c.tag === tag);

let state; // the relay's storage: kept across a restart (the last test)
async function startDev() {
  dev = spawn(`npx wrangler dev --port ${PORT} --ip 127.0.0.1 --show-interactive-dev-session=false --persist-to "${state}" --var ADMIN_KEY:${KEY} --var TTC_SEND_EVERY:0 --var TTC_TARPIT_MS:0 --var TTC_MAP_EVERY:0`,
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
    if (dev.exitCode != null || dev.signalCode != null) return resolve();
    dev.once("exit", () => setTimeout(resolve, 500)); // and the port is free again
    if (process.platform === "win32") spawn("taskkill", ["/pid", String(dev.pid), "/t", "/f"]);
    else process.kill(-dev.pid, "SIGTERM");
  });
}

before(async () => {
  state = mkdtempSync(join(tmpdir(), "holm-ttc-"));
  await startDev();
});

after(() => stopDev());

test("a scanner walks into bait unnoticed, and a real Holm behind the same address is untouched", async () => {
  const ip = net();
  const scanner = { "user-agent": "curl/8.5.0" };
  const bait = await fetch(`${BASE}/.env`, { headers: { ...scanner, "cf-connecting-ip": ip } });
  assert.equal(bait.status, 404, "the same answer as before: no sign of a trap");
  assert.equal((await bait.json()).error, "no such inbox");
  await settle();
  const d = await data();
  assert.ok(isTrapped(d, tagOf("other", ip)));
  assert.equal(d.trapped.find((c) => c.tag === tagOf("other", ip)).reason, "bait");

  const t = inbox();
  assert.equal((await post(t, note("H".repeat(40)), ip)).status, 200);
  assert.equal((await poll(t, net())).length, 1, "the Holm user's note arrived");
  assert.ok(!isTrapped(await data(), tagOf("holm", ip)));
});

test("a trapped client is answered as before, but nothing it sends arrives and it reads only honeypot notes", async () => {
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

  // Honeypot: the trapped reader (it sends a token) gets fabricated notes that look real but are not the real note.
  const honey = await poll(t, ip);
  assert.ok(honey.length >= 1, "the trapped client is fed honeypot notes");
  assert.ok(honey.every((n) => /^wnf1 [A-Za-z0-9_-]+ [A-Za-z0-9_-]+$/.test(n.message)), "they look like real Holm notes");
  assert.ok(!honey.some((n) => n.message === note("K".repeat(40))), "no real note leaks into the honeypot");
  assert.deepEqual((await poll(t, ip)).map((n) => n.message), honey.map((n) => n.message), "the honeypot inbox is steady between polls");
  assert.equal((await post(t, "hello", ip)).status, 400, "a malformed note is refused the same way as before");
  assert.equal((await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": ip } })).status, 401, "no token, refused as before");

  // Its WebSocket opens, is fed the same honeypot notes, and never gets the real new note.
  const ws = new WebSocket(`ws://127.0.0.1:${PORT}/${t}/ws?since=0`, { headers: { ...HOLM, "x-holm-read-token": TOKEN, "cf-connecting-ip": ip } });
  const events = [];
  ws.addEventListener("message", (e) => events.push(JSON.parse(e.data)));
  await new Promise((r) => ws.addEventListener("open", r));
  await post(t, note("L".repeat(40)), net());
  await new Promise((r) => setTimeout(r, 600));
  ws.close();
  assert.equal(events[0].event, "open");
  assert.ok(events.slice(1).every((e) => e.event === "message" && /^wnf1 /.test(e.message)), "only honeypot messages, oldest first");
  assert.ok(!events.some((e) => e.message === note("L".repeat(40))), "the real new note never reaches the trapped socket");
});

test("the decoy inbox from robots.txt traps whoever uses it", async () => {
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

test("trying read tokens on other inboxes adds up to a trap; an old Holm reading its own never does", async () => {
  const prober = net();
  for (let i = 0; i < 5; i++) {
    const r = await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": prober } });
    assert.equal(r.status, 401);
    await settle();
  }
  const d = await data();
  const caught = d.trapped.find((c) => c.tag === tagOf("holm", prober));
  // Trapped for probing: by points on a fresh network ("score:probe"), or at once if the network is already a known
  // script ("fingerprint"). On the shared test network earlier tests make it known, so either reason is correct.
  assert.ok(caught && ["score:probe", "fingerprint"].includes(caught.reason), caught?.reason);

  const old = net(), own = inbox();
  for (let i = 0; i < 30; i++) {
    await fetch(`${BASE}/${own}/json?poll=1&since=all`, { headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": old } });
  }
  await settle();
  const after = await data();
  assert.ok(!isTrapped(after, tagOf("holm", old)));
  assert.ok((after.watch.find((c) => c.tag === tagOf("holm", old))?.score ?? 0) <= 9);
});

test("the admin signing in is trusted and let out, even after testing a trap from the same address", async () => {
  const ip = net();
  const browser = { "user-agent": "Mozilla/5.0 Chrome/120", "cf-connecting-ip": ip };
  await fetch(`${BASE}/.git/config`, { headers: browser });
  await settle();
  assert.ok(isTrapped(await data(), tagOf("other", ip)));
  await fetch(`${BASE}/admin/ttc/data`, { headers: { ...browser, authorization: `Bearer ${KEY}` } });
  await settle();
  const d = await data();
  assert.ok(!isTrapped(d, tagOf("other", ip)));
  assert.ok(d.ledger.some((r) => r.tag === tagOf("other", ip) && r.verdict === "release"));
  await fetch(`${BASE}/.env`, { headers: browser });
  await settle();
  assert.ok(!isTrapped(await data(), tagOf("other", ip)), "trusted for 30 days");
});

test("the admin can trap and let out by hand, and the ledger's chain holds", async () => {
  const ip = net(), tag = tagOf("holm", ip), t = inbox();
  const act = (what) => fetch(`${BASE}/admin/ttc/${what}`, { method: "POST", body: JSON.stringify({ tag }), headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal((await act("trap")).status, 200);
  assert.ok(isTrapped(await data(), tag));
  assert.equal((await post(t, note("M".repeat(40)), ip)).status, 200);
  assert.deepEqual(await poll(t, net()), [], "trapped by hand: nothing arrives");
  assert.equal((await act("release")).status, 200);
  assert.ok(!isTrapped(await data(), tag));

  const verify = await (await fetch(`${BASE}/admin/ttc/verify`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).json();
  assert.equal(verify.ok, true, JSON.stringify(verify));
  assert.ok(verify.checked >= 8);
  assert.equal((await fetch(`${BASE}/admin/ttc/release`, { method: "POST", body: "{}", headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } })).status, 400);
});

test("the TTC page is locked down like the relay page, and its data needs the key", async () => {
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
  // wrangler dev may know no place for a test address: the fields are there, their values may be null.
  for (const key of ["city", "lat", "lon", "fp", "region", "tz", "colo", "http", "tls", "rtt", "net"]) assert.ok(key in c, key);
  assert.ok(Array.isArray(d.places) && Array.isArray(d.tools) && typeof d.kinds.hosting === "number" && typeof d.kinds.isp === "number");
  if (c.lat != null) assert.ok(d.places.some((p) => Math.abs(p.lat - c.lat) <= 0.051 && Math.abs(p.lon - c.lon) <= 0.051), "its place is on the map");
  // Every trapped client is on the map by its country, with or without a place.
  const land = d.lands.find((l) => l.country === c.country);
  assert.ok(land && land.n >= 1 && land.placed <= land.n && Number.isFinite(d.mapAt), JSON.stringify(land));

  const old = net(); // an old Holm reading its own inbox without a token: watched, never placed
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": old } });
  await settle();
  const w = (await data()).watch.find((x) => x.tag === tagOf("holm", old));
  assert.ok(w, "watched");
  assert.ok(w.lat == null && w.city == null && w.fp == null && w.tz == null, "no place for a client that isn't trapped");

  // Let out, then trapped again by hand (a report without details): the old place must not come back.
  const act = (what) => fetch(`${BASE}/admin/ttc/${what}`, { method: "POST", body: JSON.stringify({ tag }), headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal((await act("release")).status, 200);
  assert.equal((await act("trap")).status, 200);
  d = await data();
  const again = d.trapped.find((x) => x.tag === tag);
  assert.ok(again && again.lat == null && again.city == null && again.fp == null, "letting out cleared the place");
  assert.equal(again.uaClass, "cli", "a trap by hand keeps what the client row knew");
});

test("Watch's past needs the key and a range it offers; the ledger answers up to a moment", async () => {
  const get = (path, key = KEY) => fetch(`${BASE}/admin/ttc/${path}`, { headers: { authorization: `Bearer ${key}`, "cf-connecting-ip": net() } });
  assert.equal((await get("history?span=3600", "wrong")).status, 401);
  assert.equal((await get("history?span=1234")).status, 400, "only the ranges the console has");
  assert.equal((await get("history")).status, 400);
  // Locally there is no API token to read the counts with, as for /admin/stats: the console then shows the live line only.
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

test("the console's live line needs the key, then shows traps and counts as they happen", async () => {
  const b64 = (s) => Buffer.from(s).toString("base64url");
  const open = (key) => new WebSocket(`ws://127.0.0.1:${PORT}/admin/ttc/live`, { protocols: ["holm-admin", "k." + b64(key)], headers: { "cf-connecting-ip": net() } });
  const wrong = open("wrong");
  const refused = await new Promise((r) => { wrong.addEventListener("open", () => r(false)); wrong.addEventListener("error", () => r(true)); });
  assert.ok(refused, "a wrong key gets no line");

  const plain = await fetch(`${BASE}/admin/ttc/live`, { headers: { authorization: `Bearer ${KEY}`, "cf-connecting-ip": net() } });
  assert.equal(plain.status, 426, "only a WebSocket");

  const ws = open(KEY);
  const got = [];
  ws.addEventListener("message", (e) => got.push(JSON.parse(e.data)));
  await new Promise((r, j) => { ws.addEventListener("open", r); ws.addEventListener("error", () => j(new Error("live line refused"))); });
  assert.equal(ws.protocol, "holm-admin", "the key never comes back");
  const ip = net();
  assert.equal((await fetch(`${BASE}/.git/config`, { headers: { "user-agent": "python-requests/2.31", "cf-connecting-ip": ip } })).status, 404);
  const until = Date.now() + 5_000;
  while (Date.now() < until && !(got.some((m) => m.type === "events") && got.some((m) => m.type === "pulse"))) await new Promise((r) => setTimeout(r, 100));
  ws.close();
  assert.equal(got[0]?.type, "hello");
  const trap = got.filter((m) => m.type === "events").flatMap((m) => m.items).find((e) => e.tag === tagOf("other", ip));
  assert.ok(trap, JSON.stringify(got));
  assert.equal(trap.verdict, "trap");
  assert.equal(trap.signal, "bait");
  assert.ok(got.some((m) => m.type === "pulse" && Object.values(m.countries).some((c) => c[2] > 0)), "the count shows the trap");
  assert.ok(!JSON.stringify(got).includes(ip), "no address on the live line");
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

  // Wrangler dev gives every test client the same network. By now it has 5 or more trapped clients: it is hot.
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
  // Three Holm-looking clients from the same network, trapped: a known script.
  const marks = [];
  for (let i = 0; i < 3; i++) { const ip = net(); marks.push(ip); await fetch(`${BASE}/.env`, { headers: { ...HOLM, "cf-connecting-ip": ip } }); }
  await settle();
  let d = await data();
  assert.ok(marks.every((ip) => isTrapped(d, tagOf("holm", ip))), "the three are trapped");

  // A brand-new address reads a first inbox without a token (unauth), then a second (probe). 3 + 33 points is far
  // from 100, but the profile is known, so the probe step traps it at once.
  const fresh = net();
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": fresh } });
  await settle();
  await fetch(`${BASE}/${inbox()}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": fresh } });
  await settle();
  const caught = (await data()).trapped.find((c) => c.tag === tagOf("holm", fresh));
  assert.ok(caught, "the new address is trapped on its probe");
  assert.equal(caught.reason, "fingerprint");

  // A genuine Holm reads only its own inbox, so it never probes a second one and is never fingerprinted.
  const good = net(), own = inbox();
  for (let i = 0; i < 2; i++) { await fetch(`${BASE}/${own}/json?poll=1&since=all`, { headers: { ...HOLM, "cf-connecting-ip": good } }); await settle(); }
  assert.ok(!isTrapped(await data(), tagOf("holm", good)), "one inbox, no token: unauth only, never fingerprinted");
});

// Last, because it restarts the relay: the Sentinel opens storage it made before. Its later columns are already
// there (ALTER TABLE answers "duplicate column", which must not stop it), and nothing it kept is lost.
test("the Sentinel starts again on its own storage, with every trap still in place", async () => {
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
