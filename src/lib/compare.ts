// Friends (Phase 9): me vs a friend, computed from two StatsData (mine from stats_data, theirs
// from friend_stats_data). Pure and tested (compare.test.ts). VNs are matched by VNDB ID.
import { breakdown, isFinished, topTags } from "./stats.ts";
import type { StatsData, StatsGame } from "./types";

export interface SharedVn {
  vnId: string;
  title: string;
  mine: StatsGame;
  theirs: StatsGame;
}

/** VNs on both lists (my library games with a VNDB ID vs their entries), by title. */
export function sharedVns(me: StatsData, them: StatsData): SharedVn[] {
  const theirs = new Map(them.games.filter((g) => g.vndbId).map((g) => [g.vndbId!, g]));
  return me.games
    .filter((g) => g.vndbId && theirs.has(g.vndbId))
    .map((g) => ({ vnId: g.vndbId!, title: g.title, mine: g, theirs: theirs.get(g.vndbId!)! }))
    .sort((a, b) => a.title.localeCompare(b.title));
}

/** Pearson correlation of two equally long series; null if either doesn't vary. */
export type CommonOrder = "diff" | "theirs" | "title";

/**
 * The "In common" table: rows where neither of us scored the VN are hidden unless
 * `showUnscored` (`hidden` counts them). "Biggest difference" puts VNs we both scored first,
 * largest gap first; then VNs only one of us scored, by title.
 */
export function commonRows(shared: SharedVn[], order: CommonOrder, showUnscored: boolean): { rows: SharedVn[]; hidden: number } {
  const unscored = (s: SharedVn) => s.mine.vote == null && s.theirs.vote == null;
  const visible = showUnscored ? shared : shared.filter((s) => !unscored(s));
  const both = (s: SharedVn) => s.mine.vote != null && s.theirs.vote != null;
  const gap = (s: SharedVn) => Math.abs(s.mine.vote! - s.theirs.vote!);
  const byTitle = (a: SharedVn, b: SharedVn) => a.title.localeCompare(b.title);
  const cmp: Record<CommonOrder, (a: SharedVn, b: SharedVn) => number> = {
    diff: (a, b) => Number(both(b)) - Number(both(a)) || (both(a) && both(b) ? gap(b) - gap(a) : 0) || byTitle(a, b),
    theirs: (a, b) => (b.theirs.vote ?? -1) - (a.theirs.vote ?? -1) || byTitle(a, b),
    title: byTitle,
  };
  return { rows: [...visible].sort(cmp[order]), hidden: shared.length - visible.length };
}

export function pearson(xs: number[], ys: number[]): number | null {
  const n = xs.length;
  if (n < 2 || ys.length !== n) return null;
  const mx = xs.reduce((a, b) => a + b, 0) / n;
  const my = ys.reduce((a, b) => a + b, 0) / n;
  let sxy = 0, sxx = 0, syy = 0;
  for (let i = 0; i < n; i++) {
    sxy += (xs[i] - mx) * (ys[i] - my);
    sxx += (xs[i] - mx) ** 2;
    syy += (ys[i] - my) ** 2;
  }
  return sxx === 0 || syy === 0 ? null : sxy / Math.sqrt(sxx * syy);
}

/** Shared VNs both of us scored before a taste match is shown. */
export const MIN_SHARED_SCORES = 5;

export type TasteMatch =
  | { ok: true; n: number; r: number; percent: number }
  | { ok: false; n: number; reason: "few" | "flat" };

/**
 * Taste match from the correlation of our scores on shared VNs: r = 1 → 100%, r = 0 (no
 * relation) → 50%, r = −1 (opposite tastes) → 0%. Needs MIN_SHARED_SCORES shared scored VNs,
 * and scores that vary on both sides.
 */
export function tasteMatch(shared: SharedVn[], min = MIN_SHARED_SCORES): TasteMatch {
  const pairs = shared.filter((s) => s.mine.vote != null && s.theirs.vote != null);
  if (pairs.length < min) return { ok: false, n: pairs.length, reason: "few" };
  const r = pearson(pairs.map((p) => p.mine.vote!), pairs.map((p) => p.theirs.vote!));
  if (r == null) return { ok: false, n: pairs.length, reason: "flat" };
  return { ok: true, n: pairs.length, r, percent: Math.round(((r + 1) / 2) * 100) };
}

/** Their score that counts as "rated highly" (×10, VNDB scale: 80 = 8.0). */
export const HIGH_SCORE = 80;

/**
 * VNs they scored at least `minVote` that aren't in my library at all (blacklisted ones
 * count as in the library), best first (their score, then VNDB rating, then title).
 */
export function recommendations(me: StatsData, them: StatsData, minVote = HIGH_SCORE, n = 30): StatsGame[] {
  const mine = new Set(me.games.map((g) => g.vndbId).filter(Boolean));
  return them.games
    .filter((g) => g.vndbId && !mine.has(g.vndbId) && (g.vote ?? 0) >= minVote)
    .sort((a, b) => (b.vote ?? 0) - (a.vote ?? 0) || (b.rating ?? 0) - (a.rating ?? 0) || a.title.localeCompare(b.title))
    .slice(0, n);
}

export interface Side {
  vns: number;
  finished: number;
  scored: number;
  avgScore: number | null;
  tags: { name: string; count: number }[];
  developers: { name: string; count: number }[];
}

/** One column of the side-by-side comparison. */
export function side(d: StatsData, maxSpoiler: number, n = 8): Side {
  const scores = d.games.filter((g) => g.vote != null).map((g) => g.vote! / 10);
  return {
    vns: d.games.length,
    finished: d.games.filter((g) => isFinished(g, d)).length,
    scored: scores.length,
    avgScore: scores.length ? scores.reduce((a, b) => a + b, 0) / scores.length : null,
    tags: topTags(d, "cont", maxSpoiler, n).top.map((b) => ({ name: b.label, count: b.count })),
    developers: breakdown(d, "developer").slice(0, n).map((b) => ({ name: b.label, count: b.count })),
  };
}
