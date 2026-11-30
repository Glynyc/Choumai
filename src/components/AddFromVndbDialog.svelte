<!-- + menu → "Add from VNDB…": add VNs as "Not installed" games by title search, ID or link
     (several IDs/links: one per line), optionally with labels. Nothing is written to VNDB. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { AddVnsResult, SearchHit } from "../lib/types";
  import { parseAddInput } from "../lib/vndbid";
  import Dialog from "./Dialog.svelte";
  import SearchHitCard from "./SearchHitCard.svelte";

  let { onclose, initial = "" }: { onclose: () => void; initial?: string } = $props();

  let text = $state(untrack(() => initial));
  let hits = $state<SearchHit[]>([]);
  let searching = $state(false);
  let error = $state("");
  let busy = $state<string | null>(null);
  let labels = $state<string[]>([]);
  let newLabel = $state("");
  /** After adding several: what happened to each line. */
  let result = $state<AddVnsResult | null>(null);
  let seq = 0;
  /** The query `hits` belong to ("No results" only once that search has answered). */
  let searched = $state("");
  let first = true;

  const input = $derived(parseAddInput(text));
  const labelOptions = $derived([...new Set([...library.allLabels, ...labels])].sort((a, b) => a.localeCompare(b)));

  async function search(q: string) {
    if (q.length < 2) {
      hits = [];
      return;
    }
    const mine = ++seq;
    searching = true;
    error = "";
    try {
      const r = await api.vndbSearch(q);
      if (mine === seq) {
        hits = r;
        searched = q;
      }
    } catch (e) {
      if (mine === seq) error = errorText(e);
    } finally {
      if (mine === seq) searching = false;
    }
  }

  // One line: search as you type (debounced). Several lines: a list of IDs, no search.
  $effect(() => {
    const i = input;
    if (i.kind !== "search") {
      seq++;
      hits = [];
      searching = false;
      return;
    }
    const t = setTimeout(() => untrack(() => search(i.query)), first ? 0 : 400);
    first = false;
    return () => clearTimeout(t);
  });

  async function openGame(gameId: number) {
    onclose();
    ui.page = "library";
    await library.refresh();
    library.open(gameId, "releases");
  }

  async function add(vns: { id: string; title?: string | null; alttitle?: string | null }[]) {
    busy = vns.length === 1 ? vns[0].id : "list";
    error = "";
    try {
      const r = await api.vndbAdd(vns, labels);
      const created = r.added.filter((a) => !a.existed);
      if (created.length) vndb.running = true;
      if (vns.length === 1 && r.added.length === 1) {
        const a = r.added[0];
        ui.toast(
          a.existed ? `“${a.title}” is already in your library.` : `Added “${a.title}”. Fetching its VNDB data…`,
        );
        await openGame(a.gameId);
        return;
      }
      if (vns.length === 1 && r.notFound.length) {
        error = `VNDB has no ${r.notFound[0]}.`;
        return;
      }
      result = r;
      await library.refresh();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = null;
    }
  }

  function addLabel(e: SubmitEvent) {
    e.preventDefault();
    const l = newLabel.trim();
    newLabel = "";
    const known = labelOptions.find((x) => x.toLowerCase() === l.toLowerCase());
    if (l && !labels.includes(known ?? l)) labels = [...labels, known ?? l];
  }

  function toggleLabel(l: string) {
    labels = labels.includes(l) ? labels.filter((x) => x !== l) : [...labels, l];
  }
</script>

<Dialog title="Add from VNDB" {onclose} width={640}>
  {#if result}
    {@const created = result.added.filter((a) => !a.existed)}
    {@const existing = result.added.filter((a) => a.existed)}
    <p>
      Added {created.length} VN{created.length === 1 ? "" : "s"} as Not installed{#if created.length}; their VNDB data is
        being fetched{/if}.
    </p>
    <ul class="outcome">
      {#each result.added as a (a.vnId)}
        <li>
          <span class="mono id">{a.vnId}</span>
          <span class="t">{a.title}</span>
          {#if a.existed}<span class="tag">Already in your library</span>{/if}
          <button class="btn small" onclick={() => openGame(a.gameId)}>Open</button>
        </li>
      {/each}
      {#each result.notFound as id (id)}
        <li class="missing"><span class="mono id">{id}</span><span class="t">Not found on VNDB</span></li>
      {/each}
    </ul>
    {#if existing.length}<p class="hint">Entries already in your library were left unchanged.</p>{/if}
  {:else}
    <!-- svelte-ignore a11y_autofocus -->
    <textarea
      class="input"
      rows={input.kind === "ids" ? Math.min(8, text.split("\n").length) : 1}
      bind:value={text}
      placeholder="Title, v12345, or a vndb.org link"
      autofocus
      onkeydown={(e) => {
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && input.kind === "ids" && input.ids.length) {
          e.preventDefault();
          add(input.ids.map((id) => ({ id })));
        }
      }}
    ></textarea>
    <p class="hint">
      Search by title, or paste a VNDB ID or link. To add several, put one ID or link per line. Games are added as Not
      installed with their releases, characters and images from VNDB. Nothing is written to VNDB.
    </p>

    <div class="labels">
      <span class="lbl">Labels</span>
      {#each labelOptions as l (l)}
        <button class="chip" class:on={labels.includes(l)} aria-pressed={labels.includes(l)} onclick={() => toggleLabel(l)}>
          {l}
        </button>
      {/each}
      <form onsubmit={addLabel}>
        <input class="input new-label" bind:value={newLabel} placeholder="New label…" />
      </form>
    </div>

    {#if error}<p class="error-box">{error}</p>{/if}

    {#if input.kind === "ids"}
      <ul class="outcome">
        {#each input.ids as id (id)}
          <li><span class="mono id">{id}</span></li>
        {/each}
        {#each input.invalid as line (line)}
          <li class="missing"><span class="mono t">{line}</span><span class="tag">Not a VNDB ID or link: skipped</span></li>
        {/each}
      </ul>
    {:else if input.kind === "search"}
      <div class="results" aria-busy={searching}>
        {#if searching && !hits.length}
          <p class="muted">Searching VNDB…</p>
        {:else if !hits.length && searched === input.query}
          <p class="muted">No results.</p>
        {/if}
        {#each hits as hit (hit.id)}
          <SearchHitCard
            {hit}
            onclick={() => (hit.inLibrary != null ? openGame(hit.inLibrary) : add([hit]))}
            disabled={busy !== null}
            note={hit.inLibrary != null ? "Already in your library: click to open it" : ""}
            busy={busy === hit.id ? "Adding…" : ""}
          />
        {/each}
      </div>
    {/if}
  {/if}

  {#snippet footer()}
    {#if result}
      <button class="btn primary" onclick={onclose}>Done</button>
    {:else}
      <button class="btn" onclick={onclose}>Cancel</button>
      {#if input.kind === "ids"}
        <button class="btn primary" disabled={busy !== null || !input.ids.length} onclick={() => input.kind === "ids" && add(input.ids.map((id) => ({ id })))}>
          {busy ? "Adding…" : `Add ${input.ids.length} VN${input.ids.length === 1 ? "" : "s"}`}
        </button>
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  textarea.input {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .labels {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    margin-top: 10px;
  }
  .lbl {
    margin-right: 4px;
    color: var(--muted);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .chip {
    padding: 3px 10px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-size: 12px;
  }
  .chip.on {
    border-color: var(--accent);
    background: rgba(111, 139, 179, 0.2);
    color: var(--text-strong);
  }
  .new-label {
    width: 130px;
    padding: 3px 10px;
    font-size: 12px;
  }
  .results {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 420px;
    margin-top: 12px;
    overflow-y: auto;
  }
  .muted {
    color: var(--muted);
  }
  .outcome {
    margin: 12px 0 0;
    padding: 0;
    max-height: 340px;
    overflow-y: auto;
    list-style: none;
  }
  .outcome li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 0;
    border-top: 1px solid var(--border);
    font-size: 13px;
  }
  .id {
    flex: none;
    min-width: 70px;
    color: var(--muted);
  }
  .t {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    flex: none;
    color: #f3cf74;
    font-size: 12px;
  }
  .missing .t {
    color: var(--muted);
  }
</style>
