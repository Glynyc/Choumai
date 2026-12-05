<script lang="ts">
  import { formatPlaytime, formatRelative } from "../lib/format";
  import type { Install } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    installs,
    defaultId,
    unassigned = { playtimeS: 0, playCount: 0 },
  }: {
    installs: Install[];
    defaultId: number | null;
    /** Manual playtime without an install ("No install" row, shown when there is some). */
    unassigned?: { playtimeS: number; playCount: number };
  } = $props();
  let open = $state(false);
</script>

<div class="breakdown">
  <button class="toggle" aria-expanded={open} onclick={() => (open = !open)}>
    Playtime by install
    <span class="chev" class:up={open}><Icon name="chevron" size={14} /></span>
  </button>
  {#if open}
    <ul>
      {#each installs as i (i.id)}
        <li class:archived={i.archived}>
          <span class="name">
            {i.name}
            {#if i.id === defaultId}<span class="tag">Default</span>{/if}
            {#if i.archived}<span class="tag muted">Archived</span>{/if}
          </span>
          <span class="time">{formatPlaytime(i.playtimeS)}</span>
          <span class="sub">
            {i.playCount}
            {i.playCount === 1 ? "session" : "sessions"} · last {formatRelative(i.lastPlayed).toLowerCase()}
          </span>
        </li>
      {/each}
      {#if unassigned.playCount > 0}
        <li class="archived">
          <span class="name">No install <span class="tag muted">Manual</span></span>
          <span class="time">{formatPlaytime(unassigned.playtimeS)}</span>
          <span class="sub">{unassigned.playCount} {unassigned.playCount === 1 ? "session" : "sessions"} entered by hand</span>
        </li>
      {/if}
    </ul>
  {/if}
</div>

<style>
  .breakdown {
    margin-top: 10px;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .chev {
    display: inline-grid;
    transition: transform 0.15s;
  }
  .chev.up {
    transform: rotate(180deg);
  }
  ul {
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }
  li {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 2px 12px;
    padding: 9px 12px;
    border-bottom: 1px solid var(--border);
  }
  li:last-child {
    border-bottom: none;
  }
  li.archived {
    opacity: 0.7;
  }
  .name {
    min-width: 0;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .time {
    font-weight: 700;
    color: var(--text-strong);
  }
  .sub {
    grid-column: 1 / -1;
    color: var(--muted);
    font-size: 12px;
  }
  .tag {
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(143, 176, 219, 0.2);
    color: var(--accent-strong);
    font-size: 10px;
  }
  .tag.muted {
    background: rgba(255, 255, 255, 0.08);
    color: var(--muted);
  }
</style>
