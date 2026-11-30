<!-- Friends (Phase 9): a list of a friend's VNs (from a click on their stats or the comparison).
     VNs I already have open my game; the others can be added with Add from VNDB. -->
<script lang="ts">
  import type { StatsGame } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Dialog from "./Dialog.svelte";

  let {
    title,
    games,
    myGames,
    name,
    onclose,
    onopen,
    onadd,
  }: {
    title: string;
    games: StatsGame[];
    /** My library: VNDB ID → my game ID. */
    myGames: Map<string, number>;
    /** The friend's username. */
    name: string;
    onclose: () => void;
    onopen: (myGameId: number) => void;
    onadd: (vnId: string) => void;
  } = $props();

  const sorted = $derived(
    [...games].sort((a, b) => (b.vote ?? -1) - (a.vote ?? -1) || a.title.localeCompare(b.title)),
  );
  const score = (v: number | null) => (v == null ? "–" : (v / 10).toFixed(v % 10 ? 1 : 0));
</script>

<Dialog title={`${title} · ${name}`} {onclose} width={640}>
  {#if !sorted.length}
    <p class="muted">No VNs.</p>
  {:else}
    <ul class="games">
      {#each sorted as g (g.id)}
        {@const mineId = g.vndbId ? myGames.get(g.vndbId) : undefined}
        <li>
          <span class="thumb"><Cover title={g.title} image={g.cover} minAge={g.minAge} /></span>
          <span class="text">
            <span class="t">{g.title}</span>
            <span class="sub">
              Their score {score(g.vote)}{#if g.labels.length} · {g.labels.join(", ")}{/if}{#if g.vndbId} · {g.vndbId}{/if}
            </span>
          </span>
          {#if mineId != null}
            <button class="btn small" onclick={() => onopen(mineId)}>In my library · Open</button>
          {:else if g.vndbId}
            <button class="btn small" onclick={() => onadd(g.vndbId!)}>Add from VNDB…</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</Dialog>

<style>
  .games {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: min(60vh, 560px);
    overflow-y: auto;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 4px;
    border-bottom: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: none;
  }
  .thumb {
    position: relative;
    flex: none;
    width: 36px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .t {
    color: var(--text-strong);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .sub,
  .muted {
    color: var(--muted);
    font-size: 12px;
  }
</style>
