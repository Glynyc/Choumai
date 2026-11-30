<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { portal } from "../lib/portal";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { writeback } from "../lib/stores/writeback.svelte";
  import type { GameDetail } from "../lib/types";
  import Icon from "./Icon.svelte";

  let { game, onchanged }: { game: GameDetail; onchanged: () => Promise<void> } = $props();

  let open = $state(false);
  let newLabel = $state("");
  let root: HTMLDivElement | undefined = $state();
  let trigger: HTMLButtonElement | undefined = $state();
  // The menu is portaled out of `root`, so outside-click checks need both.
  let menu: HTMLDivElement | undefined = $state();

  function onWindowClick(e: MouseEvent) {
    const t = e.target as Node;
    if (open && !root?.contains(t) && !menu?.contains(t)) open = false;
  }

  function onWindowKeydown(e: KeyboardEvent) {
    // Close the menu first; the modal's own Esc handler closes the modal next time.
    if (open && e.key === "Escape") {
      e.stopImmediatePropagation();
      open = false;
      trigger?.focus();
    }
  }

  const options = $derived(
    [...new Set([...library.allLabels, ...game.labels])].sort((a, b) => a.localeCompare(b)),
  );

  async function save(labels: string[]) {
    const before = game.labels;
    try {
      await api.setGameLabels(game.id, labels);
      await onchanged();
      writeback.offer([
        {
          kind: "labels",
          gameId: game.id,
          added: labels.filter((l) => !before.includes(l)),
          removed: before.filter((l) => !labels.includes(l)),
        },
      ]);
    } catch (e) {
      ui.toast(`Couldn't save labels: ${errorText(e)}`, "error");
    }
  }

  function toggle(label: string) {
    save(game.labels.includes(label) ? game.labels.filter((l) => l !== label) : [...game.labels, label]);
  }

  function add(e: SubmitEvent) {
    e.preventDefault();
    const l = newLabel.trim();
    newLabel = "";
    if (l && !game.labels.some((x) => x.toLowerCase() === l.toLowerCase())) save([...game.labels, l]);
  }
</script>

<svelte:window onclick={onWindowClick} onkeydowncapture={onWindowKeydown} />

<div class="labels" bind:this={root}>
  <button class="trigger" bind:this={trigger} aria-expanded={open} onclick={() => (open = !open)}>
    <Icon name="tag" size={14} />
    {game.labels.length ? game.labels.join(", ") : "Add labels"}
    <Icon name="chevron" size={14} />
  </button>
  {#if open}
    <div class="menu" bind:this={menu} use:portal={{ anchor: trigger }}>
      {#each options as label (label)}
        <button class="item" onclick={() => toggle(label)}>
          <span class="tick">{#if game.labels.includes(label)}<Icon name="check" size={14} />{/if}</span>
          {label}
        </button>
      {/each}
      <form onsubmit={add}>
        <input placeholder="New label…" bind:value={newLabel} />
      </form>
    </div>
  {/if}
</div>

<style>
  .labels {
    position: relative;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(255, 255, 255, 0.05);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .trigger:hover {
    background: rgba(255, 255, 255, 0.1);
  }
  /* Positioned by the portal action (position: fixed + top/left). */
  .menu {
    min-width: 200px;
    max-height: min(320px, calc(100vh - 16px));
    overflow-y: auto;
    padding: 6px;
    border-radius: var(--radius);
    border: 1px solid var(--border-strong);
    background: var(--glass-strong);
    backdrop-filter: blur(16px);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 7px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    text-align: left;
  }
  .item:hover {
    background: rgba(255, 255, 255, 0.07);
  }
  .tick {
    display: inline-grid;
    place-items: center;
    width: 14px;
    color: var(--accent-strong);
  }
  form {
    margin-top: 4px;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }
  input {
    width: 100%;
    height: 30px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: rgba(0, 0, 0, 0.25);
    outline: none;
  }
  input:focus {
    border-color: var(--accent);
  }
</style>
