// Pure helpers for the admin page's numbers: the privacy floor for places and the spike finder. No Worker APIs, so
// test/insights.test.mjs runs them in Node.

/** A country or a country pair shows only with at least this many connections or notes; fewer go to "Other". */
export const PRIVACY_FLOOR = 5;

const median = (values) => {
  const v = [...values].sort((a, b) => a - b);
  if (!v.length) return 0;
  const m = Math.floor(v.length / 2);
  return v.length % 2 ? v[m] : (v[m - 1] + v[m]) / 2;
};

/** Countries with their connection counts, largest first; small ones are summed into "Other" (code "~"). */
export function countriesAboveFloor(rows, floor = PRIVACY_FLOOR) {
  const out = [];
  let other = 0;
  for (const { country, n } of rows) {
    if (country !== "XX" && n >= floor) out.push({ country, n });
    else other += n;
  }
  out.sort((a, b) => b.n - a.n);
  if (other > 0) out.push({ country: "~", n: other });
  return out;
}

/** Country-to-country lines: only pairs above the floor between countries that are themselves shown. */
export function flowsAboveFloor(rows, shown, floor = PRIVACY_FLOOR) {
  const ok = new Set(shown.map((c) => c.country).filter((c) => c !== "~"));
  return rows
    .filter((r) => r.n >= floor && ok.has(r.from) && ok.has(r.to))
    .sort((a, b) => b.n - a.n)
    .slice(0, 40);
}

const KIND_NAMES = {
  note: "Kept notes", live: "Online checks", open: "Connections", refused: "Refused requests", invite: "Invite codes", poll: "Code lookups",
};

/**
 * What looks unusual, most unusual first. Each finding: { level: "alert" | "watch", title, detail, score }.
 * - hourly: { [kind]: number[] } per hour, oldest first, the last entry the hour now running (left out of the check).
 * - Other inputs are plain totals of the last 24 hours.
 */
export function findSpikes({ hourly = {}, refused = 0, requests = 0, reasons = {}, topInbox = 0, inboxes = 0, notes = 0, newToday = 0, newBefore = [] }) {
  const found = [];
  for (const [kind, series] of Object.entries(hourly)) {
    if (!KIND_NAMES[kind] || series.length < 4) continue;
    const done = series.slice(0, -1);
    const last = done.at(-1);
    const base = median(done.slice(0, -1));
    const ratio = last / Math.max(base, 1);
    if (last >= 20 && ratio >= 3) {
      found.push({
        level: ratio >= 6 ? "alert" : "watch",
        title: `${KIND_NAMES[kind]} spiked in the last hour`,
        detail: `${last.toLocaleString("en")} against a usual ${Math.round(base).toLocaleString("en")} per hour (${ratio.toFixed(1)}×)`,
        score: ratio,
      });
    }
  }
  if (requests >= 50 && refused / requests >= 0.2) {
    const share = refused / requests;
    const [status, count] = Object.entries(reasons).sort((a, b) => b[1] - a[1])[0] ?? ["", 0];
    found.push({
      level: share >= 0.4 ? "alert" : "watch",
      title: `${Math.round(share * 100)}% of requests refused`,
      detail: `${refused.toLocaleString("en")} of ${requests.toLocaleString("en")} in 24 h` + (status ? `, mostly ${status} (${count.toLocaleString("en")})` : ""),
      score: share * 10,
    });
  }
  if (inboxes >= 3 && topInbox >= 200) {
    const avg = notes / inboxes;
    const ratio = topInbox / Math.max(avg, 1);
    if (ratio >= 10) {
      found.push({
        level: ratio >= 30 ? "alert" : "watch",
        title: "One inbox gets far more notes than the rest",
        detail: `${topInbox.toLocaleString("en")} notes in 24 h, ${Math.round(ratio)}× the average inbox`,
        score: ratio / 3,
      });
    }
  }
  const usual = median(newBefore);
  if (newToday >= 10 && newToday / Math.max(usual, 1) >= 3) {
    const ratio = newToday / Math.max(usual, 1);
    found.push({
      level: ratio >= 6 ? "alert" : "watch",
      title: "Many new inboxes today",
      detail: `${newToday.toLocaleString("en")} against a usual ${Math.round(usual).toLocaleString("en")} per day`,
      score: ratio,
    });
  }
  return found.sort((a, b) => b.score - a.score);
}

/**
 * Countries that look odd, as findings like findSpikes'. Each row: { country, name, holms (today), conns (today),
 * refused (7 days), requests (7 days), topReason }. Only countries already shown (above the floor) come in here.
 * - Many connections per Holm: one Holm reconnecting in a loop, or something posing as many.
 * - Many refused requests: clients that aren't Holm, or that the limits keep stopping.
 */
export function suspiciousCountries(rows) {
  const found = [];
  for (const r of rows) {
    if (r.holms >= 1 && r.conns >= 20) {
      const per = r.conns / r.holms;
      if (per >= 10) {
        found.push({
          level: per >= 30 ? "alert" : "watch",
          title: `Many reconnects from ${r.name}`,
          detail: `${r.conns.toLocaleString("en")} connections from ${r.holms.toLocaleString("en")} Holm${r.holms === 1 ? "" : "s"} today (${Math.round(per)} each, usual is under 5)`,
          score: per / 3,
        });
      }
    }
    if (r.refused >= 20 && r.refused / Math.max(r.requests, 1) >= 0.3) {
      const share = r.refused / Math.max(r.requests, 1);
      found.push({
        level: share >= 0.6 ? "alert" : "watch",
        title: `Many refused requests from ${r.name}`,
        detail: `${r.refused.toLocaleString("en")} of ${r.requests.toLocaleString("en")} in 7 days` + (r.topReason ? `, mostly ${r.topReason}` : ""),
        score: share * 10,
      });
    }
  }
  return found;
}
