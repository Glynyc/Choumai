<!-- Friends (Phase 9): me vs a friend. Computed in src/lib/compare.ts from both StatsData. -->
<script lang="ts">
  import * as C from "../lib/compare";
  import * as S from "../lib/stats";
  import { library } from "../lib/stores/library.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { StatsData, StatsGame } from "../lib/types";
  import Cover from "./Cover.svelte";

  let {
    me,
    them,
    name,
    onopen,
    onadd,
  }: {
    me: StatsData;
    them: StatsData;
    name: string;
    onopen: (myGameId: number) => void;
    onadd: (vnId: string) => void;
  } = $props();

  // Blacklisted games are left out per the setting, but my blacklisted VNs still count as
  // "in my library" so they're never recommended.
  const meShown = $derived(library.hideBlacklisted ? S.withoutBlacklisted(me) : me);
  const themShown = $derived(library.hideBlacklisted ? S.withoutBlacklisted(them) : them);
  const shared = $derived(C.sharedVns(meShown, themShown));
  const match = $derived(C.tasteMatch(shared));
  const recs = $derived(C.recommendations(me, themShown));
  const mySide = $derived(C.side(meShown, vndb.spoilerLevel));
  const theirSide = $derived(C.side(themShown, vndb.spoilerLevel));
  type Top = { name: string; count: number }[];
  const tops = $derived<{ title: string; me: Top; them: Top }[]>([
    { title: "Top tags", me: mySide.tags, them: theirSide.tags },
    { title: "Top developers", me: mySide.developers, them: theirSide.developers },
  ]);

  let order = $state<C.CommonOrder>("diff");
  let showUnscored = $state(false);
  const common = $derived(C.commonRows(shared, order, showUnscored));
  const score = (v: number | null) => (v == null ? "–" : (v / 10).toFixed(v % 10 ? 1 : 0));
  const avg = (v: number | null) => (v == null ? "–" : v.toFixed(2));
  const diffText = (s: C.SharedVn) =>
    s.mine.vote == null || s.theirs.vote == null ? "" : s.mine.vote === s.theirs.vote ? "=" : `${s.theirs.vote > s.mine.vote ? "+" : "−"}${(Math.abs(s.theirs.vote - s.mine.vote) / 10).toFixed(1)}`;
  const rating = (g: StatsGame) => (g.rating == null ? null : (g.rating / 10).toFixed(1));
</script>

<div class="compare">
  <div class="top">
    <section class="card match">
      <h2>Taste match</h2>
      {#if match.ok}
        <strong class="pct">{match.percent}%</strong>
        <p class="hint">
          From the {match.n} VNs you both scored (correlation {match.r.toFixed(2)}). 100% = your scores rise and fall together,
          50% = no relation, 0% = opposite tastes.
        </p>
      {:else if match.reason === "few"}
        <p class="hint">
          Needs at least {C.MIN_SHARED_SCORES} VNs you have both scored; you share {match.n} so far.
        </p>
      {:else}
        <p class="hint">Not measurable: one of you gave every shared VN the same score.</p>
      {/if}
    </section>

    <section class="card sides">
      <h2>Side by side</h2>
      <table>
        <thead><tr><th></th><th>Me</th><th>{name}</th></tr></thead>
        <tbody>
          <tr><th>VNs</th><td>{mySide.vns}</td><td>{theirSide.vns}</td></tr>
          <tr><th>Finished</th><td>{mySide.finished}</td><td>{theirSide.finished}</td></tr>
          <tr><th>Scored</th><td>{mySide.scored}</td><td>{theirSide.scored}</td></tr>
          <tr><th>Average score</th><td>{avg(mySide.avgScore)}</td><td>{avg(theirSide.avgScore)}</td></tr>
          <tr><th>In common</th><td colspan="2">{shared.length} VNs</td></tr>
        </tbody>
      </table>
    </section>
  </div>

  <div class="two">
    {#each tops as t (t.title)}
      <section class="card">
        <h2>{t.title}</h2>
        <div class="lists">
          {#each [{ who: "Me", list: t.me, other: t.them }, { who: name, list: t.them, other: t.me }] as col (col.who)}
            <div>
              <h3>{col.who}</h3>
              {#if col.list.length}
                <ol>
                  {#each col.list as x (x.name)}
                    <li class:both={col.other.some((y) => y.name === x.name)}>
                      <span>{x.name}</span><small>{x.count}</small>
                    </li>
                  {/each}
                </ol>
              {:else}
                <p class="hint">None yet.</p>
              {/if}
            </div>
          {/each}
        </div>
        <p class="hint">Highlighted: in both top lists. Counts are VNs.</p>
      </section>
    {/each}
  </div>

  <section class="card">
    <div class="h-row">
      <h2>In common ({shared.length})</h2>
      {#if shared.length}
        <div class="controls">
          <label class="check">
            <input type="checkbox" bind:checked={showUnscored} />
            Show unscored{#if !showUnscored && common.hidden}{" "}({common.hidden} hidden){/if}
          </label>
          <select class="ctl" bind:value={order} aria-label="Sort">
            <option value="diff">Biggest difference</option>
            <option value="theirs">Their score</option>
            <option value="title">Title</option>
          </select>
        </div>
      {/if}
    </div>
    {#if !shared.length}
      <p class="hint">No VN is on both lists (only VNs matched to VNDB can be compared).</p>
    {:else if !common.rows.length}
      <p class="hint">Neither of you has scored any of these {shared.length} VNs. Tick “Show unscored” to see them.</p>
    {:else}
      <div class="table-wrap">
        <table class="common">
          <thead><tr><th>VN</th><th>Me</th><th>{name}</th><th>Diff.</th></tr></thead>
          <tbody>
            {#each common.rows as s (s.vnId)}
              <tr>
                <td><button class="link" onclick={() => onopen(s.mine.id)}>{s.title}</button></td>
                <td>{score(s.mine.vote)}</td>
                <td>{score(s.theirs.vote)}</td>
                <td class="diff">{diffText(s)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>

  <section class="card">
    <h2>They rated highly, not on my list</h2>
    <p class="hint">Scored {C.HIGH_SCORE / 10} or more by {name}, and not in my library.</p>
    {#if !recs.length}
      <p class="hint">Nothing yet.</p>
    {:else}
      <ul class="recs">
        {#each recs as g (g.id)}
          <li>
            <span class="thumb"><Cover title={g.title} image={g.cover} minAge={g.minAge} /></span>
            <span class="text">
              <span class="t">{g.title}</span>
              <span class="sub">Their score <strong>{score(g.vote)}</strong>{#if rating(g)} · VNDB {rating(g)}{/if}{#if g.released} · {g.released.slice(0, 4)}{/if}</span>
            </span>
            <button class="btn small" onclick={() => onadd(g.vndbId!)}>Add from VNDB…</button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .compare {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .top {
    display: grid;
    grid-template-columns: minmax(240px, 1fr) minmax(320px, 1.4fr);
    gap: 16px;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: 16px;
  }
  @media (max-width: 900px) {
    .top {
      grid-template-columns: 1fr;
    }
  }
  .card {
    padding: 18px 20px;
    border-radius: 14px;
    border: 1px solid var(--border);
    background: var(--surface);
    min-width: 0;
  }
  h2 {
    margin: 0 0 8px;
    color: var(--text-strong);
    font-size: 16px;
  }
  h3 {
    margin: 0 0 6px;
    color: var(--muted);
    font-size: 12px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 14px;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .h-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .hint {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
  .pct {
    display: block;
    color: var(--text-strong);
    font-size: 44px;
    font-weight: 800;
    line-height: 1.1;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    text-align: left;
  }
  thead th {
    color: var(--muted);
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  tbody th {
    color: var(--muted);
    font-weight: 500;
  }
  td {
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
  }
  .table-wrap {
    max-height: 420px;
    overflow-y: auto;
    margin-top: 6px;
  }
  .common td:first-child {
    width: 60%;
  }
  .diff {
    color: var(--muted);
  }
  .lists {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 16px;
  }
  ol {
    margin: 0;
    padding: 0 0 0 18px;
  }
  ol li {
    padding: 2px 0;
    color: var(--text);
  }
  ol li span {
    margin-right: 6px;
  }
  ol li small {
    color: var(--muted);
  }
  ol li.both span {
    color: var(--accent-strong);
    font-weight: 600;
  }
  .recs {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 10px;
  }
  .recs li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    min-width: 0;
  }
  .thumb {
    position: relative;
    flex: none;
    width: 40px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .t {
    color: var(--text-strong);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .sub {
    color: var(--muted);
    font-size: 12px;
  }
  .sub strong {
    color: var(--text-strong);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--text-strong);
    text-align: left;
  }
  .link:hover {
    color: var(--accent-strong);
    text-decoration: underline;
  }
</style>
