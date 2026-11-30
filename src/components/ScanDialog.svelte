<script lang="ts">
  import { ALL_GAMES } from "../lib/types";
  import { onMount } from "svelte";
  import { api, errorText, pickFolder } from "../lib/api";
  import { formatBytes } from "../lib/format";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { GameSummary, ScanCandidate } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let { onclose }: { onclose: () => void } = $props();

  interface Row extends ScanCandidate {
    checked: boolean;
    title: string;
    /** "" = new game, otherwise an existing game id */
    target: string;
  }

  let folder = $state<string | null>(null);
  let rows = $state<Row[]>([]);
  let existing = $state<GameSummary[]>([]);
  let phase = $state<"picking" | "scanning" | "results" | "importing">("picking");
  let error = $state("");

  const checkedCount = $derived(rows.filter((r) => r.checked).length);

  async function choose() {
    phase = "picking";
    const path = await pickFolder("Choose a folder that contains your games");
    if (!path) {
      if (!folder) onclose();
      else phase = "results";
      return;
    }
    folder = path;
    phase = "scanning";
    error = "";
    try {
      const [found, games] = await Promise.all([
        api.scanFolder(path),
        api.listGames(ALL_GAMES),
      ]);
      existing = games;
      rows = found.map((c) => ({
        ...c,
        checked: c.recommended && !c.alreadyAdded,
        title: c.suggestedTitle,
        target: "",
      }));
      phase = "results";
    } catch (e) {
      error = errorText(e);
      phase = "results";
    }
  }

  async function importChecked() {
    phase = "importing";
    error = "";
    try {
      const items = rows
        .filter((r) => r.checked)
        .map((r) => ({ exePath: r.exePath, title: r.title.trim() || r.suggestedTitle, gameId: r.target ? Number(r.target) : null }));
      const n = await api.importScan(items);
      await library.refresh();
      ui.toast(`Added ${n} ${n === 1 ? "install" : "installs"}.`);
      onclose();
    } catch (e) {
      error = errorText(e);
      phase = "results";
    }
  }

  onMount(() => {
    choose();
  });
</script>

<Dialog title="Scan a folder for games" {onclose} width={860}>
  {#if phase === "picking" && !folder}
    <p class="hint">Choose a folder in the file picker…</p>
  {:else if phase === "scanning"}
    <p class="hint">Scanning {folder}…</p>
  {:else}
    {#if error}<p class="error-box">{error}</p>{/if}
    <div class="folder">
      <span class="mono">{folder}</span>
      <button class="btn small" onclick={choose} disabled={phase === "importing"}>Change folder…</button>
    </div>
    {#if rows.length === 0}
      <p class="hint">No game executables found here (looked up to two folders deep).</p>
    {:else}
      <p class="hint">
        One executable per game folder is pre-selected. Checked items with the same title become one game with
        several installs. Use "Add to" to attach an executable to a game you already have.
      </p>
      <div class="table">
        <div class="tr th">
          <span></span><span>Executable</span><span>Title</span><span>Add to</span>
        </div>
        {#each rows as row (row.exePath)}
          <div class="tr" class:off={!row.checked}>
            <input type="checkbox" bind:checked={row.checked} disabled={row.alreadyAdded} aria-label="Import {row.relativePath}" />
            <span class="exe">
              <span class="mono">{row.relativePath}</span>
              <span class="meta">
                {formatBytes(row.sizeBytes)}
                {#if row.alreadyAdded}· already in library{/if}
                {#if row.recommended}· suggested{/if}
              </span>
            </span>
            <input class="input" bind:value={row.title} disabled={!!row.target || row.alreadyAdded} />
            <select class="input" bind:value={row.target} disabled={row.alreadyAdded}>
              <option value="">New game</option>
              {#each existing as g (g.id)}<option value={String(g.id)}>{g.title}</option>{/each}
            </select>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
  {#snippet footer()}
    <span class="grow hint">{checkedCount} selected</span>
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={importChecked} disabled={checkedCount === 0 || phase !== "results"}>
      {phase === "importing" ? "Adding…" : "Add selected"}
    </button>
  {/snippet}
</Dialog>

<style>
  .folder {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 10px;
  }
  .folder .mono {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .table {
    margin-top: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .tr {
    display: grid;
    grid-template-columns: 28px minmax(0, 1.4fr) minmax(0, 1fr) minmax(0, 0.9fr);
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
  .tr.off .exe {
    opacity: 0.6;
  }
  .tr input[type="checkbox"] {
    accent-color: var(--accent);
  }
  .exe {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .exe .mono {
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
