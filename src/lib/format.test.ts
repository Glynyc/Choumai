import { test } from "node:test";
import assert from "node:assert/strict";
import { formatHoursShort, formatMonthShort, platformName, shortList } from "./format.ts";

test("shortList keeps short lists whole and cuts long ones with +N", () => {
  assert.deepEqual(shortList([]), { text: "", title: "" });
  assert.deepEqual(shortList(["Windows", "Linux", "Mac"]), { text: "Windows, Linux, Mac", title: "" });
  assert.deepEqual(shortList(["Windows", "Linux", "Mac", "Switch", "Android"]), {
    text: "Windows, Linux, Mac +2",
    title: "Windows, Linux, Mac, Switch, Android",
  });
  assert.deepEqual(shortList(["a", "b"], 1), { text: "a +1", title: "a, b" });
});

test("platformName falls back to Unknown platform and to the code", () => {
  assert.equal(platformName(null), "Unknown platform");
  assert.equal(platformName("win"), "Windows");
  assert.equal(platformName("zzz"), "zzz");
});

test("month chart values and their manual note round the same way", () => {
  assert.equal(formatHoursShort(0), "0");
  assert.equal(formatHoursShort(25 * 60), "25m");
  // 6h 4m total, all of it manual: both read "6h" (it once said "6h · incl. 6h 4m manual").
  assert.equal(formatHoursShort(6 * 3600 + 4 * 60), "6h");
  assert.equal(formatHoursShort(5 * 3600 + 40 * 60), "6h");
});

test("month labels carry an apostrophe year, never a day-like number", () => {
  const l = formatMonthShort("2026-12");
  assert.match(l, / '26$/);
  assert.doesNotMatch(l, / 26$/);
  assert.match(formatMonthShort("2005-01"), / '05$/);
});
