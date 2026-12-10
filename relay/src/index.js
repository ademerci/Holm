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
  MAX_NOTE,
} from "./notes.js";
import { admin, inboxHash, track } from "./stats.js";
import { createLimiter, hasForkMarker, isHolmClient, requestIp, withAdminHeaders } from "./security.js";
import { clientOf, decoyInbox, isTrapped, report, reportFromInbox, tap, trust } from "./sentinel.js";
import { ttcAdmin } from "./ttc-admin.js";
import { hasBrowserMarks, isBait, robotsTxt, signalFor } from "./ttc-rules.js";

export { Sentinel } from "./sentinel.js";

const INBOX_KEEP = 300, INVITE_KEEP = 20; // notes kept per inbox: the oldest go first
const TOPIC_PER_MINUTE = 60; // notes one inbox takes per minute across all senders
const IP_TOPIC_PER_MINUTE = 20; // notes one address may send to one inbox per minute
const INBOX_IP_KEPT_PER_HOUR = 100; // kept notes one address may send to one inbox per hour (< INBOX_KEEP)
const INVITE_IP_KEPT_PER_HOUR = 6; // kept cards one address may send to one invite per hour (< INVITE_KEEP)
const READ_PER_MINUTE = 60; // fallback per-address read/ws cap when READ_LIMIT binding isn't present
const POSTS_PER_IP = 120; // local edge fallback per-address POST cap when POST_LIMIT isn't bound
const HTTP_RATE = 300; // edge per-address cap across all routes including / and 404s
const SOCKET_RATE = 30; // edge per-address WebSocket upgrade cap per minute
const NEW_TOPICS_PER_IP = 20, MAX_SEEN_TOPICS = 50_000, TOPIC_MEMORY_TTL = 86_400_000;
const SOCKETS = 8; // one identity can follow its inbox from a few PCs (Holm account)
const AUTH_TTL = 30 * 24 * 3600; // rolling 30-day TTL for an inbox's registered read-token hash
const AUTH_REFRESH_THRESHOLD = 15 * 24 * 3600;
const MAX_TRACKED_IPS = 256;

// Edge limits are per isolate; the Durable Object below adds authoritative per-topic write and follower limits.
const httpLimit = createLimiter(HTTP_RATE, 60);
const socketLimit = createLimiter(SOCKET_RATE, 60);
const ipPostLimit = createLimiter(POSTS_PER_IP, 60);
const ipTopicLimit = createLimiter(IP_TOPIC_PER_MINUTE, 60, 20_000);
const newTopicLimit = createLimiter(NEW_TOPICS_PER_IP, 3600);
const readLimit = createLimiter(READ_PER_MINUTE, 60, 2048);
const seenTopics = new Map();
let nextTopicSweep = 0;

function json(status, body) {
  return new Response(JSON.stringify(body) + "\n", { status, headers: { "content-type": "application/json" } });
}
const fail = (status, error) => json(status, { code: status, error });

function randomId() {
  const alphabet = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  const bytes = crypto.getRandomValues(new Uint8Array(12));
  return Array.from(bytes, (b) => alphabet[b % 62]).join("");
}

async function sha256Bytes(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return new Uint8Array(digest);
}

function bytesToHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

const B64URL = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Honeypot notes for a trapped client. A trapped client that polls or follows an inbox gets a handful of notes that
 * look exactly like real Holm notes (`wnf1 <nonce> <ciphertext>`) but are random bytes with no key behind them: they
 * never decrypt to anything, carry no real data and do no harm. They are the same every time for one inbox and day,
 * so the inbox looks like a steady inbox with a few messages, and the attacker spends its time on noise.
 */
async function honeyNotes(topic, since, t = now()) {
  const day = Math.floor(t / 86400);
  const seed = await sha256Bytes(`honey\0${topic}\0${day}`);
  const count = 2 + (seed[0] % 4); // 2..5 notes
  const b64 = async (label, min, span) => {
    const bytes = await sha256Bytes(`honey\0${topic}\0${day}\0${label}`);
    const len = min + (bytes[0] % span);
    let s = "";
    for (let i = 0; i < len; i++) s += B64URL[bytes[(i + 1) % bytes.length] % 64];
    return s;
  };
  const notes = [];
  for (let i = 0; i < count; i++) {
    const time = t - (count - i) * (900 + (seed[i + 1] % 1200)); // spread over the last few hours, oldest first
    const message = `wnf1 ${await b64(`n${i}`, 60, 120)} ${await b64(`c${i}`, 48, 80)}`;
    if (since == null || time >= since) notes.push({ id: randomId(), time, message });
  }
  return notes;
}

function hexToBytes(hex) {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

/** Bound topic churn before it can instantiate more Durable Objects. Returns null, 429 or 503. */
function claimTopic(topic, ip) {
  const t = Date.now();
  if (t >= nextTopicSweep) {
    nextTopicSweep = t + 60_000;
    for (const [name, seen] of seenTopics) if (seen <= t - TOPIC_MEMORY_TTL) seenTopics.delete(name);
  }
  const seen = seenTopics.get(topic);
  if (seen != null && seen > t - TOPIC_MEMORY_TTL) return null;
  seenTopics.delete(topic);
  if (seenTopics.size >= MAX_SEEN_TOPICS) return 503;
  return newTopicLimit.consume(ip) ? (seenTopics.set(topic, t), null) : 429;
}

async function allowRead(env, ip) {
  const limiter = env.READ_LIMIT ?? env.POST_LIMIT;
  if (limiter && !(await limiter.limit({ key: `read:${ip}` })).success) return false;
  return readLimit.consume(ip);
}

/** The sender's country as Cloudflare sees it, two letters; XX when unknown (Tor, local tests). Never stored with an inbox. */
const countryOf = (request) => (/^[A-Z]{2}$/.test(request.cf?.country ?? "") && request.cf.country !== "T1" ? request.cf.country : "XX");

/** The Holm version in X-Holm-Client ("holm/2.9.1"); "2" for 2.x clients that sent only the major, "1.x" for none. */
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

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const path = url.pathname;
    const adminPath = path === "/admin" || path.startsWith("/admin/");
    const finish = (response) => (adminPath ? withAdminHeaders(response) : response);
    const ip = requestIp(request);
    try {
      // TTC checkpoint on the way in: who is asking (a keyed hash, never the address) and what they ask for.
      const client = await clientOf(request, env);
      const probe = {};
      if (!httpLimit.consume(ip)) {
        report(env, ctx, client, { signal: "flood", method: request.method, path: "-", status: 429 });
        return finish(fail(429, "too many requests, wait a minute"));
      }
      if (adminPath) {
        // The admin pages answer everyone the same, trapped or not: the right key always gets in.
        const ttc = path === "/admin/ttc" || path.startsWith("/admin/ttc/");
        const response = (await (ttc ? ttcAdmin(request, env, path, probe) : admin(request, env, path, probe))) ?? fail(404, "no such page");
        if (probe.adminOk) await trust(env, ctx, client);
        else if (probe.adminTried && response.status === 401) report(env, ctx, client, { signal: "adminkey", method: request.method, path, status: 401 });
        else if (response.status === 404) report(env, ctx, client, { signal: "stray", method: request.method, path, status: 404 });
        if (response.status === 101) return response; // the live console's WebSocket: a 101 can't be copied
        return finish(response);
      }
      if (path === "/robots.txt") return new Response(robotsTxt(await decoyInbox(env)), { headers: { "content-type": "text/plain" } });

      const topic = path.split("/").filter(Boolean)[0];
      const inbox = topic && isTopic(topic) ? await inboxHash(topic) : "";
      const event = (signal, status) => ({ signal, method: request.method, status, inbox, path: inbox ? "" : path });

      // Traps: what no Holm ever does traps at once; the request is answered as it would have been before.
      const hard = topic === (await decoyInbox(env)) ? "decoy" : isBait(path) ? "bait" : hasForkMarker(request) ? "fork" : null;
      if (hard) {
        const response = hard === "decoy" ? await shadow(request, url, true) : await route(request, env, url, ip, probe, client);
        report(env, ctx, client, event(hard, response.status));
        await track(env, "trapped", topic, String(response.status), "", { client: client.day, verdict: "trap", signal: hard });
        await seen(env, ctx, client, "trap", { m: request.method, k: "trapped", s: response.status, p: inbox ? `inbox ${inbox}` : path, sig: hard });
        return response;
      }
      if (await isTrapped(env, ctx, client)) {
        // Tarpit: a trapped client waits a few seconds before every answer. Long enough to cut its throughput, short
        // enough to pass for a slow, loaded server, so the script keeps running instead of being rewritten. A
        // WebSocket upgrade is left quick, because a slow handshake is the one thing a client notices at once.
        const tarpit = /^\d{1,5}$/.test(env.TTC_TARPIT_MS ?? "") ? Number(env.TTC_TARPIT_MS) : 2000 + Math.floor(Math.random() * 4000);
        if (tarpit > 0 && request.headers.get("upgrade")?.toLowerCase() !== "websocket") await sleep(tarpit);
        const response = await shadow(request, url, true);
        report(env, ctx, client, event("trapped", response.status));
        await track(env, "trapped", topic, String(response.status), "", { client: client.day, verdict: "trapped" });
        await seen(env, ctx, client, "trapped", { m: request.method, k: "trapped", s: response.status, p: inbox ? `inbox ${inbox}` : path, sig: "trapped" });
        return response;
      }

      let response;
      if (request.method === "GET" && path.endsWith("/ws") && request.headers.get("upgrade")?.toLowerCase() === "websocket" && !socketLimit.consume(ip)) {
        response = fail(429, "too many WebSocket connections, wait a minute");
      } else {
        response = await route(request, env, url, ip, probe, client);
      }

      // TTC checkpoint on the way out: what the answer says about the request.
      // A client that says it is Holm on an inbox but sends what only a browser sends is wearing Holm's name.
      const signal = signalFor({ method: request.method, path, status: response.status, topic: inbox ? topic : "", reason: probe.reason })
        ?? (inbox && client.family === "holm" && hasBrowserMarks(request.headers) ? "spoof" : null);
      if (signal) report(env, ctx, client, event(signal, response.status));
      const kind = kindOf(request, url, response, topic);
      if (kind) await track(env, kind, topic, kind === "refused" ? String(response.status) : "", "", { client: client.day, verdict: signal ? "flag" : "", signal: signal ?? "" });
      // Where and which Holm connects, counted apart from any inbox so it can't be tied to one.
      if (kind === "open") await track(env, "client", "", countryOf(request), versionOf(request));
      await seen(env, ctx, client, signal ? "flag" : "clean", { m: request.method, k: kind ?? "", s: response.status, p: signal ? (inbox ? `inbox ${inbox}` : path) : "", sig: signal ?? "" });
      return response;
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
 * What a trapped client gets: the very answers it got before, but nothing reaches an inbox and nothing comes out of
 * one. A note is "taken" (200 with a note id), a poll finds nothing, a WebSocket opens and stays quiet. Requests that
 * were refused before are refused the same way, so there is no difference to notice.
 */
async function shadow(request, url, honey = false) {
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts.length === 0) return new Response("Holm relay: inboxes for Holm's friend notes.\n");
  const topic = parts[0];
  if (!isTopic(topic) || parts.length > 2) return fail(404, "no such inbox");
  if (!isHolmClient(request)) return fail(403, "Holm clients only");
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
    // Honeypot: a trapped reader that got this far (it sent a token) gets fabricated notes instead of an empty inbox.
    const notes = honey ? await honeyNotes(topic, parseSince(url.searchParams.get("since"))) : [];
    const body = notes.map((n) => JSON.stringify({ ...n, event: "message", topic }) + "\n").join("");
    return new Response(body, { headers: { "content-type": "application/x-ndjson" } });
  }
  if (request.method === "GET" && action === "ws") {
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return fail(426, "a WebSocket only");
    if (!isInvite(topic) && !extractReadToken(request).token) return fail(401, "unauthorized");
    const notes = honey ? await honeyNotes(topic, parseSince(url.searchParams.get("since"))) : [];
    const [client, server] = Object.values(new WebSocketPair());
    server.accept();
    server.send(JSON.stringify({ id: randomId(), time: now(), event: "open", topic }));
    for (const n of notes) server.send(JSON.stringify({ ...n, event: "message", topic }));
    server.addEventListener("close", (e) => { try { server.close(e.code === 1005 ? 1000 : e.code, "bye"); } catch { /* closed */ } });
    return new Response(null, { status: 101, webSocket: client });
  }
  return fail(405, "not here");
}

async function route(request, env, url, ip, probe = {}, client = null) {
  const parts = url.pathname.split("/").filter(Boolean);
  if (parts.length === 0) return new Response("Holm relay: inboxes for Holm's friend notes.\n");
  const topic = parts[0];
  if (!isTopic(topic) || parts.length > 2) return fail(404, "no such inbox");
  if (!isHolmClient(request, env)) return fail(403, "Holm clients only");
  const action = parts[1] ?? "";

  if ((request.method === "POST" || request.method === "PUT") && action === "") {
    // Edge per-address fallback plus Cloudflare's rate limiter, then per-inbox limits in the Durable Object.
    if (!ipPostLimit.consume(ip)) return fail(429, "too many notes, wait a minute");
    if (env.POST_LIMIT && !(await env.POST_LIMIT.limit({ key: ip })).success) return fail(429, "too many notes, wait a minute");
    const text = await readTextCapped(request, MAX_BODY_BYTES);
    if (text === null) return fail(413, "note too large");
    if (!isNoteFor(topic, text)) {
      // A note that is only too long is a Holm with a long message (it then sends to ntfy); anything else is forged.
      probe.reason = text.length > MAX_NOTE && /^(wnf1|hinv1) /.test(text) ? "long" : "forged";
      return fail(400, "not a Holm note");
    }
    if (!ipTopicLimit.consume(`${ip}\0${topic}`)) return fail(429, "too many notes from this address to this inbox");
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, claimed === 429 ? "too many new inboxes, wait an hour" : "too many active inboxes");
    const keep = !/^no$/i.test(request.headers.get("cache") ?? request.headers.get("x-cache") ?? "");
    const clientKey = bytesToHex((await sha256Bytes(ip)).slice(0, 8));
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    return stub.fetch(`https://inbox/${topic}`, {
      method: "POST",
      body: text,
      headers: { "x-keep": keep ? "1" : "0", "x-client-key": clientKey, "x-country": countryOf(request) },
    });
  }
  if (request.method === "GET" && action === "json") {
    if (!["1", "true", "yes"].includes(url.searchParams.get("poll") ?? "")) return fail(400, "only polling: use /ws to follow");
    if (!(await allowRead(env, ip))) return fail(429, "too many requests, wait a minute");
    const headers = {};
    if (!isInvite(topic)) {
      const { token } = extractReadToken(request);
      if (!token) return fail(401, "unauthorized");
      headers["x-holm-read-token"] = token;
    }
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, claimed === 429 ? "too many new inboxes, wait an hour" : "too many active inboxes");
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    return stub.fetch(`https://inbox/${topic}/json?since=${encodeURIComponent(url.searchParams.get("since") ?? "")}`, { headers });
  }
  if (request.method === "GET" && action === "ws") {
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return fail(426, "a WebSocket only");
    if (!(await allowRead(env, ip))) return fail(429, "too many requests, wait a minute");
    if (!isInvite(topic) && !extractReadToken(request).token) return fail(401, "unauthorized");
    const claimed = claimTopic(topic, ip);
    if (claimed) return fail(claimed, claimed === 429 ? "too many new inboxes, wait an hour" : "too many active inboxes");
    const stub = env.INBOX.get(env.INBOX.idFromName(topic));
    const headers = new Headers(request.headers);
    headers.set("x-country", countryOf(request));
    headers.set("x-ttc-tag", client?.tag ?? "");
    return stub.fetch(new Request(request, { headers }));
  }
  return fail(405, "not here");
}

/** One inbox: its notes in SQLite, and the WebSockets following it. */
export class Inbox extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.hasNotes = null; // null = unchecked, false = absent, true = created
    this.hasMeta = null;
    this.posts = []; // times of the last minute's notes across all senders
    this.ipMinute = new Map(); // sender hash -> timestamps (s) in last 60s
    this.ipHourKept = new Map(); // sender hash -> timestamps (s) in last 3600s for kept notes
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
    if (this.hasNotes === true) return;
    this.sql.exec("CREATE TABLE IF NOT EXISTS notes (seq INTEGER PRIMARY KEY, id TEXT NOT NULL, time INTEGER NOT NULL, expires INTEGER NOT NULL, message TEXT NOT NULL)");
    this.hasNotes = true;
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
   * - A valid X-Holm-Read-Token is always required (Holm older than 2.4 sends none and can't read any more).
   * - An inbox named after its token (inboxFor) takes that token and binds it, replacing anyone who bound first.
   * - Older inboxes: once a read_hash is bound, the matching token is required; the first valid token binds it.
   */
  async authorizeRead(topic, request) {
    if (isInvite(topic)) return true;
    const { token } = extractReadToken(request);
    if (!token) return false;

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
        return true;
      }
      // Someone else bound first: only an inbox named after this very token can take it back.
      if ((await inboxFor(token)) !== topic) return false;
    }
    this.ensureMetaTable();
    this.sql.exec("INSERT OR REPLACE INTO meta (key, value, expires) VALUES ('read_hash', ?, ?)", bytesToHex(supplied), t + AUTH_TTL);
    await this.ensureAlarm(t + AUTH_TTL + 60);
    return true;
  }

  async fetch(request) {
    const url = new URL(request.url);
    const [topic, action] = url.pathname.split("/").filter(Boolean);
    if (request.method === "POST") {
      return this.post(topic, await request.text(), request.headers.get("x-keep") === "1", request.headers.get("x-client-key") ?? "unknown",
                       request.headers.get("x-country") ?? "XX");
    }
    if (!(await this.authorizeRead(topic, request))) return fail(401, "unauthorized");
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
    if (minList.length >= IP_TOPIC_PER_MINUTE) return fail(429, "too many notes from this address to this inbox");

    let hourList = null;
    if (keep) {
      const hourCap = isInvite(topic) ? INVITE_IP_KEPT_PER_HOUR : INBOX_IP_KEPT_PER_HOUR;
      hourList = this.pruneIpBucket(this.ipHourKept, clientKey, t - 3600);
      if (hourList.length >= hourCap) return fail(429, "too many kept notes from this address to this inbox");
    }

    this.posts.push(t);
    minList.push(t);
    this.ipMinute.set(clientKey, minList);
    if (keep && hourList) {
      hourList.push(t);
      this.ipHourKept.set(clientKey, hourList);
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
      const { seq } = this.sql.exec("INSERT INTO notes (id, time, expires, message) VALUES (?, ?, ?, ?) RETURNING seq",
                                    note.id, t, t + ttl, text).one();
      const keepCount = isInvite(topic) ? INVITE_KEEP : INBOX_KEEP;
      if (seq > keepCount) this.sql.exec("DELETE FROM notes WHERE seq <= ?", seq - keepCount); // by primary key: reads only what goes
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

  /** Followers only listen (keepalives are protocol pings, answered without waking us): data from one is a TTC signal. */
  async webSocketMessage(ws) {
    const attachment = ws.deserializeAttachment() ?? {};
    if (attachment.chatted || !attachment.tag) return;
    ws.serializeAttachment({ ...attachment, chatted: true }); // once per connection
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
      this.hasMeta = false;
    }
  }
}
