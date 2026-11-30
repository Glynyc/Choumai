<script lang="ts">
  import { tick } from "svelte";

  // A clearly-empty date: "Not set" + "Set date" instead of an empty <input type="date">,
  // which WebKitGTK fills with today's date in grey (easy to mistake for a real date).
  // A set date shows the input (white) with a ✕ to clear it.
  let {
    id,
    label,
    value,
    min,
    max,
    onsave,
  }: {
    id: string;
    /** For the buttons' accessible names, e.g. "started date". */
    label: string;
    value: string | null;
    min?: string | null;
    max?: string | null;
    /** Saves the new date (null = cleared); `revert` is called if that fails. */
    onsave: (value: string | null, revert: () => void) => void;
  } = $props();

  /** What's shown until the saved value comes back from the backend. */
  let shown = $state<string | null>(null);
  $effect.pre(() => {
    shown = value;
  });
  /** "Set date" was clicked: show the (still empty) input and its picker. */
  let editing = $state(false);
  let input: HTMLInputElement | undefined = $state();

  function save(next: string | null) {
    const before = value;
    shown = next;
    if (next !== value) onsave(next, () => (shown = before));
  }

  async function startEditing() {
    editing = true;
    await tick();
    input?.focus();
    try {
      input?.showPicker();
    } catch {
      // No picker API (or not allowed): the focused field still takes typing.
    }
  }

  function onchange(e: Event & { currentTarget: HTMLInputElement }) {
    const next = e.currentTarget.value.trim() || null;
    save(next);
    if (next) editing = false;
  }

  function onblur(e: FocusEvent & { currentTarget: HTMLInputElement }) {
    // Left without picking a date: back to "Not set".
    if (!e.currentTarget.value) editing = false;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape" && editing && !shown) {
      e.stopPropagation();
      editing = false;
    }
  }
</script>

{#if shown || editing}
  <span class="date-field">
    <input
      bind:this={input}
      {id}
      class="date"
      class:empty={!shown}
      type="date"
      value={shown ?? ""}
      min={min ?? undefined}
      max={max ?? undefined}
      {onchange}
      {onblur}
      {onkeydown}
    />
    {#if shown}
      <button class="clear" onclick={() => save(null)} aria-label={`Clear ${label}`} title="Clear">✕</button>
    {/if}
  </span>
{:else}
  <span class="date-field">
    <span class="unset">Not set</span>
    <button {id} class="link" onclick={startEditing} aria-label={`Set ${label}`}>Set date</button>
  </span>
{/if}

<style>
  .date-field {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .unset {
    color: var(--muted);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 12px;
    text-decoration: underline;
  }
  .date {
    padding: 2px 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.2);
    color: var(--text-strong);
    color-scheme: dark;
    font: inherit;
  }
  /* While picking a first date the field is still empty: keep WebKitGTK's grey placeholder date dim. */
  .date.empty {
    color: var(--muted);
  }
  .date:focus {
    outline: none;
    border-color: var(--accent);
  }
  .clear {
    width: 22px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: none;
    color: var(--muted);
    font-size: 12px;
    line-height: 1;
  }
  .clear:hover,
  .clear:focus-visible {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-strong);
  }
</style>
