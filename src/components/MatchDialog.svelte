<!-- Match a library game to a VNDB entry: search by title, or paste v12345 / a vndb.org link. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { GameDetail, SearchHit } from "../lib/types";
  import Dialog from "./Dialog.svelte";
  import SearchHitCard from "./SearchHitCard.svelte";

  let { game, onclose, onmatched }: { game: GameDetail; onclose: () => void; onmatched: () => void } = $props();

  let query = $state(untrack(() => game.title));
  let hits = $state<SearchHit[]>([]);
  let searching = $state(false);
  let error = $state("");
  let busyId = $state<string | null>(null);
  let seq = 0;

  async function search() {
    const q = query.trim();
    if (q.length < 2) return;
    const mine = ++seq;
    searching = true;
    error = "";
    try {
      const r = await api.vndbSearch(q);
      if (mine === seq) hits = r;
    } catch (e) {
      if (mine === seq) error = errorText(e);
    } finally {
      if (mine === seq) searching = false;
    }
  }

  // Search as you type (debounced); the first search runs immediately.
  let first = true;
  $effect(() => {
    query;
    const t = setTimeout(() => untrack(search), first ? 0 : 400);
    first = false;
    return () => clearTimeout(t);
  });

  async function choose(hit: SearchHit) {
    busyId = hit.id;
    try {
      await api.vndbMatch(game.id, hit);
      vndb.running = true;
      ui.toast(`Matched to ${hit.title} (${hit.id}). Fetching details from VNDB…`);
      onmatched();
      onclose();
    } catch (e) {
      error = errorText(e);
    } finally {
      busyId = null;
    }
  }
</script>

<Dialog title="Match to VNDB" {onclose} width={620}>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="input"
    bind:value={query}
    placeholder="Title, v12345, or a vndb.org link"
    autofocus
    onkeydown={(e) => e.key === "Enter" && search()}
  />
  <p class="hint">Matching adopts the VNDB title and fetches description, releases, characters and images. Nothing is written to VNDB.</p>

  {#if error}<p class="error-box">{error}</p>{/if}

  <div class="results" aria-busy={searching}>
    {#if searching && !hits.length}
      <p class="muted">Searching VNDB…</p>
    {:else if !hits.length}
      <p class="muted">No results.</p>
    {/if}
    {#each hits as hit (hit.id)}
      {@const taken = hit.inLibrary != null && hit.inLibrary !== game.id}
      <SearchHitCard
        {hit}
        onclick={() => choose(hit)}
        disabled={busyId !== null || taken}
        note={taken ? "Already in your library" : hit.inLibrary === game.id ? "Current match" : ""}
        busy={busyId === hit.id ? "Matching…" : ""}
      />
    {/each}
  </div>
</Dialog>

<style>
  .input {
    width: 100%;
  }
  .results {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 420px;
    margin-top: 12px;
    overflow-y: auto;
  }
  .muted {
    color: var(--muted);
  }
</style>
