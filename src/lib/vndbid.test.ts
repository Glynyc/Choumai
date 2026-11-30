// Run with `npm run test:ui`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseAddInput, parseVnId } from "./vndbid.ts";

test("VN IDs and vndb.org links parse; titles don't", () => {
  assert.equal(parseVnId("v17"), "v17");
  assert.equal(parseVnId(" V0017 "), "v17");
  assert.equal(parseVnId("https://vndb.org/v2002"), "v2002");
  assert.equal(parseVnId("https://vndb.org/v2002/chars#x"), "v2002");
  assert.equal(parseVnId("vndb.org/v5?x=1"), "v5");
  assert.equal(parseVnId("https://vndb.org/r123"), null);
  assert.equal(parseVnId("v0"), null);
  assert.equal(parseVnId("Ever17"), null);
  assert.equal(parseVnId("v17 extra"), null);
});

test("one line searches, several lines are a list of IDs", () => {
  assert.deepEqual(parseAddInput("  \n "), { kind: "empty" });
  assert.deepEqual(parseAddInput("Muv-Luv\n"), {
    kind: "search",
    query: "Muv-Luv",
  });
  assert.deepEqual(parseAddInput("v17"), { kind: "search", query: "v17" });
  assert.deepEqual(
    parseAddInput("v17\nhttps://vndb.org/v2002\n\nv17\nnot an id"),
    {
      kind: "ids",
      ids: ["v17", "v2002"],
      invalid: ["not an id"],
    },
  );
});
