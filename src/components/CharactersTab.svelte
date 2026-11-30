<script lang="ts">
  import { api, errorText } from "../lib/api";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { CharacterInfo, GameDetail } from "../lib/types";
  import Cover from "./Cover.svelte";

  let { game, onmatch }: { game: GameDetail; onmatch: () => void } = $props();

  let chars = $state<CharacterInfo[] | null>(null);
  let error = $state("");
  let reveal = $state(false);
  let open = $state<string | null>(null);
  const level = $derived(reveal ? 2 : vndb.spoilerLevel);

  $effect(() => {
    const id = game.id;
    vndb.version; // reload after a refresh
    api.getCharacters(id).then(
      (c) => (chars = c),
      (e) => (error = errorText(e)),
    );
  });

  const ROLES: [string, string][] = [
    ["main", "Protagonist"],
    ["primary", "Main characters"],
    ["side", "Side characters"],
    ["appears", "Makes an appearance"],
  ];
  const visible = $derived((chars ?? []).filter((c) => c.spoiler <= level));
  const hidden = $derived((chars ?? []).length - visible.length);
</script>

{#if !game.vndbId}
  <p class="muted">Characters come from VNDB. <button class="link" onclick={onmatch}>Match to VNDB</button> first.</p>
{:else if error}
  <p class="error-box">{error}</p>
{:else if chars === null}
  <p class="muted">Loading…</p>
{:else if chars.length === 0}
  <p class="muted">No characters cached yet. Use “Refresh from VNDB” above.</p>
{:else}
  <div class="bar">
    <span class="muted">{visible.length} characters{#if hidden}{" · "}{hidden} hidden as spoilers{/if}</span>
    <button class="link" onclick={() => (reveal = !reveal)}>{reveal ? "Hide spoilers" : "Show spoilers"}</button>
  </div>
  {#each ROLES as [role, heading] (role)}
    {@const list = visible.filter((c) => c.role === role)}
    {#if list.length}
      <h3>{heading}</h3>
      <div class="cards">
        {#each list as c (c.id)}
          {@const isOpen = open === c.id}
          <div class="card" class:open={isOpen}>
            <button class="head" aria-expanded={isOpen} onclick={() => (open = isOpen ? null : c.id)}>
              <span class="pic"><Cover title={c.name} image={c.image} generated={false} /></span>
              <span class="names">
                <span class="name">{c.name}</span>
                {#if c.original}<span class="orig">{c.original}</span>{/if}
                {#if c.spoiler > 0}<span class="spoil">Spoiler</span>{/if}
              </span>
            </button>
            {#if isOpen}
              <div class="details">
                <dl>
                  {#if c.sex}<dt>Sex</dt><dd>{({ m: "Male", f: "Female", b: "Both", n: "Sexless" } as Record<string, string>)[c.sex] ?? c.sex}</dd>{/if}
                  {#if c.age != null}<dt>Age</dt><dd>{c.age}</dd>{/if}
                  {#if c.birthday}<dt>Birthday</dt><dd>{c.birthday}</dd>{/if}
                  {#if c.height}<dt>Height</dt><dd>{c.height} cm</dd>{/if}
                  {#if c.bloodType}<dt>Blood type</dt><dd>{c.bloodType.toUpperCase()}</dd>{/if}
                  {#if c.aliases.length}<dt>Aliases</dt><dd>{c.aliases.join(", ")}</dd>{/if}
                </dl>
                {#if c.traits.some((t) => t.spoiler <= level)}
                  <div class="traits">
                    {#each c.traits.filter((t) => t.spoiler <= level) as t, i (i)}
                      <span class="trait" class:spoiler-trait={t.spoiler > 0} title={t.group}>{t.name}</span>
                    {/each}
                  </div>
                {/if}
                {#if c.descriptionHtml}
                  <!-- Safe HTML from the Rust BBCode converter. -->
                  <div class="desc" class:show-spoilers={level >= 1}>{@html c.descriptionHtml}</div>
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  {/each}
{/if}

<style>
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
  .bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 12px;
  }
  h3 {
    margin: 18px 0 8px;
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(220px, 100%), 1fr));
    gap: 8px;
  }
  .card {
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.03);
  }
  .card.open {
    grid-column: 1 / -1;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 8px;
    border: none;
    background: none;
    text-align: left;
  }
  .pic {
    position: relative;
    flex: none;
    width: 48px;
    height: 64px;
    overflow: hidden;
    border-radius: 6px;
    background: var(--surface);
  }
  .pic :global(img) {
    object-position: top;
  }
  .pic :global(.nsfw),
  .pic :global(.warn) {
    right: 2px;
    bottom: 2px;
    padding: 1px 3px;
    font-size: 8px;
  }
  .names {
    display: flex;
    min-width: 0;
    flex-direction: column;
  }
  .name {
    overflow: hidden;
    color: var(--text-strong);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .orig {
    color: var(--muted);
    font-size: 12px;
  }
  .spoil {
    color: #f38c74;
    font-size: 11px;
  }
  .details {
    padding: 4px 12px 14px;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 16px;
    margin: 0 0 10px;
    font-size: 13px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  .traits {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 10px;
  }
  .trait {
    padding: 2px 8px;
    border-radius: 999px;
    border: 1px solid var(--border);
    font-size: 11px;
  }
  .spoiler-trait {
    border-color: rgba(243, 140, 116, 0.4);
  }
  .desc {
    font-size: 13px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .desc :global(.spoiler) {
    background: rgba(255, 255, 255, 0.12);
    color: transparent;
  }
  .desc.show-spoilers :global(.spoiler) {
    background: none;
    color: inherit;
  }
  .desc :global(a) {
    color: var(--accent-strong);
  }
</style>
