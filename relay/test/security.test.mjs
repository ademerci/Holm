import { test } from "node:test";
import assert from "node:assert/strict";
import {
  checkAdminOrigin, createLimiter, declaredTooLarge, isHolmClient, issueAdminSession, normalizeIp,
  readText, requestIp, sameAdminKey, verifyAdminSession, withAdminHeaders, withRelayHeaders,
} from "../src/security.js";

test("limiters expire at the window boundary and use LRU eviction so floods never lock out new keys", () => {
  let time = 1_000_000;
  const limit = createLimiter(2, 60, 2, () => time);
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("a"), false, "a reached its per-key limit");
  assert.equal(limit.consume("b"), true);
  assert.equal(limit.size(), 2);
  // A brand-new legitimate key (e.g. real admin or user) is NEVER locked out when the map is full; LRU entry is evicted.
  assert.equal(limit.check("c"), true, "unseen key is not locked out");
  assert.equal(limit.consume("c"), true, "LRU eviction admits c while keeping map bounded");
  assert.equal(limit.size(), 2);
  time += 60_001;
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("b"), true);
  assert.equal(limit.consume("c"), true);
  assert.equal(limit.size(), 2);
});

test("failed-auth throttling tracks per-key failure counts, does not charge successful admin polling, and cannot be map-filled", () => {
  let time = 2_000_000;
  const failures = createLimiter(3, 600, 3, () => time);
  assert.equal(failures.count("attacker"), 0);
  failures.hit("attacker");
  assert.equal(failures.count("attacker"), 1);
  failures.hit("attacker");
  assert.equal(failures.count("attacker"), 2);
  failures.hit("attacker");
  assert.equal(failures.count("attacker"), 3);
  assert.equal(failures.check("attacker"), false);
  // Flood with other failing IPs beyond maxKeys: real admin IP (never failed) still passes check()!
  for (let i = 0; i < 10; i++) failures.hit(`bot-${i}`);
  assert.equal(failures.check("real-admin"), true, "real admin cannot be locked out by map-fill flood");
  assert.equal(failures.size(), 3);
  time += 600_001;
  assert.equal(failures.check("attacker"), true);
  assert.equal(failures.count("attacker"), 0);
});

test("Content-Length is only a hint and malformed declarations fail closed", () => {
  assert.equal(declaredTooLarge(new Request("https://relay/", { method: "POST" }), 8192), false);
  assert.equal(declaredTooLarge(new Request("https://relay/", { method: "POST", headers: { "content-length": "8192" } }), 8192), false);
  assert.equal(declaredTooLarge(new Request("https://relay/", { method: "POST", headers: { "content-length": "8193" } }), 8192), true);
  assert.equal(declaredTooLarge(new Request("https://relay/", { method: "POST", headers: { "content-length": "nonsense" } }), 8192), true);
});

test("chunked bodies without Content-Length are capped and cancelled", async () => {
  let cancelled = 0;
  const body = new ReadableStream({
    start(controller) {
      controller.enqueue(new Uint8Array(5_000).fill(120));
      controller.enqueue(new Uint8Array(5_000).fill(120));
    },
    cancel() { cancelled++; },
  });
  const request = new Request("https://relay/wnf-example", { method: "POST", body, duplex: "half" });
  await assert.rejects(readText(request, 8192), (error) => error.status === 413);
  assert.equal(cancelled, 1);
});

test("the stream reader preserves UTF-8 split across chunks", async () => {
  const bytes = new TextEncoder().encode("€");
  const body = new ReadableStream({
    start(controller) {
      controller.enqueue(bytes.slice(0, 1));
      controller.enqueue(bytes.slice(1));
      controller.close();
    },
  });
  const request = new Request("https://relay/wnf-example", { method: "POST", body, duplex: "half" });
  assert.equal(await readText(request, 3), "€");
});

test("admin key comparison handles unequal lengths and Unicode", async () => {
  assert.equal(await sameAdminKey("test-admin-key", "test-admin-key"), true);
  assert.equal(await sameAdminKey("test-admin-key", "test-admin-kez"), false);
  assert.equal(await sameAdminKey("test-admin-key", "x"), false);
  assert.equal(await sameAdminKey("", "test-admin-key"), false);
  assert.equal(await sameAdminKey("schlüssel-🔑", "schlüssel-🔑"), true);
});

test("short-lived HMAC admin session tokens verify, reject tampering, and expire cleanly", async () => {
  const now = 1_750_000_000;
  const session = await issueAdminSession("super-secret-admin-key", now, 3600);
  assert.match(session.token, /^hs1\.\d+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{43}$/);
  assert.equal(session.expiresAt, now + 3600);
  assert.equal(await verifyAdminSession(session.token, "super-secret-admin-key", now + 100), true);
  assert.equal(await verifyAdminSession(session.token, "wrong-key", now + 100), false);
  assert.equal(await verifyAdminSession(session.token, "super-secret-admin-key", now + 3601), false, "expired");
  const tampered = session.token.slice(0, -1) + (session.token.endsWith("A") ? "B" : "A");
  assert.equal(await verifyAdminSession(tampered, "super-secret-admin-key", now + 100), false, "tampered sig");
  // Deterministic non-canonical trailing-bit malleability check (2 unused padding bits in 43-char base64url HMAC).
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
  const lastIdx = alphabet.indexOf(session.token.at(-1));
  assert.equal(lastIdx & 3, 0, "issued canonical 32-byte base64url HMAC has zeroed trailing 2 bits");
  for (const mask of [1, 2, 3]) {
    const malleable = session.token.slice(0, -1) + alphabet[lastIdx ^ mask];
    assert.equal(await verifyAdminSession(malleable, "super-secret-admin-key", now + 100), false, `rejects non-canonical trailing bits (mask=${mask})`);
  }
  assert.equal(await verifyAdminSession("super-secret-admin-key", "super-secret-admin-key", now), false, "raw key is not a session token");
});

test("admin and relay header hardening set HSTS, Permissions-Policy, COOP, CORP, nosniff, and no-store", async () => {
  const response = withAdminHeaders(new Response("not found", { status: 404, headers: { "content-type": "text/plain" } }));
  assert.equal(response.status, 404);
  assert.equal(await response.text(), "not found");
  assert.equal(response.headers.get("content-security-policy"), "default-src 'none'; frame-ancestors 'none'");
  assert.equal(response.headers.get("x-frame-options"), "DENY");
  assert.equal(response.headers.get("x-content-type-options"), "nosniff");
  assert.equal(response.headers.get("referrer-policy"), "no-referrer");
  assert.equal(response.headers.get("cache-control"), "no-store");
  assert.match(response.headers.get("strict-transport-security") ?? "", /max-age=63072000/);
  assert.match(response.headers.get("permissions-policy") ?? "", /camera=\(\)/);
  assert.equal(response.headers.get("cross-origin-opener-policy"), "same-origin");
  assert.equal(response.headers.get("cross-origin-resource-policy"), "same-origin");

  const nonceResponse = withAdminHeaders(new Response("<html/>", { headers: { "content-security-policy": "default-src 'none'; script-src 'nonce-abc'" } }));
  assert.equal(nonceResponse.headers.get("content-security-policy"), "default-src 'none'; script-src 'nonce-abc'");

  const apiResponse = withRelayHeaders(new Response("{}", { headers: { "content-type": "application/json" } }));
  assert.equal(apiResponse.headers.get("x-content-type-options"), "nosniff");
  assert.equal(apiResponse.headers.get("cache-control"), "no-store");
  assert.match(apiResponse.headers.get("strict-transport-security") ?? "", /max-age=63072000/);
});

test("normalizeIp and requestIp canonicalize IPv6 to /64 and IPv4-mapped IPv6 to IPv4", () => {
  assert.equal(requestIp(new Request("https://relay/", { headers: { "cf-connecting-ip": " 10.1.2.3 " } })), "10.1.2.3");
  assert.equal(requestIp(new Request("https://relay/")), "local");
  assert.equal(requestIp(new Request("https://relay/", { headers: { "cf-connecting-ip": "x".repeat(65) } })), "local");

  // Rotating IPv6 interface IDs inside a /64 produce the exact same canonical prefix.
  const a = normalizeIp("2001:0db8:0000:0001:aaaa:bbbb:cccc:0001");
  const b = normalizeIp("2001:db8:0:1::ffff");
  const c = normalizeIp("[2001:DB8:0000:1::42%eth0]");
  assert.equal(a, "2001:db8:0:1::/64");
  assert.equal(b, "2001:db8:0:1::/64");
  assert.equal(c, "2001:db8:0:1::/64");
  assert.notEqual(normalizeIp("2001:db8:0:2::1"), a);

  // IPv4-mapped IPv6 normalizes to canonical IPv4.
  assert.equal(normalizeIp("::ffff:192.0.2.10"), "192.0.2.10");
  assert.equal(normalizeIp("::ffff:c000:020a"), "192.0.2.10");

  // Malformed IPv6 fails safely to "local".
  assert.equal(normalizeIp("2001::db8::1"), "local");
  assert.equal(normalizeIp("2001:zzzz::1"), "local");
});

test("checkAdminOrigin enforces same-origin and blocks cross-site/null browser requests", () => {
  const url = new URL("https://relay.holmnotch.ch/admin/stats");
  assert.equal(checkAdminOrigin(new Request(url), url), true, "CLI/Bearer without Origin");
  assert.equal(checkAdminOrigin(new Request(url, { headers: { origin: "https://relay.holmnotch.ch", "sec-fetch-site": "same-origin" } }), url), true);
  assert.equal(checkAdminOrigin(new Request(url, { headers: { origin: "https://evil.example" } }), url), false);
  assert.equal(checkAdminOrigin(new Request(url, { headers: { origin: "null" } }), url), false);
  assert.equal(checkAdminOrigin(new Request(url, { headers: { "sec-fetch-site": "cross-site" } }), url), false);
  assert.equal(checkAdminOrigin(new Request(url, { headers: { "sec-fetch-site": "same-site" } }), url), false);
});

test("isHolmClient accepts genuine Holm clients and rejects HolyNotch Bridge / fork requests", () => {
  // Genuine Holm 1.18..2.9 (User-Agent: Holm-Friends/1) and newer Holm (also X-Holm-Client: holm/2).
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1" } })), true);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2" } })), true);

  // Strict opt-in mode requires X-Holm-Client: holm/<ver>.
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1" } }), { REQUIRE_CLIENT_HEADER: "1" }), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holm/2" } }), { REQUIRE_CLIENT_HEADER: "1" }), true);

  // HolyNotch Bridge (bare HttpClient with no User-Agent) and fork headers are rejected.
  assert.equal(isHolmClient(new Request("https://relay/wnf-a")), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "HolyNotch/2.5" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/evil" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holynotch/2" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", origin: "https://holynotch.62-83-85-236.sslip.io" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", referer: "https://sites.elifox.ch/holynotch" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holm-bridge/1" } })), false);
});
