<script lang="ts">
  // "Continue playing" (Phase 7): the most recently played games, one row of them, with
  // Resume launching the game's last-used install. Collapsible (remembered).
  import { formatPlaytime, formatRelative } from "../lib/format";
  import { cardsPerRow } from "../lib/routes";
  import { library } from "../lib/stores/library.svelte";
  import { STEAM_STOP_HINT } from "../lib/steam";
  import { sessions } from "../lib/stores/sessions.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { RecentGame } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  const MIN_CARD = 280;
  const GAP = 16;

  let width = $state(0);
  const shown = $derived(library.recent.slice(0, cardsPerRow(width, MIN_CARD, GAP, library.recent.length)));
  let starting = $state<number | null>(null);

  async function resume(g: RecentGame) {
    if (g.resumeInstallId == null) return;
    starting = g.id;
    try {
      await sessions.launch(g.id, g.resumeInstallId);
      const failed = sessions.failures[g.id];
      if (failed) ui.toast(`${g.title}: ${failed.split("\n")[0]}`, "error");
    } finally {
      starting = null;
    }
  }
</script>

<section class="continue" aria-labelledby="continue-title" data-testid="continue-playing">
  <button class="toggle" id="continue-title" aria-expanded={!library.continueCollapsed} onclick={() => library.toggleContinue()}>
    <span class="chev" class:closed={library.continueCollapsed}><Icon name="chevron" size={16} /></span>
    Continue playing
  </button>

  {#if !library.continueCollapsed}
    <div class="row" bind:clientWidth={width} style:--min="{MIN_CARD}px" style:--gap="{GAP}px">
      {#each shown as g (g.id)}
        {@const running = sessions.forGame(g.id)}
        <div class="card">
          <button class="open" onclick={() => library.open(g.id)} title="Open {g.title}">
            <span class="thumb" class:uninstalled={g.installCount === 0 && library.dimUninstalled}>
              <Cover title={g.title} image={g.cover} minAge={g.minAge} />
            </span>
            <span class="text">
              <span class="title">{g.title}</span>
              <span class="meta">{formatRelative(g.lastPlayed)} · {formatPlaytime(g.playtimeS)}</span>
              {#if g.installCount === 0}<span class="meta install">Not installed</span>
              {:else if g.missingInstalls === g.installCount}<span class="meta install missing">Missing</span>
              {:else if g.resumeInstallName && g.installCount > 1}<span class="meta install">{g.resumeInstallName}</span>{/if}
            </span>
          </button>
          {#if running && sessions.waitingToClose(running)}
            <button class="btn small danger" onclick={() => sessions.forceStop(running.sessionId)} title="The game hasn't closed: end it now (unsaved progress is lost)">
              Force close
            </button>
          {:else if running}
            <button
              class="btn small playing"
              onclick={() => sessions.stop(running.sessionId)}
              disabled={sessions.isStopping(running)}
              title={running.steam && !running.waiting ? STEAM_STOP_HINT : "Stop the game"}
            >
              {sessions.isStopping(running) ? "Closing…" : `${running.waiting ? "Starting…" : "● Playing"} · Stop`}
            </button>
          {:else if g.installCount > 0 && g.missingInstalls === g.installCount}
            <button class="btn small" onclick={() => library.open(g.id)} title="The launcher isn't on this computer: edit the install or use Settings → Fix install paths">
              Fix install…
            </button>
          {:else if g.resumeInstallId != null}
            <button
              class="btn primary small"
              onclick={() => resume(g)}
              disabled={starting === g.id}
              title={g.resumeInstallName ? `Launch ${g.resumeInstallName}` : "Launch"}
            >
              <Icon name="play" size={13} /> Resume
            </button>
          {:else}
            <button class="btn small" onclick={() => library.open(g.id, "releases")} title="Not installed: set an install location in Releases">
              Go to Releases
            </button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .continue {
    margin-bottom: 22px;
  }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 10px -4px;
    padding: 4px;
    border: none;
    background: none;
    color: var(--muted);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .toggle:hover {
    color: var(--text-strong);
  }
  .chev {
    display: inline-grid;
    transition: transform 0.15s ease;
  }
  .chev.closed {
    transform: rotate(-90deg);
  }
  .row {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--min), 1fr));
    gap: var(--gap);
  }
  .card {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 10px 14px 10px 10px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--surface);
    transition: border-color 0.15s ease;
  }
  .card:hover {
    border-color: rgba(143, 176, 219, 0.35);
  }
  .open {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0;
    border: none;
    background: none;
    text-align: left;
  }
  .thumb {
    position: relative;
    flex: none;
    width: 48px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 6px;
    border: 1px solid var(--border);
  }
  .thumb.uninstalled {
    --cover-dim: saturate(0.35) brightness(0.75);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .title {
    color: var(--text-strong);
    font-weight: 600;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  .meta {
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .btn {
    flex: none;
  }
  .meta.missing {
    color: #f3b574;
  }
  .btn.playing {
    border-color: rgba(127, 207, 159, 0.6);
    color: #9fe0b8;
  }
</style>
