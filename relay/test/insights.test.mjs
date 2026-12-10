// The admin page's privacy floor and spike finder (src/insights.js).
import { test } from "node:test";
import assert from "node:assert/strict";
import { countriesAboveFloor, findSpikes, flowsAboveFloor, historyBuckets } from "../src/insights.js";

test("Watch's past: buckets by country, small countries in Other, connections stand in before requests were counted", () => {
  const row = (t, country, o = {}) => ({ t, country, clean: 0, holm: 0, flag: 0, trap: 0, trapped: 0, opens: 0, ...o });
  const out = historyBuckets([
    row(20, "CH", { clean: 2, holm: 6, opens: 3 }), row(20, "LI", { clean: 1 }), row(20, "RU", { flag: 2, trap: 1, trapped: 4 }),
    row(10, "CH", { opens: 7 }), row(10, "XX", { opens: 9 }),
    row(30, "DE", {}),
  ]);
  assert.deepEqual(out, [
    { t: 10, holm: 0, old: true, countries: { CH: [7, 0, 0, 0], "~": [9, 0, 0, 0] } },
    { t: 20, holm: 6, countries: { CH: [8, 0, 0, 0], "~": [1, 0, 0, 0], RU: [0, 2, 1, 4] } },
  ], "oldest first; a step with nothing in it is left out; a flagged country keeps its name");
});

test("small countries and unknown places go to Other", () => {
  const out = countriesAboveFloor([{ country: "CH", n: 40 }, { country: "LI", n: 2 }, { country: "XX", n: 3 }, { country: "DE", n: 9 }]);
  assert.deepEqual(out, [{ country: "CH", n: 40 }, { country: "DE", n: 9 }, { country: "~", n: 5 }]);
});

test("a line shows only between shown countries and above the floor", () => {
  const shown = [{ country: "CH", n: 40 }, { country: "DE", n: 9 }, { country: "~", n: 5 }];
  const out = flowsAboveFloor([
    { from: "CH", to: "DE", n: 12 }, { from: "CH", to: "LI", n: 50 }, { from: "DE", to: "CH", n: 4 }, { from: "CH", to: "CH", n: 7 },
  ], shown);
  assert.deepEqual(out, [{ from: "CH", to: "DE", n: 12 }, { from: "CH", to: "CH", n: 7 }]);
});

test("a spike in the last full hour is found, a quiet day is not", () => {
  const quiet = Array(30).fill(10);
  assert.deepEqual(findSpikes({ hourly: { note: [...quiet, 12, 3] } }), []);
  const [spike] = findSpikes({ hourly: { note: [...quiet, 80, 3] } });
  assert.equal(spike.level, "alert");
  assert.match(spike.title, /Kept notes spiked/);
});

test("findings come most unusual first", () => {
  const out = findSpikes({
    hourly: { refused: [...Array(30).fill(5), 20, 0] },
    refused: 300, requests: 500, reasons: { "Rate limit": 250 },
    topInbox: 3000, inboxes: 50, notes: 5000,
  });
  assert.equal(out.length, 3);
  assert.ok(out[0].score >= out[1].score && out[1].score >= out[2].score);
  assert.match(out.map((f) => f.title).join("|"), /refused/);
});
