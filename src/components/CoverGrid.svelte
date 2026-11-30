<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import CoverCard from "./CoverCard.svelte";
</script>

<div class="grid" data-testid="cover-grid" style:--tile="{library.tileSize}px">
  {#each library.games as game (game.id)}
    <CoverCard {game} onopen={() => library.open(game.id)} />
  {/each}
</div>

<style>
  .grid {
    display: grid;
    /* --tile: the toolbar's tile size slider (minimum card width). */
    grid-template-columns: repeat(auto-fill, minmax(var(--tile, 168px), 1fr));
    gap: 28px 22px;
  }
</style>
