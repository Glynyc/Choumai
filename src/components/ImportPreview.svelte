<!-- VNDB list import preview (3b): everything the import would change, in four groups.
     Nothing is applied until "Apply"; nothing is ever written to VNDB here. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, errorText } from "../lib/api";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { ImportChange, ImportPreview } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let { onclose, onapplied }: { onclose: () => void; onapplied: () => void } = $props();

  let preview = $state<ImportPreview | null>(null);
  let status = $state("Reading your VNDB list…");
  let error = $state("");
  let applying = $state(false);

  /** "<gameId>:<key>" → take VNDB's value. */
  let take = $state<Record<string, boolean>>({});
  let accept = $state<Record<number, boolean>>({});
  let add = $state<Record<string, boolean>>({});
  let openGames = $state<Record<number, boolean>>({});

  onMount(() => {
    let unlisten: (() => void) | undefined;
    listen<string>("vndb-import-progress", (e) => (status = e.payload))
      .then((u) => (unlisten = u))
      .catch(() => {});
    api
      .vndbImportPreview()
      .then((p) => {
        preview = p;
        for (const g of p.matched) for (const c of g.changes) take[`${g.gameId}:${c.key}`] = true;
        // Conflicts start on my side: VNDB's value only when chosen.
        for (const g of p.conflicts) for (const c of g.changes) take[`${g.gameId}:${c.key}`] = !c.conflict;
        for (const s of p.suggestions) accept[s.gameId] = s.accept;
        for (const n of p.notInLibrary) add[n.vnId] = n.add;
      })
      .catch((e) => (error = errorText(e)));
    return () => unlisten?.();
  });

  const matchedVns = $derived(new Set((preview?.suggestions ?? []).filter((s) => accept[s.gameId]).map((s) => s.vnId)));
  const counts = $derived({
    updates: Object.entries(take).filter(([, v]) => v).length,
    matches: Object.values(accept).filter(Boolean).length,
    adds: (preview?.notInLibrary ?? []).filter((n) => add[n.vnId] && !matchedVns.has(n.vnId)).length,
  });

  function setAll(group: "add", value: boolean) {
    if (group === "add") for (const n of preview?.notInLibrary ?? []) add[n.vnId] = value;
  }

  async function apply() {
    if (!preview) return;
    applying = true;
    error = "";
    try {
      const sum = await api.vndbImportApply({
        takeRemote: Object.entries(take)
          .filter(([, v]) => v)
          .map(([k]) => k),
        matches: preview.suggestions.filter((s) => accept[s.gameId]).map((s) => ({ gameId: s.gameId, vnId: s.vnId })),
        add: preview.notInLibrary.filter((n) => add[n.vnId] && !matchedVns.has(n.vnId)).map((n) => n.vnId),
      });
      if (sum.fetch.length) vndb.running = true;
      ui.toast(
        `Import done: ${sum.updated} updated, ${sum.matched} matched, ${sum.added} added.` +
          (sum.fetch.length ? " Fetching VNDB details for new matches…" : ""),
      );
      await library.refresh();
      onapplied();
      onclose();
    } catch (e) {
      error = errorText(e);
    } finally {
      applying = false;
    }
  }

  const show = (v: string | null) => v ?? "—";
  const pct = (c: number) => `${Math.round(c * 100)}%`;
  const kind = (c: ImportChange) => (c.key.startsWith("release:") ? "Release" : c.label);
</script>

<Dialog title="Import from VNDB" {onclose} width={880}>
  {#if error}<p class="error-box">{error}</p>{/if}
  {#if !preview}
    {#if !error}<p class="hint busy">{status}</p>{/if}
  {:else}
    <p class="hint">
      {preview.listSize} VN{preview.listSize === 1 ? "" : "s"} on {preview.username ?? "your"}'s list ·
      {preview.upToDate} already up to date. Review the changes below; nothing is applied until you press Apply, and nothing
      is written to VNDB.
    </p>

    <section>
      <h3>Updates from VNDB <span class="count">{preview.matched.length}</span></h3>
      {#if !preview.matched.length}
        <p class="empty">Nothing new from VNDB for games already in your library.</p>
      {/if}
      {#each preview.matched as g (g.gameId)}
        <div class="game">
          <button class="game-head" aria-expanded={!!openGames[g.gameId]} onclick={() => (openGames[g.gameId] = !openGames[g.gameId])}>
            <span class="t">{g.title}</span>
            <span class="muted">{g.changes.filter((c) => take[`${g.gameId}:${c.key}`]).length}/{g.changes.length} changes</span>
          </button>
          {#if openGames[g.gameId]}
            <ul class="changes">
              {#each g.changes as c (c.key)}
                <li>
                  <label class="check">
                    <input type="checkbox" bind:checked={take[`${g.gameId}:${c.key}`]} />
                    <span class="what">{kind(c)}{#if c.key.startsWith("release:")}: {c.label}{/if}</span>
                    <span class="from">{show(c.local)}</span>
                    <span class="arrow">→</span>
                    <span class="to">{show(c.remote)}</span>
                  </label>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/each}
    </section>

    {#if preview.conflicts.length}
      <section>
        <h3>Conflicts <span class="count">{preview.conflicts.length}</span></h3>
        <p class="hint">Changed both here and on VNDB since the last import. Choose which value to keep for each.</p>
        {#each preview.conflicts as g (g.gameId)}
          <div class="game">
            <div class="game-head static"><span class="t">{g.title}</span></div>
            <ul class="changes">
              {#each g.changes as c (c.key)}
                {@const k = `${g.gameId}:${c.key}`}
                <li>
                  {#if c.conflict}
                    <span class="what">{kind(c)}{#if c.key.startsWith("release:")}: {c.label}{/if}</span>
                    <div class="sides" role="radiogroup" aria-label={kind(c)}>
                      <label class="side" class:on={!take[k]}>
                        <input type="radio" name={k} checked={!take[k]} onchange={() => (take[k] = false)} />
                        <small>Choumai</small>{show(c.local)}
                      </label>
                      <label class="side" class:on={take[k]}>
                        <input type="radio" name={k} checked={take[k]} onchange={() => (take[k] = true)} />
                        <small>VNDB</small>{show(c.remote)}
                      </label>
                    </div>
                  {:else}
                    <label class="check">
                      <input type="checkbox" bind:checked={take[k]} />
                      <span class="what">{kind(c)}</span>
                      <span class="from">{show(c.local)}</span><span class="arrow">→</span><span class="to">{show(c.remote)}</span>
                    </label>
                  {/if}
                </li>
              {/each}
            </ul>
          </div>
        {/each}
      </section>
    {/if}

    <section>
      <h3>Match unmatched games <span class="count">{preview.suggestions.length}</span></h3>
      {#if !preview.suggestions.length}
        <p class="empty">No suggestions. Games without a VNDB entry can still be matched from their Releases tab.</p>
      {:else}
        <p class="hint">Library games without a VNDB entry, matched by title against your list first, then a VNDB search.</p>
        <ul class="rows">
          {#each preview.suggestions as s (s.gameId)}
            <li>
              <label class="check">
                <input type="checkbox" bind:checked={accept[s.gameId]} />
                <span class="t">{s.gameTitle}</span>
                <span class="arrow">→</span>
                <span class="t">{s.vnTitle} <span class="muted mono">{s.vnId}</span></span>
                <span class="conf" class:low={s.confidence < 0.9}>{pct(s.confidence)} · {s.source === "list" ? "on your list" : "VNDB search"}</span>
              </label>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <section>
      <h3>
        On your list, not in your library <span class="count">{preview.notInLibrary.length}</span>
        {#if preview.notInLibrary.length}
          <span class="bulk">
            <button class="link" onclick={() => setAll("add", true)}>All</button> ·
            <button class="link" onclick={() => setAll("add", false)}>None</button>
          </span>
        {/if}
      </h3>
      {#if !preview.notInLibrary.length}
        <p class="empty">Everything on your list is in your library.</p>
      {:else}
        <p class="hint">Ticked VNs are added as Not installed. Wishlist and Blacklist entries start unticked.</p>
        <ul class="rows">
          {#each preview.notInLibrary as n (n.vnId)}
            {@const viaMatch = matchedVns.has(n.vnId)}
            <li class:dim={viaMatch}>
              <label class="check">
                <input type="checkbox" bind:checked={add[n.vnId]} disabled={viaMatch} />
                <span class="t">{n.title} <span class="muted mono">{n.vnId}</span></span>
                <span class="muted">{viaMatch ? "matched to a library game above" : n.labels.join(", ")}</span>
              </label>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#snippet footer()}
    {#if preview}
      <span class="summary">{counts.updates} change{counts.updates === 1 ? "" : "s"} · {counts.matches} match{counts.matches === 1 ? "" : "es"} · {counts.adds} to add</span>
    {/if}
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={apply} disabled={!preview || applying}>{applying ? "Applying…" : "Apply"}</button>
  {/snippet}
</Dialog>

<style>
  section {
    margin-top: 18px;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 6px;
    color: var(--text-strong);
    font-size: 14px;
  }
  .count {
    padding: 0 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--muted);
    font-size: 12px;
  }
  .bulk {
    margin-left: auto;
    font-weight: 400;
    font-size: 12px;
    color: var(--muted);
  }
  .empty,
  .muted {
    color: var(--muted);
    font-size: 12px;
  }
  .busy::before {
    content: "⟳ ";
  }
  .game {
    border: 1px solid var(--border);
    border-radius: 10px;
    margin-bottom: 6px;
    overflow: hidden;
  }
  .game-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    width: 100%;
    padding: 8px 12px;
    border: none;
    background: rgba(255, 255, 255, 0.03);
    text-align: left;
  }
  .game-head.static {
    font-weight: 600;
  }
  .t {
    color: var(--text-strong);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .changes,
  .rows {
    margin: 0;
    padding: 4px 12px 8px;
    list-style: none;
  }
  .rows {
    max-height: 260px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 10px;
  }
  li {
    padding: 4px 0;
    font-size: 13px;
  }
  li.dim {
    opacity: 0.6;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .what {
    flex: none;
    min-width: 110px;
    color: var(--muted);
  }
  .from {
    color: var(--muted);
    text-decoration: line-through;
  }
  .arrow {
    color: var(--muted);
  }
  .to {
    color: var(--text-strong);
  }
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    margin-top: 4px;
  }
  .side {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    cursor: pointer;
  }
  .side.on {
    border-color: var(--accent);
    background: rgba(111, 139, 179, 0.14);
  }
  .side small {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .conf {
    margin-left: auto;
    flex: none;
    color: #7fcf9f;
    font-size: 12px;
  }
  .conf.low {
    color: #f3cf74;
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
