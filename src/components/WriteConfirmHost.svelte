<!-- Confirms VNDB write-back (3c): the exact requests, sent only on "Send to VNDB". -->
<script lang="ts">
  import { writeback } from "../lib/stores/writeback.svelte";
  import Dialog from "./Dialog.svelte";

  let showRaw = $state(false);
</script>

{#if writeback.request}
  {@const writes = writeback.request}
  <Dialog title="Update your VNDB list?" onclose={() => writeback.answer(false)} width={560}>
    <p class="hint">This change is saved in Choumai. Also write it to your list on vndb.org?</p>
    <ul class="writes">
      {#each writes as w (w.id)}
        <li>
          {#each w.summary as line, i (i)}
            <div class:head={i === 0 && w.path.startsWith("/ulist/")}>{line}</div>
          {/each}
          {#if showRaw}
            <pre class="mono">{w.method} https://api.vndb.org/kana{w.path}{w.body != null ? `\n${JSON.stringify(w.body, null, 2)}` : ""}</pre>
          {/if}
        </li>
      {/each}
    </ul>
    <button class="link" onclick={() => (showRaw = !showRaw)}>{showRaw ? "Hide" : "Show"} the exact request{writes.length === 1 ? "" : "s"}</button>
    {#snippet footer()}
      <span class="grow"></span>
      <button class="btn" onclick={() => writeback.answer(false)}>Don't send</button>
      <button class="btn primary" onclick={() => writeback.answer(true)}>Send to VNDB</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .writes {
    margin: 10px 0;
    padding: 0;
    list-style: none;
  }
  .writes li {
    padding: 8px 10px;
    margin-bottom: 6px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 13px;
  }
  .head {
    color: var(--text-strong);
    font-weight: 600;
  }
  pre {
    margin: 6px 0 0;
    padding: 8px;
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.25);
    font-size: 11px;
    white-space: pre-wrap;
    user-select: text;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 12px;
  }
  .grow {
    flex: 1;
  }
</style>
