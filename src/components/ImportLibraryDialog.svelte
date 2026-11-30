<!-- Importing a whole library from another Choumai data folder: offered on the first start of a
     release build (the dev build's dev-data), or from Settings → Backups. The source is only
     read; everything is copied. Backend: src-tauri/src/import.rs. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText, pickFolder } from "../lib/api";
  import { formatBytes } from "../lib/format";
  import { ui } from "../lib/stores/ui.svelte";
  import type { LibraryImportSource } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let {
    initial,
    firstStart = false,
    onclose,
  }: {
    /** The folder found automatically (first start), or null to pick one. */
    initial: LibraryImportSource | null;
    /** First start: closing means "start with an empty library" and is remembered. */
    firstStart?: boolean;
    onclose: () => void;
  } = $props();

  // The dialog starts from `initial` and then follows the user's folder choice.
  let source = $state<LibraryImportSource | null>(untrack(() => initial));
  let prefixes = $state(true);
  let busy = $state(false);
  let error = $state<string | null>(null);

  const total = $derived(
    source ? source.dbBytes + source.imagesBytes + source.backupsBytes + source.logsBytes + (prefixes ? source.prefixesBytes : 0) : 0,
  );

  async function choose() {
    const dir = await pickFolder("Choose a Choumai data folder (it contains library.sqlite)");
    if (!dir) return;
    error = null;
    try {
      source = await api.importInspect(dir);
    } catch (e) {
      error = errorText(e);
    }
  }

  async function run() {
    if (!source || busy) return;
    busy = true;
    error = null;
    try {
      const s = await api.importLibrary(source.path, prefixes && source.prefixesBytes > 0);
      ui.toast(`Imported ${s.games} games (${s.files} files, ${formatBytes(s.bytes)} copied).`);
      // Everything on screen is from the empty library: start fresh.
      setTimeout(() => window.location.reload(), 600);
    } catch (e) {
      error = errorText(e);
      busy = false;
    }
  }

  async function skip() {
    if (busy) return;
    if (firstStart) await api.importDismiss().catch(() => {});
    onclose();
  }
</script>

<Dialog title={firstStart ? "Bring your library over?" : "Import a library"} onclose={skip} width={600}>
  {#if firstStart}
    <p>
      This is a fresh library. Your library from the development build was found; Choumai can copy it here so you can
      carry on where you left off.
    </p>
  {:else}
    <p>
      Copies a whole library from another Choumai data folder (one containing <span class="mono">library.sqlite</span>). Only
      works while your library here is empty.
    </p>
  {/if}

  {#if source}
    <div class="src">
      <div class="path mono">{source.path}</div>
      <div class="hint">{source.games} games, {source.installs} installs · schema v{source.schema}</div>
    </div>
    <ul class="what">
      <li><span>Library database, incl. playtime, routes, friends and settings</span><span>{formatBytes(source.dbBytes)}</span></li>
      <li><span>Cached covers and character images</span><span>{formatBytes(source.imagesBytes)}</span></li>
      <li><span>Database backups</span><span>{formatBytes(source.backupsBytes)}</span></li>
      <li><span>Game session logs</span><span>{formatBytes(source.logsBytes)}</span></li>
      {#if source.prefixesBytes > 0}
        <li>
          <label class="check">
            <input type="checkbox" bind:checked={prefixes} disabled={busy} />
            <span>Wine prefixes (Windows games' saves and settings can live here)</span>
          </label>
          <span>{formatBytes(source.prefixesBytes)}</span>
        </li>
      {/if}
    </ul>
    <p class="hint">
      About {formatBytes(total)} is copied. The source folder isn't changed in any way. Your VNDB token isn't part of this: it
      stays in the system keyring, where both builds find it.
    </p>
  {:else}
    <p class="hint">No folder chosen yet.</p>
  {/if}

  {#if error}<p class="error-box">{error}</p>{/if}

  {#snippet footer()}
    <button class="btn" onclick={choose} disabled={busy}>{source ? "Choose another folder…" : "Choose folder…"}</button>
    <span class="grow"></span>
    <button class="btn" onclick={skip} disabled={busy}>{firstStart ? "Start with an empty library" : "Cancel"}</button>
    <button class="btn primary" onclick={run} disabled={!source || busy}>{busy ? "Copying…" : "Import library"}</button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0 0 12px;
    color: var(--text);
  }
  .src {
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: rgba(255, 255, 255, 0.03);
  }
  .path {
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }
  .hint {
    color: var(--muted);
    font-size: 12px;
  }
  .what {
    list-style: none;
    margin: 12px 0;
    padding: 0;
  }
  .what li {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 6px 0;
    border-bottom: 1px solid var(--border);
  }
  .what li > span:last-child {
    flex: none;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
</style>
