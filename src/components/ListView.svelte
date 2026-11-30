<script lang="ts">
  import Cover from "./Cover.svelte";
  import { formatDate, formatPlaytime, formatRelative } from "../lib/format";
  import { library } from "../lib/stores/library.svelte";
</script>

<div class="list" role="table">
  <div class="row head" role="row">
    <span></span>
    <span>Title</span>
    <span>Developer</span>
    <span>Playtime</span>
    <span>Last played</span>
    <span>Released</span>
  </div>
  {#each library.games as game (game.id)}
    <button class="row" role="row" onclick={() => library.open(game.id)}>
      <span class="thumb" class:dim={game.installCount === 0}><Cover title={game.title} image={game.cover} minAge={game.minAge} /></span>
      <span class="title">
        <span class="name">{game.title}</span>
        {#if game.originalTitle}<span class="orig">{game.originalTitle}</span>{/if}
      </span>
      <span class="muted">{game.developer ?? "—"}</span>
      <span>
        {#if game.installCount === 0 && game.playtimeS === 0}
          <span class="muted">Not installed</span>
        {:else}
          {formatPlaytime(game.playtimeS)}
        {/if}
      </span>
      <span class="muted">{formatRelative(game.lastPlayed)}</span>
      <span class="muted">{formatDate(game.releaseDate)}</span>
    </button>
  {/each}
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .row {
    display: grid;
    grid-template-columns: 44px 2.4fr 1.4fr 1fr 1fr 1fr;
    align-items: center;
    gap: 16px;
    padding: 8px 16px;
    border: none;
    border-bottom: 1px solid var(--border);
    background: none;
    text-align: left;
  }
  .row:last-child {
    border-bottom: none;
  }
  button.row:hover {
    background: rgba(255, 255, 255, 0.04);
  }
  .head {
    padding-top: 10px;
    padding-bottom: 10px;
    background: var(--bg-deep);
    color: var(--muted);
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .thumb {
    position: relative;
    display: block;
    width: 36px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .thumb.dim {
    filter: saturate(0.35) brightness(0.75);
  }
  .thumb :global(.nsfw) {
    display: none;
  }
  .title {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .name {
    color: var(--text-strong);
    font-weight: 600;
  }
  .orig,
  .muted {
    color: var(--muted);
  }
  .orig {
    font-size: 12px;
  }
</style>
