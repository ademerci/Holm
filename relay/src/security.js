// Small, dependency-free guards shared by the Worker routes and the admin page.

export const ADMIN_HEADERS = Object.freeze({
  "x-content-type-options": "nosniff",
  "x-frame-options": "DENY",
  "referrer-policy": "no-referrer",
  "cache-control": "no-store",
});

const DEFAULT_ADMIN_CSP = "default-src 'none'; frame-ancestors 'none'";
const HOLM_USER_AGENT = /^Holm-Friends\/\d+(?:\.\d+)*$/;
const HOLM_CLIENT_HEADER = /^holm\/\d+(?:\.\d+)*$/;
const FORK_MARKER = /holynotch|elifox|holm[-_ ]?bridge/i;

/** Enforce admin security headers even on a 404 or an error produced outside stats.js, preserving nonce CSPs. */
export function withAdminHeaders(response) {
  const headers = new Headers(response.headers);
  const font = headers.get("content-type") === "font/woff2"; // the console's typeface is public and may be cached
  for (const [name, value] of Object.entries(ADMIN_HEADERS)) if (!(font && name === "cache-control")) headers.set(name, value);
  if (!headers.has("content-security-policy")) headers.set("content-security-policy", DEFAULT_ADMIN_CSP);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

/** Cloudflare supplies this header; the fallback is for wrangler dev and direct bindings. */
export const requestIp = (request) => {
  const ip = request.headers.get("cf-connecting-ip")?.trim();
  return ip && ip.length <= 64 ? ip : "local";
};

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

/** Constant-time key comparison via fixed-length SHA-256 digests (no length leak). */
export async function sameAdminKey(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length === 0 || b.length === 0) return false;
  const enc = new TextEncoder();
  const [ha, hb] = await Promise.all([
    crypto.subtle.digest("SHA-256", enc.encode(a)),
    crypto.subtle.digest("SHA-256", enc.encode(b)),
  ]);
  if (typeof crypto.subtle.timingSafeEqual === "function") {
    return crypto.subtle.timingSafeEqual(ha, hb);
  }
  const left = new Uint8Array(ha), right = new Uint8Array(hb);
  let diff = 0;
  for (let i = 0; i < left.length; i++) diff |= left[i] ^ right[i];
  return diff === 0;
}

/**
 * At most `limit` hits per key in `seconds`. `check`/`hit` allow throttling failures without charging successful
 * admin polling. The map is bounded, so arbitrary addresses and topics cannot grow it forever.
 */
export function createLimiter(limit, seconds, maxKeys = 10_000, clock = () => Date.now()) {
  const hits = new Map();
  let nextSweep = 0;
  const sweep = (t) => {
    if (t < nextSweep) return;
    nextSweep = t + seconds * 1000;
    const cutoff = t - seconds * 1000;
    for (const [key, list] of hits) {
      const kept = list.filter((time) => time > cutoff);
      if (kept.length) hits.set(key, kept); else hits.delete(key);
    }
  };
  const listFor = (key, t) => (hits.get(key) ?? []).filter((time) => time > t - seconds * 1000);
  const check = (key) => {
    const t = clock();
    sweep(t);
    const list = listFor(key, t);
    if (list.length) { hits.set(key, list); return list.length < limit; }
    hits.delete(key);
    return hits.size < maxKeys;
  };
  const hit = (key) => {
    const t = clock();
    sweep(t);
    const list = listFor(key, t);
    if (list.length >= limit || (!list.length && hits.size >= maxKeys)) return false;
    list.push(t);
    hits.set(key, list);
    return true;
  };
  return {
    check,
    hit,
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
