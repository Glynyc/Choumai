<script lang="ts">
  import { library } from "../lib/stores/library.svelte";
  import { sessions } from "../lib/stores/sessions.svelte";
  import Cover from "./Cover.svelte";
  import { formatPlaytime } from "../lib/format";
  import { routeProgress } from "../lib/routes";
  import type { GameSummary } from "../lib/types";

  let { game, onopen }: { game: GameSummary; onopen: () => void } = $props();
  const routes = $derived(routeProgress(game.routesDone, game.routesTotal));
</script>

<button class="card" onclick={onopen} title={game.title}>
  <div class="cover" class:uninstalled={game.installCount === 0 && library.dimUninstalled}>
    <Cover title={game.title} image={game.cover} minAge={game.minAge} />
    {#if sessions.forGame(game.id)}
      <span class="badge playing">● Playing</span>
    {:else if game.installCount === 0}
      <span class="badge">Not installed</span>
    {:else if game.missingInstalls === game.installCount}
      <span class="badge missing" title="The launcher isn't on this computer: edit the install or use Settings → Fix install paths">Missing</span>
    {/if}
    {#if routes}
      <span class="badge routes" class:complete={routes.complete} data-testid="routes-badge">{routes.complete ? "✓ " : ""}{routes.text}</span>
    {/if}
  </div>
  <div class="meta">
    <div class="title">{game.title}</div>
    <div class="sub">{game.playtimeS > 0 ? formatPlaytime(game.playtimeS) : (game.developer ?? "")}</div>
  </div>
</button>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    /* The hovered card paints above every other card, also while it settles back (the delay
       is the lift's duration). WebKitGTK composites the lifting cover, and any card painted
       after it was composited with it for the length of the animation and redrawn a pixel
       wider and taller: the card below wobbled (check:grid's hover case). */
    position: relative;
    z-index: 0;
    transition: z-index 0s 0.2s;
  }
  .card:hover,
  .card:focus-visible {
    z-index: 1;
    transition-delay: 0s;
  }
  .cover {
    position: relative;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    overflow: hidden;
    background: var(--surface);
    transition:
      transform 0.2s ease,
      box-shadow 0.2s ease,
      border-color 0.2s ease;
  }
  /* Stacks with the NSFW blur (see Cover.svelte). Hover never unblurs. */
  .cover.uninstalled {
    --cover-dim: saturate(0.35) brightness(0.75);
  }
  .badge {
    position: absolute;
    left: 8px;
    top: 8px;
    padding: 3px 8px;
    border-radius: 999px;
    background: rgba(20, 26, 39, 0.8);
    border: 1px solid var(--border-strong);
    color: var(--text);
    font-size: 11px;
    font-weight: 600;
  }
  .card:hover .cover,
  .card:focus-visible .cover {
    transform: translateY(-4px);
    border-color: rgba(143, 176, 219, 0.45);
    box-shadow: var(--glow);
  }
  .card:focus-visible {
    outline: none;
  }
  .meta {
    padding: 0 2px;
    min-width: 0;
  }
  .title {
    color: var(--text-strong);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    margin-top: 2px;
    color: var(--muted);
    font-size: 12px;
  }
  /* Top right: the bottom holds the NSFW tag (and generated covers' titles). */
  .badge.routes {
    left: auto;
    right: 8px;
  }
  .badge.routes.complete {
    border-color: rgba(127, 207, 159, 0.6);
    color: #9fe0b8;
  }
  .badge.playing {
    border-color: rgba(127, 207, 159, 0.6);
    color: #9fe0b8;
  }
  .badge.missing {
    border-color: rgba(243, 181, 116, 0.6);
    color: #f3b574;
  }
</style>
