<!-- My Stats (Phase 8): everything computed locally (src/lib/stats.ts) from one backend read.
     Works offline; most numbers click through to the library, filtered.
     Also a friend's stats (Phase 9, `friend` set): the same sections from their public list,
     without anything based on playtime (hidden, not shown as zero); clicks go to the Friends page. -->
<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { formatHoursShort, formatMonthShort, formatPlaytime, languageName, platformName } from "../lib/format";
  import * as S from "../lib/stats";
  import { library } from "../lib/stores/library.svelte";
  import { sessions } from "../lib/stores/sessions.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { StatsData, StatsGame } from "../lib/types";
  import BarChart from "./charts/BarChart.svelte";
  import Donut from "./charts/Donut.svelte";
  import HBars from "./charts/HBars.svelte";
  import StatsCalendar from "./StatsCalendar.svelte";

  let {
    friend = null,
    onshowgames,
  }: {
    /** A friend's list (loaded by the Friends page) instead of my library. */
    friend?: { name: string; data: StatsData } | null;
    /** Friend mode: where clicks on games go (a list of their games). */
    onshowgames?: (label: string, ids: number[]) => void;
  } = $props();
  const mine = $derived(!friend);
  /** Where clicks go: my library, or (for a friend) a list of their games. */
  const act = {
    showGames(label: string, ids: number[]) {
      if (friend) onshowgames?.(label, ids);
      else library.showGames(label, ids);
    },
    open(id: number) {
      if (friend) onshowgames?.(friend.data.games.find((x) => x.id === id)?.title ?? "VN", [id]);
      else library.open(id);
    },
    tag(name: string) {
      if (!friend) return library.showTag(name);
      onshowgames?.(`Tag: ${name}`, [...new Set(friend.data.tags.filter((t) => t.name === name).map((t) => t.gameId))]);
    },
  };
  const their = $derived(friend ? "their" : "my");

  let raw = $state<StatsData | null>(null);
  let error = $state("");
  /** What the stats are computed from: blacklisted games left out when the setting is on. */
  const data = $derived(raw && library.hideBlacklisted ? S.withoutBlacklisted(raw) : raw);
  const leftOut = $derived(raw && data ? raw.games.length - data.games.length : 0);

  async function load() {
    try {
      raw = await api.statsData();
      error = "";
    } catch (e) {
      error = errorText(e);
    }
  }

  // A friend's data comes from the Friends page; mine reloads when a play session ends or a
  // VNDB refresh finishes.
  $effect(() => {
    if (friend) {
      raw = friend.data;
      return;
    }
    sessions.version;
    vndb.version;
    load();
  });
  $effect(() => {
    if (friend && collKind === "store") collKind = "language";
  });

  const today = S.dayKey(new Date());
  const games = $derived(new Map((data?.games ?? []).map((g) => [g.id, g])));
  const ov = $derived(data ? S.overview(data) : null);
  const dist = $derived(data ? S.scoreDistribution(data) : null);
  let tagCat = $state<"cont" | "ero" | "tech">("cont");
  $effect(() => {
    if (vndb.hideSexualTags && tagCat === "ero") tagCat = "cont";
  });
  const tags = $derived(data ? S.topTags(data, tagCat, vndb.spoilerLevel, 10) : { top: [], other: { tags: 0, uses: 0 }, games: 0 });
  const months = $derived(data ? S.playtimeByMonth(data) : []);
  const top = $derived(data ? S.topPlayed(data) : []);
  /** Manual seconds per game (0.3.0): marked in Most played. */
  const manualOf = $derived(data ? S.manualByGame(data) : new Map<number, number>());
  /** The month chart's note, rounded like its values (formatHoursShort). */
  const manualNote = (s: number) => (s > 0 ? `incl. ${hours(s)} manual` : undefined);
  const days = $derived(data ? S.calendar(data) : new Map());
  const streak = $derived(data ? S.streaks(data, today) : { current: 0, longest: 0, longestEnd: null });
  let collKind = $state<S.BreakdownKind>("store");
  const coll = $derived(data ? S.breakdown(data, collKind).slice(0, 12) : []);
  const back = $derived(data ? S.backlog(data, today) : null);
  const comp = $derived(data ? S.completion(data) : null);
  const vs = $derived(data ? S.scoreVsVndb(data) : { above: [], below: [] });
  const pc = $derived(data ? S.pace(data) : { games: [], overall: null });
  const staff = $derived(data ? S.favoriteStaff(data) : { writers: [], artists: [], developers: [] });
  const years = $derived(data ? S.releaseYears(data) : []);
  const reviewYears = $derived(data ? S.reviewYears(data) : []);
  let reviewYear = $state<number | null>(null);
  const shownYear = $derived(reviewYear ?? reviewYears[0] ?? null);
  const review = $derived(data && shownYear ? S.yearReview(data, shownYear, vndb.spoilerLevel, !vndb.hideSexualTags) : null);

  const STATUS = [
    [2, "Obtained"],
    [1, "Pending"],
    [3, "On loan"],
    [4, "Deleted"],
    [0, "Unknown"],
  ] as const;
  // Axis labels: "0" at the baseline (formatPlaytime(0) would say "Never played").
  const hours = formatHoursShort;
  const monthLabel = formatMonthShort;
  const score1 = (v: number | null) => (v == null ? "–" : (v / 10).toFixed(v % 10 ? 1 : 0));
  const collLabel = (k: string) =>
    k === S.NOT_SET ? k : collKind === "language" ? languageName(k) : collKind === "platform" ? platformName(k) : k;
  const idsWhere = (f: (g: StatsGame) => boolean) => (data?.games ?? []).filter(f).map((g) => g.id);
</script>

<div class="page">
  {#if mine}<h1>My Stats</h1>{/if}
  {#if leftOut > 0}
    <p class="hint">{leftOut} blacklisted game{leftOut === 1 ? " is" : "s are"} left out (Settings → VNDB → Hide blacklisted games).</p>
  {/if}
  {#if error}<p class="error-box">{error}</p>{/if}
  {#if !data || !ov}
    {#if !error}<p class="hint">Loading…</p>{/if}
  {:else if ov.games === 0}
    <p class="hint">
      {mine
        ? "Your library is empty. Add games or import your VNDB list, and your stats appear here."
        : "Nothing to show: their list is empty, or none of it is public."}
    </p>
  {:else}
    <section class="tiles">
      <button class="tile" onclick={() => act.showGames("All games", idsWhere(() => true))}>
        <span>{mine ? "VNs in library" : "VNs on their list"}</span><strong>{ov.games}</strong>
      </button>
      {#if mine}
        <button class="tile" onclick={() => act.showGames("Installed", idsWhere((g) => g.installCount > 0))}>
          <span>Installed</span><strong>{ov.installed}</strong>
        </button>
      {/if}
      <div class="tile wide">
        <span>Releases on {their} list</span>
        <div class="statuses">
          {#each STATUS as [st, name] (st)}<span><strong>{ov.releasesByStatus[st] ?? 0}</strong> {name}</span>{/each}
        </div>
      </div>
      {#if mine}
        <div class="tile">
          <span>Total playtime</span><strong>{formatPlaytime(ov.playtimeS)}</strong>
          {#if ov.manualPlaytimeS > 0}<small>incl. {formatPlaytime(ov.manualPlaytimeS)} manual</small>{/if}
        </div>
        <div class="tile"><span>Play count</span><strong>{ov.playCount}</strong></div>
      {/if}
      <button class="tile" onclick={() => data && act.showGames("Finished", idsWhere((g) => S.isFinished(g, data!)))}>
        <span>Finished</span><strong>{ov.finished}</strong>
      </button>
      <div class="tile">
        <span>Average score</span><strong>{ov.avgScore != null ? ov.avgScore.toFixed(2) : "–"}</strong>
        <small>{ov.scored} scored</small>
      </div>
    </section>

    <div class="two">
      <section class="card">
        <h2>Score distribution</h2>
        <p class="hint">Games per {their} score (rounded down). Click a bar to see them.</p>
        {#if dist}
          <BarChart
            label="Games per score"
            items={dist.scores.map((b) => ({ key: b.key, label: b.label, value: b.count }))}
            onselect={(it) => {
              const b = dist.scores.find((x) => x.key === it.key);
              if (b) act.showGames(`${mine ? "My" : "Their"} score: ${b.label}`, b.gameIds);
            }}
          />
          {#if dist.unscored.count}
            <p class="also">
              <button class="link" onclick={() => act.showGames("Unscored", dist.unscored.gameIds)}>{dist.unscored.count} unscored</button>
            </p>
          {/if}
        {/if}
      </section>

      <section class="card">
        <div class="h-row">
          <h2>Tags</h2>
          <div class="seg" role="tablist">
            {#each [["cont", "Content"], ["ero", "Sexual"], ["tech", "Technical"]] as [k, name] (k)}
              {#if k !== "ero" || !vndb.hideSexualTags}
                <button role="tab" class:on={tagCat === k} aria-selected={tagCat === k} onclick={() => (tagCat = k as typeof tagCat)}>{name}</button>
              {/if}
            {/each}
          </div>
        </div>
        {#if !tags.top.length}
          <p class="hint">No tags yet: match games to VNDB to get them.</p>
        {:else}
          <Donut
            label="Top 8 tags, by number of games"
            unit=" games"
            center={{ value: tags.games, label: "games tagged" }}
            slices={tags.top.slice(0, 8).map((b) => ({ key: b.key, label: b.label, value: b.count }))}
            onselect={(s) => act.tag(s.key)}
          />
          {#if tags.top.length > 8}
            <p class="also">
              Also in the top 10:
              {#each tags.top.slice(8) as b (b.key)}
                <button class="link" onclick={() => act.tag(b.key)}>{b.label} ({b.count})</button>
              {/each}
            </p>
          {/if}
          {#if tags.other.tags}
            <p class="also">Other: {tags.other.tags} more tags, used {tags.other.uses} times (not in the chart).</p>
          {/if}
          <p class="hint">Slices compare the top tags with each other; values are games per tag. Click a tag to {mine ? "filter the library" : "see their games with it"}.</p>
        {/if}
      </section>
    </div>

    {#if mine}
    <section class="card">
      <h2>Playtime</h2>
      {#if !months.length}
        <p class="hint">No play sessions yet. Launch a game from Choumai and its playtime shows up here.</p>
      {:else}
        <div class="two inner">
          <div>
            <h3>Per month</h3>
            <BarChart label="Hours played per month" items={months.map((m) => ({ key: m.month, label: monthLabel(m.month), value: m.seconds, note: manualNote(m.manualSeconds) }))} format={hours} />
          </div>
          <div>
            <h3>Most played</h3>
            <HBars
              rows={top.map((g) => {
                const m = manualOf.get(g.id) ?? 0;
                return { key: String(g.id), label: g.title, value: g.playtimeS, text: formatPlaytime(g.playtimeS) + (m > 0 ? ` (${formatPlaytime(m)} manual)` : "") };
              })}
              onselect={(r) => act.open(Number(r.key))}
            />
          </div>
        </div>
      {/if}
    </section>
    {/if}

    <section class="card">
      <h2>Calendar</h2>
      <StatsCalendar {days} {games} {today} years={reviewYears} streak={mine ? streak : null} onopen={act.open} />
    </section>

    <section class="card">
      <div class="h-row">
        <h2>Collection</h2>
        <div class="seg" role="tablist">
          {#each [["store", "Obtained from"], ["language", "Language"], ["platform", "Platform"], ["developer", "Developer"]].filter(([k]) => mine || k !== "store") as [k, name] (k)}
            <button role="tab" class:on={collKind === k} aria-selected={collKind === k} onclick={() => (collKind = k as S.BreakdownKind)}>{name}</button>
          {/each}
        </div>
      </div>
      <p class="hint">
        {collKind === "developer"
          ? `${mine ? "Library games" : "Their VNs"} per developer.`
          : `Releases ${mine ? "I own" : "they own"} (Obtained, Pending or On loan).`} Click a row to see the games.
      </p>
      <HBars
        rows={coll.map((b) => ({ key: b.key, label: collLabel(b.key), value: b.count }))}
        empty={collKind === "developer"
          ? mine ? "No developers yet: match games to VNDB." : "No developers known yet."
          : mine ? "No owned releases yet: set ownership in a game's Releases tab or import your VNDB list." : "VNDB doesn't show releases on their list."}
        onselect={(r) => {
          const b = coll.find((x) => x.key === r.key);
          if (b) act.showGames(`${{ store: "Store", language: "Language", platform: "Platform", developer: "Developer" }[collKind]}: ${r.label}`, b.gameIds);
        }}
      />
    </section>

    <div class="two">
      {#if back}
        <section class="card">
          <h2>Backlog</h2>
          <div class="facts">
            <div><strong>{back.games}</strong><span>unfinished games (not Finished or Dropped)</span></div>
            <div><strong>{Math.round(back.minutes / 60)}h</strong><span>VNDB length of the {back.withLength} with a length</span></div>
            {#if mine}
              <div><strong>{formatPlaytime(back.weeklyS)}</strong><span>played per week (last 12 weeks)</span></div>
              <div>
                <strong>{back.weeks == null ? "–" : back.weeks >= 520 ? "10+ years" : `${Math.ceil(back.weeks)} weeks`}</strong>
                <span>to clear it at that pace</span>
              </div>
            {/if}
          </div>
        </section>
      {/if}
      {#if comp}
        <section class="card">
          <h2>Completion</h2>
          <div class="facts">
            <button onclick={() => data && act.showGames("Started", idsWhere((g) => S.isStarted(g, data!)))}><strong>{comp.started}</strong><span>started</span></button>
            <button onclick={() => data && act.showGames("Finished", idsWhere((g) => S.isFinished(g, data!)))}><strong>{comp.finished}</strong><span>finished</span></button>
            <button onclick={() => data && act.showGames("Dropped", idsWhere((g) => S.isDropped(g, data!)))}><strong>{comp.dropped}</strong><span>dropped</span></button>
            <div><strong>{comp.avgDays == null ? "–" : `${Math.round(comp.avgDays)} d`}</strong><span>average from start to finish</span></div>
          </div>
        </section>
      {/if}
    </div>

    <div class="two">
      <section class="card">
        <h2>{mine ? "My" : "Their"} score vs VNDB</h2>
        {#if !vs.above.length && !vs.below.length}
          <p class="hint">Score games that have a VNDB rating to compare.</p>
        {:else}
          <div class="two inner">
            <div>
              <h3>Above VNDB</h3>
              <HBars rows={vs.above.map((x) => ({ key: String(x.game.id), label: x.game.title, value: x.diff, text: `+${x.diff.toFixed(1)}`, sub: `${score1(x.game.vote)} vs ${(x.game.rating! / 10).toFixed(1)}` }))} onselect={(r) => act.open(Number(r.key))} />
            </div>
            <div>
              <h3>Below VNDB</h3>
              <HBars rows={vs.below.map((x) => ({ key: String(x.game.id), label: x.game.title, value: -x.diff, text: x.diff.toFixed(1), sub: `${score1(x.game.vote)} vs ${(x.game.rating! / 10).toFixed(1)}` }))} onselect={(r) => act.open(Number(r.key))} />
            </div>
          </div>
        {/if}
      </section>

      {#if mine}
      <section class="card">
        <h2>Pace</h2>
        {#if pc.overall == null}
          <p class="hint">Finished games with Choumai playtime and a VNDB length appear here.</p>
        {:else}
          <p class="pace">
            Overall I take <strong>{Math.round(pc.overall * 100)}%</strong> of VNDB's estimate:
            {pc.overall < 0.95 ? "faster than average" : pc.overall > 1.05 ? "slower than average" : "about average"}.
          </p>
          <HBars
            rows={pc.games.slice(0, 10).map((x) => ({ key: String(x.game.id), label: x.game.title, value: x.ratio, text: `${Math.round(x.ratio * 100)}%`, sub: `${formatPlaytime(x.game.playtimeS)} / ${Math.round(x.game.lengthMinutes! / 60)}h` }))}
            onselect={(r) => act.open(Number(r.key))}
          />
        {/if}
      </section>
      {/if}
    </div>

    <section class="card">
      <h2>Favorite staff</h2>
      <p class="hint">By {their} average score, at least 2 scored VNs each. Click to see the games.</p>
      <div class="three">
        {#each [["Writers", staff.writers], ["Artists", staff.artists], ["Developers", staff.developers]] as [name, list] (name)}
          <div>
            <h3>{name}</h3>
            <HBars
              rows={(list as S.StaffScore[]).map((x) => ({ key: x.name, label: x.name, value: x.avg, text: x.avg.toFixed(2), sub: `${x.count} VNs` }))}
              empty="Not enough scored VNs yet."
              onselect={(r) => {
                const x = (list as S.StaffScore[]).find((y) => y.name === r.key);
                if (x) act.showGames(`${name}: ${x.name}`, x.gameIds);
              }}
            />
          </div>
        {/each}
      </div>
    </section>

    <section class="card">
      <h2>Release years</h2>
      <BarChart
        label={mine ? "Library games per VN release year" : "Their VNs per release year"}
        items={years.map((b) => ({ key: b.key, label: b.key === "?" ? "?" : `'${b.key.slice(2)}`, value: b.count }))}
        onselect={(it) => {
          const b = years.find((x) => x.key === it.key);
          if (b) act.showGames(b.key === "?" ? "Release year unknown" : `Released ${b.key}`, b.gameIds);
        }}
      />
    </section>

    <section class="card">
      <div class="h-row">
        <h2>Year in review</h2>
        {#if reviewYears.length}
          <select class="ctl" value={shownYear} onchange={(e) => (reviewYear = Number(e.currentTarget.value))} aria-label="Year">
            {#each reviewYears as y (y)}<option value={y}>{y}</option>{/each}
          </select>
        {/if}
      </div>
      {#if !review}
        <p class="hint">{mine ? "Finish or play something and your year shows up here." : "Once they finish something, their year shows up here."}</p>
      {:else}
        <div class="facts">
          <button onclick={() => review && act.showGames(`Finished in ${review.year}`, review.finished.map((g) => g.id))}>
            <strong>{review.finished.length}</strong><span>VNs finished</span>
          </button>
          {#if mine}<div><strong>{formatPlaytime(review.playedS)}</strong><span>played, across {review.played} VNs</span></div>{/if}
          <div class="game-fact">
            <span>Highest scored</span>
            {#if review.highest}<button class="link" onclick={() => act.open(review!.highest!.id)}>{review.highest.title} · {score1(review.highest.vote)}</button>{:else}–{/if}
          </div>
          <div class="game-fact">
            <span>First finish</span>
            {#if review.first}<button class="link" onclick={() => act.open(review!.first!.id)}>{review.first.title} · {review.first.finished}</button>{:else}–{/if}
          </div>
          <div class="game-fact">
            <span>Last finish</span>
            {#if review.last}<button class="link" onclick={() => act.open(review!.last!.id)}>{review.last.title} · {review.last.finished}</button>{:else}–{/if}
          </div>
        </div>
        {#if review.topTags.length}
          <p class="tagline">
            Top tags:
            {#each review.topTags as t (t.name)}<button class="chip" onclick={() => act.tag(t.name)}>{t.name} <small>{t.count}</small></button>{/each}
          </p>
        {/if}
        {#if review.topSexualTags.length}
          <p class="tagline">
            Top sexual tags:
            {#each review.topSexualTags as t (t.name)}<button class="chip" onclick={() => act.tag(t.name)}>{t.name} <small>{t.count}</small></button>{/each}
          </p>
        {/if}
      {/if}
    </section>
  {/if}
</div>

<style>
  .page {
    max-width: 1200px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 18px;
    color: var(--text-strong);
  }
  h2 {
    margin: 0 0 6px;
    color: var(--text-strong);
    font-size: 16px;
  }
  h3 {
    margin: 0 0 8px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .card {
    margin-bottom: 18px;
  }
  .two {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(380px, 1fr));
    gap: 18px;
  }
  .two > .card {
    margin-bottom: 18px;
  }
  .two.inner {
    gap: 24px;
  }
  .three {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 20px;
  }
  .h-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 8px;
  }
  .seg {
    display: flex;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .seg button {
    padding: 4px 10px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-size: 12px;
  }
  .seg button.on {
    background: var(--accent);
    color: var(--text-strong);
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 12px;
    margin-bottom: 18px;
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px 16px;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--surface);
    color: var(--text);
    text-align: left;
  }
  button.tile:hover {
    border-color: var(--accent);
  }
  .tile.wide {
    grid-column: span 2;
  }
  .tile > span {
    color: var(--muted);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .tile > strong {
    color: var(--text-strong);
    font-size: 26px;
    font-weight: 800;
    font-variant-numeric: tabular-nums;
  }
  .tile small {
    color: var(--muted);
    font-size: 12px;
  }
  .statuses {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 14px;
    font-size: 13px;
  }
  .statuses strong {
    color: var(--text-strong);
    font-size: 18px;
  }
  .facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
    margin-top: 8px;
  }
  .facts > * {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.02);
    color: var(--text);
    text-align: left;
  }
  .facts > button:hover {
    border-color: var(--accent);
  }
  .facts strong {
    color: var(--text-strong);
    font-size: 20px;
    font-variant-numeric: tabular-nums;
  }
  .facts span {
    color: var(--muted);
    font-size: 12px;
  }
  .game-fact .link {
    padding: 0;
    text-align: left;
  }
  .link {
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 13px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .also {
    margin: 8px 0 0;
    color: var(--muted);
    font-size: 12px;
  }
  .pace {
    margin: 4px 0 10px;
  }
  .pace strong {
    color: var(--text-strong);
  }
  .tagline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 12px 0 0;
    color: var(--muted);
    font-size: 13px;
  }
  .chip {
    padding: 3px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: none;
    color: var(--text);
    font-size: 12px;
  }
  .chip small {
    color: var(--muted);
  }
</style>
