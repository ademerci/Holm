// TTC, the Catch: the admin page for what the checkpoints found (sentinel.js). Same key and limits as /admin.
//
// GET  /admin/ttc          the operations console (admin.html, the same page as /admin)
// GET  /admin/ttc/live     WebSocket for the console: every TTC event and, while watched, request counts by country
// GET  /admin/ttc/data     clients, traps, graph, ledger; plus 24 h of tracked traffic by verdict when analytics is set up
// GET  /admin/ttc/history  Watch's past: requests by country and verdict in 360 steps (?span=<seconds>, an hour to 90 days)
// GET  /admin/ttc/ledger   older ledger rows (?before=<seq>), or the rows up to a moment (?until=<time>)
// GET  /admin/ttc/verify   checks the ledger's hash chain from its anchor to its head
// POST /admin/ttc/release  {"tag": "<24 hex>"} lets a client out of its trap
// POST /admin/ttc/trap     {"tag": "<24 hex>"} traps a client by hand

import { adminJson, authorize, consolePage, history, isSpan, query } from "./stats.js";
import { adminChanged, ask, startWatching } from "./sentinel.js";
import { isTag } from "./ttc-rules.js";

/** 24 hours of every request by verdict, and how many different clients a day: from Analytics Engine. */
async function tracked(env) {
  if (!env.CF_API_TOKEN || !env.ACCOUNT_ID) return null;
  const t = "FROM holm_relay WHERE timestamp > NOW() - INTERVAL '1' DAY AND blob1 != 'geo'"; // geo counts each request a second time
  try {
    const [verdicts, clients, kinds] = await Promise.all([
      query(env, `SELECT blob6 AS verdict, SUM(_sample_interval) AS n ${t} GROUP BY verdict`),
      query(env, `SELECT count(DISTINCT blob5) AS n ${t} AND blob5 != ''`),
      query(env, `SELECT blob1 AS kind, blob6 AS verdict, SUM(_sample_interval) AS n ${t} GROUP BY kind, verdict`),
    ]);
    return {
      verdicts: verdicts.map((r) => ({ verdict: String(r.verdict || "clean"), n: Number(r.n) })),
      clients: Number(clients[0]?.n ?? 0),
      kinds: kinds.map((r) => ({ kind: String(r.kind), verdict: String(r.verdict || "clean"), n: Number(r.n) })),
    };
  } catch { return null; }
}

/** /admin/ttc and below, or null for anything else. */
export async function ttcAdmin(request, env, path, probe = {}) {
  if (path === "/admin/ttc" || path === "/admin/ttc/") return consolePage();
  if (path === "/admin/ttc/live") return live(request, env, probe);
  const routes = { "/admin/ttc/data": "GET", "/admin/ttc/history": "GET", "/admin/ttc/ledger": "GET", "/admin/ttc/verify": "GET", "/admin/ttc/release": "POST", "/admin/ttc/trap": "POST" };
  if (!routes[path]) return null;
  if (request.method !== routes[path]) return adminJson(405, { error: "wrong method" });
  const denied = await authorize(request, env, probe);
  if (denied) return denied;
  const asked = new URL(request.url).searchParams;
  if (path === "/admin/ttc/history") {
    const span = Number(asked.get("span"));
    if (!isSpan(span)) return adminJson(400, { error: "no such range" });
    if (!env.CF_API_TOKEN || !env.ACCOUNT_ID) return adminJson(503, { error: "analytics not configured" });
    try { return adminJson(200, await history(env, span)); }
    catch (e) {
      console.error(`ttc history failed (${e?.status ?? "network"})`);
      return adminJson(502, { error: "analytics unavailable" });
    }
  }
  if (!env.SENTINEL) return adminJson(503, { error: "TTC not set up" });
  try {
    if (path === "/admin/ttc/data") {
      const [data, traffic] = await Promise.all([ask(env, "/data").then((r) => r.json()), tracked(env)]);
      return adminJson(200, { ...data, traffic });
    }
    if (path === "/admin/ttc/ledger") {
      const before = Number(asked.get("before")) || "", until = Number(asked.get("until")) || "";
      return adminJson(200, await (await ask(env, `/ledger?before=${before}&until=${until}`)).json());
    }
    if (path === "/admin/ttc/verify") return adminJson(200, await (await ask(env, "/verify")).json());
    const body = await request.json().catch(() => ({}));
    if (!isTag(body.tag)) return adminJson(400, { error: "not a client" });
    const action = path === "/admin/ttc/release" ? "/release" : "/trap";
    const result = await (await ask(env, action, { method: "POST", body: JSON.stringify({ tag: body.tag }) })).json();
    if (result.ok) adminChanged(body.tag, action === "/trap");
    return adminJson(200, result);
  } catch {
    console.error("ttc admin failed");
    return adminJson(502, { error: "Sentinel unavailable" });
  }
}

/** The console's live line. The key comes as a subprotocol (stats.js); the answer is a 101 that goes out unchanged. */
async function live(request, env, probe) {
  if (request.method !== "GET") return adminJson(405, { error: "wrong method" });
  if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return adminJson(426, { error: "WebSocket only" });
  const denied = await authorize(request, env, probe);
  if (denied) return denied;
  if (!env.SENTINEL) return adminJson(503, { error: "TTC not set up" });
  try {
    const response = await ask(env, "/live", { headers: { upgrade: "websocket" } });
    if (response.status === 101) startWatching();
    return response;
  } catch {
    console.error("ttc live failed");
    return adminJson(502, { error: "Sentinel unavailable" });
  }
}
