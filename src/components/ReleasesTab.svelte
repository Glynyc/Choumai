<!-- Releases tab, modelled on VNDB's release list. All install management lives here. -->
<script lang="ts">
  import { api, errorText, pickExecutable } from "../lib/api";
  import { formatDate, languageName, platformName } from "../lib/format";
  import {
    facetChips,
    filterReleases,
    groupByLanguage,
    installLabel,
    isOwned,
    ownStatusLabel,
    unlinkedInstalls,
  } from "../lib/releases";
  import { steamLabel } from "../lib/steam";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { GameDetail, Install, ReleaseInfo, ReleasesData } from "../lib/types";
  import Icon from "./Icon.svelte";
  import InstallDialog from "./InstallDialog.svelte";
  import PlatformIcon from "./PlatformIcon.svelte";
  import ReleaseDetails from "./ReleaseDetails.svelte";

  let {
    game,
    onchanged,
    onmatch,
    onlaunch,
  }: {
    game: GameDetail;
    onchanged: (opts?: { select?: number }) => Promise<void>;
    onmatch: () => void;
    onlaunch: (installId: number) => void;
  } = $props();

  let data = $state<ReleasesData | null>(null);
  let error = $state("");

  async function load() {
    try {
      data = await api.getReleases(game.id);
      error = "";
    } catch (e) {
      error = errorText(e);
    }
  }

  $effect(() => {
    game.id;
    game.installs; // installs changed (added, linked, archived): ownership/installed state may too
    vndb.version;
    load();
  });

  async function changed(opts?: { select?: number }) {
    await onchanged(opts);
    await load();
  }

  // Filters
  let ownedOnly = $state(false);
  let langFilter = $state<string[]>([]);
  let platFilter = $state<string[]>([]);
  const toggle = (list: string[], v: string) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

  const releases = $derived(data?.releases ?? []);
  const chips = $derived(facetChips(releases, { ownedOnly, languages: langFilter, platforms: platFilter }));
  const filtered = $derived(filterReleases(releases, { ownedOnly, languages: langFilter, platforms: platFilter }));
  const groups = $derived(groupByLanguage(filtered, data?.myLanguages ?? [], langFilter));

  /** Collapsed/expanded overrides; default is "expanded if one of my languages". */
  let expandedOverride = $state<Record<string, boolean>>({});
  const isExpanded = (lang: string, mine: boolean) => expandedOverride[lang] ?? (mine || langFilter.length > 0);
  /** Open row, keyed by group so a multi-language release only opens once. */
  // Dev only (mock backend): `&row=en:r9003` opens a row, for screenshots.
  let openRow = $state<string | null>(import.meta.env.DEV ? new URLSearchParams(location.search).get("row") : null);

  const unlinked = $derived(unlinkedInstalls(game.installs));
  const linkTargets = $derived(releases.filter((r) => !r.patch));
  let editing = $state<Install | null>(null);

  async function addInstall() {
    const exe = await pickExecutable();
    if (!exe) return;
    try {
      const id = await api.addInstall(game.id, exe);
      await changed({ select: id });
      ui.toast("Added an unlinked install. Link it to its release below.");
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  async function link(installId: number, releaseId: string) {
    if (!releaseId) return;
    try {
      await api.linkInstall(installId, releaseId);
      await changed();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  function edition(r: ReleaseInfo): string | null {
    return r.rtype === "complete" ? null : r.rtype === "partial" ? "Partial" : r.rtype === "trial" ? "Trial" : r.rtype;
  }
  const mtlIn = (r: ReleaseInfo, lang: string) => r.languages.some((l) => l.lang === lang && l.mtl);
</script>

{#if game.vndbId && error}
  <p class="error-box">{error}</p>
{:else if game.vndbId && data === null}
  <p class="muted">Loading…</p>
{:else if game.vndbId}
  {#if releases.length === 0}
    <p class="muted">No releases cached yet. Use “Refresh from VNDB” above.</p>
  {:else}
    <div class="filters">
      <label class="check"><input type="checkbox" bind:checked={ownedOnly} /> Owned only</label>
      {#if chips.languages.length > 1 || langFilter.length}
      <div class="chips" aria-label="Languages">
        {#each chips.languages as l (l)}
          <button class="chip" class:on={langFilter.includes(l)} onclick={() => (langFilter = toggle(langFilter, l))}>{languageName(l)}</button>
        {/each}
      </div>
      {/if}
      {#if chips.platforms.length > 1 || platFilter.length}
      <div class="chips" aria-label="Platforms">
        {#each chips.platforms as p (p)}
          <button class="chip" class:on={platFilter.includes(p)} onclick={() => (platFilter = toggle(platFilter, p))}>{platformName(p)}</button>
        {/each}
      </div>
      {/if}
    </div>

    {#if groups.length === 0}
      <p class="muted">No releases match these filters.</p>
    {/if}

    {#each groups as g (g.lang)}
      {@const expanded = isExpanded(g.lang, g.mine)}
      <section class="group">
        <button class="group-head" aria-expanded={expanded} onclick={() => (expandedOverride[g.lang] = !expanded)}>
          <span class="chev" class:down={expanded}><Icon name="chevron" size={14} /></span>
          <span class="lang">{languageName(g.lang)}</span>
          <span class="count">{g.releases.length}</span>
          {#if g.mine}<span class="mine">My language</span>{/if}
        </button>
        {#if expanded}
          {#each g.releases as r (r.id)}
            {@const key = `${g.lang}:${r.id}`}
            {@const own = ownStatusLabel(r.ownership)}
            <div class="rel" class:owned={isOwned(r.ownership)} class:open={openRow === key}>
              <button class="row" aria-expanded={openRow === key} onclick={() => (openRow = openRow === key ? null : key)}>
                <span class="date">{formatDate(r.released)}</span>
                <span class="age">{r.minage != null ? `${r.minage}+` : ""}</span>
                <span class="plats" title={r.platforms.map(platformName).join(", ")}>
                  {#each r.platforms.slice(0, 2) as p (p)}<PlatformIcon code={p} />{/each}
                  {#if r.platforms.length > 2}<span class="more">+{r.platforms.length - 2}</span>{/if}
                </span>
                <span class="main">
                  <span class="title" title={r.alttitle ?? r.title}>{r.title}</span>
                  <span class="flags">
                    {#if edition(r)}<span class="flag">{edition(r)}</span>{/if}
                    {#if r.patch}<span class="flag patch">Patch</span>{/if}
                    {#if !r.official}<span class="flag">Unofficial</span>{/if}
                    {#if mtlIn(r, g.lang)}<span class="flag warn">MTL</span>{/if}
                    {#if r.freeware}<span class="flag">Freeware</span>{/if}
                    {#if r.uncensored === true}<span class="flag">Uncensored</span>{:else if r.uncensored === false}<span class="flag">Censored</span>{/if}
                    {#if r.ownership?.drm === 0}<span class="flag good">DRM-free</span>{:else if r.ownership?.drm === 1}<span class="flag warn">DRM</span>{/if}
                  </span>
                </span>
                <span class="own">
                  {#if r.installIds.length}<span class="installed" title="Installed"><Icon name="check" size={13} /> Installed</span>{/if}
                  {#if r.appliedTo.length}<span class="installed">Applied</span>{/if}
                  {#if own}<span class="status s{r.ownership?.status}">{own}</span>{/if}
                </span>
              </button>
              {#if openRow === key}
                {#key r}
                  <ReleaseDetails {game} release={r} onchanged={() => changed()} {onlaunch} />
                {/key}
              {/if}
            </div>
          {/each}
        {/if}
      </section>
    {/each}
  {/if}
{:else}
  <div class="unmatched">
    <p>This game isn't matched on VNDB, so there are no releases to show yet.</p>
    <button class="btn primary" onclick={onmatch}>Match to VNDB</button>
  </div>
{/if}

<section class="unlinked">
  <div class="unlinked-head">
    <h3>{game.vndbId ? "Unlinked installs" : "Installs"}</h3>
    <button class="btn small" onclick={addInstall}><Icon name="plus" size={14} /> Add install</button>
  </div>
  {#if unlinked.length === 0}
    <p class="muted small">
      {game.vndbId ? "Every install is linked to a release." : "No installs yet. Add one by picking the game's executable."}
    </p>
  {/if}
  {#each unlinked as i (i.id)}
    <div class="inst">
      <div class="inst-text">
        <span class="iname">{installLabel(i)}</span>
        <span class="path mono" title={i.steamAppId != null ? undefined : i.exePath}>{i.steamAppId != null ? steamLabel(i.steamAppId) : i.exePath}</span>
      </div>
      {#if linkTargets.length}
        <select class="input small" value="" onchange={(e) => link(i.id, e.currentTarget.value)} aria-label="Link {i.name} to a release">
          <option value="">Link to release…</option>
          {#each linkTargets as r (r.id)}
            <option value={r.id}>{formatDate(r.released)} · {r.title} ({r.languages.map((l) => l.lang).join(", ")} · {r.platforms.join(", ")})</option>
          {/each}
        </select>
      {/if}
      <button class="icon-btn" title="Edit install" onclick={() => (editing = i)}><Icon name="edit" size={16} /></button>
    </div>
  {/each}
</section>

{#if editing}
  <InstallDialog
    install={editing}
    onclose={() => (editing = null)}
    onsaved={() => changed()}
    onarchived={async () => {
      editing = null;
      await changed();
    }}
  />
{/if}

<style>
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 12px;
  }
  .filters {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 14px;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .chip {
    padding: 3px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-size: 12px;
  }
  .chip.on {
    border-color: var(--accent);
    background: rgba(111, 139, 179, 0.2);
    color: var(--text-strong);
  }
  .group {
    margin-bottom: 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 8px 12px;
    border: none;
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-strong);
    font-weight: 600;
    text-align: left;
  }
  .chev {
    display: inline-flex;
    transform: rotate(-90deg);
    transition: transform 0.15s;
  }
  .chev.down {
    transform: none;
  }
  .count {
    padding: 0 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--muted);
    font-size: 11px;
  }
  .mine {
    margin-left: auto;
    color: var(--accent-strong);
    font-size: 11px;
    font-weight: 500;
  }
  .rel {
    border-top: 1px solid var(--border);
  }
  .rel.owned .title {
    color: var(--accent-strong);
  }
  .row {
    display: grid;
    grid-template-columns: 82px 30px 92px minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 12px;
    border: none;
    background: none;
    text-align: left;
    font-size: 13px;
  }
  .row:hover,
  .rel.open .row {
    background: rgba(111, 139, 179, 0.08);
  }
  .date,
  .age {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .plats {
    display: flex;
    align-items: center;
    gap: 3px;
    overflow: hidden;
  }
  .more {
    color: var(--muted);
    font-size: 10.5px;
  }
  .title {
    overflow: hidden;
    color: var(--text-strong);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .main {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 3px;
  }
  .flags {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .flags:empty {
    display: none;
  }
  .own {
    display: flex;
    gap: 4px;
    white-space: nowrap;
  }
  .flag,
  .status,
  .installed {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 5px;
    border: 1px solid var(--border);
    color: var(--muted);
    font-size: 10.5px;
  }
  .flag.patch {
    color: #b9a6f0;
  }
  .flag.warn {
    color: #f3a874;
  }
  .flag.good {
    color: #7fcf9f;
  }
  .installed {
    color: #7fcf9f;
    border-color: rgba(127, 207, 159, 0.35);
  }
  .status {
    color: var(--text-strong);
  }
  .status.s2 {
    border-color: rgba(127, 207, 159, 0.5);
  }
  .status.s1,
  .status.s3 {
    border-color: rgba(243, 207, 116, 0.5);
  }
  .unmatched {
    padding: 18px;
    border: 1px dashed var(--border-strong);
    border-radius: 12px;
    text-align: center;
  }
  .unlinked {
    margin-top: 18px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .unlinked-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  h3 {
    margin: 0;
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .inst {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 0;
  }
  .inst-text {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
  }
  .iname {
    color: var(--text-strong);
    font-weight: 600;
  }
  .path {
    overflow: hidden;
    color: var(--muted);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  select.small {
    max-width: 220px;
    font-size: 12px;
  }
</style>
