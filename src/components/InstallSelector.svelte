<script lang="ts">
  import { installLabel } from "../lib/releases";
  import { baseName, formatPlaytime } from "../lib/format";
  import { portal } from "../lib/portal";
  import type { Install } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    installs,
    selectedId,
    defaultId,
    onselect,
    onsetdefault,
    onedit,
  }: {
    /** Active installs only */
    installs: Install[];
    selectedId: number | null;
    defaultId: number | null;
    onselect: (id: number) => void;
    onsetdefault: (id: number | null) => void;
    onedit: (id: number) => void;
  } = $props();

  let open = $state(false);
  let trigger: HTMLButtonElement | undefined = $state();
  let menu: HTMLDivElement | undefined = $state();
  const current = $derived(installs.find((i) => i.id === selectedId));

  function onWindowClick(e: MouseEvent) {
    const t = e.target as Node;
    if (open && !trigger?.contains(t) && !menu?.contains(t)) open = false;
  }

  function onWindowKeydown(e: KeyboardEvent) {
    if (open && e.key === "Escape") {
      e.stopImmediatePropagation();
      open = false;
      trigger?.focus();
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydowncapture={onWindowKeydown} />

<div class="selector">
  <span class="label">Launching:</span>
  <button class="trigger" bind:this={trigger} aria-expanded={open} aria-haspopup="listbox" onclick={() => (open = !open)}>
    <span class="name">{current ? installLabel(current) : "Choose an install"}</span>
    {#if current && current.id === defaultId}<span class="default-tag">Default</span>{/if}
    <Icon name="chevron" size={14} />
  </button>
</div>

{#if open}
  <div class="menu" role="listbox" bind:this={menu} use:portal={{ anchor: trigger, align: "end" }}>
    {#each installs as inst (inst.id)}
      <div class="item" class:selected={inst.id === selectedId}>
        <button
          class="pick"
          role="option"
          aria-selected={inst.id === selectedId}
          onclick={() => {
            onselect(inst.id);
            open = false;
          }}
        >
          <span class="tick">{#if inst.id === selectedId}<Icon name="check" size={14} />{/if}</span>
          <span class="text">
            <span class="iname">{installLabel(inst)}</span>
            <span class="meta">{inst.steamAppId != null ? "Steam" : baseName(inst.exePath)} · {formatPlaytime(inst.playtimeS)}</span>
          </span>
        </button>
        <button
          class="mini"
          class:on={inst.id === defaultId}
          title={inst.id === defaultId ? "Default install (click to unset)" : "Set as default"}
          aria-label={inst.id === defaultId ? "Unset default" : "Set as default"}
          onclick={() => onsetdefault(inst.id === defaultId ? null : inst.id)}
        >
          <Icon name={inst.id === defaultId ? "star" : "starOutline"} size={15} />
        </button>
        <button
          class="mini"
          title="Edit install"
          aria-label="Edit {inst.name}"
          onclick={() => {
            open = false;
            onedit(inst.id);
          }}
        >
          <Icon name="edit" size={15} />
        </button>
      </div>
    {/each}
    <p class="foot">★ The default install is pre-selected when you open this game.</p>
  </div>
{/if}

<style>
  .selector {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  .label {
    color: var(--muted);
    font-size: 13px;
    white-space: nowrap;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    height: 34px;
    padding: 0 10px 0 12px;
    border-radius: 8px;
    border: 1px solid var(--border-strong);
    background: rgba(255, 255, 255, 0.06);
    font-weight: 600;
  }
  .trigger:hover {
    background: rgba(255, 255, 255, 0.1);
  }
  .name {
    flex: 1;
    min-width: 0;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .default-tag {
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(143, 176, 219, 0.2);
    color: var(--accent-strong);
    font-size: 11px;
  }
  .menu {
    width: 320px;
    max-height: min(360px, calc(100vh - 16px));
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
    gap: 2px;
    border-radius: 6px;
  }
  .item:hover,
  .item.selected {
    background: rgba(255, 255, 255, 0.06);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
    padding: 7px 8px;
    border: none;
    background: none;
    text-align: left;
  }
  .tick {
    display: inline-grid;
    place-items: center;
    width: 14px;
    flex-shrink: 0;
    color: var(--accent-strong);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .iname,
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    color: var(--muted);
    font-size: 11px;
  }
  .mini {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex-shrink: 0;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }
  .mini:hover {
    color: var(--text-strong);
    background: rgba(255, 255, 255, 0.08);
  }
  .mini.on {
    color: #f3cf74;
  }
  .foot {
    margin: 6px 8px 2px;
    color: var(--muted);
    font-size: 11px;
  }
</style>
