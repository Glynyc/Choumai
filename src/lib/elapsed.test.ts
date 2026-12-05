import { test } from "node:test";
import assert from "node:assert/strict";
import { runningElapsed } from "./elapsed.ts";

test("counts on from the last report", () => {
  assert.equal(runningElapsed(0, 1_000, 1_000), 0);
  assert.equal(runningElapsed(0, 1_000, 61_500), 60);
  assert.equal(runningElapsed(120, 1_000, 31_000), 150);
});

test("a report after a sleep replaces the counted night", () => {
  const received = 1_000;
  const nightLater = received + 8 * 3600_000;
  // Before the tracker's report arrives the UI's own clock includes the night…
  assert.equal(runningElapsed(60, received, nightLater), 60 + 8 * 3600);
  // …and the report (played time unchanged by the sleep) corrects it.
  assert.equal(runningElapsed(60, nightLater, nightLater + 2_000), 62);
});

test("never negative, also if the clock went back", () => {
  assert.equal(runningElapsed(30, 10_000, 5_000), 30);
  assert.equal(runningElapsed(-5, 0, 0), 0);
});
