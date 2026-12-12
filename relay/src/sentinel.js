// TTC (Track, Trap, Catch): the Sentinel and the checkpoints. The rules are in ttc-rules.js.
//
// Checkpoints run in every copy of the Worker, on the way in and out of each request (index.js). They know a client
// only as a keyed hash (TTC_KEY) of its normalized address (IPv6 /64) and whether it says it is Holm: no address is
// ever stored. The Sentinel is one Durable Object for the whole relay. It keeps flagged clients, traps, a graph of
// what flagged clients touched (inboxes as 12 hex characters of their SHA-256, paths) and the hash-chained ledger.
// Dedicated daily budget slices guarantee low-priority stray 404 floods can never blind high-severity security events.
// Trapped clients reach every copy of the Worker as a Bloom filter (128 KB); a "maybe" is checked with the Sentinel.

import { DurableObject } from "cloudflare:workers";
import {
  ANOMALOUS_HOLM_SIGNALS, BLOOM_BITS, DAY, FINGERPRINT_SIZE, FP_CLUSTER_SIGNALS, FP_CLUSTER_SIZE, GENESIS,
  SIEGE_SIZE, SIGNALS, SWARM_SIZE, TRAP_SCORE,
  blockText, bloomAdd, bloomHas, clean, cleanName, decay, escalate, isTag, networkKind, pointsFor, sha256Hex,
  signalLabel, uaClass, verifyChain,
} from "./ttc-rules.js";
import { HOLM_USER_AGENT, isIpv6Prefix, requestIp } from "./security.js";

export const SENTINEL_NAME = "ttc";
const FULL_EVENTS_PER_DAY = 2_000; // normal soft events (stray, unauth, flood, etc.)
const RESERVED_HIGH_PER_DAY = 2_000; // dedicated slice for traps & high-severity signals (adminkey, bad_token, siege, inbox_flood, ...)
const HARD_EVENTS_PER_DAY = 1_000; // extra traps-only emergency reserve beyond the high-severity slice
const MAX_TRAPPED = 50_000;
const MAX_VOLATILE = 10_000; // protects Bloom filter FPR if both persistent budgets ever fill
const CLIENT_DAYS = 30, LEDGER_DAYS = 90;
const TRUST_DAYS = 7; // shortened admin IP trust window; revocable at any time via Watch
const FILTER_EVERY = 60_000, EXACT_TRAPPED_FOR = 5 * 60_000, EXACT_CLEAN_FOR = 30_000;
const SEND_EVERY = 10_000, TRAPPED_REPORT_EVERY = 5 * 60_000, TRUST_EVERY = 10 * 60_000;
const MAX_EVENTS = 20, MAX_ISOLATE_KEYS = 10_000;
const WS_TICKET_TTL_MS = 30_000, MAX_WS_TICKETS = 64;
const VERIFY_BATCH = 500, VERIFY_MAX_ROWS = 50_000;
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

const HIGH_SIGNAL_NAMES = Object.entries(SIGNALS).filter(([, rule]) => rule.high || rule.hard).map(([name]) => name);
const HIGH_SIGNAL_SQL = HIGH_SIGNAL_NAMES.map((n) => `'${n}'`).join(", ");

const now = () => Math.floor(Date.now() / 1000);
const sentinel = (env) => env.SENTINEL?.get(env.SENTINEL.idFromName(SENTINEL_NAME));

// ───────────── Checkpoints (every Worker copy) ─────────────

const keys = new Map(); // secretMaterial -> CryptoKey
let ephemeralFallbackSecret = null;

async function keyMaterial(env) {
  if (env?.TTC_KEY) return `ttc:${env.TTC_KEY}`;
  // Never reuse raw ADMIN_KEY directly; domain-separate internal fallback tags and surface ttcKeyMissing in Watch.
  if (env?.ADMIN_KEY) return `fallback:${await sha256Hex(`holm-ttc-fallback-v1\0${env.ADMIN_KEY}`)}`;
  if (!ephemeralFallbackSecret) {
    ephemeralFallbackSecret = Array.from(crypto.getRandomValues(new Uint8Array(32)), (b) => b.toString(16).padStart(2, "0")).join("");
  }
  return `ephemeral:${ephemeralFallbackSecret}`;
}

async function hmacHex(env, text) {
  const secret = await keyMaterial(env);
  let key = keys.get(secret);
  if (!key) {
    key = await crypto.subtle.importKey("raw", new TextEncoder().encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    keys.clear();
    keys.set(secret, key);
  }
  const mac = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(text));
  return Array.from(new Uint8Array(mac), (b) => b.toString(16).padStart(2, "0")).join("");
}

const familyOf = (ua) => (HOLM_USER_AGENT.test(ua) ? "holm" : "other");

/** A coordinate as Cloudflare gives it (a string), to 0.01° (about 1 km): its estimate is city-level anyway. */
const degrees = (value, max) => {
  const x = parseFloat(value);
  return Number.isFinite(x) && Math.abs(x) <= max ? Math.round(x * 100) / 100 : null;
};

const tagOf = async (env, family, ip) => (await hmacHex(env, `client|${family}|${ip}`)).slice(0, 24);

/**
 * Who is asking, as TTC knows them: tag (stable, 24 hex), siblingTag (other family on same normalized IP/prefix),
 * day (changes every day, 12 hex: counts clients per day without following them), and for flagged clients only:
 * country, network (AS number and name), user agent. origin: city-level estimate & connection metadata kept for
 * trapped clients only.
 */
export async function clientOf(request, env) {
  const ip = requestIp(request);
  const ua = request.headers.get("user-agent")?.trim() ?? "";
  const family = familyOf(ua);
  const [tag, siblingTag] = await Promise.all([
    tagOf(env, family, ip),
    tagOf(env, family === "holm" ? "other" : "holm", ip),
  ]);
  const day = (await hmacHex(env, `day|${Math.floor(Date.now() / 86_400_000)}|${tag}`)).slice(0, 12);
  const cf = request.cf ?? {};
  return {
    ip, ipv6: isIpv6Prefix(ip), family, tag, siblingTag, day,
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

/** Compute the 12-hex TLS handshake fingerprint (used for cross-ASN cluster detection; persisted only on trapped clients). */
async function fpOf(o) {
  if (!o || typeof o !== "object") return null;
  const hello = clean(o.hello ?? "", 140);
  const ciphers = hello.split("|")[1];
  return ciphers ? (await sha256Hex(hello)).slice(0, 12) : null;
}

/** A trapped client's place and connection (clientOf's origin), cleaned for the clients table; nulls when unknown. */
async function placeOf(o) {
  if (!o || typeof o !== "object") return NO_PLACE;
  const lat = degrees(o.lat, 90), lon = degrees(o.lon, 180), both = lat != null && lon != null;
  const more = {
    region: cleanName(o.region), tz: clean(o.tz ?? "", 40), colo: clean(o.colo ?? "", 4), http: clean(o.http ?? "", 10),
    tls: clean(o.tls ?? "", 10), cipher: clean(o.cipher ?? "", 40), rtt: Number.isFinite(o.rtt) ? Math.max(0, Math.min(60_000, Math.round(o.rtt))) : null,
  };
  return {
    city: cleanName(o.city) || null, lat: both ? lat : null, lon: both ? lon : null,
    fp: await fpOf(o),
    origin: Object.values(more).some((v) => v != null && v !== "") ? JSON.stringify(more) : null,
  };
}

let decoyCacheKey = null;
let decoyCacheVal = null;

/**
 * The decoy inbox robots.txt names: derived EXCLUSIVELY from TTC_KEY so ADMIN_KEY is never exposed via /robots.txt.
 * Returns null when TTC_KEY is not configured (robots.txt omits the decoy inbox and Watch displays a warning banner).
 */
export async function decoyInbox(env) {
  if (!env?.TTC_KEY) return null;
  if (decoyCacheKey === env.TTC_KEY && decoyCacheVal) return decoyCacheVal;
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(env.TTC_KEY), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode("decoy inbox")));
  const hex = Array.from(mac, (b) => b.toString(16).padStart(2, "0")).join("");
  const letters = "abcdefghijklmnopqrstuvwxyz234567";
  decoyCacheKey = env.TTC_KEY;
  decoyCacheVal = "wnf-" + Array.from({ length: 26 }, (_, i) => letters[parseInt(hex.slice(i * 2, i * 2 + 2), 16) & 31]).join("");
  return decoyCacheVal;
}

const iso = {
  bits: null, epoch: "", version: 0, fetchedAt: 0, loading: null, exact: new Map(), sent: new Map(), pending: new Map(),
  flushScheduled: new Set(), cleanFps: new Set(),
  watch: false, tap: { countries: {}, holm: 0, n: 0, packets: [] }, tapAt: 0, tapLater: false,
};

/** Bounded LRU map helper: evicts only the oldest entry instead of wiping the whole map. */
function remember(map, key, value) {
  if (map.has(key)) map.delete(key);
  else if (map.size >= MAX_ISOLATE_KEYS) map.delete(map.keys().next().value);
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
      else if (iso.bits) {
        for (const tag of body.adds ?? []) {
          if (!isTag(tag)) continue;
          bloomAdd(iso.bits, tag);
          // Override any stale negative exact cache entry on this isolate immediately.
          remember(iso.exact, tag, { trapped: true, tier: 1, at: Date.now() });
        }
      }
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

/** Returns { trapped, tier } for this client. Fails open when Sentinel is unreachable. */
export async function trapState(env, ctx, client) {
  const known = iso.exact.get(client.tag);
  if (known) {
    const ttl = known.trapped ? EXACT_TRAPPED_FOR : EXACT_CLEAN_FOR;
    if (Date.now() - known.at < ttl) return { trapped: known.trapped, tier: known.tier ?? 0 };
  }
  if (!iso.bits && !iso.fetchedAt) await refresh(env); // a fresh copy of the Worker: wait once (2 s at most)
  else if (Date.now() - iso.fetchedAt > FILTER_EVERY) ctx?.waitUntil?.(refresh(env));
  if (!bloomHas(iso.bits, client.tag)) return { trapped: false, tier: 0 };
  try {
    const response = await withTimeout(sentinel(env).fetch(`https://sentinel/check?tag=${client.tag}`), 2_000);
    const { trapped, tier } = await response.json();
    const state = { trapped: !!trapped, tier: Number(tier) || 0 };
    remember(iso.exact, client.tag, { ...state, at: Date.now() });
    return state;
  } catch { return { trapped: false, tier: 0 }; }
}

/** Whether this client is trapped. Fails open: when in doubt the request goes through as before. */
export async function isTrapped(env, ctx, client) {
  return (await trapState(env, ctx, client)).trapped;
}

function markTrapped(tag, tier = 1) {
  const prev = iso.exact.get(tag);
  remember(iso.exact, tag, { trapped: true, tier: Math.max(prev?.tier ?? 0, tier), at: Date.now() });
  if (iso.bits) bloomAdd(iso.bits, tag);
}

function sendPending(env, ctx, tag) {
  const stub = sentinel(env);
  const entry = iso.pending.get(tag);
  if (!stub || !entry || !entry.events.length) {
    iso.pending.delete(tag);
    return;
  }
  iso.pending.delete(tag);
  remember(iso.sent, tag, Date.now());
  const send = stub.fetch("https://sentinel/report", { method: "POST", body: JSON.stringify({ ...entry.who, events: entry.events }) })
    .then((r) => r.json())
    .then((body) => { if (body.trapped) markTrapped(tag, Number(body.tier) || 1); })
    .catch(() => { /* counting never breaks a request */ });
  if (ctx?.waitUntil) ctx.waitUntil(send);
}

/**
 * Hands a signal to the Sentinel in the background. Soft signals from one client are sent together at most every 10 s
 * per Worker copy (with a scheduled ctx.waitUntil flush so short bursts are never silently dropped); a hard signal or
 * full batch goes immediately; a trapped client's visits at most once every 5 minutes.
 * event: { signal, method, path, status, inbox (12 hex), detail }
 */
export function report(env, ctx, client, event) {
  const stub = sentinel(env);
  if (!stub || !SIGNALS[event.signal]) return;
  const hard = !!SIGNALS[event.signal].hard;
  const known = iso.exact.get(client.tag);
  if (hard && known?.trapped && event.signal !== "manual") return; // already in: nothing new to learn
  const { ip, ...who } = client; // the address never leaves this request
  const entry = iso.pending.get(client.tag) ?? { who, events: [] };
  entry.who = who;
  if (entry.events.length < MAX_EVENTS) entry.events.push({ ...event, time: now() });
  remember(iso.pending, client.tag, entry);

  const last = iso.sent.get(client.tag) ?? 0;
  const every = Number(env.TTC_SEND_EVERY); // seconds; only the tests set it
  const wait = event.signal === "trapped" ? TRAPPED_REPORT_EVERY : Number.isFinite(every) ? every * 1000 : SEND_EVERY;
  const remaining = wait - (Date.now() - last);

  if (!hard && entry.events.length < MAX_EVENTS && remaining > 0) {
    // Schedule a background flush for non-trapped bursts so signals aren't dropped if the client stops or switches IPs.
    if (event.signal !== "trapped" && ctx?.waitUntil && !iso.flushScheduled.has(client.tag)) {
      iso.flushScheduled.add(client.tag);
      ctx.waitUntil(new Promise((r) => setTimeout(r, remaining)).then(() => {
        iso.flushScheduled.delete(client.tag);
        sendPending(env, ctx, client.tag);
      }));
    }
    return;
  }

  sendPending(env, ctx, client.tag);
  if (hard) markTrapped(client.tag, 1); // this copy shuts the door at once, before the Sentinel has answered
}

/** The admin signed in from here: both of this address's clients are trusted for 7 days (revocable) and let out. */
export async function trust(env, ctx, client) {
  const stub = sentinel(env);
  if (!stub) return;
  if (Date.now() - (iso.sent.get("trust:" + client.tag) ?? 0) < TRUST_EVERY) return;
  remember(iso.sent, "trust:" + client.tag, Date.now());
  const sibling = client.siblingTag || (await tagOf(env, client.family === "holm" ? "other" : "holm", client.ip));
  for (const tag of [client.tag, sibling]) remember(iso.exact, tag, { trapped: false, tier: 0, at: Date.now() });
  const send = stub.fetch("https://sentinel/trust", {
    method: "POST",
    body: JSON.stringify({
      tags: [client.tag, sibling],
      meta: { country: client.country, asn: client.asn, org: client.org, family: client.family },
    }),
  }).catch(() => {});
  if (ctx?.waitUntil) ctx.waitUntil(send);
}

/** The admin trapped, released, or untrusted a client: this copy knows at once, others within a minute. */
export function adminChanged(tag, trapped, untrusted = false) {
  if (untrusted) iso.sent.delete("trust:" + tag);
  if (trapped) markTrapped(tag, 2);
  else {
    remember(iso.exact, tag, { trapped: false, tier: 0, at: Date.now() });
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

/** Lazily record a clean genuine Holm TLS fingerprint once per isolate so fp_cluster never traps Holm's TLS stack. */
export function recordCleanHolmFp(env, ctx, client) {
  const stub = sentinel(env);
  if (!stub || client?.family !== "holm" || !client?.origin?.hello) return;
  const run = fpOf(client.origin).then((fp) => {
    if (!fp || iso.cleanFps.has(fp)) return;
    if (iso.cleanFps.size >= 64) return;
    iso.cleanFps.add(fp);
    return stub.fetch("https://sentinel/clean-fp", { method: "POST", body: JSON.stringify({ fp }) });
  }).catch(() => {});
  if (ctx?.waitUntil) ctx.waitUntil(run);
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

const POST_ALTER_INDEXES = [
  "CREATE INDEX IF NOT EXISTS clients_fp ON clients (fp) WHERE trapped_at IS NOT NULL",
];

const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

function toBase64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

function randomBase64Url(lenBytes) {
  const bytes = crypto.getRandomValues(new Uint8Array(lenBytes));
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function tierOf(events) {
  if (events > 50) return 3;
  if (events > 15) return 2;
  if (events > 3) return 1;
  return 0;
}

export class Sentinel extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.queue = Promise.resolve();
    this.wsTickets = new Map(); // single-use 30s WebSocket auth tickets: ticket -> expMs
    ctx.blockConcurrencyWhile(async () => {
      for (const statement of SCHEMA) this.sql.exec(statement);
      for (const column of LATER_COLUMNS) {
        try { this.sql.exec(`ALTER TABLE clients ADD COLUMN ${column}`); }
        catch (e) { if (!/duplicate column/i.test(String(e?.message ?? e))) throw e; } // there since an earlier start
      }
      for (const idx of POST_ALTER_INDEXES) this.sql.exec(idx);
      this.rebuild();
      const head = this.sql.exec("SELECT seq, hash FROM ledger ORDER BY seq DESC LIMIT 1").toArray()[0];
      this.head = head ? { seq: head.seq, hash: head.hash } : { seq: 0, hash: this.meta("anchor") ?? GENESIS };
      this.volatile = new Set(); // trapped while all persistent budgets were used up (capped at MAX_VOLATILE)
      this.budgetDay = -1;
      this.usedNormal = 0;
      this.usedHigh = 0;
      // Bounded in-memory daily unauth trackers so probe & siege still escalate under cap.high even if cap.normal fills.
      this.unauthDay = -1;
      this.unauthByTag = new Map(); // tag -> Set<subject>
      this.unauthByInbox = new Map(); // inbox -> Set<tag>
      this.cleanHolmFps = new Set(); // TLS fingerprints observed on clean Holm traffic (excluded from fp_cluster)
      this.told = new Set(); // swarms, sieges, clusters & alerts already announced on the live line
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

  /**
   * Two-tier daily ledger budget so stray 404 noise can never blind high-severity security detections:
   * - normal slice: FULL_EVENTS_PER_DAY (2,000) for low-priority soft signals
   * - high slice:   RESERVED_HIGH_PER_DAY (2,000) reserved for high-severity signals & traps
   * - hard slice:   HARD_EVENTS_PER_DAY (1,000) extra emergency reserve for traps only
   */
  syncBudget(day) {
    if (this.budgetDay !== day) {
      this.budgetDay = day;
      this.usedHigh = this.sql.exec(
        `SELECT COUNT(*) AS n FROM ledger WHERE day = ? AND (verdict = 'trap' OR signal IN (${HIGH_SIGNAL_SQL}))`,
        day,
      ).one().n;
      const total = this.sql.exec("SELECT COUNT(*) AS n FROM ledger WHERE day = ?", day).one().n;
      this.usedNormal = Math.max(0, total - this.usedHigh);
    }
    return {
      normal: this.usedNormal < FULL_EVENTS_PER_DAY,
      high: this.usedHigh < RESERVED_HIGH_PER_DAY,
      hard: this.usedHigh < RESERVED_HIGH_PER_DAY + HARD_EVENTS_PER_DAY,
      used: this.usedNormal + this.usedHigh,
    };
  }

  async append(t, tag, signal, points, score, verdict, detail) {
    const row = { seq: this.head.seq + 1, time: t, tag, signal, points: Math.round(points * 100) / 100, score: Math.round(score * 100) / 100, verdict, detail: clean(detail, 200) };
    const hash = await sha256Hex(blockText(row, this.head.hash));
    this.sql.exec("INSERT INTO ledger (seq, time, day, tag, signal, points, score, verdict, detail, prev, hash) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                  row.seq, t, Math.floor(t / DAY), tag, signal, row.points, row.score, verdict, row.detail, this.head.hash, hash);
    this.head = { seq: row.seq, hash };
    const isHigh = verdict === "trap" || SIGNALS[signal]?.high || SIGNALS[signal]?.hard;
    if (isHigh) this.usedHigh++;
    else this.usedNormal++;
  }

  // ── One-time WebSocket auth tickets (30s TTL, consumed on first use) ──

  issueWsTicket() {
    const tMs = Date.now();
    for (const [k, exp] of this.wsTickets) if (exp <= tMs) this.wsTickets.delete(k);
    while (this.wsTickets.size >= MAX_WS_TICKETS) this.wsTickets.delete(this.wsTickets.keys().next().value);
    const ticket = randomBase64Url(24);
    const exp = tMs + WS_TICKET_TTL_MS;
    this.wsTickets.set(ticket, exp);
    return { ticket, expiresAt: Math.floor(exp / 1000) };
  }

  consumeWsTicket(ticket) {
    if (typeof ticket !== "string" || !/^[A-Za-z0-9_-]{24,64}$/.test(ticket)) return { ok: false };
    const exp = this.wsTickets.get(ticket);
    if (exp == null) return { ok: false };
    this.wsTickets.delete(ticket); // single-use
    return { ok: exp > Date.now() };
  }

  // ── Live view: admin WebSockets (hibernatable: a quiet watcher costs nothing) ──

  live(request) {
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return json({ error: "WebSocket only" }, 426);
    if (this.ctx.getWebSockets("admin").length >= 8) return json({ error: "too many watchers" }, 429);
    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server, ["admin"]);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
    server.send(JSON.stringify({ type: "hello", now: now(), watching: this.watching() }));
    const headers = {};
    if ((request.headers.get("sec-websocket-protocol") ?? "").split(",").map((p) => p.trim()).includes("holm-admin")) {
      headers["sec-websocket-protocol"] = "holm-admin";
    }
    return new Response(null, { status: 101, webSocket: client, headers });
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

  /** Remember a clean Holm TLS fingerprint in memory so fp_cluster never collides with genuine .NET/Holm TLS stacks. */
  noteCleanHolmFp(fp) {
    if (typeof fp !== "string" || !/^[0-9a-f]{12}$/.test(fp)) return;
    if (this.cleanHolmFps.has(fp)) return;
    if (this.cleanHolmFps.size >= 256) this.cleanHolmFps.delete(this.cleanHolmFps.values().next().value);
    this.cleanHolmFps.add(fp);
  }

  /** Track unauth subjects/crowds in memory per UTC day so probe/siege escalation never depends on cap.normal. */
  trackUnauthMemory(day, tag, subject, inbox) {
    if (this.unauthDay !== day) {
      this.unauthDay = day;
      this.unauthByTag.clear();
      this.unauthByInbox.clear();
    }
    let others = 0;
    if (subject) {
      let subs = this.unauthByTag.get(tag);
      if (!subs) {
        if (this.unauthByTag.size >= 4_000) this.unauthByTag.delete(this.unauthByTag.keys().next().value);
        subs = new Set();
        this.unauthByTag.set(tag, subs);
      }
      for (const s of subs) if (s !== subject) others++;
      if (subs.size < 32) subs.add(subject);
    }
    let crowd = 0;
    if (inbox) {
      let tags = this.unauthByInbox.get(inbox);
      if (!tags) {
        if (this.unauthByInbox.size >= 2_000) this.unauthByInbox.delete(this.unauthByInbox.keys().next().value);
        tags = new Set();
        this.unauthByInbox.set(inbox, tags);
      }
      for (const other of tags) if (other !== tag) crowd++;
      if (tags.size < 64) tags.add(tag);
    }
    return { others, crowd };
  }

  tapped(input) {
    if (Array.isArray(input.cleanHolmFps)) for (const fp of input.cleanHolmFps.slice(0, 16)) this.noteCleanHolmFp(fp);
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
      c: clean(p.c, 2), a: Number(p.a) || 0, u: clean(p.u, 12), g: clean(p.g, 24), p: clean(p.p, 80), sig: clean(p.sig, 16),
      ci: p.v === "trap" || p.v === "trapped" ? cleanName(p.ci) : "",
    }));
    this.broadcast({ type: "pulse", now: now(), countries, holm: Math.max(0, Number(input.holm) || 0), n: Math.max(0, Number(input.n) || 0), packets });
    return { watch: this.watching() };
  }

  webSocketMessage(ws, message) {
    if (typeof message !== "string" || message.length > 64) return;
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
      case "/clean-fp": this.noteCleanHolmFp(body.fp); return json({ ok: true });
      case "/filter": return this.filter(url.searchParams.get("epoch"), Number(url.searchParams.get("version")));
      case "/check": return json(this.trappedInfo(url.searchParams.get("tag")));
      case "/report": return json(await this.serial(() => this.report(body)));
      case "/trust": return json(await this.serial(() => this.trust(body.tags, body.meta)));
      case "/untrust": return json(await this.serial(() => this.untrust(body.tag)));
      case "/release": return json(await this.serial(() => this.release(body.tag, "release")));
      case "/trap": return json(await this.serial(() => this.trapByHand(body.tag)));
      case "/ws-ticket": return json(this.issueWsTicket());
      case "/ws-ticket/consume": return json(this.consumeWsTicket(body.ticket));
      case "/data": return json(this.data());
      case "/export": return json(this.exportClient(url.searchParams.get("tag")));
      case "/ledger": return json(this.ledger(Number(url.searchParams.get("before")) || null, 200, Number(url.searchParams.get("until")) || null));
      case "/verify": return json(await this.verify(Number(url.searchParams.get("from")) || 0, Number(url.searchParams.get("limit")) || VERIFY_MAX_ROWS));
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

  trappedInfo(tag) {
    if (!isTag(tag)) return { trapped: false, tier: 0 };
    if (this.volatile.has(tag)) return { trapped: true, tier: 2 };
    const row = this.sql.exec("SELECT trapped_at, trusted_until, events FROM clients WHERE tag = ?", tag).toArray()[0];
    const is = !!row && row.trapped_at != null && !(row.trusted_until > now());
    return { trapped: is, tier: is ? tierOf(row.events ?? 0) : 0 };
  }

  async report(input) {
    const tag = input.tag;
    if (!isTag(tag) || !Array.isArray(input.events)) return { trapped: false, tier: 0 };
    const t = now(), day = Math.floor(t / DAY);
    const row = this.sql.exec("SELECT * FROM clients WHERE tag = ?", tag).toArray()[0];
    if (row?.trusted_until > t) return { trapped: false, trusted: true, tier: 0 };
    let score = decay(row?.score ?? 0, row?.scored_at ?? t, t);
    let trapped = row?.trapped_at != null || this.volatile.has(tag);
    let reason = row?.trap_reason ?? null, trappedAt = row?.trapped_at ?? null, events = row?.events ?? 0;
    let wrote = false, processed = false;
    const live = [];
    let place = null; // computed lazily only when client is or becomes trapped
    const placed = async () => (place ??= await placeOf(input.origin));
    let candidateFp = undefined; // computed lazily for cross-ASN TLS cluster matching (never persisted on non-trapped clients)
    const getFp = async () => (candidateFp === undefined ? (candidateFp = await fpOf(input.origin)) : candidateFp);
    let siblingTrapped = undefined;
    const isSiblingHardTrapped = () => {
      if (siblingTrapped !== undefined) return siblingTrapped;
      if (input.family !== "holm" || !isTag(input.siblingTag)) return (siblingTrapped = false);
      if (this.volatile.has(input.siblingTag)) return (siblingTrapped = true);
      const srow = this.sql.exec(
        "SELECT 1 AS ok FROM clients WHERE tag = ? AND trapped_at IS NOT NULL AND trap_reason IN ('bait', 'decoy', 'fork', 'manual', 'swarm', 'fp_cluster')",
        input.siblingTag,
      ).toArray()[0];
      return (siblingTrapped = !!srow);
    };

    for (const ev of input.events.slice(0, MAX_EVENTS)) {
      let signal = ev.signal;
      let rule = SIGNALS[signal];
      if (!rule) continue;
      const cap = this.syncBudget(day);
      const inbox = /^[0-9a-f]{12}$/.test(ev.inbox ?? "") ? ev.inbox : "";
      const path = inbox ? "" : clean(ev.path ?? "", 80);
      const subject = inbox || path;

      // Escalate unauth -> probe / siege BEFORE checking cap.normal so 404 floods can never blind probe/siege detection.
      if (!rule.hard && (signal === "unauth" || signal === "probe") && (cap.normal || cap.high)) {
        const mem = this.trackUnauthMemory(day, tag, subject, inbox);
        const sqlOthers = this.sql.exec(
          "SELECT COUNT(DISTINCT subject) AS n FROM hits WHERE tag = ? AND signal IN ('unauth', 'probe', 'siege', 'bad_token') AND day = ? AND subject != ?",
          tag, day, subject,
        ).one().n;
        signal = escalate(signal, Math.max(sqlOthers, mem.others));
        if (inbox) {
          const sqlCrowd = this.sql.exec(
            "SELECT COUNT(DISTINCT tag) AS n FROM hits WHERE subject = ? AND day = ? AND signal IN ('unauth', 'probe', 'siege', 'bad_token') AND tag != ?",
            inbox, day, tag,
          ).one().n;
          const crowd = Math.max(sqlCrowd, mem.crowd);
          if (crowd + 1 >= SIEGE_SIZE) {
            signal = "siege";
            this.tell(`siege:${inbox}:${day}`, "siege", `Inbox ${inbox} is under attack`, `${crowd + 1} different clients tried to read it today without its token. Each of them gets points for it.`);
          }
        }
        rule = SIGNALS[signal];
      } else if (!rule.hard && signal === "bad_token" && inbox && cap.high) {
        const mem = this.trackUnauthMemory(day, tag, subject, inbox);
        const sqlCrowd = this.sql.exec(
          "SELECT COUNT(DISTINCT tag) AS n FROM hits WHERE subject = ? AND day = ? AND signal IN ('unauth', 'probe', 'siege', 'bad_token') AND tag != ?",
          inbox, day, tag,
        ).one().n;
        const crowd = Math.max(sqlCrowd, mem.crowd);
        if (crowd + 1 >= SIEGE_SIZE) {
          this.tell(`siege:${inbox}:${day}`, "siege", `Inbox ${inbox} is under token siege`, `${crowd + 1} different clients attempted invalid read tokens on inbox ${inbox} today.`);
        }
      }

      // Recompute high-severity status AFTER escalation so probe/siege use the reserved cap.high slice.
      const isHighSig = !!(rule.high || rule.hard);
      const canScore = isHighSig ? cap.high : cap.normal;
      let add = 0, quiet = false;

      if (rule.hard) {
        add = rule.points;
      } else if (canScore) {
        const today = this.sql.exec(
          "SELECT COALESCE(SUM(points), 0) AS points, COALESCE(MAX(subject = ?), 0) AS seen FROM hits WHERE tag = ? AND signal = ? AND day = ?",
          subject, tag, signal, day,
        ).one();
        add = pointsFor(signal, { points: today.points, seen: !!today.seen });
        // Suppress ledger writes for capped 0-point repeats so low-value noise can NEVER burn the daily ledger budget.
        quiet = (signal === "trapped" && !!today.seen) || (add === 0 && !trapped);
        this.sql.exec(`INSERT INTO hits (tag, signal, subject, day, points, n) VALUES (?, ?, ?, ?, ?, 1)
                       ON CONFLICT (tag, signal, subject, day) DO UPDATE SET points = points + excluded.points, n = n + 1`, tag, signal, subject, day, add);
      } else {
        continue; // budget for this priority class is exhausted today
      }

      processed = true;
      events++;
      score += add;
      let verdict = trapped ? "trapped" : add > 0 ? "flag" : "seen";

      // Immediate operator alerts on high-severity attack indicators.
      if (signal === "adminkey") {
        this.tell(`adminkey:${tag}:${day}`, "adminkey", `Admin auth failure from ${clean(input.country ?? "XX", 2)}`,
          `Client ${tag.slice(0, 8)} (AS${Number(input.asn) || 0}) submitted a wrong admin key on ${path || "/admin"}.`);
      } else if (signal === "inbox_flood") {
        this.tell(`flood:${inbox || tag}:${day}`, "inbox_flood", `Inbox flood detected${inbox ? ` on ${inbox}` : ""}`,
          `Client ${tag.slice(0, 8)} (AS${Number(input.asn) || 0}) exceeded per-inbox write/eviction protection.`);
      } else if (signal === "bad_token" && score >= 70) {
        this.tell(`badtok:${tag}:${day}`, "bad_token", `Repeated wrong read tokens from ${tag.slice(0, 8)}`,
          `Client ${tag.slice(0, 8)} (${clean(input.country ?? "XX", 2)}, AS${Number(input.asn) || 0}) is guessing inbox tokens.`);
      }

      // Swarm: a non-Holm client from a network with SWARM_SIZE trapped clients today traps on its first flagged step.
      const swarm = !trapped && !rule.hard && add > 0 && input.family !== "holm" && this.hot(Number(input.asn) || 0, t);
      // Fingerprint (ASN + ua_class): known script on same network caught on first probe/siege/bad_token.
      const fpProfile = !trapped && !rule.hard && (signal === "probe" || signal === "siege" || signal === "bad_token") &&
        this.knownScript(Number(input.asn) || 0, clean(input.uaClass ?? "", 12), t);
      // Cross-ASN TLS fingerprint cluster: non-Holm clients matching a TLS handshake already trapped across 2+ ASNs
      // (excludes family === "holm" and any TLS fp observed on clean Holm traffic, e.g. Windows .NET SChannel).
      const toolFp = !trapped && !rule.hard && input.family !== "holm" && FP_CLUSTER_SIGNALS.has(signal) ? await getFp() : null;
      const fpCluster = !!(toolFp && this.knownToolFp(toolFp, t));
      // Cross-family escalation: if same IP's non-Holm sibling is hard-trapped, anomalous Holm signals trap at once.
      const crossFamily = !trapped && !rule.hard && ANOMALOUS_HOLM_SIGNALS.has(signal) && isSiblingHardTrapped();

      if (fpProfile) this.tell(`fp:${input.asn}:${input.uaClass}:${day}`, "fingerprint", `Known script from AS${input.asn}`, "A new address matched a script already trapped from this network. It was trapped on its first probe.");
      if (fpCluster) this.tell(`fpc:${toolFp}:${day}`, "fp_cluster", `Known TLS tool ${toolFp.slice(0, 8)} across networks`, `Client ${tag.slice(0, 8)} matched a TLS handshake already trapped ${FP_CLUSTER_SIZE}+ times and was trapped immediately.`);
      if (crossFamily) this.tell(`xfam:${tag}:${day}`, "cross_family", `Trapped IP switched to Holm UA`, `Client ${tag.slice(0, 8)} triggered ${signal} from an address whose non-Holm sibling is hard-trapped.`);
      if (swarm) this.tell(`swarm:${input.asn}:${day}`, "swarm", `Swarm from AS${input.asn}`, `${clean(input.org ?? "", 60) || "This network"} has ${SWARM_SIZE} or more trapped clients today. Its other non-Holm clients are now trapped on their first flagged step.`);

      if (!trapped && (rule.hard || swarm || fpProfile || fpCluster || crossFamily || score >= TRAP_SCORE)) {
        trapped = true;
        verdict = "trap";
        reason = rule.hard ? signal : crossFamily ? "cross_family" : swarm ? "swarm" : fpProfile ? "fingerprint" : fpCluster ? "fp_cluster" : `score:${signal}`;
        trappedAt = t;
        if (!cap.hard) {
          if (this.volatile.size < MAX_VOLATILE) {
            this.volatile.add(tag);
            this.added(tag);
          }
        } else {
          this.added(tag);
        }
      }

      const here = verdict === "trap" || verdict === "trapped" ? await placed() : NO_PLACE;
      live.push({
        t, tag, signal, label: signalLabel(signal), verdict, points: Math.round(add * 10) / 10, score: Math.round(score * 10) / 10,
        method: clean(ev.method ?? "", 8), where: inbox ? `inbox ${inbox}` : path || "-", status: Number(ev.status) || 0,
        country: clean(input.country ?? "XX", 2), asn: Number(input.asn) || 0, org: clean(input.org ?? "", 60), uaClass: clean(input.uaClass ?? "", 12),
        ...(here.city || here.lat != null ? { city: here.city, lat: here.lat, lon: here.lon } : {}),
      });

      const canWriteEdge = isHighSig ? cap.high : cap.normal;
      if (canWriteEdge && subject && !quiet) {
        this.sql.exec(`INSERT INTO edges (src, dst, kind, n, first, last) VALUES (?, ?, ?, 1, ?, ?)
                       ON CONFLICT (src, dst, kind) DO UPDATE SET n = n + 1, last = excluded.last`, tag, (inbox ? "i:" : "p:") + subject, signal, t, t);
      }

      const canAppend = verdict === "trap" || rule.hard ? cap.hard : isHighSig ? cap.high : cap.normal;
      if (!quiet && canAppend) {
        const where = inbox ? `inbox ${inbox}` : path || "-";
        await this.append(t, tag, signal, add, score, verdict, `${clean(ev.method ?? "", 8)} ${where} ${ev.status ?? ""} ${input.country ?? ""} AS${input.asn ?? 0} ${input.uaClass ?? ""}`.trim());
        wrote = true;
      }
    }

    const capAfter = this.syncBudget(day);
    if (processed && (wrote || capAfter.high || capAfter.normal)) {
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
    } else if (trapped && row && row.lat == null && capAfter.hard && this.placesLeft(day)) {
      const p = await placed();
      if (p.lat != null) this.sql.exec("UPDATE clients SET city = ?, lat = ?, lon = ?, fp = ?, origin = ? WHERE tag = ? AND lat IS NULL", p.city, p.lat, p.lon, p.fp, p.origin, tag);
    }
    if (live.length) this.broadcast({ type: "events", items: live });
    return { trapped, tier: trapped ? tierOf(events) : 0 };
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

  /** Whether a profile (one network, one client kind) already has FINGERPRINT_SIZE or more clients trapped today. */
  knownScript(asn, uaClass, t) {
    if (!asn || !uaClass) return false;
    return this.sql.exec("SELECT COUNT(*) AS n FROM clients WHERE asn = ? AND ua_class = ? AND trapped_at > ?", asn, uaClass, t - DAY).one().n >= FINGERPRINT_SIZE;
  }

  /** Whether a non-Holm TLS handshake fingerprint has been trapped FP_CLUSTER_SIZE+ times across 2+ distinct known ASNs. */
  knownToolFp(fp, t) {
    if (!fp || this.cleanHolmFps.has(fp)) return false;
    const r = this.sql.exec(
      "SELECT COUNT(*) AS n, COUNT(DISTINCT asn) AS nets FROM clients WHERE fp = ? AND trapped_at > ? AND family != 'holm' AND asn > 0",
      fp, t - 7 * DAY,
    ).one();
    return r.n >= FP_CLUSTER_SIZE && r.nets >= 2;
  }

  /** An alert for the operators on the live line, once per subject and day. Never stored, never sent to a client. */
  tell(key, kind, title, text) {
    if (this.told.has(key)) return;
    if (this.told.size > 2_000) this.told.clear();
    this.told.add(key);
    this.broadcast({ type: "alert", kind, title, text, t: now() });
  }

  async trust(tags, meta = {}) {
    const t = now();
    const country = clean(meta?.country ?? "XX", 2);
    const asn = Number(meta?.asn) || 0;
    const org = clean(meta?.org ?? "", 60);
    for (const tag of (Array.isArray(tags) ? tags : []).filter(isTag).slice(0, 2)) {
      const row = this.sql.exec("SELECT trapped_at, trusted_until FROM clients WHERE tag = ?", tag).toArray()[0];
      if (row?.trapped_at != null || this.volatile.has(tag)) await this.release(tag, "trust");
      if (row && row.trusted_until > t + (TRUST_DAYS / 2) * DAY) continue; // still trusted for long: no write
      this.sql.exec(`INSERT INTO clients (tag, first, last, scored_at, trusted_until, country, asn, org) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                     ON CONFLICT (tag) DO UPDATE SET trusted_until = excluded.trusted_until, last = excluded.last,
                       country = COALESCE(NULLIF(excluded.country, 'XX'), clients.country),
                       asn = COALESCE(NULLIF(excluded.asn, 0), clients.asn),
                       org = COALESCE(NULLIF(excluded.org, ''), clients.org)`,
                    tag, t, t, t, t + TRUST_DAYS * DAY, country, asn, org);
    }
    return { ok: true };
  }

  async untrust(tag) {
    if (!isTag(tag)) return { ok: false, error: "not a client" };
    const t = now();
    const row = this.sql.exec("SELECT trusted_until FROM clients WHERE tag = ?", tag).toArray()[0];
    const was = !!(row && row.trusted_until > t);
    if (row) this.sql.exec("UPDATE clients SET trusted_until = NULL WHERE tag = ?", tag);
    this.syncBudget(Math.floor(t / DAY));
    await this.append(t, tag, "untrust", 0, 0, "release", "admin trust revoked");
    this.broadcast({ type: "release", t, tag, why: "untrust", released: was });
    return { ok: true, untrusted: was };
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
    this.syncBudget(Math.floor(t / DAY));
    await this.append(t, tag, why, 0, 0, "release", why === "trust" ? "the admin signed in from this address" : "let out by the admin");
    if (was) this.rebuild();
    this.broadcast({ type: "release", t, tag, why, released: was });
    return { ok: true, released: was };
  }

  async trapByHand(tag) {
    if (!isTag(tag)) return { ok: false, error: "not a client" };
    return { ok: true, ...(await this.report({ tag, family: "other", events: [{ signal: "manual", method: "", path: "by the admin" }] })) };
  }

  /** Forensic evidence export for one client tag: dossier, touched graph edges, and verifiable ledger slice. */
  exportClient(tag) {
    if (!isTag(tag)) return { ok: false, error: "not a client" };
    const t = now();
    const c = this.sql.exec("SELECT * FROM clients WHERE tag = ?", tag).toArray()[0];
    const client = c ? {
      tag: c.tag, family: c.family, first: c.first, last: c.last,
      score: Math.round(decay(c.score, c.scored_at, t) * 10) / 10,
      trappedAt: c.trapped_at, reason: c.trap_reason, trusted: c.trusted_until > t, trustedUntil: c.trusted_until,
      country: c.country, asn: c.asn, org: c.org, ua: c.ua, uaClass: c.ua_class, events: c.events, net: networkKind(c.org),
      ...(c.trapped_at != null ? { city: c.city, lat: c.lat, lon: c.lon, fp: c.fp, ...originView(c.origin) } : {}),
    } : null;
    const edges = this.sql.exec("SELECT dst, kind, n, first, last FROM edges WHERE src = ? ORDER BY last DESC LIMIT 200", tag).toArray();
    const ledger = this.sql.exec(
      "SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE tag = ? ORDER BY seq ASC LIMIT 500",
      tag,
    ).toArray();
    return {
      ok: true,
      exportedAt: t,
      relay: "relay.holmnotch.ch",
      client,
      edges,
      ledger,
      chain: { head: this.head, anchor: this.meta("anchor") ?? GENESIS },
    };
  }

  data() {
    const t = now(), since = t - DAY;
    const all = this.sql.exec("SELECT * FROM clients ORDER BY last DESC LIMIT 2000").toArray();
    const view = (c) => ({
      tag: c.tag, family: c.family, first: c.first, last: c.last, score: Math.round(decay(c.score, c.scored_at, t) * 10) / 10,
      trappedAt: c.trapped_at, reason: c.trap_reason, trusted: c.trusted_until > t, trustedUntil: c.trusted_until,
      country: c.country, asn: c.asn, org: c.org, ua: c.ua, uaClass: c.ua_class, events: c.events, net: networkKind(c.org),
      ...(c.trapped_at != null ? { city: c.city, lat: c.lat, lon: c.lon, fp: c.fp, ...originView(c.origin) } : {}),
    });
    const clients = all.map(view);
    const trapped = clients.filter((c) => c.trappedAt != null).slice(0, 400);
    const watch = clients.filter((c) => c.trappedAt == null && !c.trusted && c.score >= 1).sort((a, b) => b.score - a.score).slice(0, 150);
    const trustedList = clients.filter((c) => c.trusted).slice(0, 100);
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

    const cap = this.syncBudget(Math.floor(t / DAY));

    return {
      now: t, trapScore: TRAP_SCORE,
      ttcKeyMissing: !this.env.TTC_KEY,
      trustDays: TRUST_DAYS,
      budget: {
        used: cap.used, usedNormal: this.usedNormal, usedHigh: this.usedHigh,
        full: FULL_EVENTS_PER_DAY, reserved: RESERVED_HIGH_PER_DAY, hard: HARD_EVENTS_PER_DAY,
      },
      totals: {
        trapped: count("SELECT COUNT(*) AS n FROM clients WHERE trapped_at IS NOT NULL") + this.volatile.size,
        watched: watch.length,
        trusted: trustedList.length,
        events24h: count("SELECT COUNT(*) AS n FROM ledger WHERE time > ?", since),
        traps24h: count("SELECT COUNT(*) AS n FROM ledger WHERE time > ? AND verdict = 'trap'", since),
        memoryOnly: this.volatile.size,
      },
      signals: this.sql.exec("SELECT signal, COUNT(*) AS n FROM ledger WHERE time > ? GROUP BY signal ORDER BY n DESC", since).toArray()
        .map((r) => ({ signal: r.signal, label: signalLabel(r.signal), n: r.n })),
      trapped, watch, trustedList, countries: tally("country"), networks, reasons: tally("reason"), tools, kinds,
      places: map.places, lands: map.lands, mapAt: map.at,
      graph: { nodes, links },
      ledger: this.ledger(null, 60).rows,
      chain: { head: this.head, anchor: this.meta("anchor") ?? GENESIS },
      labels: Object.fromEntries(Object.entries(SIGNALS).map(([k, v]) => [k, v.label])),
    };
  }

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
      const top = this.sql.exec("SELECT seq FROM ledger WHERE day <= ? ORDER BY day DESC, seq DESC LIMIT 1", Math.floor(until / DAY)).toArray()[0];
      if (!top) return { rows: [] };
      return { rows: this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE seq <= ? AND time <= ? ORDER BY seq DESC LIMIT 60", top.seq, until).toArray() };
    }
    const rows = before
      ? this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE seq < ? ORDER BY seq DESC LIMIT ?", before, limit).toArray()
      : this.sql.exec("SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger ORDER BY seq DESC LIMIT ?", limit).toArray();
    return { rows };
  }

  /** Chunked/paginated hash-chain verification: never loads the whole 90-day ledger into memory at once. */
  async verify(fromSeq = 0, maxRows = VERIFY_MAX_ROWS) {
    const cap = Math.max(1, Math.min(VERIFY_MAX_ROWS, Number.isFinite(maxRows) ? maxRows : VERIFY_MAX_ROWS));
    let cursor = Math.max(0, Math.floor(fromSeq));
    let prev;
    if (cursor === 0) {
      prev = this.meta("anchor") ?? GENESIS;
    } else {
      const prior = this.sql.exec("SELECT hash FROM ledger WHERE seq = ?", cursor).toArray()[0];
      if (!prior) return { ok: false, checked: 0, brokenAt: cursor, head: this.head.hash, complete: false, nextSeq: cursor };
      prev = prior.hash;
    }

    let checked = 0;
    let lastHash = prev;
    let complete = true;
    while (checked < cap) {
      const batchSize = Math.min(VERIFY_BATCH, cap - checked);
      const batch = this.sql.exec(
        "SELECT seq, time, tag, signal, points, score, verdict, detail, prev, hash FROM ledger WHERE seq > ? ORDER BY seq ASC LIMIT ?",
        cursor, batchSize,
      ).toArray();
      if (!batch.length) break;
      const res = await verifyChain(batch, prev);
      checked += batch.length;
      if (!res.ok) return { ok: false, checked, brokenAt: res.brokenAt, head: this.head.hash, complete: false, nextSeq: res.brokenAt };
      cursor = batch.at(-1).seq;
      prev = batch.at(-1).hash;
      lastHash = prev;
      if (batch.length < batchSize) break;
    }

    if (checked >= cap) {
      const more = this.sql.exec("SELECT 1 AS ok FROM ledger WHERE seq > ? LIMIT 1", cursor).toArray().length > 0;
      if (more) complete = false;
    }
    if (complete && checked > 0 && lastHash !== this.head.hash) {
      return { ok: false, checked, brokenAt: cursor, head: this.head.hash, complete: true, nextSeq: null };
    }
    return { ok: true, checked, brokenAt: null, head: this.head.hash, complete, nextSeq: complete ? null : cursor };
  }

  /** Every 6 hours: old points, graph and ledger rows go; the ledger keeps its chain checkable from an anchor. */
  async alarm() {
    await this.serial(async () => {
      const t = now(), day = Math.floor(t / DAY);
      this.sql.exec("DELETE FROM hits WHERE day < ?", day - 1);
      this.sql.exec(`DELETE FROM edges WHERE last < ? OR (last < ? AND src NOT IN (SELECT tag FROM clients WHERE trapped_at IS NOT NULL))`, t - LEDGER_DAYS * DAY, t - CLIENT_DAYS * DAY);
      this.sql.exec("DELETE FROM clients WHERE trapped_at IS NULL AND last < ? AND (trusted_until IS NULL OR trusted_until < ?)", t - CLIENT_DAYS * DAY, t);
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
