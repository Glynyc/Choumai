<script lang="ts">
  import { api, errorText, pickLocaleEmulator } from "../lib/api";
  import { appPlatform } from "../lib/stores/platform.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { DepCheck } from "../lib/types";

  // Settings → Wine / Proton (Linux): what's installed, and the dnf command for what isn't.
  // Settings → Compatibility (Windows, Phase 6): Locale Emulator for the Japanese locale.
  // Choumai never installs anything itself.
  const onWindows = appPlatform.os === "windows";
  let checks = $state<DepCheck[] | null>(null);
  let error = $state("");
  let checking = $state(false);
  let lePath = $state("");

  $effect(() => {
    if (!onWindows) return;
    api.getSettings().then((s) => (lePath = s.locale_emulator_path ?? "")).catch(() => {});
  });

  async function setLePath(path: string) {
    try {
      await api.setSetting("locale_emulator_path", path);
      lePath = path;
      await check();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  async function pickLe() {
    const p = await pickLocaleEmulator();
    if (p) await setLePath(p);
  }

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
    <h2>{onWindows ? "Compatibility" : "Wine / Proton"}</h2>
    <button class="btn small" onclick={check} disabled={checking}>{checking ? "Checking…" : "Check again"}</button>
  </div>
  {#if onWindows}
    <p class="hint">
      Games run natively. An install with “Japanese locale” on starts through Locale Emulator's default profile
      (Japanese), for games that show garbled text or won't start on a non-Japanese system.
    </p>
    <div class="le">
      <span class="le-label">LEProc.exe</span>
      <span class="mono le-path" title={lePath}>{lePath || "Not picked (looks next to Choumai and in Program Files)"}</span>
      <button class="btn small" onclick={pickLe}>Choose…</button>
      {#if lePath}<button class="btn small" onclick={() => setLePath("")}>Clear</button>{/if}
    </div>
  {:else}
    <p class="hint">
      Windows games run through Proton (umu-launcher) or Wine, chosen per install in its Runner settings. New
      <span class="mono">.exe</span> installs use Proton when umu-launcher is installed, else Wine. Prefixes are shared by
      default.
    </p>
  {/if}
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
    {#if missing.length && onWindows}
      {#each missing as c (c.id)}<p class="hint">{c.fix}</p>{/each}
    {:else if missing.length}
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
  .le {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 0 8px;
    font-size: 13px;
  }
  .le-label {
    color: var(--muted);
  }
  .le-path {
    flex: 1 1 200px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
