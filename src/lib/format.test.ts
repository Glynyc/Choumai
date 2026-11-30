import { test } from "node:test";
import assert from "node:assert/strict";
import { platformName, shortList } from "./format.ts";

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
