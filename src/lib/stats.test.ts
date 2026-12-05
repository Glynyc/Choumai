// Run with `npm run test:ui`. Days are local; pin the zone so results don't depend on the machine.
process.env.TZ = "UTC";

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  backlog,
  breakdown,
  calendar,
  completion,
  manualByGame,
  favoriteStaff,
  monthGrid,
  overview,
  pace,
  playtimeByMonth,
  releaseYears,
  reviewYears,
  scoreDistribution,
  scoreVsVndb,
  sessionDays,
  streaks,
  topPlayed,
  topTags,
  withoutBlacklisted,
  yearReview,
} from "./stats.ts";
import type { StatsData, StatsGame } from "./types.ts";

function game(id: number, o: Partial<StatsGame> = {}): StatsGame {
  return {
    id, title: `G${id}`, vndbId: `v${id}`, cover: null, minAge: null, vote: null, started: null, finished: null, rating: null,
    lengthMinutes: null, released: null, olang: "ja", developers: [], labels: [], playtimeS: 0, playCount: 0, installCount: 0,
    dateAdded: "2025-01-01T00:00:00Z", ...o,
  };
}

const H = 3600;
const data: StatsData = {
  now: "2025-03-10T12:00:00Z",
  labelIds: { Finished: 2, Dropped: 4, Playing: 1 },
  games: [
    game(1, { vote: 85, rating: 70, started: "2025-01-01", finished: "2025-01-21", labels: ["Finished"], playtimeS: 12 * H, playCount: 3,
      lengthMinutes: 600, released: "2019-07-11", developers: ["Studio K"], installCount: 1 }),
    game(2, { vote: 60, rating: 80, labels: ["Dropped"], playtimeS: 2 * H, lengthMinutes: 3000, released: "2021", developers: ["Studio K"] }),
    game(3, { vote: 100, rating: 75, finished: "2024-12-30", playtimeS: 30 * H, lengthMinutes: 2400, released: "2019-01-01", developers: ["Other"] }),
    game(4, { labels: ["Playing"], lengthMinutes: 1200, released: "TBA" }),
    game(5, { vote: 72, labels: ["Wishlist"], lengthMinutes: 300 }),
  ],
  sessions: [
    { gameId: 1, start: "2025-03-08T23:00:00Z", durationS: 2 * H }, // splits over midnight
    { gameId: 1, start: "2025-03-09T20:00:00Z", durationS: H },
    { gameId: 3, start: "2025-03-10T08:00:00Z", durationS: H },
    { gameId: 3, start: "2025-01-02T10:00:00Z", durationS: 4 * H },
    { gameId: 2, start: "2024-12-30T10:00:00Z", durationS: H },
  ],
  releases: [
    { releaseId: "r1", title: "G1 EN", status: 2, store: "demostore", storeLabel: "Demo Store", languages: ["en"], platforms: ["win"], gameIds: [1] },
    { releaseId: "r2", title: "G3 JA", status: 1, store: null, storeLabel: null, languages: ["ja", "en"], platforms: ["win", "lin"], gameIds: [3] },
    { releaseId: "r3", title: "G2 old", status: 4, store: "demostore", storeLabel: null, languages: ["en"], platforms: ["win"], gameIds: [2] },
  ],
  tags: [
    { gameId: 1, name: "Drama", category: "cont", spoiler: 0, rating: 2.5 },
    { gameId: 2, name: "Drama", category: "cont", spoiler: 0, rating: 2.0 },
    { gameId: 3, name: "Twist", category: "cont", spoiler: 2, rating: 2.0 },
    { gameId: 3, name: "Romance", category: "cont", spoiler: 0, rating: 2.0 },
    { gameId: 1, name: "Sexual Content", category: "ero", spoiler: 0, rating: 2.0 },
  ],
  staff: [
    { gameId: 1, staffId: "s1", name: "Writer W", role: "scenario" },
    { gameId: 3, staffId: "s1", name: "Writer W", role: "scenario" },
    { gameId: 2, staffId: "s2", name: "Solo S", role: "scenario" },
    { gameId: 1, staffId: "s3", name: "Artist A", role: "art" },
    { gameId: 1, staffId: "s3", name: "Artist A", role: "chardesign" },
    { gameId: 2, staffId: "s3", name: "Artist A", role: "art" },
  ],
};

test("sessions split at local midnight", () => {
  assert.deepEqual(sessionDays("2025-03-08T23:00:00Z", 2 * H), [
    { day: "2025-03-08", seconds: H },
    { day: "2025-03-09", seconds: H },
  ]);
});

test("overview and score distribution", () => {
  const o = overview(data);
  assert.equal(o.games, 5);
  assert.equal(o.installed, 1);
  assert.deepEqual(o.releasesByStatus, { 0: 0, 1: 1, 2: 1, 3: 0, 4: 1 });
  assert.equal(o.playtimeS, 44 * H);
  assert.equal(o.finished, 2, "Finished label or a finish date");
  assert.equal(o.scored, 4);
  assert.equal(o.avgScore, (8.5 + 6 + 10 + 7.2) / 4);
  const dist = scoreDistribution(data);
  assert.deepEqual(dist.scores.map((b) => b.count), [0, 0, 0, 0, 0, 1, 1, 1, 0, 1], "unscored isn't a bar");
  assert.deepEqual(dist.unscored.gameIds, [4]);
  assert.deepEqual(dist.scores[9].gameIds, [3], "10.0 lands in 10");
});

test("tags: top by game count, spoilers hidden, Other", () => {
  const t = topTags(data, "cont", 0, 1);
  assert.deepEqual(t.top.map((b) => [b.label, b.count]), [["Drama", 2]]);
  assert.deepEqual(t.other, { tags: 1, uses: 1 }, "Romance; the spoiler tag doesn't count");
  assert.equal(t.games, 3, "distinct games with a content tag, not tag uses");
  assert.equal(topTags(data, "cont", 2).top.length, 3);
  assert.equal(topTags(data, "ero", 0).top[0].label, "Sexual Content");
});

test("playtime per month fills gaps up to now; top played", () => {
  const m = playtimeByMonth(data);
  assert.deepEqual(m.map((x) => x.month), ["2024-12", "2025-01", "2025-02", "2025-03"]);
  assert.deepEqual(m.map((x) => x.seconds / H), [1, 4, 0, 4]);
  assert.deepEqual(topPlayed(data, 2).map((g) => g.id), [3, 1]);
});

test("manual sessions count everywhere and are reported apart (0.3.0)", () => {
  const withManual: StatsData = {
    ...data,
    sessions: [...data.sessions, { gameId: 3, start: "2025-03-09T10:00:00Z", durationS: 2 * H, manual: true }],
  };
  assert.equal(overview(withManual).manualPlaytimeS, 2 * H);
  assert.equal(overview(data).manualPlaytimeS, 0);
  assert.deepEqual(manualByGame(withManual), new Map([[3, 2 * H]]));
  const march = playtimeByMonth(withManual).at(-1)!;
  assert.deepEqual([march.month, march.seconds / H, march.manualSeconds / H], ["2025-03", 6, 2]);
  assert.deepEqual(calendar(withManual).get("2025-03-09")?.played, [
    { gameId: 1, seconds: 2 * H, manualSeconds: 0 },
    { gameId: 3, seconds: 2 * H, manualSeconds: 2 * H },
  ]);
  // A manual day keeps the streak going like a tracked one.
  assert.equal(streaks(withManual, "2025-03-10").current, streaks(data, "2025-03-10").current);
});

test("collection breakdowns count owned releases, developers count games", () => {
  assert.deepEqual(breakdown(data, "store").map((b) => [b.label, b.count]), [["Demo Store", 1], ["Not set", 1]], "readable names; Deleted isn't owned");
  assert.deepEqual(breakdown(data, "language").map((b) => [b.label, b.count, b.gameIds]), [["en", 2, [1, 3]], ["ja", 1, [3]]]);
  assert.deepEqual(breakdown(data, "platform")[0], { key: "win", label: "win", count: 2, gameIds: [1, 3] });
  assert.deepEqual(breakdown(data, "developer").map((b) => [b.label, b.count]), [["Studio K", 2], ["Other", 1]]);
});

test("calendar days, month grid and streaks", () => {
  const cal = calendar(data);
  assert.deepEqual(cal.get("2025-01-01")?.started, [1]);
  assert.deepEqual(cal.get("2025-01-21")?.finished, [1]);
  assert.deepEqual(cal.get("2025-03-09")?.played, [{ gameId: 1, seconds: 2 * H, manualSeconds: 0 }]);
  const grid = monthGrid(2025, 3); // March 2025 starts on a Saturday
  assert.deepEqual(grid[0], [null, null, null, null, null, "2025-03-01", "2025-03-02"]);
  assert.equal(grid.flat().filter(Boolean).length, 31);
  assert.deepEqual(streaks(data, "2025-03-10"), { current: 3, longest: 3, longestEnd: "2025-03-10" });
  assert.equal(streaks(data, "2025-03-11").current, 3, "today not played yet: the streak still counts to yesterday");
  assert.equal(streaks(data, "2025-03-12").current, 0);
});

test("backlog, completion, score vs VNDB, pace", () => {
  const b = backlog(data, "2025-03-10");
  assert.deepEqual([b.games, b.withLength, b.minutes], [2, 2, 1500], "G4 and G5: not finished or dropped");
  assert.equal(b.weeklyS, (3 + 1 + 4 + 1) * H / 12, "last 84 days: 17 Dec – 10 Mar, so 30 Dec counts");
  assert.equal(b.weeks, (1500 * 60) / b.weeklyS);
  const c = completion(data);
  assert.deepEqual(c, { started: 4, finished: 2, dropped: 1, avgDays: 20 });
  const s = scoreVsVndb(data);
  assert.deepEqual(s.above.map((x) => [x.game.id, x.diff]), [[3, 2.5], [1, 1.5]]);
  assert.deepEqual(s.below.map((x) => [x.game.id, x.diff]), [[2, -2]]);
  const p = pace(data);
  assert.deepEqual(p.games.map((x) => [x.game.id, x.ratio]), [[3, 0.75], [1, 1.2]]);
  assert.equal(p.overall, (12 * 60 + 30 * 60) / 3000);
});

test("favorite staff need two scored VNs; release years; year in review", () => {
  const f = favoriteStaff(data);
  assert.deepEqual(f.writers.map((x) => [x.name, x.avg, x.count]), [["Writer W", 9.25, 2]]);
  assert.deepEqual(f.artists.map((x) => [x.name, x.count]), [["Artist A", 2]], "art + chardesign on one game count once");
  assert.deepEqual(f.developers.map((x) => x.name), ["Studio K"]);
  assert.deepEqual(releaseYears(data).map((b) => [b.label, b.count]), [["2019", 2], ["2021", 1], ["Unknown", 2]]);
  assert.deepEqual(reviewYears(data), [2025, 2024]);
  const y = yearReview(data, 2025, 0, false);
  assert.deepEqual(y.finished.map((g) => g.id), [1]);
  assert.equal(y.playedS, 8 * H);
  assert.equal(y.played, 2);
  assert.equal(y.highest?.id, 1);
  assert.deepEqual(y.topTags.map((t) => t.name), ["Drama", "Romance"], "content tags only, no spoilers");
  assert.deepEqual(y.topSexualTags, [], "hidden by the setting");
  assert.deepEqual(yearReview(data, 2025, 0, true).topSexualTags.map((t) => t.name), ["Sexual Content"], "kept apart when shown");
  assert.equal(yearReview(data, 2024, 0, false).first?.id, 3);
});

test("blacklisted games leave every statistic", () => {
  const d: StatsData = {
    ...data,
    labelIds: { ...data.labelIds, Blacklist: 6 },
    games: data.games.map((g) => (g.id === 3 ? { ...g, labels: ["Blacklist"] } : g)),
  };
  const v = withoutBlacklisted(d);
  assert.deepEqual(v.games.map((g) => g.id), [1, 2, 4, 5]);
  assert.ok(v.sessions.every((s) => s.gameId !== 3) && v.tags.every((t) => t.gameId !== 3));
  assert.deepEqual(v.releases.map((r) => r.releaseId), ["r1", "r3"], "a release only of the blacklisted game goes");
  assert.equal(overview(v).playtimeS, 14 * H);
  assert.equal(withoutBlacklisted(data), data, "nothing blacklisted: unchanged");
});
