// My Stats (Phase 8): every statistic, computed locally from `StatsData` (one backend read).
// Pure functions, tested in stats.test.ts. Days are local-time days (the viewer's time zone).

import type { StatsData, StatsGame } from "./types";

// ── Labels and states ────────────────────────────────────────────────────────

const PLAYING = 1;
const FINISHED = 2;
const DROPPED = 4;

function hasLabel(g: StatsGame, d: StatsData, vndbId: number, name: string): boolean {
  return g.labels.some((l) => d.labelIds[l] === vndbId || l.toLowerCase() === name);
}

/** Finished: the Finished label (VNDB label 2, or a local label of that name) or a finish date. */
export const isFinished = (g: StatsGame, d: StatsData) => hasLabel(g, d, FINISHED, "finished") || !!g.finished;
export const isDropped = (g: StatsGame, d: StatsData) => hasLabel(g, d, DROPPED, "dropped");
/** Started: a start date, the Playing label, any playtime, or finished. */
export const isStarted = (g: StatsGame, d: StatsData) =>
  !!g.started || g.playtimeS > 0 || hasLabel(g, d, PLAYING, "playing") || isFinished(g, d);

const BLACKLIST = 6;
export const isBlacklisted = (g: StatsGame, d: StatsData) => hasLabel(g, d, BLACKLIST, "blacklist");

/** The data without blacklisted games (and their sessions, tags, staff; releases only theirs dropped). */
export function withoutBlacklisted(d: StatsData): StatsData {
  const out = new Set(d.games.filter((g) => isBlacklisted(g, d)).map((g) => g.id));
  if (!out.size) return d;
  return {
    ...d,
    games: d.games.filter((g) => !out.has(g.id)),
    sessions: d.sessions.filter((s) => !out.has(s.gameId)),
    tags: d.tags.filter((t) => !out.has(t.gameId)),
    staff: d.staff.filter((s) => !out.has(s.gameId)),
    releases: d.releases
      .map((r) => ({ ...r, gameIds: r.gameIds.filter((id) => !out.has(id)) }))
      .filter((r, i) => r.gameIds.length > 0 || d.releases[i].gameIds.length === 0),
  };
}

const OWNED = [1, 2, 3];

// ── Days ─────────────────────────────────────────────────────────────────────

const pad = (n: number) => String(n).padStart(2, "0");

/** Local day key, "YYYY-MM-DD". */
export function dayKey(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function monthKey(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}`;
}

/** "YYYY-MM-DD" → local midnight. */
export function parseDay(key: string): Date {
  const [y, m, d] = key.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export function addDays(key: string, n: number): string {
  const d = parseDay(key);
  d.setDate(d.getDate() + n);
  return dayKey(d);
}

/** A session split at local midnights: [{day, seconds}]. */
export function sessionDays(start: string, durationS: number): { day: string; seconds: number }[] {
  const out: { day: string; seconds: number }[] = [];
  let t = new Date(start).getTime();
  let left = Math.max(0, durationS) * 1000;
  while (left > 0) {
    const d = new Date(t);
    const next = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime();
    const chunk = Math.min(left, next - t);
    out.push({ day: dayKey(d), seconds: Math.round(chunk / 1000) });
    t += chunk;
    left -= chunk;
  }
  return out;
}

/** Seconds played per local day, per game (`manualOnly`: only manual sessions). */
export function playByDay(d: StatsData, manualOnly = false): Map<string, Map<number, number>> {
  const days = new Map<string, Map<number, number>>();
  for (const s of d.sessions) {
    if (manualOnly && !s.manual) continue;
    for (const { day, seconds } of sessionDays(s.start, s.durationS)) {
      if (seconds <= 0) continue;
      const m = days.get(day) ?? new Map<number, number>();
      m.set(s.gameId, (m.get(s.gameId) ?? 0) + seconds);
      days.set(day, m);
    }
  }
  return days;
}

// ── Overview ─────────────────────────────────────────────────────────────────

export interface Overview {
  games: number;
  installed: number;
  /** Releases on my list by rlist status (0 Unknown … 4 Deleted) */
  releasesByStatus: Record<number, number>;
  playtimeS: number;
  /** The part of playtimeS entered by hand (manual sessions, 0.3.0) */
  manualPlaytimeS: number;
  playCount: number;
  finished: number;
  scored: number;
  /** Average of my scores on the 1–10 scale */
  avgScore: number | null;
}

export function overview(d: StatsData): Overview {
  const releasesByStatus: Record<number, number> = { 0: 0, 1: 0, 2: 0, 3: 0, 4: 0 };
  for (const r of d.releases) releasesByStatus[r.status] = (releasesByStatus[r.status] ?? 0) + 1;
  const scores = d.games.filter((g) => g.vote != null).map((g) => g.vote! / 10);
  return {
    games: d.games.length,
    installed: d.games.filter((g) => g.installCount > 0).length,
    releasesByStatus,
    playtimeS: d.games.reduce((n, g) => n + g.playtimeS, 0),
    manualPlaytimeS: d.sessions.reduce((n, x) => n + (x.manual ? x.durationS : 0), 0),
    playCount: d.games.reduce((n, g) => n + g.playCount, 0),
    finished: d.games.filter((g) => isFinished(g, d)).length,
    scored: scores.length,
    avgScore: scores.length ? scores.reduce((a, b) => a + b, 0) / scores.length : null,
  };
}

export interface Bucket {
  key: string;
  label: string;
  count: number;
  gameIds: number[];
}

/** Games per score 1–10 (my score rounded down; 10 = 10.0); unscored games separately. */
export function scoreDistribution(d: StatsData): { scores: Bucket[]; unscored: Bucket } {
  const out: Bucket[] = Array.from({ length: 10 }, (_, i) => ({ key: String(i + 1), label: String(i + 1), count: 0, gameIds: [] }));
  const unscored: Bucket = { key: "none", label: "Unscored", count: 0, gameIds: [] };
  for (const g of d.games) {
    const b = g.vote == null ? unscored : out[Math.min(10, Math.max(1, Math.floor(g.vote / 10))) - 1];
    b.count++;
    b.gameIds.push(g.id);
  }
  return { scores: out, unscored };
}

// ── Tags ─────────────────────────────────────────────────────────────────────

/** Top `n` tags of a category by number of games, plus "Other" (the remaining tags' game counts). */
/**
 * Top `n` tags of a category by number of games. `other` = how many more tags there are and
 * how often they're used; `games` = distinct games with at least one such tag.
 */
export function topTags(
  d: StatsData,
  category: "cont" | "ero" | "tech",
  maxSpoiler: number,
  n = 10,
): { top: Bucket[]; other: { tags: number; uses: number }; games: number } {
  const byTag = new Map<string, Set<number>>();
  const games = new Set<number>();
  for (const t of d.tags) {
    if (t.category !== category || t.spoiler > maxSpoiler) continue;
    games.add(t.gameId);
    const s = byTag.get(t.name) ?? new Set<number>();
    s.add(t.gameId);
    byTag.set(t.name, s);
  }
  const all = [...byTag]
    .map(([name, s]) => ({ key: name, label: name, count: s.size, gameIds: [...s] }))
    .sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
  const rest = all.slice(n);
  return { top: all.slice(0, n), other: { tags: rest.length, uses: rest.reduce((x, b) => x + b.count, 0) }, games: games.size };
}

// ── Playtime ─────────────────────────────────────────────────────────────────

/** Seconds per local month, every month from the first session to `now` (gaps as 0). */
/** Manual seconds per game (the part of each game's playtime entered by hand). */
export function manualByGame(d: StatsData): Map<number, number> {
  const out = new Map<number, number>();
  for (const s of d.sessions) if (s.manual) out.set(s.gameId, (out.get(s.gameId) ?? 0) + s.durationS);
  return out;
}

function perMonth(days: Map<string, Map<number, number>>): Map<string, number> {
  const per = new Map<string, number>();
  for (const [day, games] of days) {
    const m = day.slice(0, 7);
    per.set(m, (per.get(m) ?? 0) + [...games.values()].reduce((a, b) => a + b, 0));
  }
  return per;
}

/** Every month from the first played one to now; `manualSeconds` is the part entered by hand. */
export function playtimeByMonth(d: StatsData): { month: string; seconds: number; manualSeconds: number }[] {
  const per = perMonth(playByDay(d));
  const manual = perMonth(playByDay(d, true));
  if (!per.size) return [];
  const months = [...per.keys()].sort();
  const out: { month: string; seconds: number; manualSeconds: number }[] = [];
  const end = monthKey(new Date(d.now));
  const last = months.at(-1)! > end ? months.at(-1)! : end;
  for (let [y, m] = months[0].split("-").map(Number); ; ) {
    const key = `${y}-${pad(m)}`;
    out.push({ month: key, seconds: per.get(key) ?? 0, manualSeconds: manual.get(key) ?? 0 });
    if (key >= last) break;
    m++;
    if (m > 12) {
      m = 1;
      y++;
    }
  }
  return out;
}

export function topPlayed(d: StatsData, n = 10): StatsGame[] {
  return d.games
    .filter((g) => g.playtimeS > 0)
    .sort((a, b) => b.playtimeS - a.playtimeS || a.title.localeCompare(b.title))
    .slice(0, n);
}

// ── Collection ───────────────────────────────────────────────────────────────

/** Owned releases without a store / language / platform. */
export const NOT_SET = "Not set";

export type BreakdownKind = "store" | "language" | "platform" | "developer";

/**
 * Owned releases (Pending/Obtained/On loan) by store, language or platform (counting releases),
 * or library games by developer (counting games). Sorted by count.
 */
export function breakdown(d: StatsData, kind: BreakdownKind): Bucket[] {
  const map = new Map<string, { count: number; ids: Set<number> }>();
  const add = (key: string, ids: number[]) => {
    const e = map.get(key) ?? { count: 0, ids: new Set<number>() };
    e.count++;
    ids.forEach((i) => e.ids.add(i));
    map.set(key, e);
  };
  if (kind === "developer") {
    for (const g of d.games) for (const dev of new Set(g.developers)) add(dev, [g.id]);
  } else {
    for (const r of d.releases.filter((x) => OWNED.includes(x.status))) {
      const keys = kind === "store" ? [r.store ? (r.storeLabel ?? r.store) : NOT_SET] : kind === "language" ? r.languages : r.platforms;
      for (const k of new Set(keys.length ? keys : [NOT_SET])) add(k, r.gameIds);
    }
  }
  return [...map]
    .map(([key, e]) => ({ key, label: key, count: e.count, gameIds: [...e.ids] }))
    .sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
}

// ── Calendar and streaks ─────────────────────────────────────────────────────

export interface DayInfo {
  started: number[];
  finished: number[];
  /** `manualSeconds`: the part entered by hand */
  played: { gameId: number; seconds: number; manualSeconds: number }[];
}

/** Everything that happened, by local day. Start/finish dates are already calendar days. */
export function calendar(d: StatsData): Map<string, DayInfo> {
  const days = new Map<string, DayInfo>();
  const get = (k: string) => {
    let v = days.get(k);
    if (!v) days.set(k, (v = { started: [], finished: [], played: [] }));
    return v;
  };
  for (const g of d.games) {
    if (g.started) get(g.started).started.push(g.id);
    if (g.finished) get(g.finished).finished.push(g.id);
  }
  const manual = playByDay(d, true);
  for (const [day, games] of playByDay(d)) {
    const m = manual.get(day);
    get(day).played.push(
      ...[...games].map(([gameId, seconds]) => ({ gameId, seconds, manualSeconds: m?.get(gameId) ?? 0 })).sort((a, b) => b.seconds - a.seconds),
    );
  }
  return days;
}

/** A month grid (Monday first): weeks of day keys, null outside the month. */
export function monthGrid(year: number, month: number): (string | null)[][] {
  const first = new Date(year, month - 1, 1);
  const offset = (first.getDay() + 6) % 7;
  const days = new Date(year, month, 0).getDate();
  const cells: (string | null)[] = [...Array(offset).fill(null)];
  for (let i = 1; i <= days; i++) cells.push(`${year}-${pad(month)}-${pad(i)}`);
  while (cells.length % 7) cells.push(null);
  const weeks: (string | null)[][] = [];
  for (let i = 0; i < cells.length; i += 7) weeks.push(cells.slice(i, i + 7));
  return weeks;
}

/** Consecutive days played. The current streak may end today or yesterday (today isn't over). */
export function streaks(d: StatsData, today: string): { current: number; longest: number; longestEnd: string | null } {
  const played = new Set([...playByDay(d).keys()]);
  let current = 0;
  let day = played.has(today) ? today : addDays(today, -1);
  while (played.has(day)) {
    current++;
    day = addDays(day, -1);
  }
  let longest = 0;
  let longestEnd: string | null = null;
  for (const k of [...played].sort()) {
    if (played.has(addDays(k, 1))) continue; // not the end of a run
    let n = 0;
    for (let x = k; played.has(x); x = addDays(x, -1)) n++;
    if (n > longest) {
      longest = n;
      longestEnd = k;
    }
  }
  return { current, longest, longestEnd };
}

// ── Backlog, completion, comparisons ─────────────────────────────────────────

export function backlog(
  d: StatsData,
  today: string,
): { games: number; withLength: number; minutes: number; weeklyS: number; weeks: number | null } {
  const open = d.games.filter((g) => !isFinished(g, d) && !isDropped(g, d));
  const known = open.filter((g) => (g.lengthMinutes ?? 0) > 0);
  const minutes = known.reduce((n, g) => n + g.lengthMinutes!, 0);
  // Average weekly playtime over the last 12 weeks (84 days, today included).
  const from = addDays(today, -83);
  let seconds = 0;
  for (const [day, games] of playByDay(d)) if (day >= from && day <= today) for (const s of games.values()) seconds += s;
  const weeklyS = seconds / 12;
  return { games: open.length, withLength: known.length, minutes, weeklyS, weeks: weeklyS > 0 ? (minutes * 60) / weeklyS : null };
}

export function completion(d: StatsData): { started: number; finished: number; dropped: number; avgDays: number | null } {
  const spans = d.games
    .filter((g) => g.started && g.finished && g.finished >= g.started)
    .map((g) => (parseDay(g.finished!).getTime() - parseDay(g.started!).getTime()) / 86_400_000);
  return {
    started: d.games.filter((g) => isStarted(g, d)).length,
    finished: d.games.filter((g) => isFinished(g, d)).length,
    dropped: d.games.filter((g) => isDropped(g, d)).length,
    avgDays: spans.length ? spans.reduce((a, b) => a + b, 0) / spans.length : null,
  };
}

/** My score minus the VNDB rating (1–10 scale), most above and most below. */
export function scoreVsVndb(d: StatsData, n = 5): { above: { game: StatsGame; diff: number }[]; below: { game: StatsGame; diff: number }[] } {
  const all = d.games
    .filter((g) => g.vote != null && g.rating != null)
    .map((game) => ({ game, diff: (game.vote! - game.rating!) / 10 }));
  return {
    above: all.filter((x) => x.diff > 0).sort((a, b) => b.diff - a.diff).slice(0, n),
    below: all.filter((x) => x.diff < 0).sort((a, b) => a.diff - b.diff).slice(0, n),
  };
}

/** Finished games with playtime and a VNDB length: my time / VNDB's estimate (1 = as estimated). */
export function pace(d: StatsData): { games: { game: StatsGame; ratio: number }[]; overall: number | null } {
  const games = d.games
    .filter((g) => isFinished(g, d) && g.playtimeS > 0 && (g.lengthMinutes ?? 0) > 0)
    .map((game) => ({ game, ratio: game.playtimeS / 60 / game.lengthMinutes! }))
    .sort((a, b) => a.ratio - b.ratio);
  const play = games.reduce((n, x) => n + x.game.playtimeS / 60, 0);
  const len = games.reduce((n, x) => n + x.game.lengthMinutes!, 0);
  return { games, overall: len > 0 ? play / len : null };
}

export interface StaffScore {
  name: string;
  avg: number;
  count: number;
  gameIds: number[];
}

/** Writers, artists (art + character design) and developers by my average score, at least `min` scored VNs. */
export function favoriteStaff(d: StatsData, min = 2, n = 5): { writers: StaffScore[]; artists: StaffScore[]; developers: StaffScore[] } {
  const score = new Map(d.games.filter((g) => g.vote != null).map((g) => [g.id, g.vote! / 10]));
  const rank = (pairs: [string, number][]) => {
    const by = new Map<string, Set<number>>();
    for (const [name, gid] of pairs) if (score.has(gid)) by.set(name, (by.get(name) ?? new Set()).add(gid));
    return [...by]
      .filter(([, s]) => s.size >= min)
      .map(([name, s]) => ({ name, gameIds: [...s], count: s.size, avg: [...s].reduce((a, id) => a + score.get(id)!, 0) / s.size }))
      .sort((a, b) => b.avg - a.avg || b.count - a.count || a.name.localeCompare(b.name))
      .slice(0, n);
  };
  return {
    writers: rank(d.staff.filter((s) => s.role === "scenario").map((s) => [s.name, s.gameId])),
    artists: rank(d.staff.filter((s) => s.role === "art" || s.role === "chardesign").map((s) => [s.name, s.gameId])),
    developers: rank(d.games.flatMap((g) => g.developers.map((dev) => [dev, g.id] as [string, number]))),
  };
}

/** Library games by VN release year (ascending), plus unknown/TBA. */
export function releaseYears(d: StatsData): Bucket[] {
  const map = new Map<string, number[]>();
  for (const g of d.games) {
    const y = /^\d{4}/.exec(g.released ?? "")?.[0] ?? "?";
    map.set(y, [...(map.get(y) ?? []), g.id]);
  }
  return [...map]
    .sort(([a], [b]) => (a === "?" ? 1 : b === "?" ? -1 : a.localeCompare(b)))
    .map(([key, ids]) => ({ key, label: key === "?" ? "Unknown" : key, count: ids.length, gameIds: ids }));
}

// ── Year in review ───────────────────────────────────────────────────────────

/** Years with a finish or any play, newest first. */
export function reviewYears(d: StatsData): number[] {
  const ys = new Set<number>();
  for (const g of d.games) if (g.finished) ys.add(Number(g.finished.slice(0, 4)));
  for (const day of playByDay(d).keys()) ys.add(Number(day.slice(0, 4)));
  return [...ys].filter((y) => y > 1900).sort((a, b) => b - a);
}

export interface YearReview {
  year: number;
  /** Finished that year, in order */
  finished: StatsGame[];
  playedS: number;
  played: number;
  /** Content tags only, like the donut's default tab. */
  topTags: { name: string; count: number }[];
  /** Sexual-content tags, kept apart (empty when the hide-sexual-tags setting is on). */
  topSexualTags: { name: string; count: number }[];
  highest: StatsGame | null;
  first: StatsGame | null;
  last: StatsGame | null;
}

export function yearReview(d: StatsData, year: number, maxSpoiler: number, includeEro: boolean): YearReview {
  const y = String(year);
  const finished = d.games.filter((g) => g.finished?.startsWith(y)).sort((a, b) => a.finished!.localeCompare(b.finished!));
  const playedIds = new Set<number>();
  let playedS = 0;
  for (const [day, games] of playByDay(d)) {
    if (!day.startsWith(y)) continue;
    for (const [gid, s] of games) {
      playedS += s;
      playedIds.add(gid);
    }
  }
  const year_ids = new Set([...playedIds, ...finished.map((g) => g.id)]);
  const top = (cat: string) => {
    const count = new Map<string, number>();
    for (const t of d.tags) {
      if (!year_ids.has(t.gameId) || t.spoiler > maxSpoiler || t.category !== cat) continue;
      count.set(t.name, (count.get(t.name) ?? 0) + 1);
    }
    return [...count]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 5)
      .map(([name, c]) => ({ name, count: c }));
  };
  const pool = finished.length ? finished : d.games.filter((g) => playedIds.has(g.id));
  const highest = pool.filter((g) => g.vote != null).sort((a, b) => b.vote! - a.vote!)[0] ?? null;
  return {
    year,
    finished,
    playedS,
    played: playedIds.size,
    topTags: top("cont"),
    topSexualTags: includeEro ? top("ero") : [],
    highest,
    first: finished[0] ?? null,
    last: finished.at(-1) ?? null,
  };
}
