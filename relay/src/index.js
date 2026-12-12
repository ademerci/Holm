// Holm relay: the inbox server for Holm's friend notes, on Cloudflare Workers with one Durable Object per inbox.
//
// It speaks the small part of the ntfy protocol Holm uses, so older Holm versions can leave notes here too:
//   POST /<topic>                    leave a note (text body); "Cache: no" delivers it live without keeping it
//   GET  /<topic>/json?poll=1&since= the notes kept since a time (Unix seconds, or 12h, 30m, all), one JSON per line
// and one thing ntfy doesn't have, which only Holm 1.18+ uses:
//   GET  /<topic>/ws?since=          a WebSocket: an "open" event, the kept notes since then, then each new note live
//
// The notes are sealed by Holm end to end (Friends.cs, FriendInvite.cs); this server only sees ciphertext and the inbox
// name. It takes nothing but Holm notes, keeps an inbox's last notes for a week (an invite card for 12 hours) and sleeps
// between notes: a waiting WebSocket costs nothing while its Durable Object hibernates.
//
// TTC (Track, Trap, Catch; ttc-rules.js, sentinel.js, ttc-admin.js) stands at the door of every request: it tracks
// each one, flags what no Holm does, traps clients that go too far without telling them, and shows them on /admin/ttc.

import { DurableObject } from "cloudflare:workers";
import {
  isInvite,
  isLongValidNote,
  isNoteFor,
  isTopic,
  parseSince,
  now,
  extractReadToken,
  inboxFor,
  readTextCapped,
  INBOX_TTL,
  INVITE_TTL,
  MAX_BODY_BYTES,
  P256_SPKI_PREFIX,
} from "./notes.js";
import { admin, inboxHash, track } from "./stats.js";
import { bytesToBase64Url, createLimiter, hasForkMarker, isHolmClient, requestIp, withAdminHeaders, withRelayHeaders } from "./security.js";
import { clientOf, decoyInbox, recordCleanHolmFp, report, reportFromInbox, tap, trapState, trust } from "./sentinel.js";
import { ttcAdmin } from "./ttc-admin.js";
import { hasBrowserMarks, isBait, rawPathnameOf, robotsTxt, securityTxt, signalFor } from "./ttc-rules.js";

export { Sentinel } from "./sentinel.js";

const INBOX_KEEP = 300, INVITE_KEEP = 20; // notes kept per inbox: the oldest go first
const INBOX_SENDER_KEEP = 60, INVITE_SENDER_KEEP = 6; // max ring-buffer slots one sender may hold (20% of inbox)
const TOPIC_PER_MINUTE = 60; // notes one inbox takes per minute across all senders
const IP_TOPIC_PER_MINUTE = 20; // notes one address may send to one inbox per minute
const INBOX_IP_KEPT_PER_HOUR = 100; // kept notes one address may send to one inbox per hour (< INBOX_KEEP)
const INVITE_IP_KEPT_PER_HOUR = 6; // kept cards one address may send to one invite per hour (< INVITE_KEEP)
const INBOX_IP_LIVE_PER_HOUR = 180; // Cache: no live notes one address may send to one inbox per hour
const READ_PER_MINUTE = 60; // fallback per-address read/ws cap when READ_LIMIT binding isn't present
const POSTS_PER_IP = 120; // local edge fallback per-address POST cap when POST_LIMIT isn't bound
const HTTP_RATE = 300; // edge per-address cap across all routes including / and 404s
const SOCKET_RATE = 30; // edge per-address WebSocket upgrade cap per minute
const TRAPPED_RATE = 30; // dedicated per-trapped-client cap/min so trapped floods can't burn AE/Worker budgets
const MAX_SHADOW_WS_PER_CLIENT = 2; // max concurrent non-hibernated shadow WebSockets per trapped client
const MAX_SHADOW_WS_TOTAL = 64; // isolate-wide shadow WebSocket cap
const SHADOW_WS_TTL_MS = 60_000; // auto-close idle shadow WebSockets so trapped clients can't pin isolates
const NEW_TOPICS_PER_IP = 20, MAX_SEEN_TOPICS = 50_000, TOPIC_MEMORY_TTL = 86_400_000;
const SOCKETS = 8; // one identity can follow its inbox from a few PCs (Holm account)
const AUTH_TTL = 30 * 24 * 3600; // rolling 30-day TTL for an inbox's registered read-token hash
const AUTH_REFRESH_THRESHOLD = 15 * 24 * 3600;
const MAX_TRACKED_IPS = 256;

// Edge limits are per isolate (LRU-bounded); the Durable Object below adds authoritative per-topic limits.
const httpLimit = createLimiter(HTTP_RATE, 60);
const socketLimit = createLimiter(SOCKET_RATE, 60);
const ipPostLimit = createLimiter(POSTS_PER_IP, 60);
const ipTopicLimit = createLimiter(IP_TOPIC_PER_MINUTE, 60, 20_000);
const newTopicLimit = createLimiter(NEW_TOPICS_PER_IP, 3600);
const readLimit = createLimiter(READ_PER_MINUTE, 60, 2048);
const trappedLimit = createLimiter(TRAPPED_RATE, 60, 10_000);
const adminFailCounter = createLimiter(10, 600, 10_000);
const seenTopics = new Map();
let nextTopicSweep = 0;

// Active trapped shadow WebSockets in this isolate: tag -> Set<WebSocket>
const shadowSockets = new Map();
let totalShadowSockets = 0;

function json(status, body, extraHeaders = {}) {
  return new Response(JSON.stringify(body) + "\n", {
    status,
    headers: { "content-type": "application/json", ...extraHeaders },
  });
}
const fail = (status, error, extraHeaders = {}) => json(status, { code: status, error }, extraHeaders);

const ID_ALPHABET = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
function randomId() {
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  return Array.from(bytes, (b) => ID_ALPHABET[b % 62]).join("");
}

async function sha256Bytes(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return new Uint8Array(digest);
}

function bytesToHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Counter-mode SHA-256 deterministic byte expansion (no 32-byte cyclic repetition). */
async function honeyBytes(seedPrefix, count) {
  const out = new Uint8Array(count);
  let pos = 0, block = 0;
  while (pos < count) {
    const digest = await sha256Bytes(`${seedPrefix}\0${block++}`);
    const take = Math.min(digest.length, count - pos);
    out.set(digest.subarray(0, take), pos);
    pos += take;
  }
  return out;
}

/** Encode exact raw byte counts as canonical unpadded base64url (valid padding bits & lengths, never len % 4 === 1). */
async function honeyB64Bytes(seedPrefix, byteCount) {
  return bytesToBase64Url(await honeyBytes(seedPrefix, byteCount));
}

async function honeyId(seedPrefix) {
  const bytes = await honeyBytes(seedPrefix, 12);
  let s = "";
  for (let i = 0; i < 12; i++) s += ID_ALPHABET[bytes[i] % 62];
  return s;
}

/**
 * Indistinguishable honeypot notes for a trapped client:
 * - Timestamps are anchored to the current 6-hour UTC bucket (steady across repeated polls, never drifting forward).
 * - Note IDs are deterministic per (topic, bucket, index).
 * - Payloads encode raw counter-mode SHA-256 byte buffers as canonical base64url (exact 64-byte P-256 point tail ->
 *   86 base64url chars ending in [AQgw]; valid raw ciphertext/card byte counts -> never impossible base64url lengths).
 */
async function honeyNotes(topic, since, t = now()) {
  const bucket = Math.floor(t / 21_600); // 6-hour stable epoch
  const anchor = bucket * 21_600;
  const seed = await sha256Bytes(`honey-v2\0${topic}\0${bucket}`);
  const count = isInvite(topic) ? 1 + (seed[0] % 2) : 2 + (seed[0] % 4);
  const invite = isInvite(topic);
  const notes = [];
  for (let i = 0; i < count; i++) {
    const time = anchor - (count - i) * (900 + (seed[i + 1] % 1200));
    const id = await honeyId(`honey-v2\0${topic}\0${bucket}\0id${i}`);
    let message;
    if (invite) {
      const cardBytes = 110 + (seed[i + 8] % 72); // 12 nonce + 16 tag + 82..153 plaintext bytes
      message = `hinv1 ${await honeyB64Bytes(`honey-v2\0${topic}\0${bucket}\0card${i}`, cardBytes)}`;
    } else {
      const pubTail = await honeyB64Bytes(`honey-v2\0${topic}\0${bucket}\0pub${i}`, 64); // 64 bytes -> 86 canonical b64url chars ending in [AQgw]
      const ctBytes = 72 + (seed[i + 8] % 112); // 12 nonce + 16 tag + 44..155 plaintext bytes
      const ct = await honeyB64Bytes(`honey-v2\0${topic}\0${bucket}\0ct${i}`, ctBytes);
      message = `wnf1 ${P256_SPKI_PREFIX}${pubTail} ${ct}`;
    }
    if (since == null || time >= since) notes.push({ id, time, message });
  }
  return notes;
}

/** Adaptive progressive tarpit scaled by visit tier with realistic jitter (honors env.TTC_TARPIT_MS in tests). */
function tarpitMs(env, tier = 0, path = "/") {
  if (/^\d{1,5}$/.test(env?.TTC_TARPIT_MS ?? "")) return Number(env.TTC_TARPIT_MS);
  if (path === "/") return 250 + Math.floor(Math.random() * 350);
  const ranges = [
    [500, 700],    // tier 0: 0.5–1.2 s
    [1500, 2000],  // tier 1: 1.5–3.5 s
    [3000, 3000],  // tier 2: 3.0–6.0 s
    [5000, 4000],  // tier 3: 5.0–9.0 s
  ];
  const [base, span] = ranges[Math.max(0, Math.min(3, Number(tier) || 0))];
  return base + Math.floor(Math.random() * span);
}

/** Progressive tarpit on failed admin auth attempts (honors env.TTC_TARPIT_MS in tests). */
function adminFailTarpitMs(env, tier = 0) {
  if (/^\d{1,5}$/.test(env?.TTC_TARPIT_MS ?? "")) return Number(env.TTC_TARPIT_MS);
  const base = Math.min(4000, 400 * Math.pow(2, Math.min(3, tier)));
  return base + Math.floor(Math.random() * 400);
}

function hexToBytes(hex) {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

/** Bound topic churn with LRU eviction so flooding random topics can never cause a global 503 lockout. */
function claimTopic(topic, ip) {
  const t = Date.now();
  if (t >= nextTopicSweep) {
    nextTopicSweep = t + 60_000;
    for (const [name, seen] of seenTopics) if (seen <= t - TOPIC_MEMORY_TTL) seenTopics.delete(name);
  }
  const seen = seenTopics.get(topic);
  if (seen != null && seen > t - TOPIC_MEMORY_TTL) {
    // Refresh MRU position so active legitimate inboxes are never evicted first.
    seenTopics.delete(topic);
    seenTopics.set(topic, t);
    return null;
  }
  seenTopics.delete(topic);
  if (!newTopicLimit.consume(ip)) return 429;
  if (seenTopics.size >= MAX_SEEN_TOPICS) {
    for (const [name, ts] of seenTopics) if (ts <= t - TOPIC_MEMORY_TTL) seenTopics.delete(name);
    while (seenTopics.size >= MAX_SEEN_TOPICS) seenTopics.delete(seenTopics.keys().next().value);
  }
  seenTopics.set(topic, t);
  return null;
}

async function allowRead(env, ip) {
  const limiter = env.READ_LIMIT ?? env.POST_LIMIT;
  if (limiter && !(await limiter.limit({ key: `read:${ip}` })).success) return false;
  return readLimit.consume(ip);
}

/** The sender's country as Cloudflare sees it, two letters; XX when unknown (Tor, local tests). Never stored with an inbox. */
const countryOf = (request) => (/^[A-Z]{2}$/.test(request.cf?.country ?? "") && request.cf.country !== "T1" ? request.cf.country : "XX");

/** The Holm version in X-Holm-Client ("holm/2.9.2"); "2" for 2.x clients that sent only the major, "1.x" for none. */
const versionOf = (request) => /^holm\/(\d{1,3}(?:\.\d{1,3}){0,2})$/.exec(request.headers.get("x-holm-client")?.trim() ?? "")?.[1] ?? "1.x";

/** What a request was, for the counts (stats.js); null for the plain home page. */
function kindOf(request, url, response, topic) {
  if (!topic) return null;
  if (response.status >= 400) return "refused";
  if (request.method === "POST" || request.method === "PUT") {
    if (isInvite(topic)) return "invite";
    return /^no$/i.test(request.headers.get("cache") ?? request.headers.get("x-cache") ?? "") ? "live" : "note";
  }
  return url.pathname.endsWith("/ws") ? "open" : "poll";
}

function trackShadowSocket(tag, ws, ttlMs) {
  let set = shadowSockets.get(tag);
  if (!set) { set = new Set(); shadowSockets.set(tag, set); }
  if (set.size >= MAX_SHADOW_WS_PER_CLIENT || totalShadowSockets >= MAX_SHADOW_WS_TOTAL) return false;
  set.add(ws);
  totalShadowSockets++;
  let closed = false;
  const release = () => {
    if (closed) return;
    closed = true;
    clearTimeout(timer);
    if (set.delete(ws)) totalShadowSockets = Math.max(0, totalShadowSockets - 1);
    if (set.size === 0) shadowSockets.delete(tag);
  };
  const timer = setTimeout(() => {
    try { ws.close(1000, "idle"); } catch { /* closed */ }
    release();
  }, ttlMs);
  ws.addEventListener("close", (e) => {
    release();
    try { ws.close(e.code === 1005 ? 1000 : e.code, "bye"); } catch { /* closed */ }
  });
  ws.addEventListener("error", release);
  ws.addEventListener("message", () => {
    release();
    try { ws.close(1008, "listen only"); } catch { /* closed */ }
  });
  return true;
}

export default {
  async fetch(request, env, ctx) {
    const rawPath = rawPathnameOf(request.url);
    const url = new URL(request.url);
    const path = url.pathname;
    const adminPath = path === "/admin" || path.startsWith("/admin/");
    const finish = (response) => (adminPath ? withAdminHeaders(response) : withRelayHeaders(response));
    const ip = requestIp(request);
    try {
      // TTC checkpoint on the way in: who is asking (a keyed hash of normalized IP/prefix, never the raw address).
      const client = await clientOf(request, env);
      const probe = {};
      if (!httpLimit.consume(ip)) {
        report(env, ctx, client, { signal: "flood", method: request.method, path: "-", status: 429 });
        return finish(fail(429, "too many requests, wait a minute"));
      }
      if (adminPath) {
        // Admin endpoints always allow the real key through, while logging/tarpitting failed attempts and rejecting bad origins.
        const ttc = path === "/admin/ttc" || path.startsWith("/admin/ttc/");
        const response = (await (ttc ? ttcAdmin(request, env, path, probe) : admin(request, env, path, probe))) ?? fail(404, "no such page");
        if (probe.adminOk && probe.grantTrust && path !== "/admin/ttc/untrust") {
          await trust(env, ctx, client);
        } else if (probe.adminTried && response.status === 401) {
          adminFailCounter.hit(ip);
          const fails = adminFailCounter.count(ip);
          const delay = adminFailTarpitMs(env, Math.max(0, fails - 1));
          if (delay > 0) await sleep(delay);
          report(env, ctx, client, { signal: "adminkey", method: request.method, path, status: 401 });
          await track(env, "refused", "", "401", "", { client: client.day, verdict: "flag", signal: "adminkey" });
          await seen(env, ctx, client, "flag", { m: request.method, k: "refused", s: 401, p: path, sig: "adminkey" });
        } else if (response.status === 404) {
          report(env, ctx, client, { signal: "stray", method: request.method, path, status: 404 });
          await seen(env, ctx, client, "flag", { m: request.method, k: "refused", s: 404, p: path, sig: "stray" });
        }
        if (response.status === 101) return response; // the live console's WebSocket: a 101 can't be copied
        return finish(response);
      }
      if (path === "/.well-known/security.txt") {
        if (request.method !== "GET" && request.method !== "HEAD") return finish(fail(405, "not here"));
        return finish(new Response(request.method === "HEAD" ? null : securityTxt(), {
          headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "public, max-age=3600" },
        }));
      }
      if (path === "/robots.txt") {
        if (request.method !== "GET" && request.method !== "HEAD") return finish(fail(405, "not here"));
        return finish(new Response(request.method === "HEAD" ? null : robotsTxt(await decoyInbox(env)), {
          headers: { "content-type": "text/plain; charset=utf-8" },
        }));
      }

      const topic = path.split("/").filter(Boolean)[0];
      const inbox = topic && isTopic(topic) ? await inboxHash(topic) : "";
      const event = (signal, status) => ({ signal, method: request.method, status, inbox, path: inbox ? "" : path });

      // Check isTrapped BEFORE hard traps so already-trapped clients cannot bypass tarpit/caps by hitting bait/decoy.
      const isWsUpgrade = request.method === "GET" && path.endsWith("/ws") && request.headers.get("upgrade")?.toLowerCase() === "websocket";
      const trap = await trapState(env, ctx, client);
      if (trap.trapped) {
        if (!trappedLimit.consume(client.tag)) {
          // Shed trapped floods without writing Analytics Engine points or running tarpit timers.
          return finish(fail(429, "too many requests, wait a minute"));
        }
        const tarpit = tarpitMs(env, trap.tier, path);
        if (tarpit > 0 && !isWsUpgrade) await sleep(tarpit);
        const response = await shadow(request, url, true, client.tag, env);
        report(env, ctx, client, event("trapped", response.status));
        await track(env, "trapped", topic, String(response.status), "", { client: client.day, verdict: "trapped" });
        await seen(env, ctx, client, "trapped", { m: request.method, k: "trapped", s: response.status, p: inbox ? `inbox ${inbox}` : path, sig: "trapped" });
        return finish(response);
      }

      // Hard traps: what no Holm ever does traps at once. ALWAYS route through shadow() so pre-normalization traversal
      // (e.g. POST /x/../wnf-<victim>) can never reach a real Inbox Durable Object on the trap-closing request.
      const decoy = await decoyInbox(env);
      const hard = decoy && topic === decoy ? "decoy" : isBait(path, rawPath) ? "bait" : hasForkMarker(request) ? "fork" : null;
      if (hard) {
        const response = await shadow(request, url, hard === "decoy", client.tag, env);
        report(env, ctx, client, event(hard, response.status));
        await track(env, "trapped", topic, String(response.status), "", { client: client.day, verdict: "trap", signal: hard });
        await seen(env, ctx, client, "trap", { m: request.method, k: "trapped", s: response.status, p: inbox ? `inbox ${inbox}` : path, sig: hard });
        return finish(response);
      }

      let response;
      if (request.method === "GET" && path.endsWith("/ws") && request.headers.get("upgrade")?.toLowerCase() === "websocket" && !socketLimit.consume(ip)) {
        response = fail(429, "too many WebSocket connections, wait a minute");
      } else {
        response = await route(request, env, url, ip, probe, client);
      }

      // TTC checkpoint on the way out: what the answer says about the request.
      const signal = signalFor({ method: request.method, path, rawPath, status: response.status, topic: inbox ? topic : "", reason: probe.reason })
        ?? (inbox && client.family === "holm" && hasBrowserMarks(request.headers) ? "spoof" : null);
      if (signal) report(env, ctx, client, event(signal, response.status));
      const kind = kindOf(request, url, response, topic);
      if (kind) await track(env, kind, topic, kind === "refused" ? String(response.status) : "", "", { client: client.day, verdict: signal ? "flag" : "", signal: signal ?? "" });
      // Where and which Holm connects, counted apart from any inbox so it can't be tied to one.
      if (kind === "open") {
        await track(env, "client", "", countryOf(request), versionOf(request));
        if (!signal && client.family === "holm") recordCleanHolmFp(env, ctx, client);
      }
      await seen(env, ctx, client, signal ? "flag" : "clean", { m: request.method, k: kind ?? "", s: response.status, p: signal ? (inbox ? `inbox ${inbox}` : path) : "", sig: signal ?? "" });
      return finish(response);
    } catch (e) {
      console.error(`relay request failed (${e?.status ?? "internal"})`);
      return finish(fail(500, "internal error"));
    }
  },
};

/**
 * One finished request, for Watch: counted by country and verdict, without its inbox or client, so the console can
 * show the past (stats.js history), and sent to the live view while an admin watches (sentinel.js tap).
 */
async function seen(env, ctx, client, verdict, info) {
  await track(env, "geo", "", client.country, verdict === "clean" && client.family === "holm" ? "holm" : verdict);
  tap(env, ctx, client, verdict, info);
}

/**
 * What a trapped client gets: realistic answers, but nothing reaches an inbox and nothing real leaves one.
 * Enforces shadow WebSocket caps and idle auto-close so trapped clients cannot hold unbounded isolate sockets.
 */
async function shadow(request, url, honey = false, clientTag = "shadow", env = {}) {
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts.length === 0) {
    if (request.method !== "GET" && request.method !== "HEAD") return fail(405, "not here");
    return new Response(request.method === "HEAD" ? null : "Holm relay: inboxes for Holm's friend notes.\n", {
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }
  const topic = parts[0];
  if (!isTopic(topic) || parts.length > 2) return fail(404, "no such inbox");
  if (!isHolmClient(request, env)) return fail(403, "Holm clients only");
  const action = parts[1] ?? "";
  if ((request.method === "POST" || request.method === "PUT") && action === "") {
    const text = await readTextCapped(request, MAX_BODY_BYTES);
    if (text === null) return fail(413, "note too large");
    if (!isNoteFor(topic, text)) return fail(400, "not a Holm note");
    return json(200, { id: randomId(), time: now(), event: "message", topic, message: text });
  }
  if (request.method === "GET" && action === "json") {
    if (!["1", "true", "yes"].includes(url.searchParams.get("poll") ?? "")) return fail(400, "only polling: use /ws to follow");
    if (!isInvite(topic) && !extractReadToken(request).token) return fail(401, "unauthorized");
    const notes = honey ? await honeyNotes(topic, parseSince(url.searchParams.get("since"))) : [];
    const body = notes.map((n) => JSON.stringify({ ...n, event: "message", topic }) + "\n").join("");
    return new Response(body, { headers: { "content-type": "application/x-ndjson" } });
  }
  if (request.method === "GET" && action === "ws") {
    if (isInvite(topic)) return fail(405, "invites use polling: /json?poll=1");
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return fail(426, "a WebSocket only");
    if (!extractReadToken(request).token) return fail(401, "unauthorized");
    const notes = honey ? await honeyNotes(topic, parseSince(url.searchParams.get("since"))) : [];
    const [client, server] = Object.values(new WebSocketPair());
    server.accept();
    const ttlMs = /^\d{2,6}$/.test(env?.TTC_SHADOW_WS_TTL_MS ?? "") ? Number(env.TTC_SHADOW_WS_TTL_MS) : SHADOW_WS_TTL_MS;
    if (!trackShadowSocket(clientTag, server, ttlMs)) {
      try { server.close(1008, "too many followers"); } catch { /* closed */ }
      return fail(429, "too many followers");
    }
    server.send(JSON.stringify({ id: randomId(), time: now(), event: "open", topic }));
    for (const n of notes) server.send(JSON.stringify({ ...n, event: "message", topic }));
    return new Response(null, { status: 101, webSocket: client });
  }
  return fail(405, "not here");
}

async function route(request, env, url, ip, probe = {}, client = null) {
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts.length === 0) {
    if (request.method !== "GET" && request.method !== "HEAD") return fail(405, "not here");
    return new Response(request.method === "HEAD" ? null : "Holm relay: inboxes for Holm's friend notes.\n", {
      headers: { "content-type": "text/plain; charset=utf-8" },
    });
  }
  const topic = parts[0];
  if (!isTopic(topic) || parts.length > 2) return fail(404, "no such inbox");
  if (!isHolmClient(request, env)) return fail(403, "Holm clients only");
  const action = parts[1] ?? "";

  if ((request.method === "POST" || request.method === "PUT") && action === "") {
    if (!ipPostLimit.consume(ip)) return fail(429, "too many notes, wait a minute");
    if (env.POST_LIMIT && !(await env.POST_LIMIT.limit({ key: ip })).success) return fail(429, "too many notes, wait a minute");
    const text = await readTextCapped(request, MAX_BODY_BYTES);
    if (text === null) return fail(413, "note too large");
    if (!isNoteFor(topic, text)) {
      // Only a structurally valid Holm note (genuine SPKI / hinv1 prefix + base64url) over 4 KB counts as "long".
      probe.reason = isLongValidNote(topic, text) ? "long" : "forged";
      return fail(400, "not a Holm note");
    }
    if (!ipTopicLimit.consume(`${ip}\0${topic}`)) {
      probe.reason = "inbox_flood";
      return fail(429, "too many notes from this address to this inbox");
    }
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, "too many new inboxes, wait an hour");
    const keep = !/^no$/i.test(request.headers.get("cache") ?? request.headers.get("x-cache") ?? "");
    // Use keyed client tag (already canonical IPv6 /64) instead of unsalted SHA-256 of raw IP.
    const clientKey = client?.tag ? client.tag.slice(0, 16) : bytesToHex((await sha256Bytes(ip)).slice(0, 8));
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    const res = await stub.fetch(`https://inbox/${topic}`, {
      method: "POST",
      body: text,
      headers: { "x-keep": keep ? "1" : "0", "x-client-key": clientKey, "x-country": countryOf(request) },
    });
    if (res.headers.get("x-inbox-flood") === "1") {
      probe.reason = "inbox_flood";
      const headers = new Headers(res.headers);
      headers.delete("x-inbox-flood");
      return new Response(res.body, { status: res.status, statusText: res.statusText, headers });
    }
    return res;
  }
  if (request.method === "GET" && action === "json") {
    if (!["1", "true", "yes"].includes(url.searchParams.get("poll") ?? "")) return fail(400, "only polling: use /ws to follow");
    if (!(await allowRead(env, ip))) return fail(429, "too many requests, wait a minute");
    const headers = {};
    let tokenPresent = false;
    if (!isInvite(topic)) {
      const tok = extractReadToken(request);
      tokenPresent = tok.present;
      if (!tok.token) {
        if (tok.present) probe.reason = "bad_token";
        return fail(401, "unauthorized");
      }
      headers["x-holm-read-token"] = tok.token;
    }
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, "too many new inboxes, wait an hour");
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    const res = await stub.fetch(`https://inbox/${topic}/json?since=${encodeURIComponent(url.searchParams.get("since") ?? "")}`, { headers });
    if (res.status === 401) {
      const authReason = res.headers.get("x-auth-reason");
      if (tokenPresent && authReason === "mismatch") probe.reason = "bad_token";
      if (authReason) {
        const cleaned = new Headers(res.headers);
        cleaned.delete("x-auth-reason");
        return new Response(res.body, { status: res.status, statusText: res.statusText, headers: cleaned });
      }
    }
    return res;
  }
  if (request.method === "GET" && action === "ws") {
    if (isInvite(topic)) return fail(405, "invites use polling: /json?poll=1");
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return fail(426, "a WebSocket only");
    if (!(await allowRead(env, ip))) return fail(429, "too many requests, wait a minute");
    const tok = extractReadToken(request);
    if (!tok.token) {
      if (tok.present) probe.reason = "bad_token";
      return fail(401, "unauthorized");
    }
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, "too many new inboxes, wait an hour");
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    const headers = new Headers(request.headers);
    headers.set("x-country", countryOf(request));
    headers.set("x-ttc-tag", client?.tag ?? "");
    const res = await stub.fetch(new Request(request, { headers }));
    if (res.status === 401) {
      const authReason = res.headers.get("x-auth-reason");
      if (tok.present && authReason === "mismatch") probe.reason = "bad_token";
      if (authReason) {
        const cleaned = new Headers(res.headers);
        cleaned.delete("x-auth-reason");
        return new Response(res.body, { status: res.status, statusText: res.statusText, headers: cleaned });
      }
    }
    return res;
  }
  return fail(405, "not here");
}

/** One inbox: its notes in SQLite, and the WebSockets following it. */
export class Inbox extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.hasNotes = null; // null = unchecked, false = absent, true = created
    this.hasNotesSender = false;
    this.hasMeta = null;
    this.posts = []; // times of the last minute's notes across all senders
    this.ipMinute = new Map(); // sender key -> timestamps (s) in last 60s
    this.ipHourKept = new Map(); // sender key -> timestamps (s) in last 3600s for kept notes
    this.ipHourLive = new Map(); // sender key -> timestamps (s) in last 3600s for Cache: no live notes
  }

  tableExists(name) {
    return this.sql.exec("SELECT 1 AS ok FROM sqlite_master WHERE type = 'table' AND name = ?", name).toArray().length > 0;
  }

  notesExist() {
    if (this.hasNotes === null) this.hasNotes = this.tableExists("notes");
    return this.hasNotes;
  }

  metaExist() {
    if (this.hasMeta === null) this.hasMeta = this.tableExists("meta");
    return this.hasMeta;
  }

  ensureNotesTable() {
    if (this.hasNotes !== true) {
      this.sql.exec("CREATE TABLE IF NOT EXISTS notes (seq INTEGER PRIMARY KEY, id TEXT NOT NULL, time INTEGER NOT NULL, expires INTEGER NOT NULL, message TEXT NOT NULL, sender TEXT)");
      this.hasNotes = true;
    }
    if (!this.hasNotesSender) {
      try { this.sql.exec("ALTER TABLE notes ADD COLUMN sender TEXT"); }
      catch (e) { if (!/duplicate column/i.test(String(e?.message ?? e))) throw e; }
      this.hasNotesSender = true;
    }
  }

  ensureMetaTable() {
    if (this.hasMeta === true) return;
    this.sql.exec("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL, expires INTEGER NOT NULL)");
    this.hasMeta = true;
  }

  async ensureAlarm(targetSec) {
    const targetMs = targetSec * 1000;
    const current = await this.ctx.storage.getAlarm();
    if (current == null || targetMs < current) {
      await this.ctx.storage.setAlarm(targetMs);
    }
  }

  pruneIpBucket(map, sender, cutoff) {
    const list = (map.get(sender) ?? []).filter((ts) => ts > cutoff);
    if (map.size >= MAX_TRACKED_IPS && !map.has(sender)) {
      for (const [k, v] of map) {
        const kept = v.filter((ts) => ts > cutoff);
        if (kept.length === 0) map.delete(k);
        else map.set(k, kept);
      }
      if (map.size >= MAX_TRACKED_IPS) map.delete(map.keys().next().value);
    }
    return list;
  }

  /**
   * Read authentication for wnf-* personal inboxes (not holm-inv-* invite topics).
   * Returns:
   * - "ok": authorized (binds or refreshes read_hash; v2 owner reclaim closes all existing squatter sockets with 4001)
   * - "mismatch": bound read_hash exists and supplied token did not match (scores as bad_token -> traps in 3 tries)
   * - "unbound": no read_hash and no notes yet, and token is not v2 owner (refuses with 401 without creating SQLite
   *   state, while scoring only as low-weight distinct unauth so legacy v1 Holm users reconnecting to an empty/expired
   *   inbox are never auto-trapped).
   */
  async authorizeRead(topic, request) {
    if (isInvite(topic)) return "ok";
    const { token } = extractReadToken(request);
    if (!token) return "unbound";

    const t = now();
    const supplied = await sha256Bytes(token);
    let stored = null;
    if (this.metaExist()) {
      const rows = this.sql.exec("SELECT value, expires FROM meta WHERE key = 'read_hash'").toArray();
      if (rows.length > 0 && rows[0].expires > t) stored = rows[0];
    }
    if (stored != null) {
      const expected = hexToBytes(stored.value);
      const same = supplied.byteLength === expected.byteLength && crypto.subtle.timingSafeEqual(supplied, expected);
      if (same) {
        if (stored.expires - t < AUTH_REFRESH_THRESHOLD) {
          this.sql.exec("UPDATE meta SET expires = ? WHERE key = 'read_hash'", t + AUTH_TTL);
          await this.ensureAlarm(t + AUTH_TTL + 60);
        }
        return "ok";
      }
      // Someone else bound first: only an inbox named after this very token can reclaim it.
      if ((await inboxFor(token)) !== topic) return "mismatch";
      // Kick every existing follower socket immediately so a squatter cannot remain attached or occupy SOCKETS.
      for (const ws of this.ctx.getWebSockets()) {
        try { ws.close(4001, "rebound"); } catch { /* already closed */ }
      }
    } else {
      // Unbound inbox: if no notes exist yet, require cryptographic v2 topic ownership before creating SQLite state.
      const isV2Owner = (await inboxFor(token)) === topic;
      if (!isV2Owner && !this.notesExist()) return "unbound";
    }
    this.ensureMetaTable();
    this.sql.exec("INSERT OR REPLACE INTO meta (key, value, expires) VALUES ('read_hash', ?, ?)", bytesToHex(supplied), t + AUTH_TTL);
    await this.ensureAlarm(t + AUTH_TTL + 60);
    return "ok";
  }

  async fetch(request) {
    const url = new URL(request.url);
    const [topic, action] = url.pathname.split("/").filter(Boolean);
    if (request.method === "POST") {
      return this.post(topic, await request.text(), request.headers.get("x-keep") === "1", request.headers.get("x-client-key") ?? "unknown",
                       request.headers.get("x-country") ?? "XX");
    }
    if (action === "ws" && isInvite(topic)) return fail(405, "invites use polling: /json?poll=1");
    const auth = await this.authorizeRead(topic, request);
    if (auth !== "ok") return fail(401, "unauthorized", { "x-auth-reason": auth });
    const since = parseSince(url.searchParams.get("since"));
    if (action === "json") {
      return new Response(this.kept(since).map((n) => JSON.stringify({ ...n, event: "message", topic }) + "\n").join(""),
                          { headers: { "content-type": "application/x-ndjson" } });
    }
    return this.follow(topic, since, request.headers.get("x-country") ?? "XX", request.headers.get("x-ttc-tag") ?? "");
  }

  async post(topic, text, keep, clientKey, from = "XX") {
    const t = now();
    this.posts = this.posts.filter((p) => p > t - 60);
    if (this.posts.length >= TOPIC_PER_MINUTE) return fail(429, "this inbox takes no more notes this minute");

    const minList = this.pruneIpBucket(this.ipMinute, clientKey, t - 60);
    if (minList.length >= IP_TOPIC_PER_MINUTE) {
      return fail(429, "too many notes from this address to this inbox", { "x-inbox-flood": "1" });
    }

    let hourList = null;
    let liveList = null;
    if (keep) {
      const hourCap = isInvite(topic) ? INVITE_IP_KEPT_PER_HOUR : INBOX_IP_KEPT_PER_HOUR;
      hourList = this.pruneIpBucket(this.ipHourKept, clientKey, t - 3600);
      let persistedHour = 0;
      if (this.notesExist()) {
        this.ensureNotesTable();
        persistedHour = this.sql.exec("SELECT COUNT(*) AS n FROM notes WHERE sender = ? AND time > ?", clientKey, t - 3600).one().n;
      }
      if (Math.max(hourList.length, persistedHour) >= hourCap) {
        return fail(429, "too many kept notes from this address to this inbox", { "x-inbox-flood": "1" });
      }
    } else {
      liveList = this.pruneIpBucket(this.ipHourLive, clientKey, t - 3600);
      if (liveList.length >= INBOX_IP_LIVE_PER_HOUR) {
        return fail(429, "too many live notes from this address to this inbox", { "x-inbox-flood": "1" });
      }
    }

    this.posts.push(t);
    minList.push(t);
    this.ipMinute.set(clientKey, minList);
    if (keep && hourList) {
      hourList.push(t);
      this.ipHourKept.set(clientKey, hourList);
    } else if (!keep && liveList) {
      liveList.push(t);
      this.ipHourLive.set(clientKey, liveList);
    }

    const note = { id: randomId(), time: t, event: "message", topic, message: text };
    const line = JSON.stringify(note);
    const to = new Set();
    for (const ws of this.ctx.getWebSockets()) {
      try { ws.send(line); to.add(ws.deserializeAttachment()?.country ?? "XX"); } catch { /* closing */ }
    }
    // The world map's lines: country to country, once per country the note reached; no inbox, no address.
    if (!isInvite(topic)) for (const country of to) await track(this.env, "flow", "", from, country);
    if (keep) {
      this.ensureNotesTable();
      const ttl = isInvite(topic) ? INVITE_TTL : INBOX_TTL;
      const keepCount = isInvite(topic) ? INVITE_KEEP : INBOX_KEEP;
      const senderQuota = isInvite(topic) ? INVITE_SENDER_KEEP : INBOX_SENDER_KEEP;
      // Per-sender ring-buffer fairness: one sender can hold at most 20% of the inbox (evicts only their own oldest
      // notes instead of pushing out legitimate messages from other friends).
      const senderCount = this.sql.exec("SELECT COUNT(*) AS n FROM notes WHERE sender = ? AND expires > ?", clientKey, t).one().n;
      if (senderCount >= senderQuota) {
        this.sql.exec("DELETE FROM notes WHERE seq IN (SELECT seq FROM notes WHERE sender = ? ORDER BY seq ASC LIMIT ?)", clientKey, senderCount - senderQuota + 1);
      }
      this.sql.exec("INSERT INTO notes (id, time, expires, message, sender) VALUES (?, ?, ?, ?, ?)",
                    note.id, t, t + ttl, text, clientKey);
      const total = this.sql.exec("SELECT COUNT(*) AS n FROM notes").one().n;
      if (total > keepCount) {
        this.sql.exec("DELETE FROM notes WHERE seq IN (SELECT seq FROM notes ORDER BY seq ASC LIMIT ?)", total - keepCount);
      }
      await this.ensureAlarm(t + ttl + 60);
    }
    return json(200, note);
  }

  /** The kept notes since a time, oldest first; none for "only new ones" or an empty/uninitialized inbox. */
  kept(since) {
    if (since == null || !this.notesExist()) return [];
    return this.sql.exec("SELECT id, time, message FROM notes WHERE time >= ? AND expires > ? ORDER BY seq", since, now()).toArray();
  }

  follow(topic, since, country = "XX", tag = "") {
    const open = this.ctx.getWebSockets();
    if (open.length >= SOCKETS) return fail(429, "too many followers");
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server); // hibernatable: no cost while nothing happens
    server.serializeAttachment({ topic, country, tag });
    server.send(JSON.stringify({ id: randomId(), time: now(), event: "open", topic }));
    for (const n of this.kept(since)) server.send(JSON.stringify({ ...n, event: "message", topic }));
    return new Response(null, { status: 101, webSocket: client });
  }

  /** Followers only listen (protocol pings are answered without waking us): close immediately on data frames + report chatter. */
  async webSocketMessage(ws) {
    const attachment = ws.deserializeAttachment() ?? {};
    try { ws.close(1008, "listen only"); } catch { /* already closed */ }
    if (attachment.chatted || !attachment.tag) return;
    ws.serializeAttachment({ ...attachment, chatted: true });
    await reportFromInbox(this.env, attachment.tag, await inboxHash(attachment.topic));
  }

  async webSocketClose(ws, code) {
    try { ws.close(code === 1005 ? 1000 : code, "bye"); } catch { /* already closed */ }
    await track(this.env, "close", ws.deserializeAttachment()?.topic);
  }

  async webSocketError(ws) {
    await track(this.env, "close", ws.deserializeAttachment()?.topic);
  }

  /** Expired notes and stale auth bindings go; an empty inbox is deleted entirely so it takes no storage. */
  async alarm() {
    const t = now();
    let next = null;
    if (this.notesExist()) {
      this.sql.exec("DELETE FROM notes WHERE expires <= ?", t);
      const row = this.sql.exec("SELECT MIN(expires) AS e FROM notes").one();
      if (row.e != null) next = row.e;
    }
    if (this.metaExist()) {
      if (this.ctx.getWebSockets().length === 0) {
        this.sql.exec("DELETE FROM meta WHERE expires <= ?", t);
      }
      const row = this.sql.exec("SELECT MIN(expires) AS e FROM meta").one();
      if (row.e != null) {
        const metaNext = Math.max(row.e, t + 60);
        next = next == null ? metaNext : Math.min(next, metaNext);
      }
    }
    if (next != null) {
      await this.ctx.storage.setAlarm((next + 60) * 1000);
    } else {
      await this.ctx.storage.deleteAll();
      this.hasNotes = false;
      this.hasNotesSender = false;
      this.hasMeta = false;
    }
  }
}
