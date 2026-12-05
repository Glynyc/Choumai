<!-- My Stats calendar: a month view (Monday first) with days shaded by time played,
     ▲ for VNs started and ● for VNs finished that day. Clicking a day lists what happened;
     clicking an entry opens that game. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { FINISHED, HEAT, STARTED } from "../lib/chartColors";
  import { formatPlaytime } from "../lib/format";
  import { type DayInfo, monthGrid } from "../lib/stats";
  import { library } from "../lib/stores/library.svelte";
  import type { StatsGame } from "../lib/types";
  import Cover from "./Cover.svelte";

  let {
    days,
    games,
    today,
    years,
    streak,
    onopen = (id: number) => library.open(id),
  }: {
    days: Map<string, DayInfo>;
    games: Map<number, StatsGame>;
    /** "YYYY-MM-DD" (local) */
    today: string;
    years: number[];
    /** Null for a friend: no playtime, so no heat legend or streaks. */
    streak: { current: number; longest: number; longestEnd: string | null } | null;
    onopen?: (id: number) => void;
  } = $props();

  let year = $state(untrack(() => Number(today.slice(0, 4))));
  let month = $state(untrack(() => Number(today.slice(5, 7))));
  let selected = $state<string | null>(untrack(() => (days.has(today) ? today : null)));

  const grid = $derived(monthGrid(year, month));
  const title = $derived(new Date(year, month - 1, 1).toLocaleDateString(undefined, { month: "long", year: "numeric" }));
  const yearOptions = $derived([...new Set([...years, Number(today.slice(0, 4)), year])].sort((a, b) => b - a));
  const weekdays = Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 1 + i).toLocaleDateString(undefined, { weekday: "short" }));

  function step(n: number) {
    month += n;
    if (month < 1) {
      month = 12;
      year--;
    } else if (month > 12) {
      month = 1;
      year++;
    }
    selected = null;
  }

  const playedS = (d: DayInfo | undefined) => d?.played.reduce((n, p) => n + p.seconds, 0) ?? 0;
  /** Heat step 0–3 by time played: < 30 min, < 1 h, < 2 h, more. */
  function heat(s: number): number {
    return s < 1800 ? 0 : s < 3600 ? 1 : s < 7200 ? 2 : 3;
  }

  const detail = $derived(selected ? days.get(selected) : undefined);
  const dayTitle = (k: string) =>
    new Date(Number(k.slice(0, 4)), Number(k.slice(5, 7)) - 1, Number(k.slice(8, 10))).toLocaleDateString(undefined, {
      weekday: "long",
      day: "numeric",
      month: "long",
      year: "numeric",
    });
</script>

<div class="cal-wrap">
  <div class="cal">
    <div class="head">
      <button class="nav" onclick={() => step(-1)} aria-label="Previous month">‹</button>
      <strong>{title}</strong>
      <button class="nav" onclick={() => step(1)} aria-label="Next month">›</button>
      <select class="ctl" bind:value={year} onchange={() => (selected = null)} aria-label="Jump to year">
        {#each yearOptions as y (y)}<option value={y}>{y}</option>{/each}
      </select>
    </div>
    <div class="grid" role="grid" aria-label={title}>
      {#each weekdays as w (w)}<div class="wd" role="columnheader">{w}</div>{/each}
      {#each grid as week, wi (wi)}
        {#each week as k, di (di)}
          {#if k}
            {@const info = days.get(k)}
            {@const s = playedS(info)}
            <button
              class="day"
              class:today={k === today}
              class:sel={k === selected}
              class:dark={s > 0 && heat(s) >= 2}
              style:background={s > 0 ? HEAT[heat(s)] : undefined}
              disabled={!info}
              onclick={() => (selected = k)}
              aria-label={`${k}${s ? `, played ${formatPlaytime(s)}` : ""}${info?.started.length ? `, started ${info.started.length}` : ""}${info?.finished.length ? `, finished ${info.finished.length}` : ""}`}
            >
              <span class="n">{Number(k.slice(8))}</span>
              <span class="marks">
                {#if info?.started.length}<span class="m" style:color={STARTED}>▲</span>{/if}
                {#if info?.finished.length}<span class="m" style:color={FINISHED}>●</span>{/if}
              </span>
            </button>
          {:else}
            <span class="day blank"></span>
          {/if}
        {/each}
      {/each}
    </div>
    <div class="legend">
      <span><span class="m" style:color={STARTED}>▲</span> Started a VN</span>
      <span><span class="m" style:color={FINISHED}>●</span> Finished a VN</span>
      {#if streak}<span class="ramp">
        Played
        {#each HEAT as c, i (c)}<span class="sw" style:background={c} title={["< 30 min", "< 1 h", "< 2 h", "2 h +"][i]}></span>{/each}
        <small>less → more</small>
      </span>{/if}
    </div>
    {#if streak}<div class="streaks">
      <div><strong>{streak.current}</strong> day{streak.current === 1 ? "" : "s"} <span>current streak</span></div>
      <div><strong>{streak.longest}</strong> day{streak.longest === 1 ? "" : "s"} <span>longest streak{streak.longestEnd ? `, ended ${streak.longestEnd}` : ""}</span></div>
    </div>{/if}
  </div>

  <div class="detail">
    {#if !selected}
      <p class="hint">Pick a highlighted day to see what happened.</p>
    {:else}
      <h4>{dayTitle(selected)}</h4>
      {#if !detail}
        <p class="hint">Nothing recorded.</p>
      {:else}
        <ul>
          {#each detail.started as id (`s${id}`)}
            {@const g = games.get(id)}
            {#if g}<li><button onclick={() => onopen(id)}><span class="th"><Cover title={g.title} image={g.cover} minAge={g.minAge} /></span><span><small style:color={STARTED}>▲ Started</small>{g.title}</span></button></li>{/if}
          {/each}
          {#each detail.finished as id (`f${id}`)}
            {@const g = games.get(id)}
            {#if g}<li><button onclick={() => onopen(id)}><span class="th"><Cover title={g.title} image={g.cover} minAge={g.minAge} /></span><span><small style:color={FINISHED}>● Finished</small>{g.title}</span></button></li>{/if}
          {/each}
          {#each detail.played as p (`p${p.gameId}`)}
            {@const g = games.get(p.gameId)}
            {#if g}<li><button onclick={() => onopen(p.gameId)}><span class="th"><Cover title={g.title} image={g.cover} minAge={g.minAge} /></span><span><small>Played {formatPlaytime(p.seconds)}{#if p.manualSeconds > 0} · {p.manualSeconds >= p.seconds ? "manual" : `incl. ${formatPlaytime(p.manualSeconds)} manual`}{/if}</small>{g.title}</span></button></li>{/if}
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
</div>

<style>
  .cal-wrap {
    display: grid;
    grid-template-columns: minmax(300px, 1.2fr) minmax(220px, 1fr);
    gap: 20px;
  }
  @media (max-width: 760px) {
    .cal-wrap {
      grid-template-columns: 1fr;
    }
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  .head strong {
    min-width: 150px;
    text-align: center;
    color: var(--text-strong);
  }
  .head select {
    margin-left: auto;
  }
  .nav {
    width: 30px;
    height: 30px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: none;
    color: var(--text);
    font-size: 18px;
    line-height: 1;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 4px;
  }
  .wd {
    color: var(--muted);
    font-size: 11px;
    text-align: center;
  }
  .day {
    position: relative;
    aspect-ratio: 1;
    min-height: 34px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.02);
    color: var(--text);
    text-align: left;
  }
  .day.blank {
    border-color: transparent;
    background: none;
  }
  .day:disabled {
    color: var(--muted);
    cursor: default;
  }
  .day.dark {
    color: #0f1a2c;
    font-weight: 700;
  }
  .day.today {
    border-color: var(--text-strong);
  }
  .day.sel {
    outline: 2px solid var(--accent-strong);
    outline-offset: 1px;
  }
  .n {
    font-size: 12px;
  }
  .marks {
    position: absolute;
    right: 4px;
    bottom: 2px;
    display: flex;
    gap: 2px;
    text-shadow: 0 0 2px #141a27, 0 0 2px #141a27;
  }
  .m {
    font-size: 11px;
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    margin-top: 10px;
    color: var(--muted);
    font-size: 12px;
  }
  .ramp {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .ramp small {
    margin-left: 4px;
  }
  .sw {
    width: 12px;
    height: 12px;
    border-radius: 3px;
  }
  .streaks {
    display: flex;
    gap: 24px;
    margin-top: 14px;
  }
  .streaks strong {
    color: var(--text-strong);
    font-size: 22px;
  }
  .streaks span {
    color: var(--muted);
    font-size: 12px;
  }
  .detail h4 {
    margin: 0 0 8px;
    color: var(--text-strong);
  }
  .detail ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .detail button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 5px;
    border: none;
    border-radius: 8px;
    background: none;
    color: var(--text-strong);
    text-align: left;
  }
  .detail button:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .detail button > span:last-child {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .detail small {
    color: var(--muted);
    font-size: 11px;
  }
  .th {
    position: relative;
    flex: none;
    width: 30px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 4px;
  }
</style>
