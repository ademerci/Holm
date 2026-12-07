// The admin page's privacy floor and spike finder (src/insights.js).
import { test } from "node:test";
import assert from "node:assert/strict";
import { countriesAboveFloor, findSpikes, flowsAboveFloor } from "../src/insights.js";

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

test("a country with many reconnects per Holm or many refusals is flagged", async () => {
  const { suspiciousCountries } = await import("../src/insights.js");
  const calm = { country: "CH", name: "Switzerland", holms: 20, conns: 50, refused: 2, requests: 300, topReason: null };
  const loop = { country: "RU", name: "Russia", holms: 2, conns: 62, refused: 0, requests: 62, topReason: null };
  const bots = { country: "XY", name: "Somewhere", holms: 1, conns: 3, refused: 80, requests: 90, topReason: "Not a Holm client" };
  assert.deepEqual(suspiciousCountries([calm]), []);
  const out = suspiciousCountries([calm, loop, bots]);
  assert.equal(out.length, 2);
  assert.match(out.find((f) => f.title.includes("Russia")).detail, /31 each/);
  assert.equal(out.find((f) => f.title.includes("Somewhere")).level, "alert");
});
