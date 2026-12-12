// TTC, the Catch: the admin page for what the checkpoints found (sentinel.js). Same auth and limits as /admin.
//
// GET  /admin/ttc          the operations console (admin.html, the same page as /admin)
// GET  /admin/ttc/live     WebSocket for the console (authenticated via single-use ticket from POST /admin/ws-ticket)
// GET  /admin/ttc/data     clients, traps, trusted list, graph, ledger; plus 24 h traffic by verdict
// GET  /admin/ttc/history  Watch's past: requests by country and verdict in 360 steps (?span=<seconds>, 1 h to 90 d)
// GET  /admin/ttc/ledger   older ledger rows (?before=<seq>), or the rows up to a moment (?until=<time>)
// GET  /admin/ttc/verify   chunked check of the ledger's hash chain (?from=<seq>&limit=<n>)
// GET  /admin/ttc/export   forensic JSON evidence bundle for a client (?tag=<24 hex>)
// POST /admin/ttc/release  {"tag": "<24 hex>"} lets a client out of its trap
// POST /admin/ttc/trap     {"tag": "<24 hex>"} traps a client by hand
// POST /admin/ttc/untrust  {"tag": "<24 hex>"} revokes admin IP trust immediately

import { adminJson, authorize, consolePage, history, isSpan, query } from "./stats.js";
import { adminChanged, ask, startWatching } from "./sentinel.js";
import { isTag } from "./ttc-rules.js";
import { readTextCapped } from "./notes.js";

const MAX_ADMIN_POST_BYTES = 65_536; // 64 KB hard streaming cap for admin JSON bodies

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
  if (path === "/admin/ttc" || path === "/admin/ttc/") {
    if (request.method !== "GET" && request.method !== "HEAD") return adminJson(405, { error: "wrong method" });
    return consolePage(request.method === "HEAD");
  }
  if (path === "/admin/ttc/live") return live(request, env, probe);
  const routes = {
    "/admin/ttc/data": "GET",
    "/admin/ttc/history": "GET",
    "/admin/ttc/ledger": "GET",
    "/admin/ttc/verify": "GET",
    "/admin/ttc/export": "GET",
    "/admin/ttc/release": "POST",
    "/admin/ttc/trap": "POST",
    "/admin/ttc/untrust": "POST",
  };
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
    if (path === "/admin/ttc/verify") {
      const from = Number(asked.get("from")) || "", limit = Number(asked.get("limit")) || "";
      return adminJson(200, await (await ask(env, `/verify?from=${from}&limit=${limit}`)).json());
    }
    if (path === "/admin/ttc/export") {
      const tag = asked.get("tag") ?? "";
      if (!isTag(tag)) return adminJson(400, { error: "not a client" });
      const bundle = await (await ask(env, `/export?tag=${tag}`)).json();
      return adminJson(200, bundle, { "content-disposition": `attachment; filename="holm-forensic-${tag.slice(0, 8)}.json"` });
    }
    const raw = await readTextCapped(request, MAX_ADMIN_POST_BYTES);
    if (raw === null) return adminJson(413, { error: "body too large" });
    let body = {};
    try { body = JSON.parse(raw || "{}") ?? {}; } catch { body = {}; }
    if (!isTag(body.tag)) return adminJson(400, { error: "not a client" });
    const action = path === "/admin/ttc/release" ? "/release" : path === "/admin/ttc/untrust" ? "/untrust" : "/trap";
    const result = await (await ask(env, action, { method: "POST", body: JSON.stringify({ tag: body.tag }) })).json();
    if (result.ok) adminChanged(body.tag, action === "/trap", action === "/untrust");
    return adminJson(200, result);
  } catch {
    console.error("ttc admin failed");
    return adminJson(502, { error: "Sentinel unavailable" });
  }
}

/** The console's live line. Accepts single-use ticket (POST /admin/ws-ticket) or Bearer auth; never raw key in subprotocol. */
async function live(request, env, probe) {
  if (request.method !== "GET") return adminJson(405, { error: "wrong method" });
  if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") return adminJson(426, { error: "WebSocket only" });
  const denied = await authorize(request, env, probe, { allowWsTicket: true });
  if (denied) return denied;
  if (!env.SENTINEL) return adminJson(503, { error: "TTC not set up" });
  try {
    const forwardHeaders = { upgrade: "websocket" };
    const proto = request.headers.get("sec-websocket-protocol");
    if (proto) forwardHeaders["sec-websocket-protocol"] = proto;
    const response = await ask(env, "/live", { headers: forwardHeaders });
    if (response.status === 101) startWatching();
    return response;
  } catch {
    console.error("ttc live failed");
    return adminJson(502, { error: "Sentinel unavailable" });
  }
}
