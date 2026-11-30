import { api, errorText } from "../api";
import { ALL_GAMES, type BlacklistInfo, type RecentGame, type GameSummary, type InstallStatus, type LibraryTag, type ListQuery, type SortKey, type ViewMode } from "../types";
import { ui } from "./ui.svelte";
import { vndb } from "./vndb.svelte";

export type TagState = "include" | "exclude" | null;

const SORT_KEYS: SortKey[] = ["name", "lastPlayed", "playtime", "releaseDate"];

/** Grid card minimum width (px): the tile size slider. Keep in sync with scripts/check-grid-inner.mjs. */
export const TILE_MIN = 120;
export const TILE_MAX = 280;
export const TILE_DEFAULT = 168;

/** Continue playing: how many recently played games are fetched (as many as fit in a row are shown). */
export const RECENT_LIMIT = 8;

class Library {
  games = $state<GameSummary[]>([]);
  allLabels = $state<string[]>([]);
  loaded = $state(false);
  totalCount = $state(0);
  /** Continue playing: the most recently played games, newest first. */
  recent = $state<RecentGame[]>([]);
  /** Continue playing collapsed (saved as `continue_collapsed`). */
  continueCollapsed = $state(false);
  /** Dim the covers of games with no active install (Settings → Library; default on). */
  dimUninstalled = $state(true);

  search = $state("");
  sortKey = $state<SortKey>("name");
  sortAsc = $state(true);
  view = $state<ViewMode>("grid");
  tileSize = $state(TILE_DEFAULT);
  labelFilter = $state<string[]>([]);
  installStatus = $state<InstallStatus>("all");
  /** rlist statuses (and NOT_ON_LIST); none = all */
  ownership = $state<number[]>([]);
  /** VNDB tags: games must have every included tag and none of the excluded ones. */
  tagInclude = $state<string[]>([]);
  tagExclude = $state<string[]>([]);
  allTags = $state<LibraryTag[]>([]);

  /** Setting "Hide blacklisted games" (default on): library, tag counts and My Stats. */
  hideBlacklisted = $state(true);
  /** Filter menu: show them for now, without changing the setting. */
  showBlacklisted = $state(false);
  blacklist = $state<BlacklistInfo>({ label: null, count: 0 });
  /** Hidden right now: the setting, unless shown for now or the Blacklist label is ticked in the filter. */
  hidingBlacklisted = $derived(
    this.hideBlacklisted &&
      !this.showBlacklisted &&
      !(this.blacklist.label !== null && this.labelFilter.includes(this.blacklist.label)),
  );

  /** My Stats click-through: only these games, with a chip label like "Store: demostore". */
  idFilter = $state<{ label: string; ids: number[] } | null>(null);

  selectedId = $state<number | null>(null);

  query = $derived<ListQuery>({
    search: this.search,
    sort: this.sortKey,
    asc: this.sortAsc,
    labels: this.labelFilter,
    installStatus: this.installStatus,
    ownership: this.ownership,
    tagsInclude: this.tagInclude,
    tagsExclude: this.tagExclude,
    maxSpoiler: vndb.spoilerLevel,
    gameIds: this.idFilter?.ids ?? null,
    hideBlacklisted: this.hidingBlacklisted,
  });

  hasFilters = $derived(
    this.search.trim() !== "" ||
      this.labelFilter.length > 0 ||
      this.installStatus !== "all" ||
      this.ownership.length > 0 ||
      this.tagInclude.length > 0 ||
      this.tagExclude.length > 0 ||
      this.idFilter !== null,
  );

  tagState(name: string): TagState {
    return this.tagInclude.includes(name) ? "include" : this.tagExclude.includes(name) ? "exclude" : null;
  }

  /** Click cycle: include → exclude → clear. */
  cycleTag(name: string) {
    const st = this.tagState(name);
    this.tagInclude = this.tagInclude.filter((t) => t !== name);
    this.tagExclude = this.tagExclude.filter((t) => t !== name);
    if (st === null) this.tagInclude = [...this.tagInclude, name];
    else if (st === "include") this.tagExclude = [...this.tagExclude, name];
  }

  clearTag(name: string) {
    this.tagInclude = this.tagInclude.filter((t) => t !== name);
    this.tagExclude = this.tagExclude.filter((t) => t !== name);
  }

  #seq = 0;

  /** Reloads the list for the current query. Out-of-order responses are dropped. */
  async refresh() {
    const seq = ++this.#seq;
    try {
      const [games, labels, tags, all, blacklist, recent] = await Promise.all([
        api.listGames($state.snapshot(this.query)),
        api.listLabels(),
        api.listTags(vndb.spoilerLevel, !vndb.hideSexualTags, this.hidingBlacklisted),
        this.hasFilters
          ? api.listGames(ALL_GAMES)
          : null,
        api.blacklistInfo().catch(() => ({ label: null, count: 0 })),
        api.continuePlaying(RECENT_LIMIT, this.hidingBlacklisted).catch(() => [] as RecentGame[]),
      ]);
      if (seq !== this.#seq) return;
      this.games = games;
      this.allLabels = labels;
      this.allTags = tags;
      this.blacklist = blacklist;
      this.recent = recent;
      this.totalCount = all ? all.length : games.length;
      // Drop filters for labels that no longer exist.
      const stale = this.labelFilter.filter((l) => !labels.includes(l));
      if (stale.length) this.labelFilter = this.labelFilter.filter((l) => labels.includes(l));
      this.loaded = true;
    } catch (e) {
      ui.toast(`Couldn't load the library: ${errorText(e)}`, "error");
    }
  }

  /** Restores view and sort from saved settings. */
  async loadPrefs() {
    try {
      const s = await api.getSettings();
      if (s.view_mode === "grid" || s.view_mode === "list") this.view = s.view_mode;
      if (SORT_KEYS.includes(s.sort_key as SortKey)) this.sortKey = s.sort_key as SortKey;
      if (s.sort_asc) this.sortAsc = s.sort_asc === "true";
      if (s.hide_blacklisted) this.hideBlacklisted = s.hide_blacklisted !== "false";
      this.continueCollapsed = s.continue_collapsed === "true";
      this.dimUninstalled = s.dim_uninstalled !== "false";
      const tile = Number(s.tile_size);
      if (tile >= TILE_MIN && tile <= TILE_MAX) this.tileSize = tile;
      if (s.install_status === "all" || s.install_status === "installed" || s.install_status === "notInstalled")
        this.installStatus = s.install_status;
      else if (s.installed_only === "true") this.installStatus = "installed"; // setting from before the split
    } catch {
      // Defaults are fine.
    }
  }

  setInstallStatus(v: InstallStatus) {
    this.installStatus = v;
    this.savePref("install_status", v);
  }

  toggleOwnership(status: number) {
    this.ownership = this.ownership.includes(status)
      ? this.ownership.filter((s) => s !== status)
      : [...this.ownership, status].sort((a, b) => a - b);
  }

  /** Live while dragging; `save` on release. */
  setTileSize(px: number, save: boolean) {
    this.tileSize = Math.min(TILE_MAX, Math.max(TILE_MIN, Math.round(px)));
    if (save) this.savePref("tile_size", String(this.tileSize));
  }

  toggleContinue() {
    this.continueCollapsed = !this.continueCollapsed;
    this.savePref("continue_collapsed", String(this.continueCollapsed));
  }

  setDimUninstalled(v: boolean) {
    this.dimUninstalled = v;
    this.savePref("dim_uninstalled", String(v));
  }

  setHideBlacklisted(v: boolean) {
    this.hideBlacklisted = v;
    this.savePref("hide_blacklisted", String(v));
  }

  savePref(
    key: "view_mode" | "sort_key" | "sort_asc" | "install_status" | "tile_size" | "hide_blacklisted" | "continue_collapsed" | "dim_uninstalled",
    value: string,
  ) {
    api.setSetting(key, value).catch(() => {});
  }

  toggleLabelFilter(label: string) {
    this.labelFilter = this.labelFilter.includes(label)
      ? this.labelFilter.filter((l) => l !== label)
      : [...this.labelFilter, label];
  }

  /** Tab the modal opens on (read once when it opens). */
  openTab = $state<"info" | "releases" | "characters" | "routes">("info");

  /** Clears search and filters for a click-through (the saved install-status setting is kept). */
  #resetFilters() {
    this.search = "";
    this.labelFilter = [];
    this.ownership = [];
    this.tagInclude = [];
    this.tagExclude = [];
    this.installStatus = "all";
    this.idFilter = null;
  }

  /** Opens the library showing exactly these games (My Stats). */
  showGames(label: string, ids: number[]) {
    this.#resetFilters();
    this.idFilter = { label, ids };
    ui.page = "library";
  }

  /** Opens the library filtered by one tag (My Stats). */
  showTag(name: string) {
    this.#resetFilters();
    this.tagInclude = [name];
    ui.page = "library";
  }

  open(id: number, tab: "info" | "releases" | "characters" | "routes" = "info") {
    this.openTab = tab;
    this.selectedId = id;
  }

  close() {
    this.selectedId = null;
  }
}

export const library = new Library();
