<!-- "Find Steam games…" (0.5.0): the games in Steam's libraries, added as Steam installs. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { canTick, searchSteamRows, steamImportItems, steamRows, tickRows, type SteamRow } from "../lib/steam";
  import { ALL_GAMES } from "../lib/types";
  import type { GameSummary } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let rows = $state<SteamRow[]>([]);
  let existing = $state<GameSummary[]>([]);
  let steamFound = $state(true);
  let phase = $state<"scanning" | "results" | "importing">("scanning");
  let error = $state("");
  let search = $state("");

  const shown = $derived(searchSteamRows(rows, search));
  const toAdd = $derived(steamImportItems(rows));
  const hiddenTicked = $derived(toAdd.length - steamImportItems(shown).length);
  const titleOf = (id: number | null) => existing.find((g) => g.id === id)?.title ?? "your library";

  async function load() {
    phase = "scanning";
    error = "";
    try {
      const [scan, games] = await Promise.all([api.steamScan(), api.listGames(ALL_GAMES)]);
      steamFound = scan.steamFound;
      existing = games;
      rows = steamRows(scan.apps);
    } catch (e) {
      error = errorText(e);
    }
    phase = "results";
  }

  async function add() {
    phase = "importing";
    error = "";
    try {
      const n = await api.steamImport(toAdd);
      await library.refresh();
      ui.toast(`Added ${n} Steam ${n === 1 ? "install" : "installs"}.`);
      onclose();
    } catch (e) {
      error = errorText(e);
      phase = "results";
    }
  }

  onMount(load);
</script>

<Dialog title="Find Steam games" {onclose} width={900}>
  {#if phase === "scanning"}
    <p class="hint">Looking through Steam's libraries…</p>
  {:else}
    {#if error}<p class="error-box">{error}</p>{/if}
    {#if !steamFound}
      <p class="hint">
        No Steam library was found on this computer (looked in ~/.local/share/Steam and ~/.steam). Steam installed as a
        Flatpak isn't supported.
      </p>
    {:else if rows.length === 0}
      <p class="hint">Steam has no games installed here.</p>
    {:else}
      <p class="hint">
        Games in Steam's libraries on this computer. A game whose release is in your library (by VNDB's Steam link) is
        ticked and added as an install of that release. Tick the other visual novels yourself: they become new games,
        which you can match to VNDB afterwards. Nothing in Steam is changed.
      </p>
      <div class="tools">
        <input class="input" type="search" placeholder="Search by name" aria-label="Search Steam games by name" bind:value={search} />
        <button class="btn small" onclick={() => tickRows(shown, true)} disabled={!shown.some((r) => canTick(r) && !r.checked)} title={search.trim() ? "Ticks the games shown by the search" : undefined}>Select all</button>
        <button class="btn small" onclick={() => tickRows(shown, false)} disabled={!shown.some((r) => canTick(r) && r.checked)} title={search.trim() ? "Unticks the games shown by the search" : undefined}>Select none</button>
      </div>
      <div class="table">
        <div class="tr th"><span></span><span>Steam game</span><span>Add to</span><span>Title of the new game</span></div>
        {#each shown as row (row.appId)}
          {@const added = row.addedGameId != null}
          <div class="tr" class:off={!row.checked}>
            <input type="checkbox" bind:checked={row.checked} disabled={!canTick(row)} aria-label="Add {row.name}" />
            <span class="game">
              <span class="name" title={row.installDir}>{row.name}</span>
              <span class="meta">
                app {row.appId} · {row.platform === "win" ? "Windows (Proton)" : row.platform === "lin" ? "Linux" : "platform not known"}
                {#if added}· already in {titleOf(row.addedGameId)}{:else if !row.installed}· not fully installed in Steam yet{/if}
              </span>
            </span>
            {#if added}
              <span class="meta">Already added</span><span></span>
            {:else}
            <select class="input" bind:value={row.target} aria-label="Where to add {row.name}">
              {#if row.matches.length}
                <optgroup label="Its release in your library">
                  {#each row.matches as m (m.gameId + m.releaseId)}
                    <option value={`r:${m.gameId}:${m.releaseId}`}>{m.gameTitle} · {m.releaseTitle}</option>
                  {/each}
                </optgroup>
              {/if}
              <option value="new">New game</option>
              <optgroup label="A game in your library (no release)">
                {#each existing as g (g.id)}<option value={`g:${g.id}`}>{g.title}</option>{/each}
              </optgroup>
            </select>
            {#if row.target === "new"}
              <input class="input" bind:value={row.title} aria-label="Title for {row.name}" />
            {:else}
              <span></span>
            {/if}
            {/if}
          </div>
        {:else}
          <p class="none hint">No Steam game here is called that.</p>
        {/each}
      </div>
    {/if}
  {/if}
  {#snippet footer()}
    <span class="grow hint">{toAdd.length} selected{hiddenTicked ? ` (${hiddenTicked} not shown by the search)` : ""}</span>
    <button class="btn" onclick={load} disabled={phase !== "results"}>Look again</button>
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={add} disabled={toAdd.length === 0 || phase !== "results"}>
      {phase === "importing" ? "Adding…" : "Add selected"}
    </button>
  {/snippet}
</Dialog>

<style>
  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 12px;
  }
  .tools .input {
    flex: 1;
    min-width: 0;
  }
  .none {
    margin: 0;
    padding: 12px;
  }
  .table {
    margin-top: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .tr {
    display: grid;
    grid-template-columns: 28px minmax(0, 1.2fr) minmax(0, 1.2fr) minmax(0, 0.9fr);
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }
  .tr:last-child {
    border-bottom: none;
  }
  .th {
    background: rgba(0, 0, 0, 0.2);
    color: var(--muted);
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .tr.off .game {
    opacity: 0.6;
  }
  .tr input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .game {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    color: var(--muted);
    font-size: 11px;
  }
  .grow {
    flex: 1;
  }
</style>
