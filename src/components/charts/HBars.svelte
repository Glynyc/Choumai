<!-- Ranked horizontal bars: label, bar, value. Rows are buttons when clickable. -->
<script lang="ts">
  import { BAR } from "../../lib/chartColors";

  export interface HRow {
    key: string;
    label: string;
    value: number;
    /** Shown instead of the raw value */
    text?: string;
    sub?: string;
  }

  let { rows, onselect, empty = "Nothing yet." }: { rows: HRow[]; onselect?: (r: HRow) => void; empty?: string } = $props();
  const max = $derived(Math.max(1, ...rows.map((r) => r.value)));
</script>

{#if !rows.length}
  <p class="empty">{empty}</p>
{:else}
  <ol class="hbars">
    {#each rows as r (r.key)}
      <li>
        <button disabled={!onselect} onclick={() => onselect?.(r)} title={r.label}>
          <span class="label">{r.label}{#if r.sub}<small>{r.sub}</small>{/if}</span>
          <span class="track"><span class="bar" style:width="{(r.value / max) * 100}%" style:background={BAR}></span></span>
          <span class="val">{r.text ?? r.value}</span>
        </button>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .hbars {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  button {
    display: grid;
    grid-template-columns: minmax(90px, 38%) 1fr auto;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 4px 6px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font-size: 13px;
    text-align: left;
  }
  button:not(:disabled):hover {
    background: rgba(255, 255, 255, 0.05);
  }
  button:disabled {
    cursor: default;
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label small {
    margin-left: 6px;
    color: var(--muted);
  }
  .track {
    height: 8px;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.05);
    overflow: hidden;
  }
  .bar {
    display: block;
    height: 100%;
    border-radius: 0 4px 4px 0;
  }
  .val {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .empty {
    color: var(--muted);
    font-size: 13px;
  }
</style>
