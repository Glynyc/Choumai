<!-- Donut of up to 8 categories in fixed colour order plus "Other", with a legend that also
     carries every value (identity is never colour alone). Slices separated by 2px surface gaps. -->
<script lang="ts">
  import { OTHER, SERIES } from "../../lib/chartColors";

  export interface Slice {
    key: string;
    label: string;
    value: number;
  }

  let {
    slices,
    other = 0,
    onselect,
    label,
    unit = "",
    center,
  }: {
    slices: Slice[];
    other?: number;
    onselect?: (s: Slice) => void;
    label: string;
    unit?: string;
    /** The centre figure (default: the sum of the slices). */
    center?: { value: number; label: string };
  } = $props();

  const SIZE = 180;
  const R = 78;
  const T = 26;
  let hover = $state<string | null>(null);

  const parts = $derived.by(() => {
    const list = slices.slice(0, SERIES.length).map((s, i) => ({ ...s, color: SERIES[i], click: true }));
    if (other > 0) list.push({ key: "__other", label: "Other", value: other, color: OTHER, click: false });
    const total = list.reduce((n, s) => n + s.value, 0) || 1;
    let a = -Math.PI / 2;
    return list.map((s) => {
      const span = (s.value / total) * Math.PI * 2;
      const p = { ...s, a0: a, a1: a + span, share: s.value / total };
      a += span;
      return p;
    });
  });

  function arc(a0: number, a1: number): string {
    const c = SIZE / 2;
    const r0 = R - T;
    if (a1 - a0 >= Math.PI * 2 - 1e-6) a1 = a0 + Math.PI * 2 - 1e-4;
    const large = a1 - a0 > Math.PI ? 1 : 0;
    const p = (r: number, a: number) => `${c + r * Math.cos(a)},${c + r * Math.sin(a)}`;
    return `M${p(R, a0)} A${R},${R} 0 ${large} 1 ${p(R, a1)} L${p(r0, a1)} A${r0},${r0} 0 ${large} 0 ${p(r0, a0)} Z`;
  }

  const total = $derived(slices.reduce((n, s) => n + s.value, 0) + other);
</script>

<div class="donut">
  <svg width={SIZE} height={SIZE} role="img" aria-label={label}>
    {#each parts as p (p.key)}
      <path
        d={arc(p.a0, p.a1)}
        fill={p.color}
        class:dim={hover !== null && hover !== p.key}
        class:click={p.click && !!onselect}
        onmouseenter={() => (hover = p.key)}
        onmouseleave={() => (hover = null)}
        onclick={() => p.click && onselect?.(p)}
        role="presentation"
      ><title>{p.label}: {p.value}{unit} ({Math.round(p.share * 100)}%)</title></path>
    {/each}
    <text x={SIZE / 2} y={SIZE / 2 - 2} text-anchor="middle" class="big">{center?.value ?? total}</text>
    <text x={SIZE / 2} y={SIZE / 2 + 16} text-anchor="middle" class="small">{center?.label ?? (unit.trim() || "total")}</text>
  </svg>
  <ul class="legend">
    {#each parts as p (p.key)}
      <li class:on={hover === p.key}>
        <button
          disabled={!p.click || !onselect}
          onmouseenter={() => (hover = p.key)}
          onmouseleave={() => (hover = null)}
          onclick={() => onselect?.(p)}
        >
          <span class="sw" style:background={p.color}></span>
          <span class="name">{p.label}</span>
          <span class="val">{p.value}</span>
        </button>
      </li>
    {/each}
  </ul>
</div>

<style>
  .donut {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 18px;
  }
  path {
    stroke: var(--surface);
    stroke-width: 2px;
    transition: opacity 0.12s;
  }
  path.dim {
    opacity: 0.35;
  }
  path.click {
    cursor: pointer;
  }
  .big {
    fill: var(--text-strong);
    font-size: 22px;
    font-weight: 800;
  }
  .small {
    fill: var(--muted);
    font-size: 11px;
  }
  .legend {
    flex: 1;
    min-width: 180px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .legend button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 3px 6px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font-size: 13px;
    text-align: left;
  }
  .legend button:not(:disabled):hover,
  .legend li.on button {
    background: rgba(255, 255, 255, 0.05);
  }
  .legend button:disabled {
    cursor: default;
  }
  .sw {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .val {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
</style>
