<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText, pickFolder } from "../lib/api";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { RemapRow, RemapRule } from "../lib/types";

  // Settings → Fix install paths (Phase 6): installs whose launcher isn't on this computer
  // (e.g. a library brought over from Linux) move by folder rules, /mnt/games → D:\Games.
  // Only installs whose launcher is found at the new place move; the rest stay Missing and
  // can be edited one by one. Hidden when nothing is missing.
  let rows = $state<RemapRow[] | null>(null);
  let rules = $state<RemapRule[]>([{ from: "", to: "" }]);
  let busy = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const active = $derived(rules.filter((r) => r.from.trim() && r.to.trim()));
  const found = $derived((rows ?? []).filter((r) => r.found).length);

  async function load() {
    try {
      rows = active.length ? await api.installsRemapPreview(active) : await api.installsMissing();
      // Suggest the common folder of the missing launchers as the first rule's "from".
      if (rules.length === 1 && !rules[0].from && rows.length) rules[0].from = commonFolder(rows.map((r) => r.exePath));
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  /** The deepest folder all paths share (at least one level below the root), or "". */
  function commonFolder(paths: string[]): string {
    const split = paths.map((p) => p.replace(/\\/g, "/").split("/").slice(0, -1));
    const first = split[0] ?? [];
    let n = 0;
    while (n < first.length && split.every((s) => s[n] === first[n])) n++;
    const common = first.slice(0, n).join("/");
    return n > 1 ? common : "";
  }

  function changed() {
    clearTimeout(timer);
    timer = setTimeout(load, 300);
  }

  async function chooseTo(i: number) {
    const dir = await pickFolder("Where are these games on this computer?");
    if (dir) {
      rules[i].to = dir;
      changed();
    }
  }

  async function apply() {
    busy = true;
    try {
      const moved = await api.installsRemapApply(active);
      ui.toast(`Moved ${moved} ${moved === 1 ? "install" : "installs"}.`);
      await library.refresh();
      await load();
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      busy = false;
    }
  }

  onMount(load);
</script>

{#if rows && (rows.length > 0 || active.length > 0)}
  <section class="card">
    <h2>Fix install paths</h2>
    <p class="hint">
      {rows.length} {rows.length === 1 ? "install points" : "installs point"} to a launcher that isn't on this computer
      (shown as “Missing”). Tell Choumai where their folder is now: every install under the old folder moves to the same place
      under the new one. Only installs whose launcher is found there move.
    </p>

    {#each rules as r, i (i)}
      <div class="rule">
        <input class="mono" placeholder="Old folder, e.g. /mnt/games" bind:value={r.from} oninput={changed} aria-label="Old folder" />
        <span class="arrow" aria-hidden="true">→</span>
        <input class="mono" placeholder="New folder, e.g. D:\Games" bind:value={r.to} oninput={changed} aria-label="New folder" />
        <button class="btn small" onclick={() => chooseTo(i)}>Choose…</button>
        {#if rules.length > 1}
          <button class="icon-btn" aria-label="Remove rule" title="Remove rule" onclick={() => { rules.splice(i, 1); changed(); }}>✕</button>
        {/if}
      </div>
    {/each}
    <button class="link" onclick={() => rules.push({ from: "", to: "" })}>+ Another folder</button>

    <div class="table" role="table" aria-label="Missing installs">
      {#each rows as row (row.installId)}
        <div class="tr" role="row" class:ok={row.found}>
          <span class="game" role="cell">{row.gameTitle} <small>· {row.name}</small></span>
          <span class="mono old" role="cell" title={row.exePath}>{row.exePath}</span>
          <span class="state" role="cell" title={row.newExePath ?? ""}>
            {#if row.found}✓ Found{:else if row.newExePath}Not found there{:else}No rule matches{/if}
          </span>
        </div>
      {/each}
    </div>

    <div class="actions">
      <button class="btn primary" disabled={busy || found === 0} onclick={apply}>
        {busy ? "Moving…" : `Move ${found} ${found === 1 ? "install" : "installs"}`}
      </button>
    </div>
  </section>
{/if}

<style>
  .rule {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 8px 0;
  }
  .rule input {
    flex: 1 1 0;
    min-width: 0;
    height: 34px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(20, 26, 39, 0.6);
    font-size: 12px;
  }
  .arrow {
    color: var(--muted);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .table {
    margin-top: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    max-height: 320px;
    overflow: auto;
  }
  .tr {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr) max-content;
    gap: 12px;
    align-items: center;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }
  .tr:last-child {
    border-bottom: none;
  }
  .game,
  .old {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .game small,
  .old,
  .state {
    color: var(--muted);
  }
  .ok .state {
    color: #7fcf9f;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 12px;
  }
</style>
