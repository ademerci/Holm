// TTC (Track, Trap, Catch): the Sentinel and the checkpoints. The rules are in ttc-rules.js.
//
// Checkpoints run in every copy of the Worker, on the way in and out of each request (index.js). They know a client
// only as a keyed hash (TTC_KEY) of its address and whether it says it is Holm: no address is ever stored.
// The Sentinel is one Durable Object for the whole relay. It keeps the clients with points, the traps, a graph of what
// flagged clients touched (inboxes as 12 hex characters of their SHA-256, paths) and the ledger, a hash chain of every
// event, so a changed or removed row shows. It writes only for flagged clients, within a daily budget, so a flood of
// scanners can never use up the Free plan's rows and take the relay down for real users.
// Trapped clients reach every copy of the Worker as a Bloom filter (128 KB); a "maybe" is checked with the Sentinel.

import { DurableObject } from "cloudflare:workers";
import {
  BLOOM_BITS, DAY, FINGERPRINT_SIZE, GENESIS, SIEGE_SIZE, SIGNALS, SWARM_SIZE, TRAP_SCORE,
  blockText, bloomAdd, bloomHas, clean, cleanName, decay, escalate, isTag, networkKind, pointsFor, sha256Hex, signalLabel, uaClass, verifyChain,
} from "./ttc-rules.js";
import { requestIp } from "./security.js";

export const SENTINEL_NAME = "ttc";
const FULL_EVENTS_PER_DAY = 2_000; // events with points, graph and ledger (about 6 rows each)
const HARD_EVENTS_PER_DAY = 3_000; // beyond that, traps only (2 rows each); beyond both, traps live in memory only
const MAX_TRAPPED = 50_000;
const CLIENT_DAYS = 30, LEDGER_DAYS = 90;
const TRUST_DAYS = 30;
const FILTER_EVERY = 60_000, EXACT_FOR = 5 * 60_000;
const SEND_EVERY = 10_000, TRAPPED_REPORT_EVERY = 5 * 60_000, TRUST_EVERY = 10 * 60_000;
const MAX_EVENTS = 20, MAX_ISOLATE_KEYS = 10_000;
// Live view (/admin/ttc/live): while an admin watches, every Worker copy sends a count of its requests by country
// and verdict every 5 s. Nothing of it is stored; a daily cap keeps the watching inside the Free plan.
const TAP_EVERY = 5_000, TAPS_PER_DAY = 15_000;
const VERDICTS = { clean: 0, flag: 1, trap: 2, trapped: 3 };
const MAX_PACKETS = 40;
// Where a trapped client comes from and how it connects, kept for trapped clients only (not for watched ones, which
// can be a real Holm with a few points). Columns added after the table existed; the place goes 30 days after a visit.
const LATER_COLUMNS = ["city TEXT", "lat REAL", "lon REAL", "fp TEXT", "origin TEXT"];
const NO_PLACE = { city: null, lat: null, lon: null, fp: null, origin: null };
const PLACES_PER_DAY = 2_000; // places written for trapped clients that come back while the budget keeps traps only

const now = () => Math.floor(Date.now() / 1000);
const sentinel = (env) => env.SENTINEL?.get(env.SENTINEL.idFromName(SENTINEL_NAME));

// ───────────── Checkpoints (every Worker copy) ─────────────

const keys = new Map(); // secret -> CryptoKey
async function hmacHex(env, text) {
  const secret = env.TTC_KEY || env.ADMIN_KEY || "holm-ttc-dev";
  let key = keys.get(secret);
  if (!key) {
    key = await crypto.subtle.importKey("raw", new TextEncoder().encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    keys.clear();
    keys.set(secret, key);
  }
  const mac = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(text));
  return Array.from(new Uint8Array(mac), (b) => b.toString(16).padStart(2, "0")).join("");
}

const familyOf = (ua) => (/^Holm-Friends\//.test(ua) ? "holm" : "other");
/** A coordinate as Cloudflare gives it (a string), to 0.01° (about 1 km): its estimate is city-level anyway. */
const degrees = (value, max) => {
  const x = parseFloat(value);
  return Number.isFinite(x) && Math.abs(x) <= max ? Math.round(x * 100) / 100 : null;
};
const tagOf = async (env, family, ip) => (await hmacHex(env, `client|${family}|${ip}`)).slice(0, 24);

/**
 * Who is asking, as TTC knows them: tag (stable, 24 hex), day (changes every day, 12 hex: counts clients per day
 * without following them), and for flagged clients only: country, network (AS number and name), user agent. origin:
 * where Cloudflare places the address (a city-level estimate) and how the client connects; the Sentinel keeps it for
 * trapped clients only.
 */
export async function clientOf(request, env) {
  const ip = requestIp(request);
  const ua = request.headers.get("user-agent")?.trim() ?? "";
  const family = familyOf(ua);
  const tag = await tagOf(env, family, ip);
  const day = (await hmacHex(env, `day|${Math.floor(Date.now() / 86_400_000)}|${tag}`)).slice(0, 12);
  const cf = request.cf ?? {};
  return {
    ip, family, tag, day,
    country: /^[A-Z][A-Z0-9]$/.test(cf.country ?? "") ? cf.country : "XX",
    asn: Number.isSafeInteger(cf.asn) ? cf.asn : 0,
    org: clean(cf.asOrganization ?? "", 60),
    ua: clean(ua, 120),
    uaClass: uaClass(ua),
    origin: {
      city: cleanName(cf.city), region: cleanName(cf.region), lat: degrees(cf.latitude, 90), lon: degrees(cf.longitude, 180),
      tz: clean(cf.timezone ?? "", 40), colo: clean(cf.colo ?? "", 4), http: clean(cf.httpProtocol ?? "", 10),
      tls: clean(cf.tlsVersion ?? "", 10), cipher: clean(cf.tlsCipher ?? "", 40), rtt: [cf.clientTcpRtt, cf.clientQuicRtt].find(Number.isFinite) ?? null,
      // The TLS handshake's version, cipher list and extensions: the Sentinel turns them into the tool's fingerprint.
      hello: [cf.tlsVersion, cf.tlsClientCiphersSha1, cf.tlsClientExtensionsSha1Le ?? cf.tlsClientExtensionsSha1].map((s) => clean(s ?? "", 44)).join("|"),
    },
  };
}

/** The origin column for the admin page: region, time zone, Cloudflare edge, HTTP and TLS, round trip in ms. */
function originView(text) {
  let o = {};
  try { o = JSON.parse(text ?? "{}") ?? {}; } catch { /* an unreadable row shows no details */ }
  return { region: o.region ?? "", tz: o.tz ?? "", colo: o.colo ?? "", http: o.http ?? "", tls: o.tls ?? "", cipher: o.cipher ?? "", rtt: o.rtt ?? null };
}

/** A trapped client's place and connection (clientOf's origin), cleaned for the clients table; nulls when unknown. */
async function placeOf(o) {
  if (!o || typeof o !== "object") return NO_PLACE;
  const lat = degrees(o.lat, 90), lon = degrees(o.lon, 180), both = lat != null && lon != null, hello = clean(o.hello ?? "", 140);
  const ciphers = hello.split("|")[1]; // without the cipher list a handshake names no tool, only its TLS version
  const more = {
    region: cleanName(o.region), tz: clean(o.tz ?? "", 40), colo: clean(o.colo ?? "", 4), http: clean(o.http ?? "", 10),
    tls: clean(o.tls ?? "", 10), cipher: clean(o.cipher ?? "", 40), rtt: Number.isFinite(o.rtt) ? Math.max(0, Math.min(60_000, Math.round(o.rtt))) : null,
  };
  return {
    city: cleanName(o.city) || null, lat: both ? lat : null, lon: both ? lon : null,
    // One tool shows the same handshake from any address: 12 hex of its SHA-256 name it.
    fp: ciphers ? (await sha256Hex(hello)).slice(0, 12) : null,
    origin: Object.values(more).some((v) => v != null && v !== "") ? JSON.stringify(more) : null,
  };
}

let decoyCache = null;
/** The decoy inbox robots.txt names: a valid inbox name that no Holm will ever have (it comes from TTC_KEY). */
export async function decoyInbox(env) {
  if (decoyCache) return decoyCache;
  const hex = await hmacHex(env, "decoy inbox");
  const letters = "abcdefghijklmnopqrstuvwxyz234567";
  decoyCache = "wnf-" + Array.from({ length: 26 }, (_, i) => letters[parseInt(hex.slice(i * 2, i * 2 + 2), 16) & 31]).join("");
  return decoyCache;
}

const iso = {
  bits: null, epoch: "", version: 0, fetchedAt: 0, loading: null, exact: new Map(), sent: new Map(), pending: new Map(),
  watch: false, tap: { countries: {}, holm: 0, n: 0, packets: [] }, tapAt: 0, tapLater: false,
};

function remember(map, key, value) {
  if (map.size >= MAX_ISOLATE_KEYS && !map.has(key)) map.clear(); // bounded: forgetting only costs one more check
  map.set(key, value);
}

function decodeBits(b64) {
  const s = atob(b64);
  const bits = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) bits[i] = s.charCodeAt(i);
  return bits;
}

/** The trapped clients' filter, refreshed at most once a minute; a Sentinel that doesn't answer keeps the old one. */
function refresh(env) {
  if (iso.loading) return iso.loading;
  const stub = sentinel(env);
  if (!stub) return Promise.resolve();
  iso.loading = (async () => {
    try {
      const response = await withTimeout(stub.fetch(`https://sentinel/filter?epoch=${iso.epoch}&version=${iso.version}`), 2_000);
      const body = await response.json();
      if (body.epoch !== iso.epoch) iso.exact.clear();
      if (body.full != null) iso.bits = decodeBits(body.full);
      else if (iso.bits) for (const tag of body.adds ?? []) if (isTag(tag)) bloomAdd(iso.bits, tag);
      iso.epoch = body.epoch;
      iso.version = body.version;
      iso.watch = !!body.watch;
    } catch { /* fail open: the relay keeps working, traps catch up a minute later */ }
    finally {
      iso.fetchedAt = Date.now();
      iso.loading = null;
    }
  })();
  return iso.loading;
}

function withTimeout(promise, ms) {
  let timer;
  return Promise.race([promise, new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("timeout")), ms); })])
    .finally(() => clearTimeout(timer));
}

/** Whether this client is trapped. Fails open: when in doubt the request goes through as before. */
export async function isTrapped(env, ctx, client) {
  const known = iso.exact.get(client.tag);
  if (known && Date.now() - known.at < EXACT_FOR) return known.trapped;
  if (!iso.bits && !iso.fetchedAt) await refresh(env); // a fresh copy of the Worker: wait once (2 s at most)
  else if (Date.now() - iso.fetchedAt > FILTER_EVERY) ctx?.waitUntil?.(refresh(env));
  if (!bloomHas(iso.bits, client.tag)) return false;
  try {
    const response = await withTimeout(sentinel(env).fetch(`https://sentinel/check?tag=${client.tag}`), 2_000);
    const { trapped } = await response.json();
    remember(iso.exact, client.tag, { trapped: !!trapped, at: Date.now() });
    return !!trapped;
  } catch { return false; }
}

function markTrapped(tag) {
  remember(iso.exact, tag, { trapped: true, at: Date.now() });
  if (iso.bits) bloomAdd(iso.bits, tag);
}

/**
 * Hands a signal to the Sentinel in the background. Soft signals from one client are sent together at most every 10 s
 * per Worker copy; a hard one goes at once; a trapped client's visits once every 5 minutes.
 * event: { signal, method, path, status, inbox (12 hex), detail }
 */
export function report(env, ctx, client, event) {
  const stub = sentinel(env);
  if (!stub || !SIGNALS[event.signal]) return;
  const hard = SIGNALS[event.signal].hard;
  const known = iso.exact.get(client.tag);
  if (hard && known?.trapped && event.signal !== "manual") return; // already in: nothing new to learn
  const list = iso.pending.get(client.tag) ?? [];
  if (list.length < MAX_EVENTS) list.push({ ...event, time: now() });
  remember(iso.pending, client.tag, list);
  const last = iso.sent.get(client.tag) ?? 0;
  const every = Number(env.TTC_SEND_EVERY); // seconds; only the tests set it
  const wait = event.signal === "trapped" ? TRAPPED_REPORT_EVERY : Number.isFinite(every) ? every * 1000 : SEND_EVERY;
  if (!hard && Date.now() - last < wait) return;
  iso.pending.delete(client.tag);
  remember(iso.sent, client.tag, Date.now());
  const { ip, ...who } = client; // the address never leaves this request
  const send = stub.fetch("https://sentinel/report", { method: "POST", body: JSON.stringify({ ...who, events: list }) })
    .then((r) => r.json())
    .then((body) => { if (body.trapped) markTrapped(client.tag); })
    .catch(() => { /* counting never breaks a request */ });
  if (ctx?.waitUntil) ctx.waitUntil(send);
  if (hard) markTrapped(client.tag); // this copy shuts the door at once, before the Sentinel has answered
}

/** The admin signed in from here: both of this address's clients are trusted for 30 days and let out of any trap. */
export async function trust(env, ctx, client) {
  const stub = sentinel(env);
  if (!stub) return;
  if (Date.now() - (iso.sent.get("trust:" + client.tag) ?? 0) < TRUST_EVERY) return;
  remember(iso.sent, "trust:" + client.tag, Date.now());
  const sibling = await tagOf(env, client.family === "holm" ? "other" : "holm", client.ip);
  for (const tag of [client.tag, sibling]) remember(iso.exact, tag, { trapped: false, at: Date.now() });
  const send = stub.fetch("https://sentinel/trust", { method: "POST", body: JSON.stringify({ tags: [client.tag, sibling] }) }).catch(() => {});
  if (ctx?.waitUntil) ctx.waitUntil(send);
}

/** The admin trapped or let out a client: this copy knows at once, the others within a minute (their next filter). */
export function adminChanged(tag, trapped) {
  if (trapped) markTrapped(tag);
  else {
    remember(iso.exact, tag, { trapped: false, at: Date.now() });
    iso.fetchedAt = 0; // a release starts a new filter: fetch it with the next request
  }
}

/**
 * Counts one finished request for the live view, only while an admin watches (the filter says so). verdict: clean,
 * flag, trap or trapped. A Worker copy sends its counts at most every 5 s.
 */
export function tap(env, ctx, client, verdict, info = {}) {
  if (!iso.watch) return;
  const stub = sentinel(env);
  if (!stub) return;
  const counts = (iso.tap.countries[client.country] ??= [0, 0, 0, 0]);
  counts[VERDICTS[verdict] ?? 0]++;
  if (client.family === "holm" && verdict === "clean") iso.tap.holm++;
  iso.tap.n++;
  // Packet tracking: the newest requests one by one (at most 40 per 5 s and copy; the counts above stay exact).
  // A clean request shows only its day tag, which changes every day, and never its inbox; only a trap names a city.
  if (iso.tap.packets.length < MAX_PACKETS) {
    iso.tap.packets.push({
      t: Date.now(), v: verdict, m: info.m ?? "", k: info.k ?? "", s: info.s ?? 0, c: client.country, a: client.asn, u: client.uaClass,
      g: verdict === "clean" ? client.day.slice(0, 8) : client.tag, p: info.p ?? "", sig: info.sig ?? "",
      ci: verdict === "trap" || verdict === "trapped" ? client.origin?.city ?? "" : "",
    });
  }
  const wait = TAP_EVERY - (Date.now() - iso.tapAt);
  if (wait > 0) {
    // Counts that come in between are sent once the 5 s are over, even if no request follows.
    if (!iso.tapLater && ctx?.waitUntil) {
      iso.tapLater = true;
      ctx.waitUntil(new Promise((r) => setTimeout(r, wait)).then(() => { iso.tapLater = false; if (iso.tap.n) flushTap(env, ctx); }));
    }
    return;
  }
  flushTap(env, ctx);
}

function flushTap(env, ctx) {
  const stub = sentinel(env);
  const body = iso.tap;
  iso.tap = { countries: {}, holm: 0, n: 0, packets: [] };
  iso.tapAt = Date.now();
  const send = stub.fetch("https://sentinel/tap", { method: "POST", body: JSON.stringify(body) })
    .then((r) => r.json())
    .then((answer) => { iso.watch = !!answer.watch; })
    .catch(() => { iso.watch = false; });
  if (ctx?.waitUntil) ctx.waitUntil(send);
  return send;
}

/** An admin opened the live view through this copy: it starts counting at once, the others with their next filter. */
export function startWatching() { iso.watch = true; }

/** The Sentinel's answer for the admin page (ttc-admin.js). */
export const ask = (env, path, init) => sentinel(env).fetch(`https://sentinel${path}`, init);

/** For an Inbox that sees a follower send data: reports it straight to the Sentinel. */
export async function reportFromInbox(env, tag, inbox) {
  if (!isTag(tag) || !env.SENTINEL) return;
  try {
    await sentinel(env).fetch("https://sentinel/report", {
      method: "POST", body: JSON.stringify({ tag, family: "holm", events: [{ signal: "chatter", inbox, time: now() }] }),
    });
  } catch { /* never breaks an inbox */ }
}

// ───────────── The Sentinel (one Durable Object) ─────────────

const SCHEMA = [
  `CREATE TABLE IF NOT EXISTS clients (tag TEXT PRIMARY KEY, family TEXT, first INTEGER NOT NULL, last INTEGER NOT NULL,
     score REAL NOT NULL DEFAULT 0, scored_at INTEGER NOT NULL, trapped_at INTEGER, trap_reason TEXT, released_at INTEGER,
     trusted_until INTEGER, country TEXT, asn INTEGER, org TEXT, ua TEXT, ua_class TEXT, events INTEGER NOT NULL DEFAULT 0)`,
  "CREATE INDEX IF NOT EXISTS clients_trapped ON clients (trapped_at) WHERE trapped_at IS NOT NULL",
  `CREATE TABLE IF NOT EXISTS hits (tag TEXT NOT NULL, signal TEXT NOT NULL, subject TEXT NOT NULL, day INTEGER NOT NULL,
     points REAL NOT NULL, n INTEGER NOT NULL, PRIMARY KEY (tag, signal, subject, day))`,
  `CREATE TABLE IF NOT EXISTS edges (src TEXT NOT NULL, dst TEXT NOT NULL, kind TEXT NOT NULL, n INTEGER NOT NULL,
     first INTEGER NOT NULL, last INTEGER NOT NULL, PRIMARY KEY (src, dst, kind))`,
  `CREATE TABLE IF NOT EXISTS ledger (seq INTEGER PRIMARY KEY, time INTEGER NOT NULL, day INTEGER NOT NULL, tag TEXT NOT NULL,
     signal TEXT NOT NULL, points REAL NOT NULL, score REAL NOT NULL, verdict TEXT NOT NULL, detail TEXT NOT NULL,
     prev TEXT NOT NULL, hash TEXT NOT NULL)`,
  "CREATE INDEX IF NOT EXISTS ledger_day ON ledger (day)",
  "CREATE INDEX IF NOT EXISTS hits_subject ON hits (subject, day)",
  "CREATE INDEX IF NOT EXISTS clients_asn ON clients (asn) WHERE trapped_at IS NOT NULL",
  "CREATE INDEX IF NOT EXISTS clients_profile ON clients (asn, ua_class) WHERE trapped_at IS NOT NULL",
  "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
];

const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

function toBase64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

export class Sentinel extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.queue = Promise.resolve();
    ctx.blockConcurrencyWhile(async () => {
      for (const statement of SCHEMA) this.sql.exec(statement);
      for (const column of LATER_COLUMNS) {
        try { this.sql.exec(`ALTER TABLE clients ADD COLUMN ${column}`); }
        catch (e) { if (!/duplicate column/i.test(String(e?.message ?? e))) throw e; } // there since an earlier start
      }
      this.rebuild();
      const head = this.sql.exec("SELECT seq, hash FROM ledger ORDER BY seq DESC LIMIT 1").toArray()[0];
      this.head = head ? { seq: head.seq, hash: head.hash } : { seq: 0, hash: this.meta("anchor") ?? GENESIS };
      this.volatile = new Set(); // trapped while the day's budget was used up: held in memory until a restart
      this.budgetDay = -1;
      this.told = new Set(); // swarms and sieges already announced on the live line
      this.tapDay = Math.floor(now() / DAY);
      this.taps = Number(this.meta(`taps:${this.tapDay}`) ?? 0);
      if ((await ctx.storage.getAlarm()) == null) await ctx.storage.setAlarm(Date.now() + 3_600_000);
    });
  }

  meta(key) { return this.sql.exec("SELECT value FROM meta WHERE key = ?", key).toArray()[0]?.value ?? null; }
  setMeta(key, value) { this.sql.exec("INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)", key, String(value)); }

  /** A new filter of every trapped client; copies of the Worker that knew the old one fetch it whole. */
  rebuild() {
    this.bits = new Uint8Array(BLOOM_BITS / 8);
    for (const { tag } of this.sql.exec("SELECT tag FROM clients WHERE trapped_at IS NOT NULL")) bloomAdd(this.bits, tag);
    for (const tag of this.volatile ?? []) bloomAdd(this.bits, tag);
    this.epoch = crypto.randomUUID().slice(0, 8);
    this.version = 0;
    this.adds = []; // { v, tag }, the newest 5,000
  }

  added(tag) {
    bloomAdd(this.bits, tag);
    this.adds.push({ v: ++this.version, tag });
    if (this.adds.length > 5_000) this.adds.shift();
  }

  /** One change at a time: the ledger's chain never forks, whatever arrives at once. */
  serial(fn) {
    const run = this.queue.then(fn, fn);
    this.queue = run.catch(() => {});
    return run;
  }

  /** "full", "hard" (traps only) or "none" (memory only) for today's next event. */
  budget(day) {
    if (this.budgetDay !== day) {
      this.budgetDay = day;
      this.used = this.sql.exec("SELECT COUNT(*) AS n FROM ledger WHERE day = ?", day).one().n;
    }
    return this.used < FULL_EVENTS_PER_DAY ? "full" : this.used < FULL_EVENTS_PER_DAY + HARD_EVENTS_PER_DAY ? "hard" : "none";
  }

  async append(t, tag, signal, points, score, verdict, detail) {
    const row = { seq: this.head.seq + 1, time: t, tag, signal, points: Math.round(points * 100) / 100, score: Math.round(score * 100) / 100, verdict, detail: clean(detail, 200) };
    const hash = await sha256Hex(blockText(row, this.head.hash));
    this.sql.exec("INSERT INTO ledger (seq, time, day, tag, signal, points, score, verdict, detail, prev, hash) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                  row.seq, t, Math.floor(t / DAY), tag, signal, row.points, row.score, verdict, row.detail, this.head.hash, hash);
    this.head = { seq: row.seq, hash };
    this.used++;
  }

  // ── Live view: admin WebSockets (hibernatable: a quiet watcher costs nothing) ──

  live(request) {
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return json({ error: "WebSocket only" }, 426);
    if (this.ctx.getWebSockets("admin").length >= 8) return json({ error: "too many watchers" }, 429);
    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server, ["admin"]);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
    server.send(JSON.stringify({ type: "hello", now: now(), watching: this.watching() }));
    return new Response(null, { status: 101, webSocket: client, headers: { "sec-websocket-protocol": "holm-admin" } });
  }

  watching() {
    const day = Math.floor(now() / DAY);
    if (this.tapDay !== day) { this.tapDay = day; this.taps = 0; }
    // A console in a background tab keeps its line for alerts but asks for no counts ("pulses:off").
    return this.taps < TAPS_PER_DAY && this.ctx.getWebSockets("admin").some((ws) => ws.deserializeAttachment()?.pulses !== false);
  }

  /** Sends one message to every admin watching; never stores it. */
  broadcast(message) {
    const sockets = this.ctx.getWebSockets("admin");
    if (!sockets.length) return;
    const text = JSON.stringify(message);
    for (const ws of sockets) { try { ws.send(text); } catch { /* a closing socket */ } }
  }

  tapped(input) {
    const watch = this.watching();
    if (!watch) return { watch };
    this.taps++;
    if (this.taps % 250 === 0) {
      this.setMeta(`taps:${this.tapDay}`, this.taps);
      this.sql.exec("DELETE FROM meta WHERE key LIKE 'taps:%' AND key != ?", `taps:${this.tapDay}`);
    }
    const countries = {};
    for (const [code, counts] of Object.entries(input.countries ?? {}).slice(0, 260)) {
      if (!/^[A-Z][A-Z0-9]$/.test(code) || !Array.isArray(counts)) continue;
      countries[code] = counts.slice(0, 4).map((n) => Math.max(0, Math.min(1e6, Number(n) || 0)));
    }
    const packets = (Array.isArray(input.packets) ? input.packets : []).slice(0, MAX_PACKETS).map((p) => ({
      t: Number(p.t) || Date.now(), v: VERDICTS[p.v] != null ? p.v : "clean", m: clean(p.m, 8), k: clean(p.k, 10), s: Number(p.s) || 0,
      c: clean(p.c, 2), a: Number(p.a) || 0, u: clean(p.u, 12), g: clean(p.g, 24), p: clean(p.p, 80), sig: clean(p.sig, 12),
      ci: p.v === "trap" || p.v === "trapped" ? cleanName(p.ci) : "",
    }));
    this.broadcast({ type: "pulse", now: now(), countries, holm: Math.max(0, Number(input.holm) || 0), n: Math.max(0, Number(input.n) || 0), packets });
    return { watch: this.watching() };
  }

  webSocketMessage(ws, message) {
    if (message === "pulses:on" || message === "pulses:off") ws.serializeAttachment({ pulses: message === "pulses:on" });
    else if (message === "hello") ws.send(JSON.stringify({ type: "hello", now: now(), watching: this.watching() }));
  }

  webSocketClose(ws, code) {
    try { ws.close(code === 1005 ? 1000 : code, "bye"); } catch { /* already closed */ }
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (url.pathname === "/live") return this.live(request);
    const body = request.method === "POST" ? await request.json().catch(() => ({})) : {};
    switch (url.pathname) {
      case "/tap": return json(this.tapped(body));
      case "/filter": return this.filter(url.searchParams.get("epoch"), Number(url.searchParams.get("version")));
      case "/check": return json({ trapped: this.trapped(url.searchParams.get("tag")) });
      case "/report": return json(await this.serial(() => this.report(body)));
      case "/trust": return json(await this.serial(() => this.trust(body.tags)));
      case "/release": return json(await this.serial(() => this.release(body.tag, "release")));
      case "/trap": return json(await this.serial(() => this.trapByHand(body.tag)));
      case "/data": return json(this.data());
      case "/ledger": return json(this.ledger(Number(url.searchParams.get("before")) || null, 200, Number(url.searchParams.get("until")) || null));
      case "/verify": return json(await this.verify());
      default: return json({ error: "no such route" }, 404);
    }
  }

  filter(epoch, version) {
    if (epoch === this.epoch && Number.isSafeInteger(version)) {
      if (version === this.version) return json({ epoch, version, watch: this.watching() });
      if (!this.adds.length || this.adds[0].v <= version + 1) {
        return json({ epoch, version: this.version, adds: this.adds.filter((a) => a.v > version).map((a) => a.tag), watch: this.watching() });
      }
    }
    return json({ epoch: this.epoch, version: this.version, full: toBase64(this.bits), watch: this.watching() });
  }

  trapped(tag) {
    if (!isTag(tag)) return false;
    if (this.volatile.has(tag)) return true;
    const row = this.sql.exec("SELECT trapped_at, trusted_until FROM clients WHERE tag = ?", tag).toArray()[0];
    return !!row && row.trapped_at != null && !(row.trusted_until > now());
  }

  async report(input) {
    const tag = input.tag;
    if (!isTag(tag) || !Array.isArray(input.events)) return { trapped: false };
    const t = now(), day = Math.floor(t / DAY);
    const row = this.sql.exec("SELECT * FROM clients WHERE tag = ?", tag).toArray()[0];
    if (row?.trusted_until > t) return { trapped: false, trusted: true };
    let score = decay(row?.score ?? 0, row?.scored_at ?? t, t);
    let trapped = row?.trapped_at != null || this.volatile.has(tag);
    let reason = row?.trap_reason ?? null, trappedAt = row?.trapped_at ?? null, events = row?.events ?? 0;
    let mode = this.budget(day);
    let wrote = false, processed = false;
    const live = [];
    let place = null; // worked out once, and only for a client that is or becomes trapped
    const placed = async () => (place ??= await placeOf(input.origin));

    for (const ev of input.events.slice(0, MAX_EVENTS)) {
      let signal = ev.signal;
      const rule = SIGNALS[signal];
      if (!rule) continue;
      mode = this.budget(day);
      const inbox = /^[0-9a-f]{12}$/.test(ev.inbox ?? "") ? ev.inbox : "";
      const path = inbox ? "" : clean(ev.path ?? "", 80);
      const subject = inbox || path;
      let add = 0, quiet = false;
      if (rule.hard) add = rule.points;
      else if (mode === "full") {
        if (signal === "unauth" || signal === "probe") {
          const others = this.sql.exec("SELECT COUNT(DISTINCT subject) AS n FROM hits WHERE tag = ? AND signal IN ('unauth', 'probe') AND day = ? AND subject != ?", tag, day, subject).one().n;
          signal = escalate(signal, others);
          // Siege: many different clients trying the same inbox today are one attacker with many addresses.
          if (inbox) {
            const crowd = this.sql.exec("SELECT COUNT(DISTINCT tag) AS n FROM hits WHERE subject = ? AND day = ? AND signal IN ('unauth', 'probe', 'siege') AND tag != ?", inbox, day, tag).one().n;
            if (crowd + 1 >= SIEGE_SIZE) {
              signal = "siege";
              this.tell(`siege:${inbox}:${day}`, "siege", `Inbox ${inbox} is under attack`, `${crowd + 1} different clients tried to read it today without its token. Each of them gets points for it.`);
            }
          }
        }
        const today = this.sql.exec("SELECT COALESCE(SUM(points), 0) AS points, COALESCE(MAX(subject = ?), 0) AS seen FROM hits WHERE tag = ? AND signal = ? AND day = ?", subject, tag, signal, day).one();
        add = pointsFor(signal, { points: today.points, seen: !!today.seen });
        quiet = signal === "trapped" && !!today.seen; // a trapped client's visits: one ledger row a day, not one each
        this.sql.exec(`INSERT INTO hits (tag, signal, subject, day, points, n) VALUES (?, ?, ?, ?, ?, 1)
                       ON CONFLICT (tag, signal, subject, day) DO UPDATE SET points = points + excluded.points, n = n + 1`, tag, signal, subject, day, add);
      } else continue; // over budget: soft signals aren't kept today
      processed = true;
      events++;
      score += add;
      let verdict = trapped ? "trapped" : add > 0 ? "flag" : "seen";
      // Swarm: a client that isn't Holm, from a network with several trapped clients today, is trapped on its first
      // flagged step. A real Holm on the same network is another client and is never touched by this.
      const swarm = !trapped && !rule.hard && add > 0 && input.family !== "holm" && this.hot(Number(input.asn) || 0, t);
      // Fingerprint: a new address that probes a second inbox or joins a siege, from a profile with several trapped
      // clients already. Only on "probe" and "siege", which a genuine Holm (own inbox only) never produces, so a real
      // Holm on the same network is safe even when it shares the profile.
      const fp = !trapped && !rule.hard && (signal === "probe" || signal === "siege") &&
        this.knownScript(Number(input.asn) || 0, clean(input.uaClass ?? "", 12), t);
      if (fp) this.tell(`fp:${input.asn}:${input.uaClass}:${day}`, "fingerprint", `Known script from AS${input.asn}`, `A new address matched a script already trapped from this network. It was trapped on its first probe.`);
      if (swarm) this.tell(`swarm:${input.asn}:${day}`, "swarm", `Swarm from AS${input.asn}`, `${clean(input.org ?? "", 60) || "This network"} has ${SWARM_SIZE} or more trapped clients today. Its other clients that aren't Holm are now trapped on their first flagged step.`);
      if (!trapped && (rule.hard || swarm || fp || score >= TRAP_SCORE)) {
        trapped = true;
        verdict = "trap";
        reason = rule.hard ? signal : swarm ? "swarm" : fp ? "fingerprint" : `score:${signal}`;
        trappedAt = t;
        if (mode === "none") this.volatile.add(tag);
        this.added(tag);
      }
      // A trap and a trapped client's visit carry their place, so Earth can show where they come from.
      const here = verdict === "trap" || verdict === "trapped" ? await placed() : NO_PLACE;
      live.push({
        t, tag, signal, label: signalLabel(signal), verdict, points: Math.round(add * 10) / 10, score: Math.round(score * 10) / 10,
        method: clean(ev.method ?? "", 8), where: inbox ? `inbox ${inbox}` : path || "-", status: Number(ev.status) || 0,
        country: clean(input.country ?? "XX", 2), asn: Number(input.asn) || 0, org: clean(input.org ?? "", 60), uaClass: clean(input.uaClass ?? "", 12),
        ...(here.city || here.lat != null ? { city: here.city, lat: here.lat, lon: here.lon } : {}),
      });
      if (mode === "full" && subject) {
        this.sql.exec(`INSERT INTO edges (src, dst, kind, n, first, last) VALUES (?, ?, ?, 1, ?, ?)
                       ON CONFLICT (src, dst, kind) DO UPDATE SET n = n + 1, last = excluded.last`, tag, (inbox ? "i:" : "p:") + subject, signal, t, t);
      }
      if (!quiet && (mode === "full" || (mode === "hard" && (verdict === "trap" || rule.hard)))) {
        const where = inbox ? `inbox ${inbox}` : path || "-";
        await this.append(t, tag, signal, add, score, verdict, `${clean(ev.method ?? "", 8)} ${where} ${ev.status ?? ""} ${input.country ?? ""} AS${input.asn ?? 0} ${input.uaClass ?? ""}`.trim());
        wrote = true;
      }
    }

    if (processed && (mode !== "none" || wrote)) {
      // A report without details (a trap by hand, an inbox's report) keeps what the client row already knows.
      const p = trapped ? await placed() : NO_PLACE;
      this.sql.exec(`INSERT INTO clients (tag, family, first, last, score, scored_at, trapped_at, trap_reason, country, asn, org, ua, ua_class, events, city, lat, lon, fp, origin)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (tag) DO UPDATE SET last = excluded.last, score = excluded.score, scored_at = excluded.scored_at,
                       trapped_at = excluded.trapped_at, trap_reason = excluded.trap_reason, country = COALESCE(NULLIF(excluded.country, 'XX'), clients.country),
                       asn = COALESCE(NULLIF(excluded.asn, 0), clients.asn), org = COALESCE(NULLIF(excluded.org, ''), clients.org),
                       ua = COALESCE(NULLIF(excluded.ua, ''), clients.ua), ua_class = COALESCE(NULLIF(excluded.ua_class, ''), clients.ua_class), events = excluded.events,
                       city = COALESCE(excluded.city, clients.city), lat = COALESCE(excluded.lat, clients.lat), lon = COALESCE(excluded.lon, clients.lon),
                       fp = COALESCE(excluded.fp, clients.fp), origin = COALESCE(excluded.origin, clients.origin)`,
                    tag, input.family === "holm" ? "holm" : "other", row?.first ?? t, t, score, t, trappedAt, reason,
                    clean(input.country ?? "XX", 2), Number(input.asn) || 0, clean(input.org ?? "", 60), clean(input.ua ?? "", 120), clean(input.uaClass ?? "", 12), events,
                    p.city, p.lat, p.lon, p.fp, p.origin);
    } else if (trapped && row && row.lat == null && mode === "hard" && this.placesLeft(day)) {
      // A trapped client that comes back while today's budget keeps traps only: its place is written once, if it has none.
      const p = await placed();
      if (p.lat != null) this.sql.exec("UPDATE clients SET city = ?, lat = ?, lon = ?, fp = ?, origin = ? WHERE tag = ? AND lat IS NULL", p.city, p.lat, p.lon, p.fp, p.origin, tag);
    }
    if (live.length) this.broadcast({ type: "events", items: live });
    return { trapped };
  }

  /** Whether one more place may be written today for a trapped client the budget would otherwise skip. */
  placesLeft(day) {
    if (this.placesDay !== day) { this.placesDay = day; this.placesWritten = 0; }
    return this.placesWritten++ < PLACES_PER_DAY;
  }

  /** Whether a network has SWARM_SIZE or more clients trapped in the last day. */
  hot(asn, t) {
    if (!asn) return false;
    return this.sql.exec("SELECT COUNT(*) AS n FROM clients WHERE asn = ? AND trapped_at > ?", asn, t - DAY).one().n >= SWARM_SIZE;
  }

  /**
   * Whether a profile (one network, one client kind) already has FINGERPRINT_SIZE or more clients trapped in the
   * last day: the mark of a script that keeps coming back from new addresses. The script's next address is caught on
   * its first probe or siege step, before it reaches 100 points.
   */
  knownScript(asn, uaClass, t) {
    if (!asn || !uaClass) return false;
    return this.sql.exec("SELECT COUNT(*) AS n FROM clients WHERE asn = ? AND ua_class = ? AND trapped_at > ?", asn, uaClass, t - DAY).one().n >= FINGERPRINT_SIZE;
  }

  /** An alert for the operators on the live line, once per subject and day. Never stored, never sent to a client. */
  tell(key, kind, title, text) {
    if (this.told.has(key)) return;
    if (this.told.size > 2_000) this.told.clear();
    this.told.add(key);
    this.broadcast({ type: "alert", kind, title, text, t: now() });
  }

  async trust(tags) {
    const t = now();
    for (const tag of (Array.isArray(tags) ? tags : []).filter(isTag).slice(0, 2)) {
      const row = this.sql.exec("SELECT trapped_at, trusted_until FROM clients WHERE tag = ?", tag).toArray()[0];
      if (row?.trapped_at != null || this.volatile.has(tag)) await this.release(tag, "trust");
      if (row && row.trusted_until > t + (TRUST_DAYS / 2) * DAY) continue; // still trusted for long: no write
      this.sql.exec(`INSERT INTO clients (tag, first, last, scored_at, trusted_until) VALUES (?, ?, ?, ?, ?)
                     ON CONFLICT (tag) DO UPDATE SET trusted_until = excluded.trusted_until, last = excluded.last`, tag, t, t, t, t + TRUST_DAYS * DAY);
    }
    return { ok: true };
  }

  async release(tag, why) {
    if (!isTag(tag)) return { ok: false, error: "not a client" };
    const t = now();
    const row = this.sql.exec("SELECT trapped_at, score FROM clients WHERE tag = ?", tag).toArray()[0];
    const was = row?.trapped_at != null || this.volatile.has(tag);
    this.volatile.delete(tag);
    // Let out, it is no attacker of ours any more: where it comes from goes with the trap.
    if (row) this.sql.exec(`UPDATE clients SET trapped_at = NULL, trap_reason = NULL, score = 0, scored_at = ?, released_at = ?,
                              city = NULL, lat = NULL, lon = NULL, fp = NULL, origin = NULL WHERE tag = ?`, t, t, tag);
    this.budget(Math.floor(t / DAY));
    await this.append(t, tag, why, 0, 0, "release", why === "trust" ? "the admin signed in from this address" : "let out by the admin");
    if (was) this.rebuild();
    this.broadcast({ type: "release", t, tag, why, released: was });
    return { ok: true, released: was };
  }

  async trapByHand(tag) {
    if (!isTag(tag)) return { ok: false, error: "not a client" };
    return { ok: true, ...(await this.report({ tag, family: "other", events: [{ signal: "manual", method: "", path: "by the admin" }] })) };
  }

  data() {
    const t = now(), since = t - DAY;
    const all = this.sql.exec("SELECT * FROM clients ORDER BY last DESC LIMIT 2000").toArray();
    const view = (c) => ({
      tag: c.tag, family: c.family, first: c.first, last: c.last, score: Math.round(decay(c.score, c.scored_at, t) * 10) / 10,
      trappedAt: c.trapped_at, reason: c.trap_reason, trusted: c.trusted_until > t, country: c.country, asn: c.asn, org: c.org,
      ua: c.ua, uaClass: c.ua_class, events: c.events, net: networkKind(c.org),
      ...(c.trapped_at != null ? { city: c.city, lat: c.lat, lon: c.lon, fp: c.fp, ...originView(c.origin) } : {}),
    });
    const clients = all.map(view);
    const trapped = clients.filter((c) => c.trappedAt != null).slice(0, 400);
    const watch = clients.filter((c) => c.trappedAt == null && !c.trusted && c.score >= 1).sort((a, b) => b.score - a.score).slice(0, 150);
    const count = (sql, ...args) => this.sql.exec(sql, ...args).one().n;

    // The graph: the most interesting clients, what they touched, and the networks they came from.
    const picked = [...trapped.slice(0, 90), ...watch.slice(0, 60)];
    const ids = new Set(picked.map((c) => c.tag));
    const nodes = picked.map((c) => ({ id: c.tag, type: c.trappedAt != null ? "trapped" : "flagged", label: c.tag.slice(0, 8), country: c.country, score: c.score, reason: c.reason, org: c.org, asn: c.asn }));
    const links = [];
    const seen = new Set();
    for (const c of picked) {
      if (!c.asn) continue;
      const id = "n:" + c.asn;
      if (!seen.has(id)) { seen.add(id); nodes.push({ id, type: "network", label: `AS${c.asn}`, org: c.org }); }
      links.push({ source: c.tag, target: id, kind: "network", n: 1 });
    }
    if (ids.size) {
      // Filtered here, not with a long IN (...): a Durable Object's query takes 100 parameters at most.
      let kept = 0;
      for (const e of this.sql.exec("SELECT src, dst, kind, n FROM edges ORDER BY last DESC LIMIT 5000")) {
        if (!ids.has(e.src) || kept++ >= 800) continue;
        if (!seen.has(e.dst)) {
          seen.add(e.dst);
          nodes.push({ id: e.dst, type: e.dst.startsWith("i:") ? "inbox" : "path", label: e.dst.slice(2, 30) });
        }
        links.push({ source: e.src, target: e.dst, kind: e.kind, n: e.n });
      }
    }

    const tally = (key) => Object.entries(trapped.reduce((m, c) => ((m[c[key] || "?"] = (m[c[key] || "?"] ?? 0) + 1), m), {}))
      .map(([name, n]) => ({ name, n })).sort((a, b) => b.n - a.n).slice(0, 12);
    const networks = Object.values(trapped.reduce((m, c) => {
      const k = c.asn || 0;
      (m[k] ??= { asn: k, org: c.org, kind: c.net, n: 0 }).n++;
      return m;
    }, {})).sort((a, b) => b.n - a.n).slice(0, 12);

    // The origin cards: the trapped among the 2,000 clients seen last, by tool (TLS fingerprint) and by kind of network,
    // made from the rows already read. The maps get every trapped client, also the ones gone quiet (trappedMap).
    const held = all.filter((c) => c.trapped_at != null), map = this.trappedMap(t);
    const tools = Object.values(held.reduce((m, c) => {
      if (!c.fp) return m;
      const k = (m[c.fp] ??= { fp: c.fp, apps: {}, nets: new Set(), lands: new Set(), n: 0 });
      k.n++; k.apps[c.ua_class] = (k.apps[c.ua_class] ?? 0) + 1; k.nets.add(c.asn); k.lands.add(c.country);
      return m;
    }, {})).sort((a, b) => b.n - a.n).slice(0, 12)
      .map((k) => ({ fp: k.fp, app: Object.entries(k.apps).sort((a, b) => b[1] - a[1])[0][0], n: k.n, nets: k.nets.size, lands: k.lands.size }));
    const kinds = { hosting: 0, isp: 0 };
    for (const c of held) if (c.org) kinds[networkKind(c.org)]++;

    return {
      now: t, trapScore: TRAP_SCORE,
      budget: { used: (this.budget(Math.floor(t / DAY)), this.used), full: FULL_EVENTS_PER_DAY, hard: HARD_EVENTS_PER_DAY },
      totals: {
        trapped: count("SELECT COUNT(*) AS n FROM clients WHERE trapped_at IS NOT NULL") + this.volatile.size,
        watched: watch.length,
        trusted: clients.filter((c) => c.trusted).length,
        events24h: count("SELECT COUNT(*) AS n FROM ledger WHERE time > ?", since),
        traps24h: count("SELECT COUNT(*) AS n FROM ledger WHERE time > ? AND verdict = 'trap'", since),
        memoryOnly: this.volatile.size,
      },
      signals: this.sql.exec("SELECT signal, COUNT(*) AS n FROM ledger WHERE time > ? GROUP BY signal ORDER BY n DESC", since).toArray()
        .map((r) => ({ signal: r.signal, label: signalLabel(r.signal), n: r.n })),
      trapped, watch, countries: tally("country"), networks, reasons: tally("reason"), tools, kinds,
      places: map.places, lands: map.lands, mapAt: map.at,
      graph: { nodes, links },
      ledger: this.ledger(null, 60).rows,
      chain: { head: this.head, anchor: this.meta("anchor") ?? GENESIS },
      labels: Object.fromEntries(Object.entries(SIGNALS).map(([k, v]) => [k, v.label])),
    };
  }

  /**
   * Every trapped client for the maps: by country (with how many of them have a place), and by place (0.1°, about
   * 10 km) where the relay knows it. Read from all trapped rows at most every 5 minutes (TTC_MAP_EVERY, seconds; only
   * the tests set it) and shared by every console, so a console left open doesn't use up the Free plan's rows read.
   */
  trappedMap(t) {
    const every = Number(this.env.TTC_MAP_EVERY ?? 300);
    if (this.map && t - this.map.at < every) return this.map;
    const lands = this.sql.exec(`SELECT country, COUNT(*) AS n, COUNT(lat) AS placed, MIN(trapped_at) AS first, MAX(last) AS last
                                 FROM clients WHERE trapped_at IS NOT NULL GROUP BY country ORDER BY n DESC LIMIT 250`).toArray();
    const places = this.sql.exec(`SELECT ROUND(lat, 1) AS la, ROUND(lon, 1) AS lo, COUNT(*) AS n, MIN(trapped_at) AS first, MAX(last) AS last,
                                  MAX(city) AS city, MAX(country) AS country FROM clients WHERE trapped_at IS NOT NULL AND lat IS NOT NULL
                                  GROUP BY la, lo ORDER BY n DESC LIMIT 600`).toArray()
      .map((p) => ({ lat: p.la, lon: p.lo, n: p.n, first: p.first, last: p.last, city: p.city, country: p.country }));
    this.map = { at: t, lands, places };
    return this.map;
  }

  /** Newest first: the newest rows, those before a row (the ledger view pages back), or the 60 up to a moment (Watch's replay). */
  ledger(before, limit, until) {
    if (until) {
      // That day's last row comes from the day index; from there back, only the day's later rows are passed over.
      const top = this.sql.exec("SELECT seq FROM ledger WHERE day <= ? ORDER BY day DESC, seq DESC LIMIT 1", Math.floor(until / DAY)).toArray()[0];
      if (!top) return { rows: [] };
      return { rows: this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE seq <= ? AND time <= ? ORDER BY seq DESC LIMIT 60", top.seq, until).toArray() };
    }
    const rows = before
      ? this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE seq < ? ORDER BY seq DESC LIMIT ?", before, limit).toArray()
      : this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger ORDER BY seq DESC LIMIT ?", limit).toArray();
    return { rows };
  }

  async verify() {
    const rows = this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger ORDER BY seq").toArray();
    const result = await verifyChain(rows, this.meta("anchor") ?? GENESIS);
    if (result.ok && rows.length && rows.at(-1).hash !== this.head.hash) return { ok: false, checked: rows.length, brokenAt: rows.at(-1).seq };
    return { ...result, head: this.head.hash };
  }

  /** Every 6 hours: old points, graph and ledger rows go; the ledger keeps its chain checkable from an anchor. */
  async alarm() {
    await this.serial(async () => {
      const t = now(), day = Math.floor(t / DAY);
      this.sql.exec("DELETE FROM hits WHERE day < ?", day - 1);
      this.sql.exec(`DELETE FROM edges WHERE last < ? OR (last < ? AND src NOT IN (SELECT tag FROM clients WHERE trapped_at IS NOT NULL))`, t - LEDGER_DAYS * DAY, t - CLIENT_DAYS * DAY);
      this.sql.exec("DELETE FROM clients WHERE trapped_at IS NULL AND last < ? AND (trusted_until IS NULL OR trusted_until < ?)", t - CLIENT_DAYS * DAY, t);
      // A trapped client stays trapped, but its place goes 30 days after its last visit.
      this.sql.exec("UPDATE clients SET city = NULL, lat = NULL, lon = NULL, origin = NULL WHERE last < ? AND (city IS NOT NULL OR lat IS NOT NULL OR origin IS NOT NULL)", t - CLIENT_DAYS * DAY);
      const cut = this.sql.exec("SELECT seq, hash FROM ledger WHERE time < ? ORDER BY seq DESC LIMIT 1", t - LEDGER_DAYS * DAY).toArray()[0];
      if (cut) {
        this.sql.exec("DELETE FROM ledger WHERE seq <= ?", cut.seq);
        this.setMeta("anchor", cut.hash);
      }
      const over = this.sql.exec("SELECT COUNT(*) AS n FROM clients WHERE trapped_at IS NOT NULL").one().n - MAX_TRAPPED;
      if (over > 0) {
        this.sql.exec("DELETE FROM clients WHERE tag IN (SELECT tag FROM clients WHERE trapped_at IS NOT NULL ORDER BY last LIMIT ?)", over);
        this.rebuild();
      }
    });
    await this.ctx.storage.setAlarm(Date.now() + 6 * 3_600_000);
  }
}
