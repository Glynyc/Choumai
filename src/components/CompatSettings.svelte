<script lang="ts">
  import { api, errorText } from "../lib/api";
  import type { DepCheck } from "../lib/types";

  // Settings → Wine / Proton: what's installed, and the dnf command for what isn't.
  // Choumai never installs anything itself.
  let checks = $state<DepCheck[] | null>(null);
  let error = $state("");
  let checking = $state(false);

  async function check() {
    checking = true;
    error = "";
    try {
      checks = await api.compatStatus();
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  $effect(() => {
    check();
  });

  const missing = $derived((checks ?? []).filter((c) => !c.ok && c.fix));
</script>

<section class="card">
  <div class="head">
    <h2>Wine / Proton</h2>
    <button class="btn small" onclick={check} disabled={checking}>{checking ? "Checking…" : "Check again"}</button>
  </div>
  <p class="hint">
    Windows games run through Proton (umu-launcher) or Wine, chosen per install in its Runner settings. New
    <span class="mono">.exe</span> installs use Proton when umu-launcher is installed, else Wine. Prefixes are shared by
    default.
  </p>
  {#if error}<p class="error-box">{error}</p>{/if}
  {#if checks}
    <ul class="checks">
      {#each checks as c (c.id)}
        <li class:bad={!c.ok && !c.optional} class:opt={!c.ok && c.optional}>
          <span class="mark" aria-hidden="true">{c.ok ? "✓" : c.optional ? "–" : "✕"}</span>
          <span class="name">{c.name}{#if c.optional && !c.ok}<small>{" "}(optional)</small>{/if}</span>
          <span class="detail" title={c.detail}>{c.detail}</span>
        </li>
      {/each}
    </ul>
    {#if missing.length}
      <p class="hint">To install what's missing, run in a terminal:</p>
      <pre class="mono cmd">{missing.map((c) => c.fix).join("\n")}</pre>
    {/if}
    {#if missing.length}
      {#each missing.filter((c) => c.link) as c (c.id)}
        <p class="hint">{c.name}: <a href={c.link} data-ext>{c.link}</a></p>
      {/each}
    {/if}
  {:else if !error}
    <p class="hint">Checking…</p>
  {/if}
</section>

<style>
  .hint a {
    color: var(--accent-strong);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .checks {
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
  }
  .checks li {
    display: grid;
    grid-template-columns: 20px minmax(160px, 220px) 1fr;
    gap: 8px;
    align-items: baseline;
    padding: 6px 0;
    border-top: 1px solid var(--border);
    font-size: 13px;
  }
  .mark {
    color: #7fcf9f;
    font-weight: 800;
  }
  .bad .mark {
    color: #f38c74;
  }
  .opt .mark {
    color: var(--muted);
  }
  .name small {
    color: var(--muted);
  }
  .detail {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .cmd {
    margin: 4px 0 0;
    padding: 10px 12px;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.25);
    white-space: pre-wrap;
    user-select: text;
  }
</style>
