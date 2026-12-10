// TTC (Track, Trap, Catch): the rules. Pure functions with no Worker APIs, so test/ttc.test.mjs runs them in Node.
//
// Track: every request gets a checkpoint on the way in and on the way out (index.js). What a genuine Holm never does
//        is a signal with points; a client's points fade by half every day.
// Trap:  a hard signal (scanner bait, a decoy inbox, a fork client) or 100 points traps the client. A trapped client
//        gets answers that look exactly like before, but nothing it sends is delivered and nothing it reads is real.
//        It is never told. Only the admin can let it out (/admin/ttc).
// Catch: the admin page shows the clients, their signals, the graph and the hash-chained ledger (sentinel.js).
//
// A client is a keyed hash of its address and whether it says it is Holm: a scanner with curl and a real Holm behind
// the same VPN or mobile network address are two different clients, so the scanner's trap never hits the Holm user.

export const TRAP_SCORE = 100;
export const HALF_LIFE = 24 * 3600; // seconds until points count half
export const DAY = 86_400;

/**
 * What a genuine Holm never does, and what it costs. hard: traps at once. cap: most points one client gets for this
 * signal in one day. distinct: points only for a subject (inbox, path) not seen with this signal today.
 * A Holm older than 2.4 reads without a token every two minutes: "unauth" counts once per inbox and day, so it never
 * traps a real user. A chat message too long for one note: "long", a few points at most.
 */
export const SIGNALS = Object.freeze({
  bait: { points: TRAP_SCORE, hard: true, label: "Scanner bait path" },
  decoy: { points: TRAP_SCORE, hard: true, label: "Decoy from robots.txt" },
  fork: { points: TRAP_SCORE, hard: true, label: "Fork or bridge client" },
  manual: { points: TRAP_SCORE, hard: true, label: "Trapped by the admin" },
  swarm: { points: TRAP_SCORE, hard: true, label: "Not Holm, from a network with trapped clients" },
  spoof: { points: 35, label: "Says it is Holm, sends browser headers", cap: 70 },
  siege: { points: 30, label: "One of many clients trying the same inbox", distinct: true },
  probe: { points: 30, label: "Read token tried on a second inbox", distinct: true },
  unauth: { points: 3, label: "Read without a valid token", distinct: true, cap: 9 },
  foreign: { points: 25, label: "Not a Holm client on an inbox" },
  forged: { points: 20, label: "Malformed note" },
  long: { points: 2, label: "Note too long", cap: 10 },
  oversize: { points: 15, label: "Body over 8 KB", cap: 45 },
  method: { points: 5, label: "Wrong method or not a WebSocket", cap: 30 },
  flood: { points: 5, label: "Rate limit hit", cap: 40 },
  stray: { points: 2, label: "Unknown path", cap: 60 },
  adminkey: { points: 12, label: "Wrong admin key" },
  chatter: { points: 20, label: "Sent data on a listen-only socket", cap: 60 },
  trapped: { points: 0, label: "Trapped client came back" },
  // A reason only, never an incoming signal: a new address that matches a known trapped script (points 0 so a
  // forged "fingerprint" event does nothing).
  fingerprint: { points: 0, label: "Known script, new address" },
});

export const signalLabel = (name) => SIGNALS[name]?.label ?? name;

// Paths that scanners try and Holm never asks for. Holm asks only for /, /wnf-…, /holm-inv-… and the admin pages.
const BAIT = [
  /(^|\/)\.(env|git|svn|hg|bzr|aws|ssh|docker|vscode|idea|npmrc|htaccess|htpasswd|ds_store|bash_history|config)(\/|$|\.)/i,
  /\.(php\d?|phtml|asp|aspx|ashx|jsp|jspx|cgi|pl|sh|bak|sql|old|swp|ini|log|yml|yaml|conf|pem|key|tar|tgz|gz|zip|rar|7z)$/i,
  /^\/(graphql|swagger|api-docs|openapi|v2\/_catalog|v1\/(models|chat|completions)|\.kube|metrics|phpinfo|sftp-config|terraform|dump|database|db\/|s3cfg|env\.js|_next\/|static\/|assets\/|user\/login|users\/sign_in|login|signin|register|api\/(v\d\/)?(users|auth|login|admin|config|keys|token))/i,
  /^\/(wp-|wordpress|xmlrpc|phpmyadmin|pma|myadmin|mysql|dbadmin|adminer|cgi-bin|actuator|server-status|server-info|vendor\/|boaform|hnap1|owa\/|ecp\/|autodiscover|solr|console|manager\/html|druid|telescope|_ignition|_profiler|debug|jenkins|setup|install|shell|cmd|eval|api\/jsonws|remote\/|sdk|geoserver|hudson|webdav|portal|login\.action|struts|cf_scripts|mgmt|backup|internal\/|config\.json|credentials|secrets|id_rsa)/i,
];
const TRAVERSAL = /(\.\.|%2e%2e|%252e|%00|\x00)/i;

/** Paths that a person or a crawler may ask for in good faith: never points. */
const HARMLESS = /^\/(favicon\.ico|robots\.txt|sitemap\.xml|ads\.txt|humans\.txt|security\.txt|apple-touch-icon[\w.-]*\.png|\.well-known\/[\w./-]*)$/i;

/**
 * Headers only a browser sends. Holm is a desktop app (.NET): it never sends them, so a client that says it is Holm
 * and sends one is a script or a web page wearing Holm's name.
 */
const BROWSER_MARKS = ["origin", "referer", "cookie", "sec-ch-ua", "sec-fetch-site", "sec-fetch-dest"];
export const hasBrowserMarks = (headers) => BROWSER_MARKS.some((name) => headers.has(name));

/** How many trapped clients in one day make a network "hot", and how many clients on one inbox make a siege. */
export const SWARM_SIZE = 5, SIEGE_SIZE = 4;

/**
 * How many trapped clients of one profile (same network and same client kind) make that profile a "known script".
 * After this many, a new address that probes a second inbox or joins a siege is trapped on its first flagged step.
 * A genuine Holm only ever reads its own inbox, so it never probes or sieges and is never caught this way.
 */
export const FINGERPRINT_SIZE = 3;

/** Whether this path is bait: a scanner's guess, a decoy from robots.txt or a path traversal. */
export function isBait(path) {
  if (HARMLESS.test(path)) return false;
  if (TRAVERSAL.test(path)) return true;
  return BAIT.some((re) => re.test(path));
}

export const isHarmless = (path) => path === "/" || HARMLESS.test(path);

/** The robots.txt the relay serves: crawlers that obey it never meet its decoys; scanners that read it walk into them. */
export function robotsTxt(decoyInbox) {
  return `User-agent: *\nDisallow: /admin\nDisallow: /backup/\nDisallow: /internal/\nDisallow: /${decoyInbox}/\n`;
}

/** A user agent as a short class for the counts: never more than a family name. */
export function uaClass(ua) {
  const s = (ua ?? "").trim();
  if (!s) return "none";
  if (/^Holm-Friends\//.test(s)) return "holm";
  if (/holynotch|elifox|bridge/i.test(s)) return "fork";
  if (/curl|wget|httpie/i.test(s)) return "cli";
  if (/python|aiohttp|httpx|requests|scrapy/i.test(s)) return "python";
  if (/go-http|okhttp|java|apache-http|node|axios|undici|got\b|reqwest|libwww|ruby/i.test(s)) return "library";
  if (/bot|crawl|spider|scan|zgrab|masscan|nmap|nuclei|nikto|censys|shodan|expanse/i.test(s)) return "scanner";
  if (/mozilla|chrome|safari|firefox|edg\//i.test(s)) return "browser";
  return "other";
}

/** Printable, short text for the admin page: control characters out, cut to max. */
export function clean(text, max = 80) {
  return String(text ?? "").replace(/[^\x20-\x7e]/g, "?").slice(0, max);
}

/** A place name as Cloudflare gives it (Zürich, São Paulo): letters of any script stay, control characters go. */
export const cleanName = (text, max = 40) => String(text ?? "").normalize("NFC").replace(/[\p{C}<>]/gu, "").trim().slice(0, max);

// Networks that rent out machines (cloud, hosting, VPN and proxy exits): where scanners run, rarely where people live.
const HOSTING = /\b(amazon|aws|google llc|google cloud|microsoft|azure|digitalocean|linode|akamai|ovh|hetzner|vultr|choopa|contabo|alibaba|aliyun|tencent|oracle|scaleway|online s\.?a\.?s|m247|leaseweb|hostinger|ionos|kamatera|psychz|colocrossing|frantech|buyvm|datacamp|cdn77|g-core|gcore|selectel|timeweb|aeza|stark industries|pq hosting|hostroyale|worldstream|nforce|hostwinds|interserver|quadranet|zenlayer|ucloud|dreamhost|godaddy|liquid web|rackspace|equinix|cloudflare|fastly|censys|shodan|driftnet|internet measurement|hosting|datacenter|data center|servers?|cloud|vps|colocation)\b/i;

/** "hosting" for a network that rents out machines, "isp" for any other, "" when the network is unknown. */
export const networkKind = (org) => (!org ? "" : HOSTING.test(org) ? "hosting" : "isp");

/**
 * The signal a finished request gives, or null. probe holds what the route learned: reason ("long" for a note that
 * is only too long), whether a token was sent. Statuses from the admin pages are judged apart (adminSignal).
 */
export function signalFor({ method, path, status, topic, reason }) {
  if (status < 400) return null;
  if (status === 404) return isHarmless(path) ? null : "stray";
  if (!topic) return status === 405 ? "method" : null;
  if (status === 401) return "unauth"; // becomes "probe" in the Sentinel once a second inbox is tried
  if (status === 403) return "foreign";
  if (status === 400) return method === "POST" || method === "PUT" ? (reason === "long" ? "long" : "forged") : "method";
  if (status === 413) return "oversize";
  if (status === 405 || status === 426) return "method";
  if (status === 429) return "flood";
  return null;
}

/** Points that fade: what a score of `score` at `at` is worth at `t`. */
export function decay(score, at, t) {
  if (!score || t <= at) return score || 0;
  return score * Math.pow(0.5, (t - at) / HALF_LIFE);
}

/**
 * The points a signal adds, given what this client already had from it today: { points (sum today), seen (whether the
 * subject was already counted today), distinct (how many other subjects today) }. Returns the points to add.
 */
export function pointsFor(signal, { points = 0, seen = false, distinct = 0 } = {}) {
  const rule = SIGNALS[signal];
  if (!rule) return 0;
  if (rule.hard) return rule.points;
  if (rule.distinct && seen) return 0;
  const add = rule.points;
  if (rule.cap != null) return Math.max(0, Math.min(add, rule.cap - points));
  return add;
}

/** "unauth" on a second, third … inbox the same day is someone trying a token on inboxes that aren't theirs. */
export const escalate = (signal, distinctToday) => (signal === "unauth" && distinctToday >= 1 ? "probe" : signal);

// ── Bloom filter of trapped clients ──
// Each Worker copy keeps one (128 KB) instead of the whole list, and asks the Sentinel only when the filter says
// "maybe". A client is 24 hex characters (96 bits); its bits come from that.

export const BLOOM_BITS = 1 << 20;
export const BLOOM_HASHES = 7;

export function bloomIndexes(tag) {
  const h1 = parseInt(tag.slice(0, 8), 16) >>> 0;
  const h2 = (parseInt(tag.slice(8, 16), 16) | 1) >>> 0;
  const out = [];
  for (let i = 0; i < BLOOM_HASHES; i++) out.push(((h1 + Math.imul(i, h2)) >>> 0) % BLOOM_BITS);
  return out;
}

export function bloomAdd(bits, tag) {
  for (const i of bloomIndexes(tag)) bits[i >>> 3] |= 1 << (i & 7);
}

export function bloomHas(bits, tag) {
  if (!bits) return false;
  for (const i of bloomIndexes(tag)) if (!(bits[i >>> 3] & (1 << (i & 7)))) return false;
  return true;
}

export const isTag = (t) => typeof t === "string" && /^[0-9a-f]{24}$/.test(t);

// ── The ledger: a hash chain ──
// Every event row carries the hash of the row before it, so a row changed or removed later breaks the chain and the
// admin page says where.

export const GENESIS = "0".repeat(64);

/** The text that a ledger row's hash covers. */
export function blockText(row, prev) {
  return [prev, row.seq, row.time, row.tag, row.signal, row.points, row.score, row.verdict, row.detail].join("|");
}

export async function sha256Hex(text) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Checks rows (oldest first) against the anchor before them. { ok, checked, brokenAt } */
export async function verifyChain(rows, anchor = GENESIS) {
  let prev = anchor;
  for (const row of rows) {
    if (row.prev !== prev || (await sha256Hex(blockText(row, prev))) !== row.hash) return { ok: false, checked: rows.length, brokenAt: row.seq };
    prev = row.hash;
  }
  return { ok: true, checked: rows.length, brokenAt: null };
}
