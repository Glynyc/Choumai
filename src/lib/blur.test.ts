// Run with `npm run test:ui`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { coverBlur, shouldBlur } from "./blur.ts";

const off = { enabled: false, threshold: 1, adultCovers: false };

test("image rating blur uses the threshold", () => {
  assert.equal(shouldBlur({ sexual: 1.2 }, { enabled: true, threshold: 1 }), true);
  assert.equal(shouldBlur({ sexual: 0.4 }, { enabled: true, threshold: 0.5 }), false);
  assert.equal(shouldBlur({ sexual: 2 }, { enabled: false, threshold: 0.5 }), false);
  assert.equal(shouldBlur(null, { enabled: true, threshold: 0 }), false);
});

test("18+ covers blur independently of the image rating", () => {
  const safeCover = { sexual: 0 };
  assert.equal(coverBlur(safeCover, 18, off), null);
  assert.equal(coverBlur(safeCover, 18, { ...off, adultCovers: true }), "18+");
  assert.equal(coverBlur(safeCover, 17, { ...off, adultCovers: true }), null);
  assert.equal(coverBlur(safeCover, null, { ...off, adultCovers: true }), null, "unknown age: not blurred");
  assert.equal(coverBlur({ sexual: 2 }, 0, { ...off, enabled: true }), "nsfw");
  assert.equal(coverBlur(null, 18, { ...off, adultCovers: true }), null, "no real image: nothing to blur");
});
