// Runs the relay locally (wrangler dev: the real workerd runtime with local Durable Objects and SQLite) and checks it
// the way Holm uses it. `npm test` in relay/.
import { test, before, after } from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import http from "node:http";
import { fileURLToPath } from "node:url";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { isLongValidNote, isNoteFor, parseSince, readTextCapped, inboxFor, MAX_BODY_BYTES, P256_SPKI_PREFIX } from "../src/notes.js";

const PORT = 8799;
const BASE = `http://127.0.0.1:${PORT}`;
let dev;

const letters = "abcdefghijklmnopqrstuvwxyz234567";
const topic = (prefix, n) => prefix + Array.from(crypto.getRandomValues(new Uint8Array(n)), (b) => letters[b & 31]).join("");
const inbox = () => topic("wnf-", 26);
const invite = () => topic("holm-inv-", 20);
// Authentic 122-char NIST P-256 SPKI base64url key (36-char ASN.1 prefix + 86 base64url chars) as Friends.cs sends.
const FAKE_P256_SPKI = P256_SPKI_PREFIX + "A".repeat(86);
const note = (body = "B".repeat(120)) => `wnf1 ${FAKE_P256_SPKI} ${body}`;
const card = () => `hinv1 ${"C".repeat(80)}`;
// Each run is its own address to the per-address limit, so runs right after one another don't share a minute.
const ip = `10.${[0, 0, 0].map(() => Math.floor(Math.random() * 250)).join(".")}`;
const HOLM_HEADERS = { "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2" };
const post = (t, text, headers = {}) => fetch(`${BASE}/${t}`, { method: "POST", body: text, headers: { ...HOLM_HEADERS, "cf-connecting-ip": ip, ...headers } });
const TOKEN = "t".repeat(43); // every test inbox is read with this token unless a test says otherwise
const poll = async (t, since = "all", headers = {}) => (await (await fetch(`${BASE}/${t}/json?poll=1&since=${since}`, { headers: { ...HOLM_HEADERS, "x-holm-read-token": TOKEN, ...headers } })).text())
  .split("\n").filter(Boolean).map((l) => JSON.parse(l));

before(async () => {
  const state = mkdtempSync(join(tmpdir(), "holm-relay-"));
  dev = spawn(`npx wrangler dev --port ${PORT} --ip 127.0.0.1 --show-interactive-dev-session=false --persist-to "${state}" --var ADMIN_KEY:test-admin-key --var TTC_KEY:test-ttc-key --var TTC_TARPIT_MS:0`,
              { cwd: fileURLToPath(new URL("..", import.meta.url)), shell: true, stdio: ["ignore", "pipe", "pipe"], detached: process.platform !== "win32" });
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("wrangler dev didn't start")), 60_000);
    const look = (d) => { if (/Ready on/.test(String(d))) { clearTimeout(timer); resolve(); } };
    dev.stdout.on("data", look);
    dev.stderr.on("data", look);
  });
});

after(() => {
  if (process.platform === "win32") spawn("taskkill", ["/pid", String(dev.pid), "/t", "/f"]);
  else process.kill(-dev.pid, "SIGTERM");
});

test("only authentic Holm notes (P-256 SPKI prefix) and Holm inboxes are accepted", async () => {
  assert.ok(isNoteFor(inbox(), note()));
  assert.ok(!isNoteFor(inbox(), `wnf1 ${"A".repeat(91)} ${"B".repeat(120)}`), "non-SPKI key prefix rejected");
  assert.ok(!isNoteFor(inbox(), card()));
  assert.ok(!isNoteFor(invite(), note()));
  assert.ok(!isNoteFor(inbox(), note("B".repeat(5000))));
  assert.ok(isLongValidNote(inbox(), note("B".repeat(5000))), "valid SPKI over 4 KB counts as long");
  assert.ok(!isLongValidNote(inbox(), "wnf1 " + "@".repeat(5000)), "garbage over 4 KB is forged, not long");
  assert.equal((await post(inbox(), "hello")).status, 400);
  assert.equal((await post(inbox(), `wnf1 ${"A".repeat(91)} ${"B".repeat(120)}`)).status, 400);
  assert.equal((await post("my-topic", note())).status, 404);
  assert.equal((await post(inbox(), note("B".repeat(5000)))).status, 400);
  assert.equal((await post(inbox(), note("B".repeat(9000)))).status, 413);
});

test("since as ntfy reads it", () => {
  assert.equal(parseSince("all"), 0);
  assert.equal(parseSince("1700000000"), 1700000000);
  assert.equal(parseSince("12h", 100000), 100000 - 43200);
  assert.equal(parseSince(""), null);
  assert.equal(parseSince("abc"), null);
});

test("a note is kept and found by polling, as ntfy answers, with relay security headers", async () => {
  const t = inbox();
  const sent = await post(t, note());
  assert.equal(sent.status, 200);
  assert.equal(sent.headers.get("x-content-type-options"), "nosniff");
  assert.equal(sent.headers.get("cache-control"), "no-store");
  assert.match(sent.headers.get("strict-transport-security") ?? "", /max-age=63072000/);
  const body = await sent.json();
  assert.equal(body.event, "message");
  const kept = await poll(t);
  assert.equal(kept.length, 1);
  assert.equal(kept[0].message, note());
  assert.equal(kept[0].event, "message");
  assert.equal(kept[0].id, body.id);
  assert.deepEqual(await poll(t, String(body.time + 1)), []);
  assert.equal((await fetch(`${BASE}/${t}/json`, { headers: HOLM_HEADERS })).status, 400, "no ntfy streaming: Holm follows with /ws");
});

test("an invite card waits at its code's inbox and invites reject WebSocket upgrades", async () => {
  const t = invite();
  assert.equal((await post(t, card())).status, 200);
  assert.equal((await poll(t, "12h"))[0].message, card());
  assert.deepEqual(await poll(invite(), "12h"), []);
  assert.equal(await wsHandshake(`/${t}/ws`, { "cf-connecting-ip": "10.210.1.1" }), 405, "invites use polling, not /ws");
});

test("Cache: no is delivered live but not kept", async () => {
  const t = await inboxFor(TOKEN);
  assert.equal((await post(t, note("P".repeat(60)), { "X-Cache": "no" })).status, 200);
  assert.deepEqual(await poll(t), []);
});

test("relay serves RFC 9116 /.well-known/security.txt and health banner on GET /", async () => {
  const root = await fetch(`${BASE}/`);
  assert.equal(root.status, 200);
  assert.match(await root.text(), /Holm relay/);
  const sec = await fetch(`${BASE}/.well-known/security.txt`);
  assert.equal(sec.status, 200);
  const txt = await sec.text();
  assert.match(txt, /Contact: mailto:djordje\.mojsilovic@avtoris\.studio/);
  assert.match(txt, /Policy: https:\/\/github\.com\/ademerci\/Holm\/blob\/main\/SECURITY\.md/);
});

function follow(t, since, token = TOKEN, extraHeaders = {}) {
  const ws = new WebSocket(`ws://127.0.0.1:${PORT}/${t}/ws${since != null ? `?since=${since}` : ""}`, {
    headers: { ...HOLM_HEADERS, "x-holm-read-token": token, ...extraHeaders },
  });
  const events = [];
  const waiters = [];
  ws.addEventListener("message", (e) => { events.push(JSON.parse(e.data)); waiters.splice(0).forEach((w) => w()); });
  const until = async (n) => {
    const deadline = Date.now() + 10_000;
    while (events.length < n) {
      if (Date.now() > deadline) throw new Error(`only ${events.length} of ${n} events`);
      await new Promise((r) => { waiters.push(r); setTimeout(r, 200); });
    }
    return events;
  };
  return { ws, events, until, opened: new Promise((r) => ws.addEventListener("open", r)) };
}

test("a follower gets the open event, what was kept, then new notes live", async () => {
  const t = inbox();
  await post(t, note("1".repeat(40)));
  const f = follow(t, "all");
  await f.opened;
  const [open, first] = await f.until(2);
  assert.equal(open.event, "open");
  assert.ok(open.time > 1_700_000_000);
  assert.equal(first.message, note("1".repeat(40)));
  await post(t, note("2".repeat(40)));
  await post(t, note("3".repeat(40)), { Cache: "no" }); // presence: live only
  const events = await f.until(4);
  assert.deepEqual(events.slice(2).map((e) => e.message), [note("2".repeat(40)), note("3".repeat(40))]);
  f.ws.close();
});

test("without since a follower gets only new notes", async () => {
  const t = inbox();
  await post(t, note("o".repeat(40)));
  const f = follow(t);
  await f.opened;
  await f.until(1);
  await post(t, note("n".repeat(40)));
  const events = await f.until(2);
  assert.equal(events[1].message, note("n".repeat(40)));
  assert.equal(events.length, 2);
  f.ws.close();
});

test("follower sending application data on listen-only /ws is immediately closed with 1008", async () => {
  const tok = "w".repeat(43);
  const t = await inboxFor(tok);
  const f = follow(t, null, tok, { "cf-connecting-ip": "10.211.1.1" });
  await f.opened;
  await f.until(1);
  const closed = new Promise((resolve) => f.ws.addEventListener("close", (e) => resolve(e.code)));
  f.ws.send("unsolicited frame");
  const code = await closed;
  assert.equal(code, 1008, "listen-only socket closes immediately on chatter");
});

test("an inbox enforces per-IP and per-topic minute quotas", async () => {
  const t = inbox();
  const ip1 = "10.201.1.1";
  const singleIp = [];
  for (let i = 0; i < 21; i++) {
    singleIp.push((await post(t, note(String(i).padStart(40, "x")), { "cf-connecting-ip": ip1 })).status);
  }
  assert.equal(singleIp.filter((s) => s === 200).length, 20, singleIp.join(","));
  assert.equal(singleIp.at(-1), 429);

  // Additional distinct IPs can fill up to the 60/min topic cap, then the 61st is rejected.
  const more = [];
  for (const addr of ["10.201.1.2", "10.201.1.3"]) {
    for (let i = 0; i < 20; i++) {
      more.push((await post(t, note(String(i).padStart(40, "y")), { "cf-connecting-ip": addr })).status);
    }
  }
  assert.equal(more.filter((s) => s === 200).length, 40, more.join(","));
  assert.equal((await post(t, note("z".repeat(40)), { "cf-connecting-ip": "10.201.1.4" })).status, 429);
});

test("IPv6 interface-ID rotation within a /64 shares per-IP topic quotas", async () => {
  const t = inbox();
  let ok = 0, limited = 0;
  for (let i = 1; i <= 21; i++) {
    const r = await post(t, note(String(i).padStart(40, "v")), { "cf-connecting-ip": `2001:db8:feed:1::${i.toString(16)}` });
    if (r.status === 200) ok++;
    if (r.status === 429) limited++;
  }
  assert.equal(ok, 20);
  assert.equal(limited, 1);
});

test("streaming body cap rejects oversized chunked and non-numeric Content-Length payloads", async () => {
  let chunksRead = 0;
  const stream = new ReadableStream({
    pull(controller) {
      chunksRead++;
      controller.enqueue(new Uint8Array(2048).fill(65));
      if (chunksRead >= 20) controller.close();
    },
  });
  const fakeReq = { headers: new Headers({ "content-length": "not-a-number" }), body: stream };
  assert.equal(await readTextCapped(fakeReq, MAX_BODY_BYTES), null);
  assert.ok(chunksRead <= 6, `stopped streaming early after ${chunksRead} chunks`);

  const t = inbox();
  const oversized = new ReadableStream({
    start(controller) {
      controller.enqueue(new TextEncoder().encode(`wnf1 ${FAKE_P256_SPKI} `));
      for (let i = 0; i < 10; i++) controller.enqueue(new TextEncoder().encode("B".repeat(1024)));
      controller.close();
    },
  });
  const res = await fetch(`${BASE}/${t}`, {
    method: "POST",
    body: oversized,
    duplex: "half",
    headers: { ...HOLM_HEADERS, "cf-connecting-ip": "10.202.2.2" },
  });
  assert.equal(res.status, 413);
});

test("GET /json is rate-limited per IP", async () => {
  const tok = "r".repeat(43);
  const t = await inboxFor(tok);
  const readIp = "10.203.3.3";
  let lastStatus = 0;
  let okCount = 0;
  for (let i = 0; i < 61; i++) {
    const r = await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM_HEADERS, "x-holm-read-token": tok, "cf-connecting-ip": readIp } });
    lastStatus = r.status;
    if (r.status === 200) okCount++;
  }
  assert.equal(okCount, 60);
  assert.equal(lastStatus, 429);
});

function wsHandshake(path, headers = {}) {
  return new Promise((resolve, reject) => {
    const req = http.request({
      host: "127.0.0.1",
      port: PORT,
      path,
      method: "GET",
      headers: {
        connection: "Upgrade",
        upgrade: "websocket",
        "sec-websocket-version": "13",
        "sec-websocket-key": Buffer.from(crypto.getRandomValues(new Uint8Array(16))).toString("base64"),
        ...HOLM_HEADERS,
        ...headers,
      },
    });
    req.on("upgrade", (res, socket) => {
      socket.destroy();
      resolve(res.statusCode ?? 101);
    });
    req.on("response", (res) => {
      res.resume();
      res.on("end", () => resolve(res.statusCode));
    });
    req.on("error", reject);
    req.end();
  });
}

test("excess WebSocket followers are rejected with 429 instead of evicting existing ones", async () => {
  const tok = "f".repeat(43);
  const t = await inboxFor(tok);
  const followers = [];
  try {
    for (let i = 0; i < 8; i++) {
      const f = follow(t, null, tok);
      await f.opened;
      await f.until(1);
      followers.push(f);
    }
    const ninthStatus = await wsHandshake(`/${t}/ws`, { "x-holm-read-token": tok, "cf-connecting-ip": "10.204.4.4" });
    assert.equal(ninthStatus, 429);

    await post(t, note("S".repeat(40)), { "cf-connecting-ip": "10.204.4.5" });
    const events = await followers[0].until(2);
    assert.equal(events[1].message, note("S".repeat(40)));
  } finally {
    for (const f of followers) { try { f.ws.close(); } catch {} }
  }
});

test("wnf-* inbox binds X-Holm-Read-Token and rejects unauthorized reads and empty-inbox squatting", async () => {
  const t = inbox();
  const tokenA = "a".repeat(43);
  const tokenB = "b".repeat(43);

  // Reading a brand-new empty inbox with a non-owner token is refused (blocks empty-DO SQLite spam & pre-connect squatting).
  const emptyRead = await fetch(`${BASE}/${t}/json?poll=1&since=all`, {
    headers: { ...HOLM_HEADERS, "x-holm-read-token": tokenA, "cf-connecting-ip": "10.205.5.4" },
  });
  assert.equal(emptyRead.status, 401);

  await post(t, note("R".repeat(40)), { "cf-connecting-ip": "10.205.5.5" });

  // Malformed token is rejected even before binding.
  const badFmt = await fetch(`${BASE}/${t}/json?poll=1&since=all`, {
    headers: { ...HOLM_HEADERS, "x-holm-read-token": "too-short", "cf-connecting-ip": "10.205.5.6" },
  });
  assert.equal(badFmt.status, 401);

  // First valid token binds read_hash on a legacy inbox with existing notes.
  const first = await poll(t, "all", { "x-holm-read-token": tokenA, "cf-connecting-ip": "10.205.5.6" });
  assert.equal(first.length, 1);
  assert.equal(first[0].message, note("R".repeat(40)));

  // Subsequent unauthenticated or wrong-token reads on /json and /ws are rejected with 401.
  const unauthJson = await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM_HEADERS, "cf-connecting-ip": "10.205.5.7" } });
  assert.equal(unauthJson.status, 401);
  const wrongJson = await fetch(`${BASE}/${t}/json?poll=1&since=all`, {
    headers: { ...HOLM_HEADERS, "x-holm-read-token": tokenB, "cf-connecting-ip": "10.205.5.7" },
  });
  assert.equal(wrongJson.status, 401);
  assert.equal(await wsHandshake(`/${t}/ws`, { "cf-connecting-ip": "10.205.5.7" }), 401);
  assert.equal(await wsHandshake(`/${t}/ws`, { "x-holm-read-token": tokenB, "cf-connecting-ip": "10.205.5.7" }), 401);

  // Matching token succeeds on both /json and /ws.
  const again = await poll(t, "all", { "x-holm-read-token": tokenA, "cf-connecting-ip": "10.205.5.6" });
  assert.equal(again.length, 1);
  assert.equal(await wsHandshake(`/${t}/ws`, { "x-holm-read-token": tokenA, "cf-connecting-ip": "10.205.5.6" }), 101);
});

test("v2 inbox reclaim immediately closes squatter WebSockets and frees SOCKETS for the real owner", async () => {
  // No token is always refused.
  const fresh = inbox();
  assert.equal((await fetch(`${BASE}/${fresh}/json?poll=1&since=all`, { headers: { ...HOLM_HEADERS, "cf-connecting-ip": "10.207.7.1" } })).status, 401);
  assert.equal(await wsHandshake(`/${fresh}/ws`, { "cf-connecting-ip": "10.207.7.1" }), 401);

  // Holm 2.4.2+ v2 inbox: if a squatter attaches after a note arrived, owner reclaim kicks all squatter sockets (4001).
  const owner = "o".repeat(43), squatter = "s".repeat(43);
  const t = await inboxFor(owner);
  await post(t, note("Q".repeat(40)), { "cf-connecting-ip": "10.207.7.2" });
  const sq = follow(t, "all", squatter, { "cf-connecting-ip": "10.207.7.3" });
  await sq.opened;
  await sq.until(2);
  const sqClosed = new Promise((resolve) => sq.ws.addEventListener("close", (e) => resolve(e.code)));

  // Real owner connects via /ws -> reclaims read_hash AND kicks the squatter immediately.
  const own = follow(t, "all", owner, { "cf-connecting-ip": "10.207.7.4" });
  await own.opened;
  await own.until(2);
  assert.equal(await sqClosed, 4001, "squatter WebSocket closed with 4001 on owner reclaim");
  own.ws.close();

  const locked = await fetch(`${BASE}/${t}/json?poll=1&since=all`, { headers: { ...HOLM_HEADERS, "x-holm-read-token": squatter, "cf-connecting-ip": "10.207.7.3" } });
  assert.equal(locked.status, 401);
});

test("per-sender invite ring-buffer quota prevents one sender from evicting other cards", async () => {
  const t = invite();
  const realCard = `hinv1 ${"R".repeat(80)}`;
  assert.equal((await post(t, realCard, { "cf-connecting-ip": "10.212.1.1" })).status, 200);
  // Another sender hits their 6/hour invite cap -> 7th is rejected with 429, and realCard remains intact.
  for (let i = 0; i < 6; i++) {
    assert.equal((await post(t, `hinv1 ${String(i).padStart(80, "Z")}`, { "cf-connecting-ip": "10.212.1.2" })).status, 200);
  }
  assert.equal((await post(t, `hinv1 ${"X".repeat(80)}`, { "cf-connecting-ip": "10.212.1.2" })).status, 429);
  const kept = await poll(t, "12h");
  assert.ok(kept.some((c) => c.message === realCard), "legitimate invite card preserved");
});

test("only a WebSocket follows", async () => {
  assert.equal((await fetch(`${BASE}/${inbox()}/ws`, { headers: HOLM_HEADERS })).status, 426);
  assert.equal((await fetch(`${BASE}/${inbox()}/other`, { headers: HOLM_HEADERS })).status, 405);
});

test("relay refuses HolyNotch Bridge and non-Holm clients while accepting older Holm clients", async () => {
  const t = inbox();
  const inv = invite();
  const bridgeIp = "10.209.9.1";

  // Legacy Holm 1.18..2.9 (User-Agent: Holm-Friends/1 without X-Holm-Client) still works.
  assert.equal((await fetch(`${BASE}/${t}`, {
    method: "POST", body: note("L".repeat(40)),
    headers: { "user-agent": "Holm-Friends/1", "cf-connecting-ip": bridgeIp },
  })).status, 200);

  // HolyNotch Bridge (bare HttpClient without User-Agent, or fork User-Agent / headers) is rejected with 403.
  assert.equal((await fetch(`${BASE}/${t}`, { method: "POST", body: note("B".repeat(40)), headers: { "user-agent": "", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/${inv}`, { method: "POST", body: card(), headers: { "user-agent": "", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/${inv}/json?poll=1&since=0`, { headers: { "user-agent": "", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/${t}`, { method: "POST", body: note("B".repeat(40)), headers: { "user-agent": "HolyNotch/2.5", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/${t}`, { method: "POST", body: note("B".repeat(40)), headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holynotch/1", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/${t}`, { method: "POST", body: note("B".repeat(40)), headers: { "user-agent": "Holm-Friends/1", origin: "https://holynotch.62-83-85-236.sslip.io", "cf-connecting-ip": bridgeIp } })).status, 403);
  assert.equal(await wsHandshake(`/${t}/ws`, { "user-agent": "HolyNotch/2.5", "x-holm-read-token": TOKEN, "cf-connecting-ip": bridgeIp }), 403);
});

test("topic claim cap limits new distinct topics per IP", async () => {
  const churnIp = "10.208.8.8";
  const statuses = [];
  for (let i = 0; i < 21; i++) {
    statuses.push((await post(invite(), card(), { "cf-connecting-ip": churnIp })).status);
  }
  assert.equal(statuses.slice(0, 20).every((s) => s === 200), true, statuses.join(","));
  assert.equal(statuses[20], 429);
});

test("the admin page has strict security headers, enforces methods/origins, and supports POST /admin/auth sessions", async () => {
  const page = await fetch(`${BASE}/admin`);
  assert.equal(page.status, 200);
  assert.equal(page.headers.get("x-frame-options"), "DENY");
  assert.equal(page.headers.get("x-content-type-options"), "nosniff");
  assert.equal(page.headers.get("referrer-policy"), "no-referrer");
  assert.match(page.headers.get("strict-transport-security") ?? "", /max-age=63072000/);
  assert.match(page.headers.get("permissions-policy") ?? "", /camera=\(\)/);
  assert.equal(page.headers.get("cross-origin-opener-policy"), "same-origin");
  assert.equal(page.headers.get("cross-origin-resource-policy"), "same-origin");
  const csp = page.headers.get("content-security-policy") ?? "";
  assert.match(csp, /default-src 'none'/);
  assert.match(csp, /frame-ancestors 'none'/);
  const nonceMatch = /script-src 'nonce-([A-Za-z0-9_-]+)'/.exec(csp);
  assert.ok(nonceMatch, "CSP must carry a script nonce");
  const html = await page.text();
  assert.match(html, /<title>Holm relay<\/title>/);
  assert.ok(!html.includes("fonts.googleapis.com"), "no external font origin");
  assert.ok(html.includes(`<script nonce="${nonceMatch[1]}">`), "inline script uses CSP nonce");
  assert.ok(html.includes("(() => {"), "inline script is IIFE-isolated from third-party MapLibre GL");
  assert.ok(!html.includes('"k." +'), "admin.html never sends raw key in Sec-WebSocket-Protocol");
  assert.ok(html.includes("v.nextSeq"), "admin.html Check the chain follows paginated /admin/ttc/verify");
  assert.match(csp, /font-src 'self'/);

  // Verify inline console JS parses cleanly.
  const scriptBody = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)?.[1];
  assert.ok(scriptBody, "inline script present");
  assert.doesNotThrow(() => new Function(scriptBody), "admin.html inline JS has valid syntax");

  const font = await fetch(`${BASE}/admin/allo.woff2`);
  assert.equal(font.status, 200);
  assert.equal(font.headers.get("content-type"), "font/woff2");
  assert.equal(font.headers.get("x-content-type-options"), "nosniff");
  assert.match(font.headers.get("cache-control") ?? "", /immutable/);
  assert.equal(new TextDecoder().decode((await font.arrayBuffer()).slice(0, 4)), "wOF2");

  // Strict method & Origin checks on admin endpoints.
  const adminIp = "10.206.6.6";
  assert.equal((await fetch(`${BASE}/admin/stats`, { method: "POST", headers: { authorization: "Bearer test-admin-key", "cf-connecting-ip": adminIp } })).status, 405);
  assert.equal((await fetch(`${BASE}/admin`, { method: "POST", headers: { "cf-connecting-ip": adminIp } })).status, 405);
  assert.equal((await fetch(`${BASE}/admin/stats`, { headers: { authorization: "Bearer test-admin-key", origin: "https://evil.example", "cf-connecting-ip": adminIp } })).status, 403);
  assert.equal((await fetch(`${BASE}/admin/stats`, { headers: { authorization: "Bearer test-admin-key", "sec-fetch-site": "cross-site", "cf-connecting-ip": adminIp } })).status, 403);

  assert.equal((await fetch(`${BASE}/admin/stats`, { headers: { "cf-connecting-ip": adminIp } })).status, 401);
  assert.equal((await fetch(`${BASE}/admin/stats`, { headers: { authorization: "Bearer wrong", "cf-connecting-ip": adminIp } })).status, 401);

  // Exchange ADMIN_KEY at POST /admin/auth for a short-lived HMAC session token.
  const authRes = await fetch(`${BASE}/admin/auth`, {
    method: "POST",
    body: JSON.stringify({ key: "test-admin-key" }),
    headers: { "content-type": "application/json", "cf-connecting-ip": adminIp },
  });
  assert.equal(authRes.status, 200);
  const { token, expiresAt } = await authRes.json();
  assert.match(token, /^hs1\./);
  assert.ok(expiresAt > Math.floor(Date.now() / 1000));

  // Both session token and Bearer ADMIN_KEY work on /admin/stats.
  const statsBySession = await fetch(`${BASE}/admin/stats`, { headers: { authorization: `Bearer ${token}`, "cf-connecting-ip": adminIp } });
  assert.equal(statsBySession.status, 503);
  assert.equal((await statsBySession.json()).error, "analytics not configured");
  const stats = await fetch(`${BASE}/admin/stats`, { headers: { authorization: "Bearer test-admin-key", "cf-connecting-ip": adminIp } });
  assert.equal(stats.status, 503);

  const missing = await fetch(`${BASE}/admin/other`, { headers: { "cf-connecting-ip": adminIp } });
  assert.equal(missing.status, 404);
  assert.equal(missing.headers.get("x-frame-options"), "DENY");
  assert.equal(missing.headers.get("x-content-type-options"), "nosniff");
  assert.equal(missing.headers.get("referrer-policy"), "no-referrer");
  assert.match(missing.headers.get("content-security-policy") ?? "", /default-src 'none'/);

  // Per-IP failure-only throttle on /admin/stats (5 wrong attempts / 10 min + Retry-After).
  const rateIp = "10.206.6.7";
  const statuses = [];
  let retryAfter = null;
  for (let i = 0; i < 6; i++) {
    const r = await fetch(`${BASE}/admin/stats`, { headers: { authorization: "Bearer wrong", "cf-connecting-ip": rateIp } });
    statuses.push(r.status);
    if (r.status === 429) retryAfter = r.headers.get("retry-after");
  }
  assert.equal(statuses.slice(0, 5).every((s) => s === 401), true, statuses.join(","));
  assert.equal(statuses[5], 429);
  assert.equal(retryAfter, "600");
});
