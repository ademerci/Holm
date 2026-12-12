// Anonymous usage counts for the admin page: one Analytics Engine data point per request, holding what kind of
// request it was and a short hash of the inbox, never an address, a note or the inbox name itself. Kept 3 months.
//
// GET  /admin           the page (admin.html: exchanges key via POST /admin/auth for a short-lived session token)
// POST /admin/auth      exchanges ADMIN_KEY for an HMAC-signed short-lived session token
// POST /admin/ws-ticket issues a single-use 30s ticket for GET /admin/ttc/live
// GET  /admin/stats     the numbers as JSON; accepts "Authorization: Bearer <session|ADMIN_KEY>"
// Secrets: ADMIN_KEY (the page's key) and CF_API_TOKEN (Account Analytics: Read, to query the counts).

import PAGE from "./admin.html"; // wrangler bundles .html as text
import ALLO from "./allo.woff2"; // the console's typeface, bundled as bytes (wrangler.toml rules); licence in allo-OFL.txt
import {
  ADMIN_HEADERS, checkAdminOrigin, createLimiter, issueAdminSession, requestIp, sameAdminKey, verifyAdminSession,
} from "./security.js";
import { readTextCapped } from "./notes.js";
import { ask } from "./sentinel.js";
import { countriesAboveFloor, findSpikes, flowsAboveFloor, historyBuckets } from "./insights.js";
import { GEO } from "./geo.js";

const DATASET = "holm_relay";
const FREE = { workerRequests: 100_000, objectRequests: 100_000, rowsWritten: 100_000, storageBytes: 5 * 1024 ** 3 };
const adminFailures = createLimiter(5, 600);

function randomNonce() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** An inbox as the counts know it: 12 hex characters of its SHA-256, so the counts can't be used to read it. */
export async function inboxHash(topic) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(topic));
  return Array.from(new Uint8Array(digest).slice(0, 6), (b) => b.toString(16).padStart(2, "0")).join("");
}

/**
 * Counts one request. Kinds: note (kept), live (presence, not kept), invite (a card), poll (an invite lookup),
 * open and close (an inbox's WebSocket), refused (anything turned away; a = its status), trapped (TTC: a trapped
 * client, or the request that trapped it; a = its status). Three kinds carry no inbox and no client:
 * client (a = country, b = Holm version, one per connection), flow (a = from country, b = to country, per note) and
 * geo (a = country, b = clean, holm (clean, from a Holm), flag, trap or trapped; one per request: Watch's past).
 */
export async function track(env, kind, topic, a = "", b = "", ttc = {}) {
  if (!env.STATS) return;
  try {
    const inbox = topic && topic.startsWith("wnf-") ? await inboxHash(topic) : "";
    // TTC (sentinel.js): blob5 the client's tag for today only, blob6 the verdict, blob7 the signal.
    env.STATS.writeDataPoint({ blobs: [kind, inbox, a, b, ttc.client ?? "", ttc.verdict ?? "", ttc.signal ?? ""], indexes: [kind] });
  } catch { /* counting never breaks a note */ }
}

export async function query(env, sql) {
  const response = await fetch(`https://api.cloudflare.com/client/v4/accounts/${env.ACCOUNT_ID}/analytics_engine/sql`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.CF_API_TOKEN}` },
    body: `${sql} FORMAT JSON`,
  });
  if (!response.ok) {
    // Cancel upstream error bodies so service or account details never leak into responses or logs.
    try { await response.body?.cancel(); } catch { /* already closed */ }
    throw Object.assign(new Error("upstream unavailable"), { status: response.status });
  }
  return (await response.json()).data ?? [];
}

const n = (v) => Number(v ?? 0);

const REASONS = {
  "400": "Not a Holm note", "401": "Missing or wrong read token", "403": "Not a Holm client", "404": "Unknown inbox",
  "405": "Wrong method", "413": "Note too large", "426": "Not a WebSocket", "429": "Rate limit", "500": "Relay error",
};

/** Today's exact Free plan usage from Cloudflare's GraphQL Analytics API; null when it can't be read. */
async function exactUsage(env) {
  const day = new Date().toISOString().slice(0, 10);
  const queryText = `query ($accountTag: String!, $dayStart: Time!, $day: Date!) {
    viewer { accounts(filter: { accountTag: $accountTag }) {
      w: workersInvocationsAdaptive(limit: 10000, filter: { datetime_geq: $dayStart }) { sum { requests errors } }
      o: durableObjectsInvocationsAdaptiveGroups(limit: 10000, filter: { date_geq: $day }) { sum { requests } }
      s: durableObjectsStorageGroups(limit: 10000, filter: { date_geq: $day }) { max { storedBytes } }
    } }
  }`;
  try {
    const response = await fetch("https://api.cloudflare.com/client/v4/graphql", {
      method: "POST",
      headers: { authorization: `Bearer ${env.CF_API_TOKEN}`, "content-type": "application/json" },
      body: JSON.stringify({ query: queryText, variables: { accountTag: env.ACCOUNT_ID, dayStart: `${day}T00:00:00Z`, day } }),
    });
    if (!response.ok) { try { await response.body?.cancel(); } catch { /* closed */ } return null; }
    const body = await response.json();
    const a = body?.data?.viewer?.accounts?.[0];
    if (!a || body.errors?.length) return null;
    const sum = (rows, f) => (rows ?? []).reduce((t, r) => t + n(r.sum?.[f]), 0);
    return {
      workerRequests: sum(a.w, "requests"),
      workerErrors: sum(a.w, "errors"),
      objectRequests: sum(a.o, "requests"),
      storedBytes: Math.max(0, ...(a.s ?? []).map((r) => n(r.max?.storedBytes))),
    };
  } catch { return null; }
}

/** The numbers the admin page shows. Places come only above the privacy floor (insights.js); no inbox ever leaves. */
export async function stats(env) {
  const t = `FROM ${DATASET} WHERE timestamp > NOW() - INTERVAL`;
  const [connections, active1, active7, active30, today, days, hours, firsts, reasonRows, countryRows, versionRows, flowRows, top, exact] = await Promise.all([
    query(env, `SELECT blob2 AS inbox, sumIf(_sample_interval, blob1 = 'open') - sumIf(_sample_interval, blob1 = 'close') AS open ${t} '7' DAY AND blob1 IN ('open', 'close') GROUP BY inbox`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '1' DAY AND blob1 = 'open'`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '7' DAY AND blob1 = 'open'`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '30' DAY AND blob1 = 'open'`),
    query(env, `SELECT blob1 AS kind, SUM(_sample_interval) AS n ${t} '1' DAY GROUP BY kind`),
    query(env, `SELECT intDiv(toUInt32(timestamp), 86400) * 86400 AS day, blob1 AS kind, SUM(_sample_interval) AS n ${t} '14' DAY GROUP BY day, kind ORDER BY day`),
    query(env, `SELECT intDiv(toUInt32(timestamp), 3600) * 3600 AS hour, blob1 AS kind, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 IN ('note', 'live', 'open', 'refused', 'invite', 'poll') GROUP BY hour, kind ORDER BY hour`),
    query(env, `SELECT min(toUInt32(timestamp)) AS first ${t} '90' DAY AND blob1 = 'open' AND blob2 != '' GROUP BY blob2`),
    query(env, `SELECT blob3 AS status, SUM(_sample_interval) AS n ${t} '1' DAY AND blob1 = 'refused' GROUP BY status`),
    query(env, `SELECT blob3 AS country, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'client' GROUP BY country`),
    query(env, `SELECT blob4 AS version, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'client' GROUP BY version`),
    query(env, `SELECT blob3 AS src, blob4 AS dst, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'flow' GROUP BY src, dst`),
    query(env, `SELECT blob2 AS inbox, SUM(_sample_interval) AS n ${t} '1' DAY AND blob1 IN ('note', 'live') AND blob2 != '' GROUP BY inbox ORDER BY n DESC LIMIT 1`),
    exactUsage(env),
  ]);
  const last24h = Object.fromEntries(today.map((r) => [r.kind, n(r.n)]));
  const count = (...kinds) => kinds.reduce((sum, k) => sum + (last24h[k] ?? 0), 0);
  const workerRequests = count("note", "live", "invite", "poll", "open", "refused", "trapped");
  const objectRequests = count("note", "live", "invite", "poll", "open");
  const rowsWritten = 2 * count("note", "invite");
  const perDay = {};
  for (const r of days) (perDay[n(r.day)] ??= {})[r.kind] = n(r.n);

  const hourNow = Math.floor(Date.now() / 3_600_000) * 3600;
  const hourly = {};
  for (const kind of ["note", "live", "open", "refused", "invite", "poll"]) hourly[kind] = new Array(168).fill(0);
  for (const r of hours) {
    const i = 167 - (hourNow - n(r.hour)) / 3600;
    if (hourly[r.kind] && i >= 0 && i < 168) hourly[r.kind][i] = n(r.n);
  }

  const dayNow = Math.floor(Date.now() / 86_400_000) * 86400;
  const newPerDay = new Array(14).fill(0);
  for (const r of firsts) {
    const i = 13 - Math.floor((dayNow - Math.floor(n(r.first) / 86400) * 86400) / 86400);
    if (i >= 0 && i < 14) newPerDay[i]++;
  }

  const reasons = {};
  for (const r of reasonRows) {
    const name = REASONS[r.status] ?? `Status ${String(r.status).slice(0, 3)}`;
    reasons[name] = (reasons[name] ?? 0) + n(r.n);
  }
  const countries = countriesAboveFloor(countryRows.map((r) => ({ country: String(r.country), n: n(r.n) })));
  const flows = flowsAboveFloor(flowRows.map((r) => ({ from: String(r.src), to: String(r.dst), n: n(r.n) })), countries);
  const versions = versionRows.map((r) => ({ version: String(r.version).slice(0, 12), n: n(r.n) })).sort((a, b) => b.n - a.n);
  const active = { day: n(active1[0]?.n), week: n(active7[0]?.n), month: n(active30[0]?.n) };
  const notes = count("note", "live");
  const inboxesWithNotes = connections.length;
  const spikes = findSpikes({
    hourly: Object.fromEntries(Object.entries(hourly).map(([k, v]) => [k, v.slice(-48)])),
    refused: count("refused"), requests: workerRequests, reasons,
    topInbox: n(top[0]?.n), inboxes: inboxesWithNotes, notes,
    newToday: newPerDay[13], newBefore: newPerDay.slice(0, 13),
  });

  return {
    online: connections.filter((r) => n(r.open) > 0).length,
    active,
    last24h,
    quota: {
      workerRequests: { used: exact?.workerRequests ?? workerRequests, free: FREE.workerRequests, exact: !!exact },
      objectRequests: { used: exact?.objectRequests ?? objectRequests, free: FREE.objectRequests, exact: !!exact },
      rowsWritten: { used: rowsWritten, free: FREE.rowsWritten, exact: false },
      storage: exact ? { used: exact.storedBytes, free: FREE.storageBytes, exact: true } : null,
    },
    errors: exact ? exact.workerErrors : null,
    days: Object.entries(perDay).map(([day, kinds]) => ({ day: Number(day), ...kinds })),
    hours: { start: hourNow - 23 * 3600, ...Object.fromEntries(Object.entries(hourly).map(([k, v]) => [k, v.slice(-24)])) },
    newInboxes: { start: dayNow - 13 * 86400, perDay: newPerDay },
    reasons: Object.entries(reasons).map(([reason, n]) => ({ reason, n })).sort((a, b) => b.n - a.n),
    quality: { opensPerInbox: active.day ? +(count("open") / active.day).toFixed(1) : null },
    countries, flows, versions, spikes,
  };
}

/** The ranges Watch can show, in seconds, as Analytics Engine intervals: the last hour up to the 3 months kept. */
const SPANS = { 3600: "'1' HOUR", 86400: "'1' DAY", 604800: "'7' DAY", 2592000: "'30' DAY", 7776000: "'90' DAY" };
export const isSpan = (span) => Object.hasOwn(SPANS, span);

/**
 * Watch's past: requests by country and verdict (the geo points) over one of the ranges, in 360 steps.
 */
export async function history(env, span) {
  const step = span / 360;
  const rows = await query(env, `SELECT intDiv(toUInt32(timestamp), ${step}) * ${step} AS t, blob3 AS country,
    sumIf(_sample_interval, blob4 = 'clean') AS clean, sumIf(_sample_interval, blob4 = 'holm') AS holm,
    sumIf(_sample_interval, blob4 = 'flag') AS flag, sumIf(_sample_interval, blob4 = 'trap') AS trap,
    sumIf(_sample_interval, blob4 = 'trapped') AS trapped, sumIf(_sample_interval, blob1 = 'client') AS opens
    FROM ${DATASET} WHERE timestamp > NOW() - INTERVAL ${SPANS[span]} AND blob1 IN ('geo', 'client')
    GROUP BY t, country ORDER BY t DESC LIMIT 20000`);
  return {
    span, step,
    buckets: historyBuckets(rows.map((r) => ({
      t: n(r.t), country: /^[A-Z][A-Z0-9]$/.test(r.country) ? r.country : "XX",
      clean: n(r.clean), holm: n(r.holm), flag: n(r.flag), trap: n(r.trap), trapped: n(r.trapped), opens: n(r.opens),
    }))),
  };
}

export const adminJson = (status, body, extra = {}) => new Response(JSON.stringify(body), {
  status,
  headers: {
    ...ADMIN_HEADERS,
    "content-type": "application/json",
    "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
    ...extra,
  },
});

/**
 * Extract a single-use WebSocket ticket ("holm-admin, t.<ticket>") from Sec-WebSocket-Protocol.
 * Raw admin keys ("k.<key>") are never accepted in Sec-WebSocket-Protocol.
 */
function socketTicket(request) {
  const offered = (request.headers.get("sec-websocket-protocol") ?? "").split(",").map((p) => p.trim());
  if (!offered.includes("holm-admin")) return "";
  const ticket = offered.find((p) => p.startsWith("t."))?.slice(2) ?? "";
  return /^[A-Za-z0-9_-]{24,64}$/.test(ticket) ? ticket : "";
}

async function checkAdminRateAndOrigin(request, env) {
  const url = new URL(request.url);
  if (!checkAdminOrigin(request, url)) return adminJson(403, { error: "forbidden origin" });
  const ip = requestIp(request);
  if (env.ADMIN_LIMIT && !(await env.ADMIN_LIMIT.limit({ key: ip })).success) {
    return adminJson(429, { error: "too many requests" });
  }
  if (!adminFailures.check(ip)) {
    return adminJson(429, { error: "too many attempts, wait ten minutes" }, { "retry-after": "600" });
  }
  if (!env.ADMIN_KEY) return adminJson(503, { error: "admin not configured" });
  return null;
}

/**
 * The door to every admin route: same-origin check, rate limits, then auth.
 * - REST endpoints accept Authorization: Bearer <short-lived session token | ADMIN_KEY>.
 * - WebSocket (/admin/ttc/live, allowWsTicket: true) accepts Authorization: Bearer or single-use Sec-WebSocket-Protocol
 *   ticket ("holm-admin, t.<ticket>") issued via POST /admin/ws-ticket. Never accepts raw ADMIN_KEY in subprotocols.
 */
export async function authorize(request, env, probe = {}, { allowWsTicket = false } = {}) {
  const blocked = await checkAdminRateAndOrigin(request, env);
  if (blocked) return blocked;
  const ip = requestIp(request);
  const auth = request.headers.get("authorization") ?? "";
  const bearer = auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";

  if (bearer) {
    probe.adminTried = true;
    const isSession = await verifyAdminSession(bearer, env.ADMIN_KEY);
    const isRawKey = !isSession && (await sameAdminKey(bearer, env.ADMIN_KEY));
    if (!isSession && !isRawKey) {
      adminFailures.hit(ip);
      return adminJson(401, { error: "wrong key" });
    }
    probe.adminOk = true;
    // Grant/refresh IP trust on raw ADMIN_KEY auth, not on ongoing session polls (so self-untrust sticks cleanly).
    if (isRawKey) probe.grantTrust = true;
    return null;
  }

  if (allowWsTicket && env.SENTINEL) {
    probe.adminTried = true;
    const ticket = socketTicket(request);
    if (ticket) {
      try {
        const res = await ask(env, "/ws-ticket/consume", { method: "POST", body: JSON.stringify({ ticket }) });
        const { ok } = await res.json();
        if (ok) {
          probe.adminOk = true;
          return null;
        }
      } catch { /* fall through to 401 */ }
    }
    adminFailures.hit(ip);
    return adminJson(401, { error: "wrong key" });
  }

  probe.adminTried = true;
  adminFailures.hit(ip);
  return adminJson(401, { error: "wrong key" });
}

// Watch's Earth view is picked by hand. Only then the page loads MapLibre GL from jsDelivr (with the nonce, pinned by
// its hash), vector tiles and fonts from OpenFreeMap and night lights from NASA; MapLibre draws in a blob: worker.
const MAP_HOSTS = "https://tiles.openfreemap.org https://gibs.earthdata.nasa.gov";

/** An admin page with its own script nonce. */
export function adminPage(html, headOnly = false) {
  const nonce = randomNonce();
  return new Response(headOnly ? null : html.replace(/__NONCE__/g, nonce), {
    headers: {
      ...ADMIN_HEADERS,
      "content-type": "text/html; charset=utf-8",
      "content-security-policy":
        `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'unsafe-inline'; connect-src 'self' ${MAP_HOSTS}; img-src data: blob: ${MAP_HOSTS}; worker-src blob:; child-src blob:; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'`,
    },
  });
}

/** The operations console (admin.html): the same page for /admin and /admin/ttc, with the world map's grid. */
export const consolePage = (headOnly = false) => adminPage(PAGE.replace("__GEO__", () => JSON.stringify(GEO)), headOnly);

/** The console's typeface (Allo by Josh Puckett, SIL Open Font License 1.1), served from the relay itself: no font host sees the admin. */
export const consoleFont = (headOnly = false) => new Response(headOnly ? null : ALLO, {
  headers: { ...ADMIN_HEADERS, "content-type": "font/woff2", "cache-control": "public, max-age=2592000, immutable" },
});

/** POST /admin/auth: exchange ADMIN_KEY (body or Bearer) for a short-lived HMAC-signed session token. */
async function authSession(request, env, probe) {
  if (request.method !== "POST") return adminJson(405, { error: "wrong method" });
  const blocked = await checkAdminRateAndOrigin(request, env);
  if (blocked) return blocked;
  const ip = requestIp(request);
  let key = "";
  const auth = request.headers.get("authorization") ?? "";
  if (auth.startsWith("Bearer ")) {
    key = auth.slice(7).trim();
  } else {
    const raw = await readTextCapped(request, 4096);
    if (raw === null) return adminJson(413, { error: "body too large" });
    try { key = String(JSON.parse(raw)?.key ?? "").trim(); } catch { key = ""; }
  }
  probe.adminTried = true;
  if (!(await sameAdminKey(key, env.ADMIN_KEY))) {
    adminFailures.hit(ip);
    return adminJson(401, { error: "wrong key" });
  }
  probe.adminOk = true;
  probe.grantTrust = true;
  const session = await issueAdminSession(env.ADMIN_KEY);
  return adminJson(200, session);
}

/** POST /admin/ws-ticket: issue a single-use 30s WebSocket ticket for /admin/ttc/live. */
async function issueTicket(request, env, probe) {
  if (request.method !== "POST") return adminJson(405, { error: "wrong method" });
  const denied = await authorize(request, env, probe);
  if (denied) return denied;
  if (!env.SENTINEL) return adminJson(503, { error: "TTC not set up" });
  try {
    const res = await ask(env, "/ws-ticket", { method: "POST" });
    return adminJson(200, await res.json());
  } catch {
    console.error("ws ticket failed");
    return adminJson(502, { error: "Sentinel unavailable" });
  }
}

/** /admin, its typeface, /admin/auth, /admin/ws-ticket and /admin/stats, or null for anything else. */
export async function admin(request, env, path, probe = {}) {
  if (path === "/admin" || path === "/admin/") {
    if (request.method !== "GET" && request.method !== "HEAD") return adminJson(405, { error: "wrong method" });
    return consolePage(request.method === "HEAD");
  }
  if (path === "/admin/allo.woff2") {
    if (request.method !== "GET" && request.method !== "HEAD") return adminJson(405, { error: "wrong method" });
    return consoleFont(request.method === "HEAD");
  }
  if (path === "/admin/auth") return authSession(request, env, probe);
  if (path === "/admin/ws-ticket") return issueTicket(request, env, probe);
  if (path !== "/admin/stats") return null;
  if (request.method !== "GET") return adminJson(405, { error: "wrong method" });
  const denied = await authorize(request, env, probe);
  if (denied) return denied;
  const json = adminJson;
  if (!env.CF_API_TOKEN || !env.ACCOUNT_ID) return json(503, { error: "analytics not configured" });
  try { return json(200, await stats(env)); }
  catch (e) {
    console.error(`admin upstream failed (${e?.status ?? "network"})`);
    return json(502, { error: "analytics unavailable" });
  }
}
