// Releases tab logic (pure, unit-tested in releases.test.ts with `npm run test:ui`).
// Keep this file free of runtime imports so Node can run it directly.
import type { ExtLink, Install, Ownership, ReleaseInfo } from "./types";

/** Pending, Obtained or On loan. */
export function isOwned(o: Ownership | null | undefined): boolean {
  return o?.status === 1 || o?.status === 2 || o?.status === 3;
}

export const OWN_STATUS: { value: Ownership["status"]; label: string }[] = [
  { value: null, label: "Not on my list" },
  { value: 0, label: "Unknown" },
  { value: 1, label: "Pending" },
  { value: 2, label: "Obtained" },
  { value: 3, label: "On loan" },
  { value: 4, label: "Deleted" },
];

export function ownStatusLabel(o: Ownership | null | undefined): string | null {
  if (o?.status == null) return null;
  return OWN_STATUS.find((s) => s.value === o.status)?.label ?? null;
}

export interface ReleaseFilter {
  ownedOnly: boolean;
  /** Empty = all languages. */
  languages: string[];
  /** Empty = all platforms. */
  platforms: string[];
}

export function filterReleases(releases: ReleaseInfo[], f: ReleaseFilter): ReleaseInfo[] {
  return releases.filter(
    (r) =>
      (!f.ownedOnly || isOwned(r.ownership)) &&
      (f.languages.length === 0 || r.languages.some((l) => f.languages.includes(l.lang))) &&
      (f.platforms.length === 0 || r.platforms.some((p) => f.platforms.includes(p))),
  );
}

export interface LanguageGroup {
  lang: string;
  releases: ReleaseInfo[];
  /** One of my languages: starts expanded. */
  mine: boolean;
}

/**
 * Groups by language like VNDB's release list. A multi-language release appears
 * in every group it belongs to. My languages come first (in the order given),
 * then the rest by size. When a language filter is active, only those groups show.
 */
export function groupByLanguage(releases: ReleaseInfo[], myLanguages: string[], onlyLanguages: string[] = []): LanguageGroup[] {
  const groups = new Map<string, ReleaseInfo[]>();
  for (const r of releases) {
    for (const lang of new Set(r.languages.map((l) => l.lang))) {
      if (onlyLanguages.length && !onlyLanguages.includes(lang)) continue;
      if (!groups.has(lang)) groups.set(lang, []);
      groups.get(lang)!.push(r);
    }
  }
  const rank = (lang: string) => {
    const i = myLanguages.indexOf(lang);
    return i < 0 ? Number.MAX_SAFE_INTEGER : i;
  };
  return [...groups.entries()]
    .map(([lang, rs]) => ({ lang, releases: rs, mine: myLanguages.includes(lang) }))
    .sort((a, b) => rank(a.lang) - rank(b.lang) || b.releases.length - a.releases.length || a.lang.localeCompare(b.lang));
}

/** Every language and platform present, most common first (for the filter chips). */
export function chipOptions(releases: ReleaseInfo[]): { languages: string[]; platforms: string[] } {
  const count = (keys: string[][]) => {
    const m = new Map<string, number>();
    for (const ks of keys) for (const k of new Set(ks)) m.set(k, (m.get(k) ?? 0) + 1);
    return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([k]) => k);
  };
  return {
    languages: count(releases.map((r) => r.languages.map((l) => l.lang))),
    platforms: count(releases.map((r) => r.platforms)),
  };
}

/**
 * Chips that can still match something: each row lists values present in this
 * VN's releases under the *other* active filters, plus anything already selected
 * (so it can be turned off).
 */
export function facetChips(releases: ReleaseInfo[], f: ReleaseFilter): { languages: string[]; platforms: string[] } {
  const keep = (opts: string[], selected: string[]) => [...opts, ...selected.filter((s) => !opts.includes(s))];
  return {
    languages: keep(chipOptions(filterReleases(releases, { ...f, languages: [] })).languages, f.languages),
    platforms: keep(chipOptions(filterReleases(releases, { ...f, platforms: [] })).platforms, f.platforms),
  };
}

/** Extlinks that aren't shops (wikis, socials, databases). */
const NOT_STORES = new Set([
  "website", "wikidata", "wikipedia", "twitter", "x", "youtube", "pixiv", "anison", "egs", "erotrail", "vgmdb",
  "mobygames", "gamefaqs", "encubed", "renai", "melonbooks_wiki", "patreon", "patreonp", "substar", "fanbox",
  "fantia", "boosty", "ci-en", "kofi", "afdian", "discord", "facebook", "instagram", "tumblr", "vk", "weibo",
]);

export interface StoreOption {
  /** VNDB site key, stored in obtained_from_store */
  value: string;
  label: string;
  url: string | null;
}

/** Store picker options for a release: its shop links (deduplicated by site), in VNDB's order. */
export function storeOptions(extlinks: ExtLink[], current?: string | null): StoreOption[] {
  const seen = new Set<string>();
  const out: StoreOption[] = [];
  for (const l of extlinks) {
    if (!l.name || NOT_STORES.has(l.name) || seen.has(l.name)) continue;
    seen.add(l.name);
    out.push({ value: l.name, label: l.label || l.name, url: l.url });
  }
  // A stored value that isn't a link here (or free text from "Other…") stays selectable.
  if (current && !seen.has(current)) out.push({ value: current, label: current, url: null });
  return out;
}

/** "English 1st Offence + 18+ patch": install name plus applied patches. */
export function installLabel(i: Pick<Install, "name" | "patches">): string {
  return [i.name, ...i.patches.map((p) => p.title)].join(" + ");
}

/** Installs with no linked release, for the Releases tab's "Unlinked installs" section. */
export function unlinkedInstalls(installs: Install[]): Install[] {
  return installs.filter((i) => !i.archived && !i.releaseId);
}
