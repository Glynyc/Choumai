<!-- One VNDB search result (Match to VNDB, Add from VNDB). -->
<script lang="ts">
  import { formatDate, formatRating } from "../lib/format";
  import { shouldBlur } from "../lib/media";
  import { vndb } from "../lib/stores/vndb.svelte";
  import type { SearchHit } from "../lib/types";

  let {
    hit,
    onclick,
    disabled = false,
    note = "",
    busy = "",
  }: { hit: SearchHit; onclick: () => void; disabled?: boolean; note?: string; busy?: string } = $props();
</script>

<button class="hit" {onclick} {disabled}>
  <span class="thumb">
    {#if hit.imageUrl}
      <img src={hit.imageUrl} alt="" class:blurred={shouldBlur({ sexual: hit.imageSexual }, vndb.blur)} />
    {/if}
  </span>
  <span class="text">
    <span class="title">{hit.title}</span>
    {#if hit.alttitle}<span class="alt">{hit.alttitle}</span>{/if}
    <span class="meta">
      {hit.id} · {formatDate(hit.released)}{#if hit.developers.length} · {hit.developers.join(", ")}{/if}{#if hit.rating} · ★ {formatRating(hit.rating)}{/if}
    </span>
    {#if note}<span class="note">{note}</span>{/if}
  </span>
  {#if busy}<span class="muted">{busy}</span>{/if}
</button>

<style>
  .hit {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.03);
    text-align: left;
  }
  .hit:hover:not(:disabled) {
    border-color: var(--accent);
    background: rgba(111, 139, 179, 0.12);
  }
  .hit:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .thumb {
    flex: none;
    width: 44px;
    aspect-ratio: 2 / 3;
    overflow: hidden;
    border-radius: 4px;
    background: var(--surface);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .blurred {
    filter: blur(8px);
  }
  .text {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 2px;
  }
  .title {
    color: var(--text-strong);
    font-weight: 600;
  }
  .alt,
  .meta {
    color: var(--muted);
    font-size: 12px;
  }
  .note {
    color: #f3cf74;
    font-size: 12px;
  }
  .muted {
    color: var(--muted);
  }
</style>
