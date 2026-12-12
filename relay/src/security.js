// Small, dependency-free guards shared by the Worker routes and the admin page.

export const ADMIN_HEADERS = Object.freeze({
  "x-content-type-options": "nosniff",
  "x-frame-options": "DENY",
  "referrer-policy": "no-referrer",
  "cache-control": "no-store",
  "strict-transport-security": "max-age=63072000; includeSubDomains",
  "permissions-policy": "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
  "cross-origin-opener-policy": "same-origin",
  "cross-origin-resource-policy": "same-origin",
});

export const RELAY_HEADERS = Object.freeze({
  "x-content-type-options": "nosniff",
  "cache-control": "no-store",
  "strict-transport-security": "max-age=63072000; includeSubDomains",
  "referrer-policy": "no-referrer",
});

const DEFAULT_ADMIN_CSP = "default-src 'none'; frame-ancestors 'none'";
export const HOLM_USER_AGENT = /^Holm-Friends\/\d+(?:\.\d+)*$/;
export const HOLM_CLIENT_HEADER = /^holm\/\d+(?:\.\d+)*$/;
const FORK_MARKER = /holynotch|elifox|holm[-_ ]?bridge/i;
export const ADMIN_SESSION_TTL = 8 * 3600; // 8 hours
const ADMIN_SESSION_RE = /^hs1\.(\d{9,12})\.([A-Za-z0-9_-]{16,44})\.([A-Za-z0-9_-]{43})$/;

/** Enforce admin security headers even on a 404 or an error produced outside stats.js, preserving nonce CSPs. */
export function withAdminHeaders(response) {
  if (response.status === 101) return response;
  const headers = new Headers(response.headers);
  const font = headers.get("content-type") === "font/woff2"; // the console's typeface is public and may be cached
  for (const [name, value] of Object.entries(ADMIN_HEADERS)) if (!(font && name === "cache-control")) headers.set(name, value);
  if (!headers.has("content-security-policy")) headers.set("content-security-policy", DEFAULT_ADMIN_CSP);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

/** Enforce baseline security headers on non-admin relay API responses without copying WebSocket 101 upgrades. */
export function withRelayHeaders(response) {
  if (response.status === 101) return response;
  const headers = new Headers(response.headers);
  for (const [name, value] of Object.entries(RELAY_HEADERS)) if (!headers.has(name)) headers.set(name, value);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

function parseIpv4Tail(part) {
  const octets = part.split(".");
  if (octets.length !== 4) return null;
  const nums = [];
  for (const o of octets) {
    if (!/^\d{1,3}$/.test(o)) return null;
    const n = Number(o);
    if (n > 255) return null;
    nums.push(n);
  }
  return [(nums[0] << 8) | nums[1], (nums[2] << 8) | nums[3]];
}

/**
 * Canonicalize an IP address for rate limiting and TTC client hashing:
 * - IPv4 addresses are kept trimmed as-is.
 * - IPv4-mapped IPv6 (::ffff:a.b.c.d) is normalized to its canonical IPv4 so it shares limits/traps with IPv4.
 * - All other IPv6 addresses are normalized to their canonical /64 prefix (xxxx:xxxx:xxxx:xxxx::/64) so
 *   rotating interface IDs inside a /64 cannot bypass per-IP rate limits or TTC traps.
 */
export function normalizeIp(raw) {
  if (typeof raw !== "string") return "local";
  let ip = raw.trim();
  if (!ip || ip.length > 64) return "local";
  if (ip.startsWith("[") && ip.endsWith("]")) ip = ip.slice(1, -1);
  const zone = ip.indexOf("%");
  if (zone >= 0) ip = ip.slice(0, zone);
  if (!ip) return "local";
  if (!ip.includes(":")) return ip;

  const lower = ip.toLowerCase();
  const halves = lower.split("::");
  if (halves.length > 2) return "local";

  const parseSide = (side, allowV4Tail) => {
    if (!side) return [];
    const parts = side.split(":");
    const out = [];
    for (let i = 0; i < parts.length; i++) {
      const p = parts[i];
      if (allowV4Tail && i === parts.length - 1 && p.includes(".")) {
        const pair = parseIpv4Tail(p);
        if (!pair) return null;
        out.push(pair[0], pair[1]);
      } else {
        if (!/^[0-9a-f]{1,4}$/.test(p)) return null;
        out.push(parseInt(p, 16));
      }
    }
    return out;
  };

  const left = parseSide(halves[0], halves.length === 1);
  const right = halves.length === 2 ? parseSide(halves[1], true) : [];
  if (!left || !right) return "local";

  let groups;
  if (halves.length === 1) {
    if (left.length !== 8) return "local";
    groups = left;
  } else {
    const missing = 8 - (left.length + right.length);
    if (missing < 1) return "local";
    groups = [...left, ...new Array(missing).fill(0), ...right];
  }

  // ::ffff:a.b.c.d -> canonical IPv4
  if (groups[0] === 0 && groups[1] === 0 && groups[2] === 0 && groups[3] === 0 && groups[4] === 0 && groups[5] === 0xffff) {
    return `${groups[6] >> 8}.${groups[6] & 255}.${groups[7] >> 8}.${groups[7] & 255}`;
  }
  return `${groups[0].toString(16)}:${groups[1].toString(16)}:${groups[2].toString(16)}:${groups[3].toString(16)}::/64`;
}

export const isIpv6Prefix = (ip) => typeof ip === "string" && ip.endsWith("::/64");

/** Cloudflare supplies this header; the fallback is for wrangler dev and direct bindings. */
export const requestIp = (request) => normalizeIp(request.headers.get("cf-connecting-ip"));

/**
 * Positive check that a topic request comes from a genuine Holm client:
 * - Every genuine Holm version since 1.18 sends `User-Agent: Holm-Friends/1` on POST, /json and /ws.
 * - HolyNotch's HolmBridgeService (commit a24bf32) uses a bare HttpClient with no User-Agent, so this
 *   blocks the bridge immediately without breaking older Holm versions in the wild.
 * - Newer Holm clients also send `X-Holm-Client: holm/2`; if present it must match `holm/<ver>`, and
 *   setting `env.REQUIRE_CLIENT_HEADER = "1"` makes it mandatory once older Holm clients have updated.
 * - Requests carrying HolyNotch/elifox/bridge markers in client headers are always refused.
 */
export function isHolmClient(request, env = {}) {
  const ua = request.headers.get("user-agent")?.trim() ?? "";
  if (!HOLM_USER_AGENT.test(ua)) return false;
  if (hasForkMarker(request)) return false;
  const client = request.headers.get("x-holm-client")?.trim() ?? "";
  if (client) return HOLM_CLIENT_HEADER.test(client);
  return env?.REQUIRE_CLIENT_HEADER !== "1";
}

/** Whether a request names HolyNotch, elifox or a bridge in its client headers (TTC traps it). */
export function hasForkMarker(request) {
  for (const name of ["user-agent", "x-holm-client", "origin", "referer", "sec-websocket-protocol"]) {
    const value = request.headers.get(name);
    if (value && FORK_MARKER.test(value)) return true;
  }
  return false;
}

/**
 * Enforce same-origin checks on /admin/* API and WebSocket endpoints.
 * - If `Origin` is present, it must exactly match `url.origin` (rejects cross-origin and "null" origins).
 * - If `Sec-Fetch-Site` is present, reject `cross-site` and `same-site`; allow `same-origin` (and `none` on top-level GETs).
 * - Non-browser API scripts that omit both `Origin` and `Sec-Fetch-Site` remain supported with Bearer auth.
 */
export function checkAdminOrigin(request, url, { allowNoneFetchSite = false } = {}) {
  const origin = request.headers.get("origin");
  if (origin != null && origin !== "") {
    if (origin.trim() !== url.origin) return false;
  }
  const fetchSite = request.headers.get("sec-fetch-site")?.trim().toLowerCase();
  if (fetchSite) {
    if (fetchSite === "same-origin") return true;
    if (allowNoneFetchSite && fetchSite === "none") return true;
    return false;
  }
  return true;
}

export function bytesToBase64Url(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i++) s += String.fromCharCode(bytes[i]);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function timingSafeBytesEqual(a, b) {
  if (a.byteLength !== b.byteLength) return false;
  if (typeof crypto.subtle.timingSafeEqual === "function") return crypto.subtle.timingSafeEqual(a, b);
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

/** Constant-time key comparison via fixed-length SHA-256 digests (no length leak). */
export async function sameAdminKey(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length === 0 || b.length === 0) return false;
  const enc = new TextEncoder();
  const [ha, hb] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(a)),
    crypto.subtle.digest("SHA-256", enc.encode(b)),
  ]);
  return timingSafeBytesEqual(new Uint8Array(ha), new Uint8Array(hb));
}

const sessionKeys = new Map();
async function sessionKeyFor(adminKey) {
  let key = sessionKeys.get(adminKey);
  if (!key) {
    const material = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`holm-admin-session-v1\0${adminKey}`));
    key = await crypto.subtle.importKey("raw", material, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    sessionKeys.clear();
    sessionKeys.set(adminKey, key);
  }
  return key;
}

/** Mint a short-lived HMAC-SHA256 admin session token derived from a domain-separated key (never raw ADMIN_KEY). */
export async function issueAdminSession(adminKey, nowSec = Math.floor(Date.now() / 1000), ttl = ADMIN_SESSION_TTL) {
  const key = await sessionKeyFor(adminKey);
  const nonce = bytesToBase64Url(crypto.getRandomValues(new Uint8Array(16)));
  const exp = nowSec + ttl;
  const payload = `hs1.${exp}.${nonce}`;
  const sig = new Uint8Array(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(payload)));
  return { token: `${payload}.${bytesToBase64Url(sig)}`, expiresAt: exp, ttl };
}

/** Verify a short-lived admin session token in constant time. */
export async function verifyAdminSession(token, adminKey, nowSec = Math.floor(Date.now() / 1000)) {
  if (typeof token !== "string" || typeof adminKey !== "string" || !adminKey) return false;
  const match = ADMIN_SESSION_RE.exec(token);
  if (!match) return false;
  const exp = Number(match[1]);
  if (!Number.isSafeInteger(exp) || exp <= nowSec || exp > nowSec + 86_400) return false;
  const key = await sessionKeyFor(adminKey);
  const payload = `hs1.${match[1]}.${match[2]}`;
  const enc = new TextEncoder();
  const expected = new Uint8Array(await crypto.subtle.sign("HMAC", key, enc.encode(payload)));
  const expectedB64 = bytesToBase64Url(expected);
  return timingSafeBytesEqual(enc.encode(match[3]), enc.encode(expectedB64));
}

/**
 * At most `limit` hits per key in `seconds`. `check`/`hit` allow throttling failures without charging successful
 * admin polling. Bounded by `maxKeys` with LRU eviction (never failing closed for unseen keys, so flooding random
 * keys can never lock out legitimate users or the admin).
 */
export function createLimiter(limit, seconds, maxKeys = 10_000, clock = () => Date.now()) {
  const hits = new Map();
  let nextSweep = 0;
  const sweepAll = (t) => {
    nextSweep = t + seconds * 1000;
    const cutoff = t - seconds * 1000;
    for (const [key, list] of hits) {
      const kept = list.filter((time) => time > cutoff);
      if (kept.length) hits.set(key, kept); else hits.delete(key);
    }
  };
  const sweep = (t) => { if (t >= nextSweep) sweepAll(t); };
  const listFor = (key, t) => (hits.get(key) ?? []).filter((time) => time > t - seconds * 1000);
  const touch = (key, list) => {
    hits.delete(key);
    hits.set(key, list);
  };
  const check = (key) => {
    const t = clock();
    sweep(t);
    const list = listFor(key, t);
    if (list.length) { touch(key, list); return list.length < limit; }
    hits.delete(key);
    return true;
  };
  const hit = (key) => {
    const t = clock();
    sweep(t);
    const list = listFor(key, t);
    if (list.length >= limit) {
      touch(key, list);
      return false;
    }
    if (!hits.has(key) && hits.size >= maxKeys) {
      sweepAll(t);
      while (hits.size >= maxKeys) hits.delete(hits.keys().next().value);
    }
    list.push(t);
    touch(key, list);
    return true;
  };
  const count = (key) => {
    const t = clock();
    sweep(t);
    return listFor(key, t).length;
  };
  return {
    check,
    hit,
    count,
    consume: (key) => check(key) && hit(key),
    size: () => hits.size,
  };
}

/** Content-Length is only an early hint; the stream reader enforces the real byte limit. */
export function declaredTooLarge(request, limit) {
  const value = request.headers.get("content-length");
  if (value == null || value === "") return false;
  if (!/^\d+$/.test(value.trim())) return true;
  const size = Number(value.trim());
  return !Number.isSafeInteger(size) || size > limit;
}

/** Read at most `limit` bytes, cancelling an oversized stream instead of buffering the rest of it. */
export async function readText(request, limit) {
  if (!request.body) return "";
  const reader = request.body.getReader();
  const decoder = new TextDecoder();
  const chunks = [];
  let size = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > limit) throw Object.assign(new Error("too large"), { status: 413 });
      const text = decoder.decode(value, { stream: true });
      if (text) chunks.push(text);
    }
    const tail = decoder.decode();
    if (tail) chunks.push(tail);
    return chunks.join("");
  } catch (e) {
    try { await reader.cancel(); } catch { /* already closed */ }
    throw e;
  }
}
