<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { demoLibrary } from "../lib/mock";
  import { library } from "../lib/stores/library.svelte";
  import { ui } from "../lib/stores/ui.svelte";
  import type { AppInfo } from "../lib/types";
  import Backups from "./Backups.svelte";
  import CompatSettings from "./CompatSettings.svelte";
  import FixInstallPaths from "./FixInstallPaths.svelte";
  import VndbAccount from "./VndbAccount.svelte";
  import VndbSettings from "./VndbSettings.svelte";
  import WindowSettings from "./WindowSettings.svelte";

  let info = $state<AppInfo | null>(null);
  let seeding = $state(false);

  onMount(async () => {
    try {
      info = await api.appInfo();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  });

  let removing = $state(false);

  async function removeDemo() {
    removing = true;
    try {
      const n = await api.devDemoCount(demoLibrary);
      if (n === 0) {
        ui.toast("No demo games in the library.");
        return;
      }
      const ok = await ui.confirm({
        title: `Remove ${n} demo game${n === 1 ? "" : "s"}?`,
        message:
          "Their fake installs and play sessions are removed too.\n\n" +
          "Only untouched demo entries are removed: a game is kept if you linked a real install to it. Nothing on disk is touched.",
        confirmLabel: "Remove",
        danger: true,
      });
      if (!ok) return;
      const removed = await api.devRemoveDemo(demoLibrary);
      await library.refresh();
      ui.toast(`Removed ${removed} demo game${removed === 1 ? "" : "s"}.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      removing = false;
    }
  }

  async function seed() {
    seeding = true;
    try {
      const n = await api.devSeed(demoLibrary);
      await library.refresh();
      ui.toast(`Loaded ${n} demo games.`);
      ui.page = "library";
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      seeding = false;
    }
  }
</script>

<div class="page">
  <h1>Settings</h1>

  {#if info}
    <section class="card">
      <h2>Library data</h2>
      <dl>
        <dt>Data folder</dt>
        <dd class="mono">{info.dataDir}</dd>
        <dt>Database</dt>
        <dd class="mono">{info.dbPath}</dd>
        <dt>Schema version</dt>
        <dd>v{info.schemaVersion}</dd>
      </dl>
    </section>

    <section class="card">
      <h2>Library</h2>
      <label class="check">
        <input type="checkbox" checked={library.dimUninstalled} onchange={(e) => library.setDimUninstalled(e.currentTarget.checked)} />
        Dim covers of games that aren't installed
      </label>
      <p class="hint">
        Games with no install show a faded cover in the library and in Continue playing. When this is off, their covers show in
        full colour and only the “Not installed” badge marks them.
      </p>
    </section>

    <WindowSettings />

    <FixInstallPaths />

    <Backups backupsDir={info.backupsDir} schemaVersion={info.schemaVersion} />

    <VndbAccount />

    <VndbSettings />

    <CompatSettings />

    {#if info.devBuild}
      <section class="card">
        <h2>Developer</h2>
        <p class="hint">
          Fills an empty library with {demoLibrary.length} invented games, installs and play sessions for testing.
          Only available in development builds. To start over, close the app and delete the
          <span class="mono">dev-data</span> folder.
        </p>
        <div class="dev-actions">
          <button class="btn" onclick={seed} disabled={seeding}>{seeding ? "Loading…" : "Load demo library"}</button>
          <button class="btn danger-ghost" onclick={removeDemo} disabled={removing}>
            {removing ? "Removing…" : "Remove demo games"}
          </button>
        </div>
        <p class="hint">
          Removes only the generated demo entries (matched by title, fake VNDB ID and fake install paths) and their
          installs and sessions. Your real games stay.
        </p>
      </section>
    {/if}
  {:else}
    <p class="hint">Loading…</p>
  {/if}
</div>

<style>
  .check {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .page {
    max-width: 860px;
    margin: 0 auto;
    padding: 28px 28px 60px;
  }
  h1 {
    margin: 0 0 20px;
    color: var(--text-strong);
    font-size: 26px;
  }
  .page :global(.card) {
    margin-bottom: 18px;
    padding: 20px 22px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .page :global(.card h2) {
    margin: 0 0 8px;
    color: var(--text-strong);
    font-size: 16px;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 20px;
    margin: 8px 0 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    word-break: break-all;
  }
  .dev-actions {
    display: flex;
    gap: 8px;
  }
</style>
