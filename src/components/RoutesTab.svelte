<script lang="ts">
  // Route checklist (Phase 7): local only. Suggestions come from the VN's main heroines
  // (VNDB has no route list), spoiler-gated by the spoiler setting.
  import { tick } from "svelte";
  import { api, errorText } from "../lib/api";
  import { formatDate } from "../lib/format";
  import { dropIndex, moveItem, routeProgress, sameOrder } from "../lib/routes";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { GameDetail, Route, RouteSuggestion } from "../lib/types";
  import Icon from "./Icon.svelte";

  let {
    game,
    onchanged,
    onmatch,
  }: {
    game: GameDetail;
    /** Route counts changed (badge on the card and in the info bar). */
    onchanged: () => void;
    onmatch: () => void;
  } = $props();

  let routes = $state<Route[]>([]);
  let loaded = $state(false);
  let suggestions = $state<RouteSuggestion[]>([]);
  let picked = $state<Record<string, boolean>>({});
  /** The suggestion box: open on its own while there are no routes, else on request. */
  let showSuggestions = $state(false);
  let newName = $state("");
  let editingId = $state<number | null>(null);
  let editName = $state("");
  let busy = $state(false);

  const progress = $derived(routeProgress(routes.filter((r) => r.done).length, routes.length));
  const suggestOpen = $derived(suggestions.length > 0 && (showSuggestions || (loaded && routes.length === 0)));

  // Only a different game or spoiler level reloads (not every refresh of the modal's game).
  const gameId = $derived(game.id);
  $effect(() => {
    load(gameId, vndb.spoilerLevel);
  });

  async function load(id: number, level: number) {
    try {
      const [r, s] = await Promise.all([api.listRoutes(id), api.routeSuggestions(id, level)]);
      if (id !== game.id) return;
      routes = r;
      setSuggestions(s);
      loaded = true;
    } catch (e) {
      ui.toast(`Couldn't load the routes: ${errorText(e)}`, "error");
    }
  }

  function setSuggestions(s: RouteSuggestion[]) {
    suggestions = s;
    picked = Object.fromEntries(s.map((x) => [x.characterId, picked[x.characterId] ?? true]));
  }

  /** Runs a change; the backend answers with the game's routes in order. */
  async function apply(run: () => Promise<Route[]>, opts: { suggestions?: boolean } = {}) {
    busy = true;
    try {
      const counts = (rs: Route[]) => `${rs.filter((r) => r.done).length}/${rs.length}`;
      const before = counts(routes);
      routes = await run();
      if (opts.suggestions) setSuggestions(await api.routeSuggestions(game.id, vndb.spoilerLevel));
      if (counts(routes) !== before) onchanged();
      return true;
    } catch (e) {
      ui.toast(errorText(e), "error");
      return false;
    } finally {
      busy = false;
    }
  }

  async function addNew(e: SubmitEvent) {
    e.preventDefault();
    const name = newName.trim();
    if (!name) return;
    if (await apply(() => api.addRoutes(game.id, [{ name }]), { suggestions: true })) newName = "";
  }

  async function addSuggested() {
    const chosen = suggestions.filter((s) => picked[s.characterId]);
    if (!chosen.length) return;
    const ok = await apply(() => api.addRoutes(game.id, chosen.map((s) => ({ name: s.name, characterId: s.characterId }))), {
      suggestions: true,
    });
    if (ok) showSuggestions = false;
  }

  function toggle(r: Route) {
    apply(() => api.setRouteDone(r.id, !r.done));
  }

  async function startEdit(r: Route) {
    editingId = r.id;
    editName = r.name;
    await tick();
    const el = document.getElementById(`route-edit-${r.id}`) as HTMLInputElement | null;
    el?.focus();
    el?.select();
  }

  async function saveEdit(r: Route) {
    if (editingId !== r.id) return;
    const name = editName.trim();
    editingId = null;
    if (!name || name === r.name) return;
    await apply(() => api.renameRoute(r.id, name), { suggestions: true });
  }

  function editKey(e: KeyboardEvent, r: Route) {
    if (e.key === "Enter") {
      e.preventDefault();
      saveEdit(r);
    } else if (e.key === "Escape") {
      // Cancels the rename only; the modal stays open.
      e.preventDefault();
      e.stopPropagation();
      editingId = null;
    }
  }

  async function remove(r: Route) {
    const ok = await ui.confirm({
      title: "Delete route?",
      message: `“${r.name}”${r.done ? ", ticked off" + (r.doneAt ? ` on ${formatDate(r.doneAt)}` : "") + "," : ""} will be removed from this game's checklist.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (ok) apply(() => api.deleteRoute(r.id), { suggestions: true });
  }

  async function move(index: number, to: number) {
    const order = moveItem(routes, index, to);
    if (sameOrder(order.map((r) => r.id), routes.map((r) => r.id))) return;
    routes = order;
    await apply(() => api.reorderRoutes(game.id, order.map((r) => r.id)));
    await tick();
    // Keep focus on the moved row's button so repeated presses keep moving it.
    document.getElementById(`route-${order[Math.max(0, Math.min(order.length - 1, to))].id}`)?.querySelector<HTMLElement>(index < to ? ".down" : ".up")?.focus();
  }

  // Drag to reorder with pointer events (works the same in WebKitGTK and the browser,
  // without HTML5 drag and drop).
  let list: HTMLOListElement | undefined = $state();
  let dragId = $state<number | null>(null);
  let dragStart: number[] = [];

  function dragDown(e: PointerEvent, r: Route) {
    if (e.button !== 0 || busy) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragId = r.id;
    dragStart = routes.map((x) => x.id);
  }

  function dragMove(e: PointerEvent) {
    if (dragId == null || !list) return;
    const rows = [...list.querySelectorAll<HTMLElement>(":scope > li")].filter((li) => li.dataset.id !== String(dragId));
    const mids = rows.map((li) => {
      const b = li.getBoundingClientRect();
      return b.top + b.height / 2;
    });
    const from = routes.findIndex((x) => x.id === dragId);
    const to = dropIndex(mids, e.clientY);
    if (from !== to) routes = moveItem(routes, from, to);
  }

  function dragUp() {
    if (dragId == null) return;
    dragId = null;
    const order = routes.map((r) => r.id);
    if (!sameOrder(order, dragStart)) apply(() => api.reorderRoutes(game.id, order));
  }
</script>

<div class="routes-tab">
  <div class="head">
    <h3>Routes</h3>
    {#if progress}
      <span class="progress" class:complete={progress.complete}>
        {#if progress.complete}<Icon name="check" size={13} />{/if}
        {progress.text}
      </span>
      <div
        class="bar"
        role="progressbar"
        aria-label="Routes done"
        aria-valuemin={0}
        aria-valuemax={routes.length}
        aria-valuenow={routes.filter((r) => r.done).length}
      >
        <span style:width="{(routes.filter((r) => r.done).length / routes.length) * 100}%"></span>
      </div>
    {/if}
  </div>

  {#if !loaded}
    <p class="muted">Loading…</p>
  {:else}
    {#if routes.length}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ol class="list" bind:this={list} onpointermove={dragMove} onpointerup={dragUp} onpointercancel={dragUp}>
        {#each routes as r, i (r.id)}
          <li id="route-{r.id}" data-id={r.id} class:dragging={dragId === r.id} class:done={r.done}>
            <button class="handle" title="Drag to reorder" aria-label="Drag {r.name} to reorder" tabindex="-1" onpointerdown={(e) => dragDown(e, r)}>
              <svg width="10" height="16" viewBox="0 0 10 16" aria-hidden="true">
                {#each [3, 8, 13] as y (y)}<circle cx="2.5" cy={y} r="1.4" /><circle cx="7.5" cy={y} r="1.4" />{/each}
              </svg>
            </button>
            {#if editingId === r.id}
              <input
                id="route-edit-{r.id}"
                class="input edit"
                bind:value={editName}
                maxlength="200"
                aria-label="Route name"
                onkeydown={(e) => editKey(e, r)}
                onblur={() => saveEdit(r)}
              />
            {:else}
              <label class="check">
                <input type="checkbox" checked={r.done} disabled={busy} onchange={() => toggle(r)} />
                <span class="box"><Icon name="check" size={13} /></span>
                <span class="name">{r.name}</span>
              </label>
            {/if}
            {#if r.done && r.doneAt}<span class="when" title="Ticked off">{formatDate(r.doneAt)}</span>{/if}
            <div class="actions">
              <button class="icon-btn up" aria-label="Move {r.name} up" title="Move up" disabled={i === 0 || busy} onclick={() => move(i, i - 1)}>
                <Icon name="asc" size={15} />
              </button>
              <button class="icon-btn down" aria-label="Move {r.name} down" title="Move down" disabled={i === routes.length - 1 || busy} onclick={() => move(i, i + 1)}>
                <Icon name="desc" size={15} />
              </button>
              <button class="icon-btn" aria-label="Rename {r.name}" title="Rename" onclick={() => startEdit(r)}><Icon name="edit" size={15} /></button>
              <button class="icon-btn" aria-label="Delete {r.name}" title="Delete" onclick={() => remove(r)}><Icon name="trash" size={15} /></button>
            </div>
          </li>
        {/each}
      </ol>
    {:else if !suggestOpen}
      <p class="muted">No routes yet. Add the routes you want to tick off as you play them.</p>
    {/if}

    <form class="add" onsubmit={addNew}>
      <input class="input" placeholder="Add a route, e.g. a heroine's name or “True end”" bind:value={newName} maxlength="200" aria-label="New route name" />
      <button class="btn" type="submit" disabled={!newName.trim() || busy}><Icon name="plus" size={15} /> Add</button>
    </form>

    {#if suggestOpen}
      <section class="suggest" aria-labelledby="suggest-title">
        <h4 id="suggest-title">Suggested from the main characters</h4>
        <p class="muted small">VNDB has no list of routes, so these are the VN's main heroines. Pick the ones that have a route.</p>
        <div class="chips">
          {#each suggestions as s (s.characterId)}
            <label class="chip" class:on={picked[s.characterId]} title={s.original ?? ""}>
              <input type="checkbox" bind:checked={picked[s.characterId]} />
              {s.name}
            </label>
          {/each}
        </div>
        <div class="suggest-actions">
          <button class="btn primary small" onclick={addSuggested} disabled={busy || !suggestions.some((s) => picked[s.characterId])}>
            Add {suggestions.filter((s) => picked[s.characterId]).length} selected
          </button>
          {#if routes.length}<button class="btn small" onclick={() => (showSuggestions = false)}>Hide</button>{/if}
        </div>
      </section>
    {:else if suggestions.length}
      <button class="link small" onclick={() => (showSuggestions = true)}>
        Suggest routes from the main characters ({suggestions.length})
      </button>
    {:else if !game.vndbId}
      <p class="muted small">
        <button class="link" onclick={onmatch}>Match to VNDB</button> to get route suggestions from the VN's main characters.
      </p>
    {/if}
  {/if}
</div>

<style>
  .routes-tab {
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 14px;
  }
  h3 {
    margin: 0;
    color: var(--text-strong);
    font-size: 15px;
  }
  .progress {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--muted);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
  }
  .progress.complete {
    color: #9fe0b8;
  }
  .bar {
    flex: 1;
    max-width: 220px;
    height: 6px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent-strong);
    transition: width 0.2s ease;
  }
  .list {
    list-style: none;
    margin: 0 0 14px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 4px 8px 4px 4px;
    border-bottom: 1px solid var(--border);
    background: rgba(255, 255, 255, 0.015);
  }
  li:last-child {
    border-bottom: none;
  }
  li.dragging {
    background: rgba(143, 176, 219, 0.12);
  }
  .handle {
    display: grid;
    place-items: center;
    width: 22px;
    height: 32px;
    padding: 0;
    border: none;
    background: none;
    color: var(--muted);
    fill: currentColor;
    cursor: grab;
    touch-action: none;
  }
  li.dragging .handle {
    cursor: grabbing;
  }
  .check {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    min-width: 0;
    cursor: pointer;
  }
  /* Visually hidden but focusable; the label (box + name) is the click target. */
  .check input {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    opacity: 0;
  }
  .box {
    flex: none;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: 6px;
    border: 1.5px solid var(--border-strong);
    color: transparent;
  }
  .check input:checked + .box {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--text-strong);
  }
  .check input:focus-visible + .box {
    outline: 2px solid var(--accent-strong);
    outline-offset: 2px;
  }
  .name {
    flex: 1;
    min-width: 0;
    padding: 6px 0;
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }
  li.done .name {
    color: var(--muted);
    text-decoration: line-through;
    text-decoration-color: rgba(138, 150, 171, 0.6);
  }
  .edit {
    flex: 1;
    min-width: 0;
    min-height: 32px;
    padding: 4px 8px;
  }
  .when {
    flex: none;
    color: var(--muted);
    font-size: 12px;
  }
  .actions {
    display: flex;
    flex: none;
  }
  .actions .icon-btn {
    width: 28px;
    height: 28px;
  }
  .actions .icon-btn:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .add {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
  }
  .add .input {
    flex: 1;
    min-width: 0;
  }
  .suggest {
    padding: 14px 16px;
    border-radius: var(--radius);
    border: 1px dashed var(--border-strong);
  }
  h4 {
    margin: 0 0 4px;
    color: var(--text-strong);
    font-size: 13px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin: 10px 0 12px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    color: var(--muted);
    font-size: 13px;
    cursor: pointer;
  }
  .chip.on {
    border-color: rgba(143, 176, 219, 0.55);
    background: rgba(111, 139, 179, 0.18);
    color: var(--text-strong);
  }
  .chip input {
    margin: 0;
    accent-color: var(--accent);
  }
  .suggest-actions {
    display: flex;
    gap: 8px;
  }
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 12px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
