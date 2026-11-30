import { test } from "node:test";
import assert from "node:assert/strict";
import { cardsPerRow, dropIndex, moveItem, routeProgress, sameOrder } from "./routes.ts";

test("route progress text, singular, complete, none", () => {
  assert.equal(routeProgress(0, 0), null);
  assert.deepEqual(routeProgress(2, 5), { text: "2/5 routes", complete: false });
  assert.deepEqual(routeProgress(1, 1), { text: "1/1 route", complete: true });
  assert.deepEqual(routeProgress(5, 5), { text: "5/5 routes", complete: true });
});

test("moveItem moves up, down, clamps, ignores bad sources", () => {
  const a = ["a", "b", "c", "d"];
  assert.deepEqual(moveItem(a, 0, 2), ["b", "c", "a", "d"]);
  assert.deepEqual(moveItem(a, 3, 0), ["d", "a", "b", "c"]);
  assert.deepEqual(moveItem(a, 1, 99), ["a", "c", "d", "b"]);
  assert.deepEqual(moveItem(a, 1, -5), ["b", "a", "c", "d"]);
  assert.deepEqual(moveItem(a, 7, 0), a);
  assert.deepEqual(a, ["a", "b", "c", "d"], "input untouched");
});

test("dropIndex counts the row middles above the pointer", () => {
  const mids = [10, 30, 50];
  assert.equal(dropIndex(mids, 0), 0);
  assert.equal(dropIndex(mids, 11), 1);
  assert.equal(dropIndex(mids, 49), 2);
  assert.equal(dropIndex(mids, 500), 3);
  assert.equal(dropIndex([], 5), 0);
});

test("sameOrder", () => {
  assert.ok(sameOrder([1, 2], [1, 2]));
  assert.ok(!sameOrder([1, 2], [2, 1]));
  assert.ok(!sameOrder([1], [1, 2]));
});

test("cardsPerRow fits cards with gaps, within 1…max", () => {
  assert.equal(cardsPerRow(1000, 280, 16, 8), 3);
  assert.equal(cardsPerRow(280, 280, 16, 8), 1);
  assert.equal(cardsPerRow(100, 280, 16, 8), 1);
  assert.equal(cardsPerRow(5000, 280, 16, 8), 8);
  assert.equal(cardsPerRow(0, 280, 16, 8), 1);
});
