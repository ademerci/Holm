// Anonymous usage counts for the admin page: one Analytics Engine data point per request, holding what kind of
// request it was and a short hash of the inbox, never an address, a note or the inbox name itself. Kept 3 months.
//
// GET /admin        the page (admin.html: asks for the admin key, keeps it in the browser; ?demo shows made-up numbers)
// GET /admin/stats  the numbers as JSON; needs "Authorization: Bearer <ADMIN_KEY>"
// Secrets: ADMIN_KEY (the page's key) and CF_API_TOKEN (Account Analytics: Read, to query the counts).

import PAGE from "./admin.html"; // wrangler bundles .html as text
import { ADMIN_HEADERS, createLimiter, requestIp, sameAdminKey } from "./security.js";
import { countriesAboveFloor, findSpikes, flowsAboveFloor, suspiciousCountries } from "./insights.js";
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
 * open and close (an inbox's WebSocket), refused (anything turned away; a = its status). Two kinds carry no inbox:
 * client (a = country, b = Holm version, one per connection) and flow (a = from country, b = to country, per note).
 */
export async function track(env, kind, topic, a = "", b = "") {
  if (!env.STATS) return;
  try {
    const inbox = topic && topic.startsWith("wnf-") ? await inboxHash(topic) : "";
    env.STATS.writeDataPoint({ blobs: [kind, inbox, a, b], indexes: [kind] });
  } catch { /* counting never breaks a note */ }
}

async function query(env, sql) {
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
  const query = `{ viewer { accounts(filter: { accountTag: "${env.ACCOUNT_ID}" }) {
    w: workersInvocationsAdaptive(limit: 10000, filter: { datetime_geq: "${day}T00:00:00Z" }) { sum { requests errors } }
    o: durableObjectsInvocationsAdaptiveGroups(limit: 10000, filter: { date_geq: "${day}" }) { sum { requests } }
    s: durableObjectsStorageGroups(limit: 10000, filter: { date_geq: "${day}" }) { max { storedBytes } }
  } } }`;
  try {
    const response = await fetch("https://api.cloudflare.com/client/v4/graphql", {
      method: "POST",
      headers: { authorization: `Bearer ${env.CF_API_TOKEN}`, "content-type": "application/json" },
      body: JSON.stringify({ query }),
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
  const dayStart = Math.floor(Date.now() / 86_400_000) * 86400;
  const [connections, active1, active7, active30, today, days, hours, firsts, reasonRows, countryRows, versionRows, flowRows, top, exact, seenRows, connTodayRows, denyRows] = await Promise.all([
    // Online now: inboxes with more opened than closed WebSockets this week (a lost close makes it a little high).
    query(env, `SELECT blob2 AS inbox, sumIf(_sample_interval, blob1 = 'open') - sumIf(_sample_interval, blob1 = 'close') AS open ${t} '7' DAY AND blob1 IN ('open', 'close') GROUP BY inbox`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '1' DAY AND blob1 = 'open'`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '7' DAY AND blob1 = 'open'`),
    query(env, `SELECT count(DISTINCT blob2) AS n ${t} '30' DAY AND blob1 = 'open'`),
    query(env, `SELECT blob1 AS kind, SUM(_sample_interval) AS n ${t} '1' DAY GROUP BY kind`),
    query(env, `SELECT intDiv(toUInt32(timestamp), 86400) * 86400 AS day, blob1 AS kind, SUM(_sample_interval) AS n ${t} '14' DAY GROUP BY day, kind ORDER BY day`),
    query(env, `SELECT intDiv(toUInt32(timestamp), 3600) * 3600 AS hour, blob1 AS kind, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 IN ('note', 'live', 'open', 'refused', 'invite', 'poll') GROUP BY hour, kind ORDER BY hour`),
    // The first connection of each inbox in the data kept (3 months): only its day leaves this function.
    query(env, `SELECT min(toUInt32(timestamp)) AS first ${t} '90' DAY AND blob1 = 'open' AND blob2 != '' GROUP BY blob2`),
    query(env, `SELECT blob3 AS status, SUM(_sample_interval) AS n ${t} '1' DAY AND blob1 = 'refused' GROUP BY status`),
    query(env, `SELECT blob3 AS country, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'client' GROUP BY country`),
    query(env, `SELECT blob4 AS version, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'client' GROUP BY version`),
    query(env, `SELECT blob3 AS src, blob4 AS dst, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'flow' GROUP BY src, dst`),
    // The busiest inbox's count and how many inboxes got notes: only the two numbers leave, never the hash.
    query(env, `SELECT blob2 AS inbox, SUM(_sample_interval) AS n ${t} '1' DAY AND blob1 IN ('note', 'live') AND blob2 != '' GROUP BY inbox ORDER BY n DESC LIMIT 1`),
    exactUsage(env),
    // Holms per country and version today: each inbox counted once a UTC day, the inbox itself never stored.
    query(env, `SELECT blob3 AS country, blob4 AS version, SUM(_sample_interval) AS n ${t} '2' DAY AND toUInt32(timestamp) >= ${dayStart} AND blob1 = 'seen' GROUP BY country, version`),
    query(env, `SELECT blob3 AS country, SUM(_sample_interval) AS n ${t} '2' DAY AND toUInt32(timestamp) >= ${dayStart} AND blob1 = 'client' GROUP BY country`),
    query(env, `SELECT blob3 AS country, blob4 AS status, SUM(_sample_interval) AS n ${t} '7' DAY AND blob1 = 'deny' GROUP BY country, status`),
  ]);
  const last24h = Object.fromEntries(today.map((r) => [r.kind, n(r.n)]));
  const count = (...kinds) => kinds.reduce((sum, k) => sum + (last24h[k] ?? 0), 0);
  const workerRequests = count("note", "live", "invite", "poll", "open", "refused");
  const objectRequests = count("note", "live", "invite", "poll", "open");
  const rowsWritten = 2 * count("note", "invite");
  const perDay = {};
  for (const r of days) (perDay[n(r.day)] ??= {})[r.kind] = n(r.n);

  // Hourly series over 7 days, zero-filled, the last entry being the hour now running.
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
  // Per shown country: Holms and connections today, notes sent and refusals over 7 days.
  const holmsBy = {}, versionsBy = {}, connsBy = {}, denyBy = {};
  for (const r of seenRows) {
    holmsBy[r.country] = (holmsBy[r.country] ?? 0) + n(r.n);
    versionsBy[r.version] = (versionsBy[r.version] ?? 0) + n(r.n);
  }
  for (const r of connTodayRows) connsBy[r.country] = n(r.n);
  for (const r of denyRows) (denyBy[r.country] ??= {})[REASONS[r.status] ?? `Status ${String(r.status).slice(0, 3)}`] = n(r.n);
  for (const c of countries) {
    if (c.country === "~") continue;
    const deny = denyBy[c.country] ?? {};
    c.holms = holmsBy[c.country] ?? 0;
    c.connsToday = connsBy[c.country] ?? 0;
    c.notesOut = flowRows.filter((r) => r.src === c.country).reduce((sum, r) => sum + n(r.n), 0);
    c.refused = Object.values(deny).reduce((a, b) => a + b, 0);
    c.topReason = Object.entries(deny).sort((a, b) => b[1] - a[1])[0]?.[0] ?? null;
  }
  // Versions by Holms today once those counts exist, else by connections over 7 days.
  const byHolms = Object.keys(versionsBy).length > 0;
  const versions = (byHolms ? Object.entries(versionsBy).map(([version, v]) => ({ version, n: v }))
                            : versionRows.map((r) => ({ version: String(r.version), n: n(r.n) })))
    .map((v) => ({ version: v.version.slice(0, 12), n: v.n })).sort((a, b) => b.n - a.n);
  const active = { day: n(active1[0]?.n), week: n(active7[0]?.n), month: n(active30[0]?.n) };
  const notes = count("note", "live");
  const inboxesWithNotes = connections.length; // inboxes seen this week: a fair base for the average
  const spikes = findSpikes({
    hourly: Object.fromEntries(Object.entries(hourly).map(([k, v]) => [k, v.slice(-48)])),
    refused: count("refused"), requests: workerRequests, reasons,
    topInbox: n(top[0]?.n), inboxes: inboxesWithNotes, notes,
    newToday: newPerDay[13], newBefore: newPerDay.slice(0, 13),
  }).concat(suspiciousCountries(countries.filter((c) => c.country !== "~").map((c) => ({
    country: c.country, name: GEO.centres[c.country]?.[2] ?? c.country, holms: c.holms, conns: c.connsToday,
    refused: c.refused, requests: c.n + c.refused, topReason: c.topReason,
  })))).sort((a, b) => b.score - a.score);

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
    countries, flows, versions, versionsBy: byHolms ? "holms" : "connections", spikes,
  };
}

/** /admin and /admin/stats, or null for anything else. */
export async function admin(request, env, path) {
  if (path === "/admin" || path === "/admin/") {
    const nonce = randomNonce();
    const html = PAGE.replace("__NONCE__", nonce).replace("__GEO__", () => JSON.stringify(GEO));
    return new Response(html, {
      headers: {
        ...ADMIN_HEADERS,
        "content-type": "text/html; charset=utf-8",
        "content-security-policy":
          `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'unsafe-inline'; connect-src 'self'; img-src 'none'; font-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'`,
      },
    });
  }
  if (path !== "/admin/stats") return null;
  const json = (status, body, extra = {}) => new Response(JSON.stringify(body), {
    status,
    headers: {
      ...ADMIN_HEADERS,
      "content-type": "application/json",
      "content-security-policy": "default-src 'none'; frame-ancestors 'none'",
      ...extra,
    },
  });
  const ip = requestIp(request);
  if (env.ADMIN_LIMIT && !(await env.ADMIN_LIMIT.limit({ key: ip })).success) {
    return json(429, { error: "too many requests" });
  }
  if (!adminFailures.check(ip)) {
    return json(429, { error: "too many attempts, wait ten minutes" }, { "retry-after": "600" });
  }
  if (!env.ADMIN_KEY) return json(503, { error: "admin not configured" });
  const auth = request.headers.get("authorization") ?? "";
  const key = auth.startsWith("Bearer ") ? auth.slice(7) : "";
  if (!(await sameAdminKey(key, env.ADMIN_KEY))) {
    adminFailures.hit(ip);
    return json(401, { error: "wrong key" });
  }
  if (!env.CF_API_TOKEN || !env.ACCOUNT_ID) return json(503, { error: "analytics not configured" });
  try { return json(200, await stats(env)); }
  catch (e) {
    console.error(`admin upstream failed (${e?.status ?? "network"})`);
    return json(502, { error: "analytics unavailable" });
  }
}
