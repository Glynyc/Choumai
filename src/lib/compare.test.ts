// Run with `npm run test:ui`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { commonRows, pearson, recommendations, sharedVns, side, tasteMatch } from "./compare.ts";
import type { StatsData, StatsGame } from "./types.ts";

function game(id: number, vn: string | null, vote: number | null, o: Partial<StatsGame> = {}): StatsGame {
  return {
    id, title: `T${id}`, vndbId: vn, cover: null, minAge: null, vote, started: null, finished: null, rating: null,
    lengthMinutes: null, released: null, olang: null, developers: [], labels: [], playtimeS: 0, playCount: 0,
    installCount: 0, dateAdded: "2025-01-01T00:00:00Z", ...o,
  };
}

function data(games: StatsGame[], o: Partial<StatsData> = {}): StatsData {
  return { games, sessions: [], releases: [], tags: [], staff: [], labelIds: { Finished: 2 }, now: "2026-01-01T00:00:00Z", ...o };
}

test("pearson: perfect, opposite, none, flat", () => {
  assert.equal(pearson([1, 2, 3], [2, 4, 6]), 1);
  assert.equal(pearson([1, 2, 3], [3, 2, 1]), -1);
  assert.equal(pearson([1, 2, 3, 4], [1, 3, 3, 1]), 0);
  assert.equal(pearson([5, 5, 5], [1, 2, 3]), null);
  assert.equal(pearson([1], [1]), null);
});

test("shared VNs are matched by VNDB ID, unmatched local games never match", () => {
  const me = data([game(1, "v1", 80), game(2, "v2", null), game(3, null, 90)]);
  const them = data([game(10, "v2", 70), game(11, "v1", 60), game(12, "v9", 90)]);
  const s = sharedVns(me, them);
  assert.deepEqual(s.map((x) => [x.vnId, x.mine.id, x.theirs.id]), [["v1", 1, 11], ["v2", 2, 10]]);
});

test("taste match needs enough shared scores that vary", () => {
  const mk = (pairs: [number | null, number | null][]) =>
    sharedVns(data(pairs.map(([m], i) => game(i + 1, `v${i}`, m))), data(pairs.map(([, t], i) => game(i + 100, `v${i}`, t))));
  const few = tasteMatch(mk([[80, 80], [70, 60], [null, 90], [90, 85]]));
  assert.deepEqual(few, { ok: false, n: 3, reason: "few" }, "an unscored side doesn't count");
  const same = tasteMatch(mk([[50, 40], [60, 50], [70, 60], [80, 70], [90, 80]]));
  assert.deepEqual(same, { ok: true, n: 5, r: 1, percent: 100 });
  const opposite = tasteMatch(mk([[50, 90], [60, 80], [70, 70], [80, 60], [90, 50]]));
  assert.equal(opposite.ok && opposite.percent, 0);
  const flat = tasteMatch(mk([[70, 50], [70, 60], [70, 70], [70, 80], [70, 90]]));
  assert.deepEqual(flat, { ok: false, n: 5, reason: "flat" });
});

test("recommendations: highly rated by them and not in my library at all, best first", () => {
  const me = data([game(1, "v1", null), game(2, "v6", null, { labels: ["Blacklist"] })]);
  const them = data([
    game(10, "v1", 95), // already mine
    game(11, "v2", 80, { rating: 70 }),
    game(12, "v3", 90),
    game(13, "v4", 79), // below 8
    game(14, "v5", null),
    game(15, "v6", 100), // blacklisted by me: still in my library
    game(16, "v7", 80, { rating: 85 }),
  ]);
  assert.deepEqual(recommendations(me, them).map((g) => g.vndbId), ["v3", "v7", "v2"]);
  assert.deepEqual(recommendations(me, them, 90).map((g) => g.vndbId), ["v3"]);
});

test("side: counts, average, top content tags and developers", () => {
  const d = data(
    [game(1, "v1", 80, { labels: ["Finished"], developers: ["A"] }), game(2, "v2", 60, { finished: "2025-02-01", developers: ["A", "B"] }), game(3, "v3", null)],
    { tags: [{ gameId: 1, name: "Drama", category: "cont", spoiler: 0, rating: 2 }, { gameId: 2, name: "Drama", category: "cont", spoiler: 0, rating: 2 }, { gameId: 2, name: "Twist", category: "cont", spoiler: 2, rating: 2 }] },
  );
  const s = side(d, 0);
  assert.deepEqual([s.vns, s.finished, s.scored, s.avgScore], [3, 2, 2, 7]);
  assert.deepEqual(s.tags, [{ name: "Drama", count: 2 }], "spoiler tags left out");
  assert.deepEqual(s.developers, [{ name: "A", count: 2 }, { name: "B", count: 1 }]);
});

test("in common: unscored-by-both hidden by default, biggest difference only among VNs both scored", () => {
  const me = data([
    game(1, "v1", 80, { title: "Close" }),
    game(2, "v2", 90, { title: "Far" }),
    game(3, "v3", null, { title: "Only theirs" }),
    game(4, "v4", null, { title: "Nobody" }),
    game(5, "v5", 70, { title: "Only mine" }),
  ]);
  const them = data([game(11, "v1", 70), game(12, "v2", 40), game(13, "v3", 100), game(14, "v4", null), game(15, "v5", null)]);
  const shared = sharedVns(me, them);
  const titles = (r: { rows: { title: string }[] }) => r.rows.map((x) => x.title);

  const d = commonRows(shared, "diff", false);
  assert.equal(d.hidden, 1);
  // Both scored first (gap 5.0 before 1.0), even though "Only theirs" has a 10; then the rest by title.
  assert.deepEqual(titles(d), ["Far", "Close", "Only mine", "Only theirs"]);
  const all = commonRows(shared, "diff", true);
  assert.equal(all.hidden, 0);
  assert.deepEqual(titles(all), ["Far", "Close", "Nobody", "Only mine", "Only theirs"]);
  assert.deepEqual(titles(commonRows(shared, "theirs", false)), ["Only theirs", "Close", "Far", "Only mine"]);
  assert.deepEqual(titles(commonRows(shared, "title", false)), ["Close", "Far", "Only mine", "Only theirs"]);
});
