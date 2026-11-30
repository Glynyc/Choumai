<script lang="ts">
  import { fly } from "svelte/transition";
  import { ui } from "../lib/stores/ui.svelte";
</script>

<div class="toasts" aria-live="polite">
  {#each ui.toasts as t (t.id)}
    <button class="toast" class:error={t.kind === "error"} onclick={() => ui.dismiss(t.id)} transition:fly={{ y: 12, duration: 160 }}>
      {t.text}
    </button>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 2000;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: min(420px, calc(100vw - 40px));
  }
  .toast {
    padding: 12px 16px;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    background: var(--glass-strong);
    backdrop-filter: blur(16px);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.4);
    text-align: left;
    line-height: 1.45;
    white-space: pre-line;
  }
  .toast.error {
    border-color: rgba(230, 110, 110, 0.5);
    color: #ffc9c9;
  }
</style>
