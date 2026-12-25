// Steam installs (0.5.0): an install with a Steam app ID launches through Steam.
// The same parsing as the backend's `steam::parse_app_id` (which is the one that decides).

import type { ExtLink, SteamFound, SteamImport } from "./types";

const LINKS: [host: string, marker: string][] = [
  ["store.steampowered.com", "/app/"],
  ["steamcommunity.com", "/app/"],
  ["steamdb.info", "/app/"],
  ["steam://", "rungameid/"],
  ["steam://", "run/"],
  ["steam://", "launch/"],
];

function digits(s: string): number | null {
  const d = /^\d{1,10}/.exec(s)?.[0];
  const n = d ? Number(d) : 0;
  return n > 0 && n <= 0xffffffff ? n : null;
}

/** A Steam app ID from a number, a store/community link or a `steam://rungameid/…` link. */
export function parseSteamAppId(text: string): number | null {
  const t = text.trim();
  if (/^\d+$/.test(t)) return t.length <= 10 ? digits(t) : null;
  const lower = t.toLowerCase();
  for (const [host, marker] of LINKS) {
    const h = lower.indexOf(host);
    if (h < 0) continue;
    const m = lower.indexOf(marker, h);
    if (m >= 0) return digits(t.slice(m + marker.length));
  }
  return null;
}

/** The Steam app a release is sold as, from its VNDB store links (`name: "steam"`). */
export function steamAppOf(extlinks: ExtLink[]): number | null {
  for (const l of extlinks) {
    if (l.name !== "steam") continue;
    const id = parseSteamAppId(l.url);
    if (id) return id;
  }
  return null;
}

/** Steam games are ended with a signal: no "Quit?" dialog, so nothing gets saved. */
export const STEAM_STOP_HINT = "Stop closes a Steam game immediately, so save first.";

/** What stands where other installs show their executable. */
export function steamLabel(appId: number): string {
  return `Steam · app ${appId}`;
}

// "Find Steam games…": where each found game goes.

/** A row's destination: a release of a library game, an existing game (unlinked), or a new game. */
export type SteamTarget = `r:${number}:${string}` | `g:${number}` | "new";

export interface SteamRow extends SteamFound {
  checked: boolean;
  target: SteamTarget;
  /** The new game's title (target "new") */
  title: string;
}

/**
 * The rows as the dialog first shows them: a game goes to its first matching release, else
 * becomes a new game. Only games matched to a release (by VNDB's Steam link) start ticked:
 * the others may well not be visual novels.
 */
export function steamRows(found: SteamFound[]): SteamRow[] {
  return found.map((f) => ({
    ...f,
    checked: canTick(f) && f.matches.length > 0,
    target: f.matches.length ? (`r:${f.matches[0].gameId}:${f.matches[0].releaseId}` as const) : "new",
    title: f.name,
  }));
}

/** Not games that are already added, nor ones Steam hasn't finished installing. */
export function canTick(row: SteamFound): boolean {
  return row.installed && row.addedGameId == null;
}

/** "Select all" / "Select none" for these rows; rows that can't be ticked stay as they are. */
export function tickRows(rows: SteamRow[], checked: boolean): void {
  for (const r of rows) if (canTick(r)) r.checked = checked;
}

/** The rows whose name contains the search text. The same objects, so ticks outlive a search. */
export function searchSteamRows(rows: SteamRow[], search: string): SteamRow[] {
  const q = search.trim().toLowerCase();
  return q ? rows.filter((r) => r.name.toLowerCase().includes(q)) : rows;
}

/** What to send for the ticked rows, shown by the search or not. Rows that can't be ticked are never sent. */
export function steamImportItems(rows: SteamRow[]): SteamImport[] {
  return rows
    .filter((r) => r.checked && canTick(r))
    .map((r) => {
      const [kind, game, ...rest] = r.target.split(":");
      return {
        appId: r.appId,
        title: r.title.trim() || r.name,
        gameId: kind === "new" ? null : Number(game),
        releaseId: kind === "r" ? rest.join(":") : null,
        platform: r.platform,
      };
    });
}
