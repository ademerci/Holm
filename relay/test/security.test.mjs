import { test } from "node:test";
import assert from "node:assert/strict";
import { createLimiter, declaredTooLarge, isHolmClient, readText, requestIp, sameAdminKey, withAdminHeaders } from "../src/security.js";

test("limiters expire at the window boundary and bound remembered keys", () => {
  let time = 1_000_000;
  const limit = createLimiter(2, 60, 2, () => time);
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("a"), false);
  assert.equal(limit.consume("b"), true);
  assert.equal(limit.consume("c"), false, "a full map fails closed");
  time += 60_001;
  assert.equal(limit.consume("a"), true);
  assert.equal(limit.consume("b"), true);
  assert.equal(limit.consume("c"), false, "the two fresh keys fill the bounded map again");
});

test("failed-auth throttling does not charge successful admin polling", () => {
  let time = 2_000_000;
  const failures = createLimiter(2, 600, 10, () => time);
  for (let i = 0; i < 2; i++) {
    assert.equal(failures.check("ip"), true);
    failures.hit("ip");
  }
  assert.equal(failures.check("ip"), false);
  time += 600_001;
  assert.equal(failures.check("ip"), true);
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

test("admin hardening preserves custom CSP and adds default headers on 404/errors", async () => {
  const response = withAdminHeaders(new Response("not found", { status: 404, headers: { "content-type": "text/plain" } }));
  assert.equal(response.status, 404);
  assert.equal(await response.text(), "not found");
  assert.equal(response.headers.get("content-security-policy"), "default-src 'none'; frame-ancestors 'none'");
  assert.equal(response.headers.get("x-frame-options"), "DENY");
  assert.equal(response.headers.get("x-content-type-options"), "nosniff");
  assert.equal(response.headers.get("referrer-policy"), "no-referrer");
  assert.equal(response.headers.get("cache-control"), "no-store");

  const nonceResponse = withAdminHeaders(new Response("<html/>", { headers: { "content-security-policy": "default-src 'none'; script-src 'nonce-abc'" } }));
  assert.equal(nonceResponse.headers.get("content-security-policy"), "default-src 'none'; script-src 'nonce-abc'");
});

test("requestIp trims and caps cf-connecting-ip", () => {
  assert.equal(requestIp(new Request("https://relay/", { headers: { "cf-connecting-ip": " 10.1.2.3 " } })), "10.1.2.3");
  assert.equal(requestIp(new Request("https://relay/")), "local");
  assert.equal(requestIp(new Request("https://relay/", { headers: { "cf-connecting-ip": "x".repeat(65) } })), "local");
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
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holynotch/2" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", origin: "https://holynotch.62-83-85-236.sslip.io" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", referer: "https://sites.elifox.ch/holynotch" } })), false);
  assert.equal(isHolmClient(new Request("https://relay/wnf-a", { headers: { "user-agent": "Holm-Friends/1", "x-holm-client": "holm-bridge/1" } })), false);
});
