<!-- "Send my pending changes to VNDB…" (3c): every difference between Choumai and my VNDB
     list that write-back can send, each with a checkbox. The ticked ones then go through the
     usual write confirmation; nothing is sent from here directly. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { writeback } from "../lib/stores/writeback.svelte";
  import type { PendingChange } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let items = $state<PendingChange[] | null>(null);
  let error = $state("");
  let ticked = $state<Record<string, boolean>>({});
  const keyOf = (p: PendingChange) => `${p.gameId}:${p.key}`;

  onMount(async () => {
    try {
      const list = await api.vndbPendingChanges();
      for (const p of list) ticked[keyOf(p)] = p.suggested && !p.blocked;
      items = list;
    } catch (e) {
      error = errorText(e);
    }
  });

  const groups = $derived.by(() => {
    const m = new Map<number, { title: string; vnId: string; items: PendingChange[] }>();
    for (const p of items ?? []) {
      const g = m.get(p.gameId) ?? { title: p.title, vnId: p.vnId, items: [] };
      g.items.push(p);
      m.set(p.gameId, g);
    }
    return [...m.values()].sort((a, b) => a.title.localeCompare(b.title));
  });
  const chosen = $derived((items ?? []).filter((p) => ticked[keyOf(p)] && !p.blocked));
  const sendable = $derived((items ?? []).filter((p) => !p.blocked).length);

  function setAll(v: boolean) {
    for (const p of items ?? []) ticked[keyOf(p)] = v && !p.blocked;
  }

  async function review() {
    const changes = chosen.map((p) => p.change);
    onclose();
    await writeback.offer(changes);
  }

  const show = (v: string | null) => v ?? "—";
</script>

<Dialog title="Send pending changes to VNDB" {onclose} width={760}>
  {#if error}<p class="error-box">{error}</p>{/if}
  {#if !items}
    {#if !error}<p class="hint">Comparing your library with your VNDB list…</p>{/if}
  {:else if !items.length}
    <p class="hint">Nothing to send: your scores, dates, VNDB labels and release ownership match your VNDB list.</p>
  {:else}
    <div class="top">
      <p class="hint">
        {items.length} difference{items.length === 1 ? "" : "s"} in {groups.length} VN{groups.length === 1 ? "" : "s"}. Tick what
        should go to VNDB; you'll see the exact requests before anything is sent. Changes that would clear or remove
        something on VNDB start unticked. Notes and labels that only exist on VNDB aren't included.
      </p>
      <span class="bulk"><button class="link" onclick={() => setAll(true)}>All</button> · <button class="link" onclick={() => setAll(false)}>None</button></span>
    </div>
    <div class="list">
      <div class="cols" aria-hidden="true"><span></span><span>Field</span><span>Choumai (sent)</span><span>VNDB now</span></div>
      {#each groups as g (g.vnId)}
        <div class="game">{g.title} <span class="muted mono">{g.vnId}</span></div>
        {#each g.items as p (keyOf(p))}
          <label class="row" class:off={!ticked[keyOf(p)]} class:blocked={!!p.blocked}>
            <input type="checkbox" bind:checked={ticked[keyOf(p)]} disabled={!!p.blocked} />
            <span class="fname">{p.key.startsWith("release:") ? `Release: ${p.label}` : p.label}</span>
            <span class="local">{show(p.local)}</span>
            <span class="remote">{show(p.remote)}</span>
            {#if p.blocked}<span class="why">Can't be sent: {p.blocked} (vndb.org/{p.vnId}).</span>{/if}
          </label>
        {/each}
      {/each}
    </div>
  {/if}

  {#snippet footer()}
    {#if items?.length}<span class="summary">{chosen.length} of {sendable} ticked</span>{/if}
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={review} disabled={!chosen.length}>Review and send…</button>
  {/snippet}
</Dialog>

<style>
  .top {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }
  .bulk {
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .list {
    max-height: 55vh;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 4px 10px 8px;
  }
  .cols,
  .row {
    display: grid;
    grid-template-columns: 22px minmax(120px, 1.3fr) 1fr 1fr;
    gap: 10px;
    align-items: center;
  }
  .cols {
    position: sticky;
    top: 0;
    padding: 6px 0;
    background: var(--surface);
    color: var(--muted);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .game {
    margin-top: 8px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
    color: var(--text-strong);
    font-weight: 600;
  }
  .row {
    padding: 3px 0;
    font-size: 13px;
    cursor: pointer;
  }
  .row.off {
    opacity: 0.6;
  }
  .row.blocked {
    cursor: default;
  }
  .why {
    grid-column: 2 / -1;
    color: var(--muted);
    font-size: 12px;
  }
  .fname {
    color: var(--muted);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .local {
    color: var(--text-strong);
  }
  .remote {
    color: var(--muted);
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
    font-weight: 400;
  }
  .summary {
    margin-right: auto;
    color: var(--muted);
    font-size: 13px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
  }
</style>
