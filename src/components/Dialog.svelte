<script lang="ts" module>
  // Open dialogs, innermost last. Only the top one reacts to Esc/Tab.
  const stack: symbol[] = [];
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { portal } from "../lib/portal";
  import Icon from "./Icon.svelte";

  let {
    title,
    onclose,
    children,
    footer,
    width = 520,
  }: {
    title: string;
    onclose: () => void;
    children: Snippet;
    footer?: Snippet;
    width?: number;
  } = $props();

  const id = Symbol("dialog");
  let box: HTMLDivElement | undefined = $state();

  $effect(() => {
    stack.push(id);
    const prev = document.activeElement as HTMLElement | null;
    // Focus the first field, or the dialog itself.
    queueMicrotask(() => {
      const first = box?.querySelector<HTMLElement>("input, textarea, select, button:not(.close)");
      (first ?? box)?.focus();
    });
    return () => {
      stack.splice(stack.indexOf(id), 1);
      prev?.focus?.();
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (stack[stack.length - 1] !== id || !box) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation();
      onclose();
    } else if (e.key === "Tab") {
      // Keep focus inside this dialog; also stops the game modal's own trap.
      e.stopImmediatePropagation();
      const f = [
        ...box.querySelectorAll<HTMLElement>(
          'button:not([disabled]), a[href], input:not([disabled]), select:not([disabled]), textarea, [tabindex]:not([tabindex="-1"])',
        ),
      ];
      if (!f.length) return;
      const i = f.indexOf(document.activeElement as HTMLElement);
      if (e.shiftKey && i <= 0) {
        e.preventDefault();
        f[f.length - 1].focus();
      } else if (!e.shiftKey && i === f.length - 1) {
        e.preventDefault();
        f[0].focus();
      }
    }
  }
</script>

<svelte:window onkeydowncapture={onkeydown} />

<div class="root" use:portal transition:fade={{ duration: 120 }}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={onclose}></div>
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    style:width={`min(${width}px, calc(100vw - 32px))`}
    bind:this={box}
    transition:scale={{ start: 0.97, duration: 140 }}
  >
    <header>
      <h2>{title}</h2>
      <button class="icon-btn close" aria-label="Close" onclick={onclose}><Icon name="close" /></button>
    </header>
    <div class="body">{@render children()}</div>
    {#if footer}
      <footer>{@render footer()}</footer>
    {/if}
  </div>
</div>

<style>
  .root {
    inset: 0;
    display: grid;
    place-items: center;
    padding: 16px;
  }
  .scrim {
    position: absolute;
    inset: 0;
    background: rgba(10, 14, 22, 0.55);
  }
  .dialog {
    position: relative;
    max-height: calc(100vh - 32px);
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-strong);
    background: var(--glass-strong);
    backdrop-filter: blur(24px);
    box-shadow: 0 30px 80px rgba(0, 0, 0, 0.55);
    outline: none;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 18px 18px 6px 22px;
  }
  h2 {
    flex: 1;
    margin: 0;
    color: var(--text-strong);
    font-size: 17px;
  }
  .body {
    padding: 10px 22px 18px;
    overflow-y: auto;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 22px 18px;
    border-top: 1px solid var(--border);
  }
</style>
