// Run with `npm run test:ui` (Node's test runner, TypeScript types stripped).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  chipOptions,
  facetChips,
  filterReleases,
  groupByLanguage,
  installLabel,
  isOwned,
  storeOptions,
  unlinkedInstalls,
} from "./releases.ts";
import type { Install, Ownership, ReleaseInfo } from "./types.ts";

function rel(id: string, langs: string[], platforms: string[], status: Ownership["status"] | undefined = undefined): ReleaseInfo {
  return {
    id, title: id, alttitle: null, released: null, minage: null, patch: false, freeware: false, official: true,
    uncensored: null, hasEro: false, rtype: "complete", producers: [], extlinks: [], pkgfront: null,
    languages: langs.map((lang, i) => ({ lang, title: null, mtl: false, main: i === 0 })),
    platforms, installIds: [], appliedTo: [],
    ownership: status === undefined ? null : { status, obtainedFromStore: null, obtainedFromUrl: null, notes: "", drm: null, drmNote: "" },
  };
}

const releases = [
  rel("r1", ["ja"], ["win"]),
  rel("r2", ["en"], ["win"], 2),
  rel("r3", ["ja", "en", "zh-Hans"], ["swi"], 1),
  rel("r4", ["ru"], ["win"], 4),
  rel("r5", ["ru"], ["lin"], null),
];

test("multi-language releases appear in every language group", () => {
  const g = groupByLanguage(releases, ["en", "ja"]);
  const ids = (lang: string) => g.find((x) => x.lang === lang)!.releases.map((r) => r.id);
  assert.deepEqual(ids("en"), ["r2", "r3"]);
  assert.deepEqual(ids("ja"), ["r1", "r3"]);
  assert.deepEqual(ids("zh-Hans"), ["r3"]);
});

test("my languages come first, in order, and start expanded", () => {
  const g = groupByLanguage(releases, ["en", "ja"]);
  assert.deepEqual(g.map((x) => x.lang), ["en", "ja", "ru", "zh-Hans"]);
  assert.deepEqual(g.map((x) => x.mine), [true, true, false, false]);
});

test("language chips restrict which groups show", () => {
  assert.deepEqual(groupByLanguage(releases, ["en"], ["ru"]).map((x) => x.lang), ["ru"]);
});

test("Owned only means Obtained, Pending or On loan", () => {
  assert.equal(isOwned({ status: 2 } as Ownership), true);
  assert.equal(isOwned({ status: 1 } as Ownership), true);
  assert.equal(isOwned({ status: 3 } as Ownership), true);
  for (const s of [0, 4, null] as const) assert.equal(isOwned({ status: s } as Ownership), false);
  assert.equal(isOwned(null), false);
  const owned = filterReleases(releases, { ownedOnly: true, languages: [], platforms: [] });
  assert.deepEqual(owned.map((r) => r.id), ["r2", "r3"]);
});

test("language and platform filters combine", () => {
  const f = filterReleases(releases, { ownedOnly: false, languages: ["en", "ru"], platforms: ["win"] });
  assert.deepEqual(f.map((r) => r.id), ["r2", "r4"]);
  assert.deepEqual(chipOptions(releases).platforms, ["win", "lin", "swi"]);
});

test("store options come from shop extlinks, deduplicated", () => {
  const opts = storeOptions([
    { url: "https://jastusa.com/x", label: "JAST USA", name: "jastusa" },
    { url: "https://example.com", label: "Official website", name: "website" },
    { url: "https://store.steampowered.com/app/1", label: "Steam", name: "steam" },
    { url: "https://store.steampowered.com/app/2", label: "Steam", name: "steam" },
    { url: "https://en.wikipedia.org/x", label: "Wikipedia", name: "wikipedia" },
  ]);
  assert.deepEqual(opts.map((o) => o.value), ["jastusa", "steam"]);
  assert.equal(opts[0].label, "JAST USA");
  // A saved free-text store stays selectable.
  assert.deepEqual(storeOptions([], "Local shop").map((o) => o.value), ["Local shop"]);
});

test("selector label includes applied patches", () => {
  const i = { name: "English 1st Offence", patches: [{ id: "r9", title: "18+ patch" }] };
  assert.equal(installLabel(i), "English 1st Offence + 18+ patch");
  assert.equal(installLabel({ name: "Plain", patches: [] }), "Plain");
});

test("unlinked installs are active installs without a release", () => {
  const base = { archived: false, releaseId: null } as Install;
  const list = [
    { ...base, id: 1 },
    { ...base, id: 2, releaseId: "r1" },
    { ...base, id: 3, archived: true },
  ] as Install[];
  assert.deepEqual(unlinkedInstalls(list).map((i) => i.id), [1]);
});

test("chips only offer values present in this VN's releases under the other filters", () => {
  const none = { ownedOnly: false, languages: [], platforms: [] };
  assert.deepEqual(facetChips(releases, none).languages.sort(), ["en", "ja", "ru", "zh-Hans"]);
  // Owned only: r2 (en, win) and r3 (ja/en/zh-Hans, swi) remain.
  const owned = facetChips(releases, { ...none, ownedOnly: true });
  assert.deepEqual(owned.languages.sort(), ["en", "ja", "zh-Hans"]);
  assert.deepEqual(owned.platforms.sort(), ["swi", "win"]);
  // Picking Linux narrows languages to Russian; the picked platform stays selectable.
  const lin = facetChips(releases, { ...none, platforms: ["lin"] });
  assert.deepEqual(lin.languages, ["ru"]);
  assert.ok(lin.platforms.includes("lin"));
  // A selected chip that no longer matches anything stays visible so it can be cleared.
  assert.ok(facetChips(releases, { ownedOnly: true, languages: ["ru"], platforms: [] }).languages.includes("ru"));
});
