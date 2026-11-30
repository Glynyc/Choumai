<script lang="ts">
  import { formatDate, formatDateTime, formatLength } from "../lib/format";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { GameDetail, ListFields } from "../lib/types";

  let {
    game,
    onmatch,
    onsavelist,
  }: {
    game: GameDetail;
    onmatch: () => void;
    /** Saves my score / dates (GameModal), calling `revert` if that fails. */
    onsavelist: (patch: Partial<ListFields>, revert: () => void) => void;
  } = $props();

  function saveDate(key: "started" | "finished", el: HTMLInputElement) {
    const before = game[key] ?? "";
    const value = el.value.trim() || null;
    if (value !== game[key]) onsavelist({ [key]: value }, () => (el.value = before));
  }

  /** Per-view override of the spoiler setting. */
  let reveal = $state(false);
  const level = $derived(reveal ? 2 : vndb.spoilerLevel);
  let allTags = $state(false);
  const SUMMARY = 10;
  const GROUPS: [string, string][] = [
    ["cont", "Content"],
    ["ero", "Sexual content"],
    ["tech", "Technical"],
  ];
  const tagGroups = $derived(
    GROUPS.filter(([cat]) => !(cat === "ero" && vndb.hideSexualTags))
      .map(([cat, label]) => {
        const visible = game.tags.filter((t) => (t.category || "cont") === cat && t.spoiler <= level).sort((a, b) => b.rating - a.rating);
        return { cat, label, tags: allTags ? visible : visible.slice(0, SUMMARY), more: visible.length - SUMMARY };
      })
      .filter((g) => g.tags.length),
  );
  const hasMore = $derived(tagGroups.some((g) => g.more > 0));
  const hiddenTags = $derived(game.tags.filter((t) => t.spoiler > level).length);
  const developers = $derived(game.developers.length ? game.developers.join(", ") : (game.developer ?? "—"));
</script>

<div class="info-tab" class:show-spoilers={level >= 1}>
  <!-- Wraps everything; the left panel never scrolls sideways. -->
  {#if game.descriptionHtml}
    <!-- Safe: built by the Rust BBCode converter, which escapes everything and allows only a fixed tag set. -->
    <div class="desc">{@html game.descriptionHtml}</div>
  {:else if game.vndbId}
    <p class="muted">No description on VNDB, or it hasn't been fetched yet.</p>
  {:else}
    <p class="muted">
      Not matched on VNDB yet.
      <button class="link" onclick={onmatch}>Match to VNDB</button> to fill in the description, releases and characters.
    </p>
  {/if}

  <dl class="facts">
    <dt>Developer</dt>
    <dd>{developers}</dd>
    <dt>Release date</dt>
    <dd>{formatDate(game.releaseDate)}</dd>
    <dt>Length</dt>
    <dd>{formatLength(game.lengthMinutes)}</dd>
    <dt>Added</dt>
    <dd>{formatDate(game.dateAdded)}</dd>
    <dt><label for="started">Started</label></dt>
    <dd>
      <input
        id="started"
        class="date"
        type="date"
        value={game.started ?? ""}
        max={game.finished ?? undefined}
        onchange={(e) => saveDate("started", e.currentTarget)}
      />
    </dd>
    <dt><label for="finished">Finished</label></dt>
    <dd>
      <input
        id="finished"
        class="date"
        type="date"
        value={game.finished ?? ""}
        min={game.started ?? undefined}
        onchange={(e) => saveDate("finished", e.currentTarget)}
      />
    </dd>
    {#if game.fetchedAt}
      <dt>VNDB data</dt>
      <dd class="muted">Updated {formatDateTime(game.fetchedAt)}</dd>
    {/if}
  </dl>

  {#if tagGroups.length}
    <div class="tag-head">
      <h3>Tags</h3>
      {#if hasMore || allTags}
        <div class="seg" role="group" aria-label="Tag detail">
          <button class:on={!allTags} onclick={() => (allTags = false)}>Summary</button>
          <button class:on={allTags} onclick={() => (allTags = true)}>All</button>
        </div>
      {/if}
    </div>
    {#each tagGroups as g (g.cat)}
      <div class="tag-group">
        <span class="tag-label">{g.label}</span>
        <div class="tags">
          {#each g.tags as tag (tag.name)}
            <span class="tag" class:spoiler-tag={tag.spoiler > 0} title={`Rating ${tag.rating.toFixed(1)}`}>{tag.name}</span>
          {/each}
          {#if !allTags && g.more > 0}<button class="link small" onclick={() => (allTags = true)}>+{g.more} more</button>{/if}
        </div>
      </div>
    {/each}
  {/if}
  {#if hiddenTags || reveal || game.descriptionHtml?.includes('class="spoiler"')}
    <button class="link small" onclick={() => (reveal = !reveal)}>
      {reveal ? "Hide spoilers" : `Show spoilers${hiddenTags ? ` (${hiddenTags} tags)` : ""}`}
    </button>
  {/if}

  {#if game.staff.length}
    <h3>Staff</h3>
    <dl class="staff">
      {#each game.staff as group (group.role)}
        <dt>{group.role}</dt>
        <dd>
          {#each group.people as p, i (p.id + i)}{#if i > 0}{", "}{/if}<span title={p.original ?? ""}>{p.name}</span>{#if p.note}<span class="muted">{` (${p.note})`}</span>{/if}{/each}
        </dd>
      {/each}
    </dl>
  {/if}

  {#if game.notes}
    <h3>Notes</h3>
    <p class="notes">{game.notes}</p>
  {/if}
</div>

<style>
  .info-tab {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .desc {
    line-height: 1.65;
  }
  .desc :global(blockquote) {
    margin: 10px 0;
    padding-left: 12px;
    border-left: 2px solid var(--border-strong);
    color: var(--muted);
  }
  .desc :global(a) {
    color: var(--accent-strong);
  }
  .desc :global(.spoiler) {
    background: rgba(255, 255, 255, 0.12);
    color: transparent;
    border-radius: 3px;
  }
  .show-spoilers .desc :global(.spoiler) {
    background: none;
    color: inherit;
    text-decoration: underline dotted var(--muted);
  }
  .muted {
    color: var(--muted);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    text-decoration: underline;
  }
  .link.small {
    margin-top: 8px;
    font-size: 12px;
  }
  .facts,
  .staff {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 8px 24px;
    margin: 18px 0;
  }
  .facts {
    padding-top: 16px;
    border-top: 1px solid var(--border);
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    color: var(--text-strong);
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tag {
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: rgba(255, 255, 255, 0.05);
    font-size: 12px;
  }
  .tag-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 22px 0 8px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
  }
  .tag-head h3 {
    margin: 0;
    padding: 0;
    border: none;
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 7px;
    overflow: hidden;
  }
  .seg button {
    padding: 3px 10px;
    border: none;
    background: none;
    color: var(--muted);
    font-size: 12px;
  }
  .seg button.on {
    background: rgba(111, 139, 179, 0.25);
    color: var(--text-strong);
  }
  .tag-group {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: 10px;
    margin-bottom: 10px;
  }
  .tag-label {
    padding-top: 4px;
    color: var(--muted);
    font-size: 12px;
  }
  .spoiler-tag {
    border-color: rgba(243, 140, 116, 0.4);
  }
  h3 {
    margin: 22px 0 8px;
    padding-top: 14px;
    border-top: 1px solid var(--border);
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .notes {
    margin: 0;
    white-space: pre-wrap;
    line-height: 1.55;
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
  .date:focus {
    outline: none;
    border-color: var(--accent);
  }
</style>
