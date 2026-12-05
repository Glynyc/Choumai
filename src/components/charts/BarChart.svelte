<!-- Single-series vertical bar chart (SVG): rounded data-ends on a zero baseline, recessive
     grid, hover tooltip, click-through, and a screen-reader table. -->
<script lang="ts">
  import { BAR, BAR_HOVER } from "../../lib/chartColors";

  export interface BarItem {
    key: string;
    label: string;
    value: number;
    /** Extra text after the value in the tooltip and the screen-reader table (e.g. "incl. 2h manual"). */
    note?: string;
  }

  let {
    items,
    format = (v: number) => String(v),
    onselect,
    height = 180,
    label,
  }: {
    items: BarItem[];
    format?: (v: number) => string;
    onselect?: (item: BarItem) => void;
    height?: number;
    /** What the chart shows (the section title names the series). */
    label: string;
  } = $props();

  let width = $state(600);
  let hover = $state<number | null>(null);

  const PAD_L = 44;
  const PAD_B = 22;
  const PAD_T = 8;
  const plotH = $derived(height - PAD_B - PAD_T);
  const plotW = $derived(Math.max(10, width - PAD_L - 4));
  const band = $derived(plotW / Math.max(1, items.length));
  const barW = $derived(Math.max(2, Math.min(36, band * 0.72, band - 2)));

  /** A round axis top: 1, 2 or 5 × 10^n at or above the max. */
  const max = $derived.by(() => {
    const m = Math.max(0, ...items.map((i) => i.value));
    if (m <= 0) return 1;
    const p = 10 ** Math.floor(Math.log10(m));
    return ([1, 2, 5, 10].map((k) => k * p).find((v) => v >= m) ?? 10 * p);
  });
  const y = (v: number) => PAD_T + plotH - (v / max) * plotH;
  /** Show every n-th x label so they never collide (~46px each). */
  const every = $derived(Math.max(1, Math.ceil(items.length / Math.max(1, Math.floor(plotW / 46)))));

  function bar(i: number, v: number): string {
    const x = PAD_L + i * band + (band - barW) / 2;
    const top = y(v);
    const h = PAD_T + plotH - top;
    const r = Math.min(4, barW / 2, h);
    // Rounded top corners, square at the baseline.
    return `M${x},${top + h} V${top + r} Q${x},${top} ${x + r},${top} H${x + barW - r} Q${x + barW},${top} ${x + barW},${top + r} V${top + h} Z`;
  }
</script>

<div class="chart" bind:clientWidth={width}>
  <svg {width} {height} role="img" aria-label={label}>
    {#each [0, 0.5, 1] as f (f)}
      <line class="grid" x1={PAD_L} x2={width - 4} y1={y(max * f)} y2={y(max * f)} />
      <text class="axis" x={PAD_L - 6} y={y(max * f) + 4} text-anchor="end">{format(max * f)}</text>
    {/each}
    {#each items as it, i (it.key)}
      {#if it.value > 0}
        <path d={bar(i, it.value)} fill={hover === i ? BAR_HOVER : BAR} />
      {/if}
      {#if i % every === 0}
        <text class="axis" x={PAD_L + i * band + band / 2} y={height - 6} text-anchor="middle">{it.label}</text>
      {/if}
      <!-- Hit target: the whole column, bigger than the mark. Focusable only when clickable. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <rect
        class="hit"
        class:click={!!onselect && it.value > 0}
        x={PAD_L + i * band}
        y={PAD_T}
        width={band}
        height={plotH}
        role={onselect ? "button" : undefined}
        tabindex={onselect && it.value > 0 ? 0 : undefined}
        aria-label={`${it.label}: ${format(it.value)}${it.note ? `, ${it.note}` : ""}`}
        onmouseenter={() => (hover = i)}
        onmouseleave={() => (hover = null)}
        onfocus={() => (hover = i)}
        onblur={() => (hover = null)}
        onclick={() => it.value > 0 && onselect?.(it)}
        onkeydown={(e) => (e.key === "Enter" || e.key === " ") && it.value > 0 && onselect?.(it)}
      />
    {/each}
  </svg>
  {#if hover !== null && items[hover]}
    {@const it = items[hover]}
    <div class="tip" style:left="{Math.min(width - 70, Math.max(70, PAD_L + hover * band + band / 2))}px" style:top="{Math.max(0, y(it.value) - (it.note ? 50 : 34))}px">
      <strong>{format(it.value)}</strong> · {it.label}{#if it.note}<br /><small>{it.note}</small>{/if}
    </div>
  {/if}
  <table class="sr-only">
    <caption>{label}</caption>
    <tbody>
      {#each items as it (it.key)}<tr><th>{it.label}</th><td>{format(it.value)}{it.note ? ` (${it.note})` : ""}</td></tr>{/each}
    </tbody>
  </table>
</div>

<style>
  .chart {
    position: relative;
    width: 100%;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .grid {
    stroke: rgba(255, 255, 255, 0.07);
  }
  .axis {
    fill: var(--muted);
    font-size: 11px;
  }
  .hit {
    fill: transparent;
  }
  .hit.click {
    cursor: pointer;
  }
  .hit:focus {
    outline: none;
  }
  .tip {
    position: absolute;
    transform: translateX(-50%);
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--bg-deep, #141a27);
    color: var(--text);
    font-size: 12px;
    white-space: nowrap;
    pointer-events: none;
  }
  .tip strong {
    color: var(--text-strong);
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
