<!-- Floating progress for the background VNDB refresh, with Cancel. -->
<script lang="ts">
  import { fly } from "svelte/transition";
  import { vndb } from "../lib/stores/vndb.svelte";

  const pct = $derived.by(() => {
    const p = vndb.progress;
    if (!p || !p.total) return null;
    return Math.round((100 * p.done) / p.total);
  });
</script>

{#if vndb.progress}
  <div class="progress" role="status" transition:fly={{ y: 12, duration: 160 }}>
    <div class="text">
      <strong>VNDB</strong>
      <span>{vndb.progress.message}</span>
    </div>
    {#if vndb.running}
      <div class="bar"><div class="fill" class:indeterminate={pct === null} style:width={pct === null ? "30%" : `${pct}%`}></div></div>
      <button class="btn small" onclick={() => vndb.cancel()}>Cancel</button>
    {/if}
  </div>
{/if}

<style>
  .progress {
    position: fixed;
    left: 24px;
    bottom: 24px;
    z-index: 200;
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: min(560px, calc(100vw - 48px));
    padding: 10px 14px;
    border: 1px solid var(--border-strong);
    border-radius: 12px;
    background: var(--glass-strong);
    backdrop-filter: blur(16px);
    box-shadow: 0 12px 30px rgba(0, 0, 0, 0.4);
  }
  .text {
    display: flex;
    min-width: 0;
    flex-direction: column;
    font-size: 12px;
  }
  .text span {
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bar {
    width: 140px;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.1);
  }
  .fill {
    height: 100%;
    background: var(--accent-strong);
    transition: width 0.3s;
  }
  .indeterminate {
    animation: slide 1.2s ease-in-out infinite alternate;
  }
  @keyframes slide {
    from {
      transform: translateX(-20%);
    }
    to {
      transform: translateX(260%);
    }
  }
</style>
