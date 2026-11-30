<script lang="ts">
  import { library, TILE_MAX, TILE_MIN } from "../lib/stores/library.svelte";
  import { OWN_STATUS } from "../lib/releases";
  import { NOT_ON_LIST, type InstallStatus, type SortKey, type ViewMode } from "../lib/types";
  import Icon from "./Icon.svelte";

  const sortOptions: { key: SortKey; label: string }[] = [
    { key: "name", label: "Name" },
    { key: "lastPlayed", label: "Last played" },
    { key: "playtime", label: "Playtime" },
    { key: "releaseDate", label: "Release date" },
  ];

  // Dev screenshots: `?mock&filter` opens the menu.
  let filterOpen = $state(import.meta.env.DEV && new URLSearchParams(location.search).has("filter"));
  let filterEl: HTMLDivElement | undefined = $state();

  const INSTALL_STATUS: { value: InstallStatus; label: string }[] = [
    { value: "all", label: "All" },
    { value: "installed", label: "Installed" },
    { value: "notInstalled", label: "Not installed" },
  ];
  /** Ownership filter values: rlist statuses, with "Not on my list" as NOT_ON_LIST. */
  const OWNERSHIP = OWN_STATUS.map((s) => ({ value: s.value ?? NOT_ON_LIST, label: s.label }));
  const ownLabel = (v: number) => OWNERSHIP.find((o) => o.value === v)?.label ?? String(v);

  const activeFilters = $derived(
    library.labelFilter.length +
      (library.installStatus !== "all" ? 1 : 0) +
      library.ownership.length +
      library.tagInclude.length +
      library.tagExclude.length +
      (library.idFilter ? 1 : 0),
  );

  let tagSearch = $state("");
  const shownTags = $derived.by(() => {
    const q = tagSearch.trim().toLowerCase();
    const list = q ? library.allTags.filter((t) => t.name.toLowerCase().includes(q)) : library.allTags;
    // Active tags first, so they're easy to find and clear.
    return [...list].sort((a, b) => Number(!!library.tagState(b.name)) - Number(!!library.tagState(a.name))).slice(0, 200);
  });

  function clearAll() {
    library.labelFilter = [];
    library.tagInclude = [];
    library.tagExclude = [];
    library.ownership = [];
    library.idFilter = null;
    if (library.installStatus !== "all") library.setInstallStatus("all");
  }

  function onWindowClick(e: MouseEvent) {
    if (filterOpen && filterEl && !filterEl.contains(e.target as Node)) filterOpen = false;
  }

  function setSort(key: SortKey) {
    library.sortKey = key;
    library.savePref("sort_key", key);
  }
  function toggleDir() {
    library.sortAsc = !library.sortAsc;
    library.savePref("sort_asc", String(library.sortAsc));
  }
  function setView(v: ViewMode) {
    library.view = v;
    library.savePref("view_mode", v);
  }
</script>

<svelte:window onclick={onWindowClick} />

<div class="toolbar">
  <div class="filter" bind:this={filterEl}>
    <button class="ctl" class:active={activeFilters > 0} aria-expanded={filterOpen} onclick={() => (filterOpen = !filterOpen)}>
      <Icon name="filter" size={16} />
      Filter
      {#if activeFilters}<span class="badge">{activeFilters}</span>{/if}
    </button>
    {#if filterOpen}
      <div class="popover" role="menu">
        <div class="popover-title first">Install status</div>
        <div class="seg" role="radiogroup" aria-label="Install status">
          {#each INSTALL_STATUS as o (o.value)}
            <button
              role="radio"
              aria-checked={library.installStatus === o.value}
              class:active={library.installStatus === o.value}
              onclick={() => library.setInstallStatus(o.value)}>{o.label}</button
            >
          {/each}
        </div>
        <div class="popover-title">Ownership</div>
        <p class="none">Any of the game's releases · none checked = all</p>
        <div class="own-grid">
          {#each OWNERSHIP as o (o.value)}
            <label class="check">
              <input type="checkbox" checked={library.ownership.includes(o.value)} onchange={() => library.toggleOwnership(o.value)} />
              {o.label}
            </label>
          {/each}
        </div>
        <div class="popover-title">Labels</div>
        {#each library.allLabels as label (label)}
          <label class="check">
            <input
              type="checkbox"
              checked={library.labelFilter.includes(label)}
              onchange={() => library.toggleLabelFilter(label)}
            />
            {label}
          </label>
        {:else}
          <p class="none">No labels yet. Add them from a game's detail view.</p>
        {/each}
        {#if library.hideBlacklisted && library.blacklist.count > 0}
          <label class="check bl">
            <input type="checkbox" bind:checked={library.showBlacklisted} />
            Show blacklisted games for now ({library.blacklist.count})
          </label>
          <p class="none">The setting stays on. Ticking the Blacklist label above also shows them.</p>
        {/if}
        <div class="popover-title">Tags</div>
        {#if library.allTags.length}
          <input class="input tag-search" type="search" placeholder="Search tags" bind:value={tagSearch} />
          <p class="none">Click: include · again: exclude · again: clear</p>
          <div class="tag-list">
            {#each shownTags as t (t.name)}
              {@const st = library.tagState(t.name)}
              <button class="tag-row {st ?? ''}" onclick={() => library.cycleTag(t.name)} title={st === "include" ? "Included: click to exclude" : st === "exclude" ? "Excluded: click to clear" : "Click to include"}>
                <span class="mark">{st === "include" ? "+" : st === "exclude" ? "−" : ""}</span>
                <span class="tname">{t.name}</span>
                <span class="tcount">{t.count}</span>
              </button>
            {:else}
              <p class="none">No tags match.</p>
            {/each}
          </div>
        {:else}
          <p class="none">Tags appear once games are matched on VNDB.</p>
        {/if}
        {#if activeFilters}
          <button class="clear" onclick={clearAll}>Clear filters</button>
        {/if}
      </div>
    {/if}
  </div>

  <label class="search">
    <Icon name="search" size={16} />
    <input type="search" placeholder="Search your library" bind:value={library.search} />
  </label>

  <div class="spacer"></div>

  <span class="count">{library.games.length} {library.games.length === 1 ? "game" : "games"}</span>

  <div class="sort">
    <span class="label">Sort by</span>
    <select class="ctl" value={library.sortKey} onchange={(e) => setSort(e.currentTarget.value as SortKey)}>
      {#each sortOptions as o (o.key)}
        <option value={o.key}>{o.label}</option>
      {/each}
    </select>
    <button class="ctl square" title={library.sortAsc ? "Ascending" : "Descending"} onclick={toggleDir}>
      <Icon name={library.sortAsc ? "asc" : "desc"} size={16} />
    </button>
  </div>

  <label class="tile" title="Tile size" class:off={library.view !== "grid"}>
    <Icon name="grid" size={12} />
    <input
      type="range"
      min={TILE_MIN}
      max={TILE_MAX}
      step="4"
      value={library.tileSize}
      disabled={library.view !== "grid"}
      aria-label="Tile size"
      oninput={(e) => library.setTileSize(Number(e.currentTarget.value), false)}
      onchange={(e) => library.setTileSize(Number(e.currentTarget.value), true)}
    />
    <Icon name="grid" size={18} />
  </label>

  <div class="segmented" role="group" aria-label="View">
    <button class:active={library.view === "grid"} title="Grid view" onclick={() => setView("grid")}>
      <Icon name="grid" size={16} />
    </button>
    <button class:active={library.view === "list"} title="List view" onclick={() => setView("list")}>
      <Icon name="list" size={16} />
    </button>
  </div>
</div>

{#if library.hidingBlacklisted && library.blacklist.count > 0}
  <p class="bl-note">
    {library.blacklist.count} blacklisted game{library.blacklist.count === 1 ? "" : "s"} hidden ·
    <button class="link" onclick={() => (library.showBlacklisted = true)}>Show them</button>
  </p>
{:else if library.showBlacklisted && library.hideBlacklisted}
  <p class="bl-note">
    Showing blacklisted games for now ·
    <button class="link" onclick={() => (library.showBlacklisted = false)}>Hide them again</button>
  </p>
{/if}

{#if activeFilters}
  <div class="active-filters" aria-label="Active filters">
    {#if library.idFilter}
      <button class="fchip" onclick={() => (library.idFilter = null)} title="From My Stats">
        {library.idFilter.label} <span aria-hidden="true">×</span>
      </button>
    {/if}
    {#if library.installStatus !== "all"}
      <button class="fchip" onclick={() => library.setInstallStatus("all")}>
        {library.installStatus === "installed" ? "Installed" : "Not installed"} <span aria-hidden="true">×</span>
      </button>
    {/if}
    {#each library.ownership as o (o)}
      <button class="fchip" onclick={() => library.toggleOwnership(o)}>Owned: {ownLabel(o)} <span aria-hidden="true">×</span></button>
    {/each}
    {#each library.labelFilter as l (l)}
      <button class="fchip" onclick={() => library.toggleLabelFilter(l)}>Label: {l} <span aria-hidden="true">×</span></button>
    {/each}
    {#each library.tagInclude as t (t)}
      <button class="fchip inc" onclick={() => library.clearTag(t)}>+ {t} <span aria-hidden="true">×</span></button>
    {/each}
    {#each library.tagExclude as t (t)}
      <button class="fchip exc" onclick={() => library.clearTag(t)}>− {t} <span aria-hidden="true">×</span></button>
    {/each}
    <button class="fclear" onclick={clearAll}>Clear all</button>
  </div>
{/if}


<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 20px 28px 16px;
  }
  .filter {
    position: relative;
  }
  .badge {
    display: inline-grid;
    place-items: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: rgba(255, 255, 255, 0.22);
    font-size: 11px;
    font-weight: 700;
  }
  .popover {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    z-index: 20;
    width: 340px;
    max-height: calc(100vh - 150px);
    overflow-y: auto;
    padding: 10px;
    border-radius: var(--radius);
    border: 1px solid var(--border-strong);
    background: var(--surface);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.4);
  }
  .popover-title {
    margin-top: 6px;
    padding: 8px 6px 6px;
    border-top: 1px solid var(--border);
    color: var(--muted);
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .popover-title.first {
    margin-top: 0;
    padding-top: 2px;
    border-top: none;
  }
  .seg {
    display: flex;
    padding: 2px;
    margin: 0 6px 4px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: rgba(0, 0, 0, 0.15);
  }
  .seg button {
    flex: 1;
    padding: 5px 6px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .seg button.active {
    background: var(--accent);
    color: var(--text-strong);
  }
  .own-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px;
    border-radius: 6px;
    cursor: pointer;
  }
  .check:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .check input {
    accent-color: var(--accent);
  }
  .none {
    margin: 4px 6px;
    color: var(--muted);
    font-size: 12px;
  }
  .clear {
    width: 100%;
    margin-top: 6px;
    padding: 6px;
    border: none;
    border-top: 1px solid var(--border);
    background: none;
    color: var(--accent-strong);
    text-align: left;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    width: min(360px, 40vw);
    height: 36px;
    padding: 0 16px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--muted);
    transition: border-color 0.15s, background 0.15s;
  }
  .search:focus-within {
    border-color: var(--accent);
    background: var(--surface-2);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: none;
    color: var(--text);
  }
  .search input::placeholder {
    color: var(--muted);
  }
  .spacer {
    flex: 1;
  }
  .count {
    color: var(--muted);
    font-size: 13px;
  }
  .sort {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .sort .label {
    color: var(--muted);
    font-size: 13px;
  }
  select.ctl {
    padding-right: 8px;
  }
  .square {
    width: 34px;
    padding: 0;
    justify-content: center;
  }
  .tile {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .tile.off {
    opacity: 0.45;
  }
  .tile input {
    width: 96px;
    accent-color: var(--accent);
  }
  .segmented {
    display: flex;
    padding: 2px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .segmented button {
    display: grid;
    place-items: center;
    width: 32px;
    height: 28px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }
  .segmented button.active {
    background: var(--accent);
    color: var(--text-strong);
  }
  .tag-search {
    width: 100%;
    margin: 2px 0 4px;
  }
  .tag-list {
    display: flex;
    flex-direction: column;
    max-height: 240px;
    overflow-y: auto;
  }
  .tag-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 6px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    text-align: left;
    font-size: 13px;
  }
  .tag-row:hover {
    background: rgba(255, 255, 255, 0.06);
  }
  .tag-row .mark {
    width: 12px;
    font-weight: 800;
  }
  .tag-row.include {
    color: #7fcf9f;
  }
  .tag-row.exclude {
    color: #f38c74;
    text-decoration: line-through;
  }
  .tname {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tcount {
    color: var(--muted);
    font-size: 11px;
  }
  .active-filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: -4px 0 16px;
  }
  .fchip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    color: var(--text);
    font-size: 12px;
  }
  .fchip.inc {
    border-color: rgba(127, 207, 159, 0.5);
  }
  .fchip.exc {
    border-color: rgba(243, 140, 116, 0.5);
  }
  .fclear {
    padding: 0;
    border: none;
    background: none;
    color: var(--muted);
    font-size: 12px;
    text-decoration: underline;
  }
  .check.bl {
    margin-top: 6px;
  }
  .bl-note {
    margin: -4px 28px 10px;
    color: var(--muted);
    font-size: 12px;
  }
  .bl-note .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 12px;
  }
  .bl-note .link:hover {
    text-decoration: underline;
  }
</style>
