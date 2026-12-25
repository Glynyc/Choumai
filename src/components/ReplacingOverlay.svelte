<!--
  Covers the whole app while an import or restore replaces the library (0.5.0, review item 9).
  The database is locked for that time, so anything clicked elsewhere would only wait without
  saying why; and what's on screen is about to be stale. Shown via `ui.replacing`; the page
  reloads when the work is done. Keys are swallowed so nothing underneath can be operated.
-->
<script lang="ts">
  import { ui } from "../lib/stores/ui.svelte";

  let box = $state<HTMLElement | null>(null);

  $effect(() => {
    if (!ui.replacing) return;
    box?.focus();
    const swallow = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    // Capture phase on the window: before dialogs, the modal and the reload shortcut.
    window.addEventListener("keydown", swallow, true);
    return () => window.removeEventListener("keydown", swallow, true);
  });
</script>

{#if ui.replacing}
  <div class="overlay">
    <div class="box" role="alertdialog" aria-modal="true" aria-labelledby="replacing-title" aria-describedby="replacing-text" tabindex="-1" bind:this={box}>
      <span class="spinner" aria-hidden="true"></span>
      <div>
        <h2 id="replacing-title">{ui.replacing === "import" ? "Importing the backup…" : "Restoring the backup…"}</h2>
        <p id="replacing-text">Your library is being replaced. This can take a moment for a large library. Choumai reloads when it's done.</p>
      </div>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    /* Above dialogs and the detail modal, below toasts (2000) so an error still shows. */
    z-index: 1500;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(13, 17, 26, 0.72);
    cursor: progress;
  }
  .box {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    max-width: 440px;
    padding: 20px 22px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text);
    outline: none;
  }
  h2 {
    margin: 0 0 6px;
    font-size: 16px;
    color: var(--text-strong);
  }
  p {
    margin: 0;
    line-height: 1.5;
    color: var(--muted);
  }
  .spinner {
    width: 18px;
    height: 18px;
    margin-top: 2px;
    flex: none;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
  }
</style>
