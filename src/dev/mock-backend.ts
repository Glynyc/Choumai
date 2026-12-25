// Dev-only stand-in for the Rust backend, so the UI can run in a plain browser
// (layout checks, screenshots). Enabled by opening the dev server with `?mock`.
// main.ts only imports this behind `import.meta.env.DEV`, so it never ships.
//
// Serves the invented demo library from src/lib/mock.ts. Read-only: writes are
// accepted and ignored.

import { mockIPC } from "@tauri-apps/api/mocks";
import { coverFor } from "../lib/covers";
import { demoLibrary } from "../lib/mock";
import type { CharacterInfo, GameDetail, GameSummary, Install, ListQuery, NewRoute, Ownership, RecentGame, ReleaseInfo, Route, SessionInfo, SessionInput, StatsData } from "../lib/types";

const DAY = 86_400_000;
const iso = (daysAgo: number) => new Date(Date.now() - daysAgo * DAY).toISOString();

const escapeHtml = (t: string) =>
  t.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function build(): GameDetail[] {
  let installId = 1;
  return demoLibrary.map((g, gi): GameDetail => {
    const installs: Install[] = g.installs.map((s, ii) => ({
      id: installId++,
      gameId: gi + 1,
      name: s.name,
      releaseId: null,
      exePath: s.exePath,
      workingDir: s.exePath.replace(/\/[^/]*$/, ""),
      launchArgs: "",
      runner: s.runner,
      prefixPath: s.separatePrefix ? "/mock/prefixes/x" : null,
      protonPath: null,
      japaneseLocale: !!s.japaneseLocale,
      env: {},
      extraArgs: "",
      archived: !!s.archived,
      dateAdded: iso(400 - gi * 25),
      platform: /\.exe$/i.test(s.exePath) ? "win" : "lin",
      playtimeS: s.playtimeMinutes * 60,
      lastPlayed: s.lastPlayedDaysAgo == null ? null : iso(s.lastPlayedDaysAgo),
      playCount: s.sessions,
      // `&missing`: the first game's launchers aren't found (Phase 6, Fix install paths).
      exeMissing: gi === 0 && new URLSearchParams(location.search).has("missing"),
      // `&steam`: the first game's first install launches through Steam (0.5.0).
      steamAppId: gi === 0 && ii === 0 && new URLSearchParams(location.search).has("steam") ? 812560 : null,
      release: null,
      patches: [],
    }));
    const played = installs.filter((i) => i.lastPlayed).map((i) => i.lastPlayed!);
    const def = g.installs.findIndex((s) => s.default);
    const active = installs.filter((i) => !i.archived);
    return {
      id: gi + 1,
      title: g.title,
      originalTitle: g.originalTitle ?? null,
      vndbId: g.vndbId ?? null,
      developer: g.developer ?? null,
      releaseDate: g.releaseDate ?? null,
      rating: g.rating ?? null,
      labels: [...g.labels].sort(),
      installCount: active.length,
      minAge: gi % 2 === 0 ? 18 : 12,
      vote: gi % 3 === 0 ? 85 - gi : null,
      started: gi % 3 === 0 ? "2025-03-01" : null,
      finished: gi === 0 ? "2025-04-10" : null,
      playtimeS: installs.reduce((n, i) => n + i.playtimeS, 0),
      lastPlayed: played.sort().at(-1) ?? null,
      playCount: installs.reduce((n, i) => n + i.playCount, 0),
      dateAdded: iso(400 - gi * 25),
      // A generated "real" cover with an invented VNDB rating, so the NSFW blur can be checked.
      cover: {
        id: `cv${9000 + gi}`, url: "", localPath: coverFor(`${g.title} `), error: null, violence: 0,
        // The Not installed game is explicit too: its dimming must stack with the blur.
        sexual: active.length === 0 ? 1.5 : [0, 2, 0.4, 1.2, 0, 0, 1.9, 0, 0.6, 0, 0, 0][gi % 12],
      },
      notes: g.notes ?? "",
      descriptionHtml: g.description ? escapeHtml(g.description).replace(/\n/g, "<br>") : null,
      developers: g.developer ? [g.developer] : [],
      staff: [],
      fetchedAt: null,
      lengthMinutes: g.lengthMinutes ?? null,
      olang: g.olang ?? null,
      tags: g.tags.map((name, i) => ({ name, rating: 3 - i * 0.1, spoiler: 0, category: i === 2 ? "tech" : "cont" })),
      defaultInstallId: def >= 0 ? installs[def].id : null,
      lastInstallId: null,
      selectedInstallId: (def >= 0 ? installs[def] : active[0])?.id ?? null,
      installs,
      ownedPlatforms: ["win", "lin", "mac"],
      ownedLanguages: ["en"],
      vnPlatforms: ["win", "lin", "mac"],
      unassignedPlaytimeS: 0,
      unassignedPlayCount: 0,
      routesDone: 0,
      routesTotal: 0,
      missingInstalls: active.filter((i) => i.exeMissing).length,
    };
  });
}

function list(all: GameDetail[], q: ListQuery): GameSummary[] {
  const s = q.search.trim().toLowerCase();
  const key = (g: GameDetail): string | number | null =>
    q.sort === "name" ? g.title.toLowerCase() : q.sort === "playtime" ? g.playtimeS : q.sort === "lastPlayed" ? g.lastPlayed : g.releaseDate;
  return all
    .filter((g) => !s || [g.title, g.originalTitle, g.developer].some((x) => x?.toLowerCase().includes(s)))
    .filter((g) => q.labels.every((l) => g.labels.includes(l)))
    .filter((g) => !q.gameIds || q.gameIds.includes(g.id))
    .filter((g) => !q.hideBlacklisted || !g.labels.includes("Blacklist"))
    .filter((g) => q.installStatus === "all" || (q.installStatus === "installed") === g.installCount > 0)
    .filter((g) => {
      if (!q.ownership?.length) return true;
      const st = demoReleases(g).map((r) => r.ownership?.status).filter((s) => s != null) as number[];
      return q.ownership.some((o) => (o === -1 ? st.length === 0 : st.includes(o)));
    })
    .filter((g) => (q.tagsInclude ?? []).every((t) => g.tags.some((x) => x.name === t)))
    .filter((g) => !(q.tagsExclude ?? []).some((t) => g.tags.some((x) => x.name === t)))
    .sort((a, b) => {
      const ka = key(a), kb = key(b);
      if (ka == null || kb == null) return ka == null ? (kb == null ? 0 : 1) : -1; // nulls last
      return (ka < kb ? -1 : ka > kb ? 1 : 0) * (q.asc ? 1 : -1);
    });
}

// Invented releases and characters so the detail tabs have something to show.
function rel(id: string, title: string, released: string, langs: string[], platforms: string[], extra: Partial<ReleaseInfo> = {}): ReleaseInfo {
  return {
    id, title, alttitle: null, released, minage: 18, patch: false, freeware: false, official: true, uncensored: null,
    hasEro: true, rtype: "complete", producers: [{ name: "Demo Publisher", developer: false, publisher: true }],
    extlinks: [], pkgfront: null, ownership: null, installIds: [], appliedTo: [],
    languages: langs.map((lang, i) => ({ lang, title: null, mtl: false, main: i === 0 })),
    platforms, ...extra,
  };
}

function demoReleases(g: GameDetail): ReleaseInfo[] {
  const own = (status: Ownership["status"], drm: Ownership["drm"] = null): Ownership =>
    ({ status, obtainedFromStore: status === 2 ? "demostore" : null, obtainedFromUrl: null, notes: "", drm, drmNote: "" });
  const active = g.installs.filter((i) => !i.archived);
  return [
    rel("r9001", `${g.title}`, "2016-03-31", ["ja"], ["win"], { minage: 18 }),
    rel("r9002", `${g.title} – Trial`, "2016-01-15", ["ja"], ["win"], { rtype: "trial", freeware: true, minage: 12 }),
    rel("r9003", `${g.title} (English)`, "2019-07-11", ["en"], ["win", "lin", "mac"], {
      ownership: own(2, 0), uncensored: true, installIds: active.slice(0, 1).map((i) => i.id),
      extlinks: [
        { url: "https://example.com/store/demo", label: "Demo Store", name: "demostore" },
        { url: "https://store.steampowered.com/app/812560/", label: "Steam", name: "steam" },
        { url: "https://example.com", label: "Official website", name: "website" },
      ],
    }),
    rel("r9004", `${g.title} Console Edition`, "2021-02-25", ["ja", "en", "zh-Hans"], ["swi", "ps4"], { uncensored: false, minage: 17, ownership: own(1) }),
    rel("r9005", `${g.title} 18+ Restoration Patch`, "2019-08-01", ["en"], ["win"], { patch: true, official: false, appliedTo: active.slice(0, 1).map((i) => i.id) }),
    rel("r9006", `${g.title} (Russian)`, "2022-10-10", ["ru"], ["win"], { official: false, languages: [{ lang: "ru", title: null, mtl: true, main: true }] }),
  ];
}

function demoCharacters(): CharacterInfo[] {
  const c = (id: string, name: string, role: string, spoiler = 0): CharacterInfo => ({
    id, name, original: null, role, spoiler, image: null, aliases: [], sex: "f", age: 17, birthday: "4/1", height: 160, bloodType: "a",
    descriptionHtml: `${name} is an invented demo character.`, traits: [{ group: "Personality", name: "Kind", spoiler: 0 }],
  });
  return [c("c901", "Akari Demo", "main"), c("c902", "Hina Demo", "primary"), c("c903", "Ren Demo", "primary"), c("c904", "Shopkeeper", "side"), c("c905", "Secret Sister", "primary", 2)];
}

/** Invented My Stats data derived from the demo games (deterministic). */
function demoStats(games: GameDetail[]): StatsData {
  const now = Date.now();
  const labelIds: Record<string, number> = { Playing: 1, Finished: 2, Stalled: 3, Dropped: 4, Wishlist: 5 };
  const sessions: StatsData["sessions"] = [];
  for (const g of games) {
    const n = Math.min(40, g.playCount);
    for (let i = 0; i < n; i++) {
      const daysAgo = ((g.id * 7 + i * 3) % 150) + (i % 2);
      const start = new Date(now - daysAgo * DAY);
      start.setHours(19 + ((g.id + i) % 5), (i * 17) % 60, 0, 0);
      // Some of game 1's time was entered by hand (0.3.0).
      sessions.push({ gameId: g.id, start: start.toISOString(), durationS: Math.max(600, Math.round(g.playtimeS / Math.max(1, n))), manual: g.id === 1 && i % 3 === 0 });
    }
  }
  const day = (ago: number) => new Date(now - ago * DAY).toISOString().slice(0, 10);
  const writers = ["Aoi Writer", "Ren Scribe", "Mika Pen"];
  return {
    now: new Date(now).toISOString(),
    labelIds,
    games: games.map((g, i) => ({
      id: g.id, title: g.title, vndbId: g.vndbId, cover: g.cover, minAge: g.minAge,
      vote: g.vote ?? (i % 4 === 1 ? 70 + i : null),
      started: g.started ?? (g.playtimeS > 0 ? day(160 - i * 9) : null),
      finished: g.labels.includes("Finished") ? (g.finished ?? day(40 - i * 3)) : null,
      rating: g.rating, lengthMinutes: g.lengthMinutes, released: g.releaseDate, olang: g.olang,
      developers: g.developers, labels: g.labels, playtimeS: g.playtimeS, playCount: g.playCount,
      installCount: g.installCount, dateAdded: g.dateAdded,
    })),
    sessions,
    releases: games.filter((g) => g.vndbId).flatMap((g) =>
      demoReleases(g)
        .filter((r) => r.ownership?.status != null)
        .map((r) => ({
          releaseId: `${g.id}-${r.id}`, title: r.title, status: r.ownership!.status!, store: r.ownership!.obtainedFromStore ?? (g.id % 2 ? "demostore" : null), storeLabel: g.id % 2 ? "Demo Store" : null,
          languages: r.languages.map((l) => l.lang), platforms: r.platforms, gameIds: [g.id],
        })),
    ),
    tags: games.flatMap((g) => g.tags.map((t) => ({ gameId: g.id, name: t.name, category: t.category as "cont", spoiler: t.spoiler, rating: t.rating }))),
    staff: games.map((g) => ({ gameId: g.id, staffId: `s${g.id % 3}`, name: writers[g.id % 3], role: "scenario" })),
  };
}

/** Invented route checklists, kept in memory (Phase 7) so the Routes tab can be tried out. */
function mockRoutes(games: GameDetail[]) {
  let next = 1;
  const all: Route[] = [];
  const mk = (gameId: number, name: string, done = false, characterId: string | null = null): Route => ({
    id: next++, gameId, name, position: 0, done, doneAt: done ? iso(12) : null, characterId,
  });
  const ofGame = (id: number) => all.filter((r) => r.gameId === id).sort((x, y) => x.position - y.position);
  const renumber = (id: number) => ofGame(id).forEach((r, i) => (r.position = i));
  const sync = (id: number) => {
    renumber(id);
    const g = games.find((x) => x.id === id);
    if (g) [g.routesDone, g.routesTotal] = [ofGame(id).filter((r) => r.done).length, ofGame(id).length];
    return ofGame(id).map((r) => ({ ...r }));
  };
  all.push(mk(1, "Akari Demo", true, "c901"), mk(1, "Hina Demo", true, "c902"), mk(1, "Ren Demo"), mk(1, "True end"));
  all.push(mk(2, "Route A", true), mk(2, "Route B", true));
  all.push(mk(4, "Common route"));
  for (const g of games) sync(g.id);
  const fail = (msg: string) => { throw msg; };
  const byId = (id: unknown) => all.find((r) => r.id === id) ?? fail("That route no longer exists");
  return {
    list: (id: number) => sync(id),
    add(id: number, routes: NewRoute[]) {
      for (const r of routes) {
        const name = r.name.trim();
        if (!name) fail("A route needs a name");
        if (ofGame(id).some((x) => x.name.toLowerCase() === name.toLowerCase())) {
          if (routes.length === 1) fail(`This game already has a route called “${name}”`);
          continue;
        }
        all.push({ ...mk(id, name, false, r.characterId ?? null), position: 1e9 });
      }
      return sync(id);
    },
    rename(id: unknown, name: string) { const r = byId(id); r.name = name.trim(); return sync(r.gameId); },
    done(id: unknown, done: boolean) { const r = byId(id); r.done = done; r.doneAt = done ? (r.doneAt ?? new Date().toISOString()) : null; return sync(r.gameId); },
    reorder(gameId: number, ids: number[]) { ids.forEach((id, i) => (byId(id).position = i)); return sync(gameId); },
    remove(id: unknown) { const r = byId(id); all.splice(all.indexOf(r), 1); return sync(r.gameId); },
    suggestions(gameId: number, level: number) {
      const g = games.find((x) => x.id === gameId);
      if (!g?.vndbId) return [];
      const taken = ofGame(gameId);
      return demoCharacters()
        .filter((c) => (c.role === "main" || c.role === "primary") && c.sex === "f" && c.spoiler <= level)
        .filter((c) => !taken.some((r) => r.characterId === c.id || r.name.toLowerCase() === c.name.toLowerCase()))
        .map((c) => ({ characterId: c.id, name: c.name, original: c.original }));
    },
  };
}

/**
 * Invented play sessions (0.3.0), kept in memory so the Sessions dialog can be tried out:
 * each install's playtime split into its play count, plus on game 1 a manual session without
 * an install and a failed one. Every change recomputes the game's and installs' totals.
 */
function mockSessions(games: GameDetail[]) {
  let next = 1;
  const all: SessionInfo[] = [];
  const day = 86_400_000;
  for (const g of games) {
    for (const ins of g.installs) {
      for (let k = 0; k < ins.playCount; k++) {
        const start = new Date(Date.parse(ins.lastPlayed ?? new Date().toISOString()) - k * 3 * day);
        const dur = Math.max(60, Math.round(ins.playtimeS / ins.playCount));
        all.push({
          id: next++, installId: ins.id, installName: ins.name, startedAt: start.toISOString(),
          endedAt: new Date(start.getTime() + dur * 1000).toISOString(), durationS: dur,
          status: k === 2 ? "recovered" : "ok", manual: false, editedAt: null, error: null,
        });
      }
    }
  }
  const gameOf = new Map<number, number>();
  for (const s of all) gameOf.set(s.id, games.find((g) => g.installs.some((i) => i.id === s.installId))!.id);
  const add = (gameId: number, s: Omit<SessionInfo, "id">) => { const id = next++; all.push({ id, ...s }); gameOf.set(id, gameId); };
  add(1, { installId: null, installName: null, startedAt: new Date(Date.now() - 40 * day).toISOString(), endedAt: null,
    durationS: 7200, status: "ok", manual: true, editedAt: null, error: null });
  add(1, { installId: games[0].installs[0]?.id ?? null, installName: games[0].installs[0]?.name ?? null,
    startedAt: new Date(Date.now() - 20 * day).toISOString(), endedAt: null, durationS: 3, status: "failed", manual: false,
    editedAt: null, error: "Exit code 1\nwine: could not load kernel32.dll" });
  const counted = (s: SessionInfo) => s.status === "ok" || s.status === "recovered";
  const ofGame = (id: number) => all.filter((s) => gameOf.get(s.id) === id).sort((x, y) => y.startedAt.localeCompare(x.startedAt));
  const sync = (id: number) => {
    const g = games.find((x) => x.id === id);
    const list = ofGame(id);
    if (g) {
      const c = list.filter(counted);
      g.playtimeS = c.reduce((n, s) => n + s.durationS, 0);
      g.playCount = c.length;
      g.lastPlayed = c[0]?.startedAt ?? null;
      const none = c.filter((s) => s.installId == null);
      g.unassignedPlaytimeS = none.reduce((n, s) => n + s.durationS, 0);
      g.unassignedPlayCount = none.length;
      for (const ins of g.installs) {
        const mine = c.filter((s) => s.installId === ins.id);
        ins.playtimeS = mine.reduce((n, s) => n + s.durationS, 0);
        ins.playCount = mine.length;
        ins.lastPlayed = mine[0]?.startedAt ?? null;
      }
    }
    return list.map((s) => ({ ...s }));
  };
  for (const g of games) sync(g.id);
  const fail = (msg: string) => { throw msg; };
  const byId = (id: unknown) => all.find((s) => s.id === id) ?? fail("That session doesn't exist any more.");
  const apply = (s: SessionInfo, inp: SessionInput) => {
    if (inp.durationS < 60 || inp.durationS > 86400) fail("A session lasts between 1 minute and 24 hours.");
    const ins = games.flatMap((g) => g.installs).find((i) => i.id === inp.installId);
    Object.assign(s, {
      startedAt: inp.startedAt, durationS: inp.durationS, installId: inp.installId, installName: ins?.name ?? null,
      endedAt: new Date(Date.parse(inp.startedAt) + inp.durationS * 1000).toISOString(),
    });
  };
  return {
    list: (gameId: number) => sync(gameId),
    add(gameId: number, inp: SessionInput) {
      const s: SessionInfo = { id: 0, installId: null, installName: null, startedAt: "", endedAt: null, durationS: 0, status: "ok", manual: true, editedAt: null, error: null };
      apply(s, inp);
      add(gameId, s);
      return sync(gameId);
    },
    update(id: unknown, inp: SessionInput) {
      const s = byId(id);
      apply(s, inp);
      if (s.status === "failed") [s.status, s.error] = ["ok", null];
      s.editedAt = new Date().toISOString();
      return sync(gameOf.get(s.id)!);
    },
    remove(id: unknown) { const s = byId(id); all.splice(all.indexOf(s), 1); return sync(gameOf.get(s.id)!); },
  };
}

/** An invented friend's public list (Phase 9): most of my demo VNs with other scores, plus a few I don't have. */
function demoFriend(games: GameDetail[]): StatsData {
  const mine = demoStats(games);
  const ids = new Map<string, number>();
  const theirs: StatsData["games"] = mine.games
    .filter((g) => g.vndbId)
    .map((g, i) => {
      ids.set(g.vndbId!, i + 1);
      const vote = i % 4 === 3 ? null : Math.min(100, Math.max(30, (g.vote ?? 70) + [5, -10, 12, 0, -5, 8][i % 6]));
      return { ...g, id: i + 1, vote, labels: vote ? ["Finished", "Voted"] : ["Playing"], playtimeS: 0, playCount: 0, installCount: 0, finished: vote ? g.finished : null };
    });
  const extra = [
    ["v95001", "Harbor of Paper Cranes", 95, 82],
    ["v95002", "Midsummer Relay", 90, 77],
    ["v95003", "The Clockmaker's Daughter", 85, 80],
    ["v95004", "Snowfield Postcards", 80, 71],
    ["v95005", "Static Between Stations", 70, 68],
  ] as const;
  for (const [vn, title, vote, rating] of extra) {
    const id = theirs.length + 1;
    theirs.push({
      id, title, vndbId: vn, cover: { id: `cv${vn}`, url: "", localPath: coverFor(`${title} `), error: null, violence: 0, sexual: 0 },
      minAge: null, vote, started: null, finished: "2025-09-01", rating, lengthMinutes: 1800, released: "2021-05-01", olang: "ja",
      developers: ["Lighthouse Works"], labels: ["Finished", "Voted"], playtimeS: 0, playCount: 0, installCount: 0, dateAdded: iso(90),
    });
  }
  const remap = (gid: number) => ids.get(mine.games.find((g) => g.id === gid)?.vndbId ?? "") ?? 0;
  return {
    ...mine,
    games: theirs,
    sessions: [],
    releases: mine.releases.map((r) => ({ ...r, store: null, storeLabel: null, gameIds: r.gameIds.map(remap).filter(Boolean) })),
    tags: [
      ...mine.tags.map((t) => ({ ...t, gameId: remap(t.gameId) })).filter((t) => t.gameId),
      ...theirs.slice(-5).map((g) => ({ gameId: g.id, name: "Slice of Life", category: "cont" as const, spoiler: 0, rating: 2.5 })),
    ],
    staff: mine.staff.map((x) => ({ ...x, gameId: remap(x.gameId) })).filter((x) => x.gameId),
    labelIds: { Playing: 1, Finished: 2, Voted: 7 },
  };
}

/** `&set=key:value,…` from the URL. */
function presetSettings(): Record<string, string> {
  return Object.fromEntries(
    (new URLSearchParams(location.search).get("set") ?? "")
      .split(",")
      .filter(Boolean)
      .map((kv) => kv.split(":") as [string, string]),
  );
}

/** Settings saved during this page load (the mock keeps them in memory). */
const savedSettings: Record<string, string> = {};

export function installMockBackend() {
  const games = build();
  const routes = mockRoutes(games);
  const sessionsMock = mockSessions(games);
  const friends = [
    { id: 1, userId: "u90002", username: "lantern-reader", addedAt: iso(30), fetchedAt: iso(2), fetchError: null as string | null, entries: 0, scored: 0, releases: 0 },
    { id: 2, userId: "u90003", username: "night-owl", addedAt: iso(10), fetchedAt: iso(9), fetchError: "Can't reach VNDB: timed out", entries: 0, scored: 0, releases: 0 },
  ];
  // `&friendme`: the first friend is one of my own accounts (added before that was refused).
  for (const f of friends) Object.assign(f, { isMe: f.id === 1 && new URLSearchParams(location.search).has("friendme") });
  const friendData = demoFriend(games);
  for (const f of friends) Object.assign(f, { entries: friendData.games.length, scored: friendData.games.filter((g) => g.vote).length, releases: friendData.releases.length });
  mockIPC((cmd, args) => {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      // "Find Steam games…" (0.5.0), invented games; `&nosteam` = no Steam here.
      case "steam_scan": {
        if (new URLSearchParams(location.search).has("nosteam")) return { steamFound: false, apps: [] };
        const app = (appId: number, name: string, over: object = {}) => ({
          appId, name, installDir: `/mock/Steam/steamapps/common/${name}`, installed: true, platform: "win", addedGameId: null, matches: [], ...over,
        });
        return {
          steamFound: true,
          apps: [
            app(900010, "Amber Harbor", { platform: "lin" }),
            app(812560, `${games[0].title}: Steam Edition`, {
              matches: [
                { gameId: 1, gameTitle: games[0].title, releaseId: "r9003", releaseTitle: `${games[0].title} (English)` },
                { gameId: 1, gameTitle: games[0].title, releaseId: "r9004", releaseTitle: `${games[0].title} Console Edition` },
              ],
            }),
            app(900020, games[2].title, { addedGameId: 3 }),
            app(900030, "Zenith Ascending", { installed: false }),
            // Not visual novels: they start unticked.
            ...["Space Tractor", "Tractor Racing 2", "Goblin Depot", "Hex Quarry", "Rally of Teapots", "Turnip Tactics"].map((n, i) => app(900040 + i, n)),
          ],
        };
      }
      case "steam_import":
        return (a.items as unknown[]).length;
      case "friends_list":
        return friends;
      case "friend_stats_data":
        return friendData;
      case "friend_refresh":
        return { friend: friends.find((f) => f.id === a.id), error: null };
      case "friend_add":
        throw "Adding friends needs the desktop app (this is the browser mock).";
      case "tray_status":
      case "tray_apply": {
        // `&set=tray_enabled:true` shows it on; `&notray` pretends the tray library is missing.
        const on = ({ ...presetSettings(), ...savedSettings }).tray_enabled === "true";
        const missing = new URLSearchParams(location.search).has("notray");
        return {
          active: on && !missing,
          error: missing && (on || cmd === "tray_apply") ? "The system tray library isn't installed. Install it with: sudo dnf install libayatana-appindicator-gtk3" : null,
          minimizeUnsupported: true,
        };
      }
      case "toggle_fullscreen":
        return true;
      case "list_sessions":
        return sessionsMock.list(a.gameId as number);
      case "add_manual_session":
        return sessionsMock.add(a.gameId as number, a.session as SessionInput);
      case "update_session":
        return sessionsMock.update(a.id, a.session as SessionInput);
      case "delete_session":
        return sessionsMock.remove(a.id);
      case "list_routes":
        return routes.list(a.gameId as number);
      case "add_routes":
        return routes.add(a.gameId as number, a.routes as NewRoute[]);
      case "rename_route":
        return routes.rename(a.id, a.name as string);
      case "set_route_done":
        return routes.done(a.id, a.done as boolean);
      case "reorder_routes":
        return routes.reorder(a.gameId as number, a.ids as number[]);
      case "delete_route":
        return routes.remove(a.id);
      case "route_suggestions":
        return routes.suggestions(a.gameId as number, a.maxSpoiler as number);
      case "continue_playing":
        return games
          .filter((g) => g.lastPlayed && !(a.hideBlacklisted && g.labels.includes("Blacklist")))
          .sort((x, y) => (y.lastPlayed ?? "").localeCompare(x.lastPlayed ?? ""))
          .slice(0, a.limit as number)
          .map((g): RecentGame => {
            const inst = g.installs.find((i) => i.id === g.selectedInstallId);
            return { ...g, resumeInstallId: inst?.id ?? null, resumeInstallName: inst?.name ?? null };
          });
      case "list_games":
        return list(games, a.query as ListQuery);
      case "list_tags": {
        const counts = new Map<string, number>();
        for (const g of games) for (const t of g.tags) counts.set(t.name, (counts.get(t.name) ?? 0) + 1);
        return [...counts].sort((x, y) => y[1] - x[1] || x[0].localeCompare(y[0])).map(([name, count]) => ({ name, category: "cont", count }));
      }
      case "list_labels":
        return [...new Set(games.flatMap((g) => g.labels))].sort();
      case "get_game":
        return games.find((g) => g.id === a.id);
      case "get_settings":
        // `&set=key:value,key:value` presets settings for screenshots; saved ones win.
        return { ...presetSettings(), ...savedSettings };
      case "set_setting":
        savedSettings[a.key as string] = a.value as string;
        return null;
      case "app_info":
        return { dataDir: "/mock", dbPath: "/mock/library.sqlite", backupsDir: "/mock/backups", schemaVersion: 1, devBuild: true };
      // `&missing`: two installs whose launcher isn't found (Fix install paths).
      case "installs_missing":
      case "installs_remap_preview": {
        if (!new URLSearchParams(location.search).has("missing")) return [];
        const rules = (a.rules as { from: string; to: string }[] | undefined) ?? [];
        const rows = [
          { installId: 901, gameId: 1, gameTitle: games[0]?.title ?? "Game", name: "English", exePath: "/mnt/games/Hoshimi Bay/HoshimiBay.exe" },
          { installId: 902, gameId: 2, gameTitle: games[1]?.title ?? "Game", name: "Steam", exePath: "/home/you/vn/Clockwork/game.exe" },
        ];
        return rows.map((r) => {
          const rule = rules.find((x) => x.from && x.to && r.exePath.startsWith(x.from.replace(/\/$/, "") + "/"));
          const newExePath = rule ? rule.to.replace(/[\\/]$/, "") + "\\" + r.exePath.slice(rule.from.replace(/\/$/, "").length + 1).replaceAll("/", "\\") : null;
          return { ...r, newExePath, found: newExePath !== null && r.installId === 901 };
        });
      }
      case "installs_remap_apply":
        return 1;
      case "list_backups":
        return [];
      // `&importoffer`: the first-start offer to import the dev library.
      case "import_offer":
        return new URLSearchParams(location.search).has("importoffer")
          ? { path: "/home/you/choumai/dev-data", games: 223, installs: 3, schema: 7, dbBytes: 35e6, imagesBytes: 251e6, backupsBytes: 57e6, logsBytes: 40e3, prefixesBytes: 311e6 }
          : null;
      case "import_dismiss":
        return null;
      case "import_inspect":
      case "import_library":
        throw "Importing needs the desktop app (this is the browser mock).";
      case "get_releases": {
        const g = games.find((x) => x.id === a.gameId);
        return g?.vndbId
          ? { vnId: g.vndbId, olang: g.olang ?? "ja", myLanguages: ["en", g.olang ?? "ja"], releases: demoReleases(g) }
          : { vnId: null, olang: null, myLanguages: ["en"], releases: [] };
      }
      case "get_characters":
        return games.find((x) => x.id === a.gameId)?.vndbId ? demoCharacters() : [];
      case "vndb_job_running":
        return false;
      case "running_sessions": {
        // `&steamrun`: game 1 runs through Steam (`=wait`: Steam is still starting it;
        // `=umu`: not Steam, Proton getting ready).
        const run = new URLSearchParams(location.search).get("steamrun");
        if (run === null) return [];
        return [{ sessionId: 1, gameId: 1, installId: games[0].installs[0].id, startedAt: new Date().toISOString(), waiting: run === "wait" || run === "umu", playedS: 754, steam: run !== "umu" }];
      }
      case "list_protons":
        return [
          { value: "GE-Proton", label: "GE-Proton (latest, downloaded by umu)" },
          { value: "UMU-Proton", label: "UMU-Proton (latest, downloaded by umu)" },
          { value: "/mock/compatibilitytools.d/GE-Proton10-4", label: "GE-Proton10-4" },
        ];
      case "compat_status":
        return [
          { id: "wine", name: "Wine", ok: true, detail: "wine-11.21 (Staging) · /usr/bin/wine", fix: null, optional: false },
          new URLSearchParams(location.search).has("umumissing")
            ? { id: "umu", name: "umu-launcher (Proton)", ok: false, detail: "Not found", fix: "# umu-launcher isn't in Fedora's repos: download umu-launcher-<version>-zipapp.tar from\n# https://github.com/Open-Wine-Components/umu-launcher/releases, then:\ntar -xf umu-launcher-*-zipapp.tar\nsudo install -m 755 umu/umu-run /usr/local/bin/umu-run", optional: false, link: "https://github.com/Open-Wine-Components/umu-launcher/releases" }
            : { id: "umu", name: "umu-launcher (Proton)", ok: true, detail: "umu-launcher version 1.4.4 · /usr/local/bin/umu-run", fix: null, optional: false, link: null },
          { id: "winetricks", name: "winetricks", ok: false, detail: "Not found", fix: "sudo dnf install winetricks", optional: true },
          { id: "ja-locale", name: "Japanese locale (ja_JP.UTF-8)", ok: false, detail: "Not installed: the Japanese locale toggle won't take effect", fix: "sudo dnf install glibc-langpack-ja", optional: false },
          { id: "cjk-fonts", name: "Japanese fonts", ok: true, detail: "2 font families, e.g. Noto Sans CJK JP", fix: null, optional: false },
          { id: "display", name: "Display for games", ok: true, detail: "DISPLAY=:0 · WAYLAND_DISPLAY=wayland-0", fix: null, optional: false },
        ];
      case "prefix_dir":
        return "/mock/prefixes/default";
      case "launch_install":
        throw "Launching needs the desktop app (this is the browser mock).";
      case "vndb_search": {
        // Invented results so the Match / Add from VNDB dialogs can be checked.
        const q = String(a.query ?? "");
        const hit = (id: string, title: string, inLibrary: number | null = null) => ({
          id, title, alttitle: null, released: "2015-04-01", developers: ["Demo Works"], imageUrl: null, imageSexual: 0, rating: 7.4, inLibrary,
        });
        return [hit("v90101", `${q} (demo)`), hit("v90102", `${q} Second Season`), hit(games[0].vndbId ?? "v1", games[0].title, games[0].id)];
      }
      case "vndb_pending_changes":
        return [
          { gameId: 1, title: games[0].title, vnId: "v90001", key: "started", label: "Started", local: "2025-03-01", remote: null, change: { kind: "started", gameId: 1, date: "2025-03-01" }, suggested: true, blocked: null },
          { gameId: 1, title: games[0].title, vnId: "v90001", key: "finished", label: "Finished", local: "2025-04-10", remote: null, change: { kind: "finished", gameId: 1, date: "2025-04-10" }, suggested: true, blocked: null },
          { gameId: 2, title: games[1].title, vnId: "v90002", key: "vote", label: "My score", local: null, remote: "7", change: { kind: "vote", gameId: 2, vote: null }, suggested: false, blocked: null },
          { gameId: 2, title: games[1].title, vnId: "v90002", key: "finished", label: "Finished", local: null, remote: "2025-05-02", change: { kind: "finished", gameId: 2, date: null }, suggested: false, blocked: "VNDB's API can't clear dates, so clear it on vndb.org" },
        ];
      case "vndb_write_plan":
        return { writes: [], notSent: [] };
      case "vndb_outbox":
        return [];
      case "blacklist_info":
        return { label: "Blacklist", count: games.filter((g) => g.labels.includes("Blacklist")).length };
      case "stats_data":
        return demoStats(games);
      case "vndb_account":
        return {
          connected: true, userId: "u90001", username: "demo-reader", permissions: ["listread"],
          storage: { kind: "keyring", keyringError: null }, lastImport: null,
        };
      case "vndb_import_preview": {
        const ch = (key: string, label: string, local: string | null, remote: string | null, conflict = false) => ({ key, label, local, remote, conflict });
        return {
          username: "demo-reader", listSize: 9, upToDate: 3,
          matched: [
            { gameId: 1, title: games[0].title, vnId: "v90001", changes: [ch("vote", "My score", null, "8.5"), ch("finished", "Finished", null, "2025-04-10"), ch("labels", "Labels", "Playing", "Finished, Voted"), ch("release:r9001", "English Steam release", null, "Obtained")] },
            { gameId: 2, title: games[1].title, vnId: "v90002", changes: [ch("started", "Started", null, "2025-06-15")] },
          ],
          conflicts: [{ gameId: 3, title: games[2].title, vnId: "v90003", changes: [ch("vote", "My score", "6", "7.5", true), ch("notes", "Notes", null, "Reread the true route.")] }],
          suggestions: [
            { gameId: 7, gameTitle: games[6].title, vnId: "v90107", vnTitle: games[6].title, confidence: 1, source: "list", accept: true },
            { gameId: 8, gameTitle: games[7].title, vnId: "v90108", vnTitle: `${games[7].title}: Director's Cut`, confidence: 0.72, source: "search", accept: false },
          ],
          notInLibrary: [
            { vnId: "v90107", title: games[6].title, alttitle: null, labels: ["Stalled"], vote: null, add: true },
            { vnId: "v90201", title: "Harbor of Paper Cranes", alttitle: null, labels: ["Playing"], vote: null, add: true },
            { vnId: "v90202", title: "Midsummer Relay", alttitle: null, labels: ["Wishlist"], vote: null, add: false },
          ],
        };
      }
      case "vndb_add": {
        const vns = a.vns as { id: string; title?: string | null }[];
        return { added: vns.map((v, i) => ({ vnId: v.id, gameId: games[i % games.length].id, title: v.title ?? v.id, existed: false })), notFound: [] };
      }
      default:
        // Writes and anything else: accept and do nothing.
        return null;
    }
  });
  console.info("[choumai] mock backend active (demo data, read-only)");
}
