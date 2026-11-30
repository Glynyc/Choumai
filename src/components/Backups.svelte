<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText } from "../lib/api";
  import { formatBytes, formatDateTime } from "../lib/format";
  import { ui } from "../lib/stores/ui.svelte";
  import type { BackupInfo } from "../lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";
  import ImportLibraryDialog from "./ImportLibraryDialog.svelte";

  let { backupsDir, schemaVersion }: { backupsDir: string; schemaVersion: number } = $props();

  let backups = $state<BackupInfo[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let restoring = $state<BackupInfo | null>(null);
  let deleting = $state<BackupInfo | null>(null);
  let importing = $state(false);

  const total = $derived(backups.reduce((n, b) => n + b.sizeBytes, 0));

  const REASONS: Record<string, string> = {
    daily: "Daily",
    manual: "Manual",
    prerestore: "Before restore",
  };
  const reasonLabel = (r: string) =>
    REASONS[r] ?? (r.startsWith("premigrate-v") ? `Before update (schema v${r.slice(12)})` : r);

  async function load() {
    try {
      backups = await api.listBackups();
    } catch (e) {
      ui.toast(`Couldn't list backups: ${errorText(e)}`, "error");
    } finally {
      loading = false;
    }
  }

  async function backupNow() {
    busy = true;
    try {
      const name = await api.backupNow();
      await load();
      ui.toast(`Backup created: ${name}`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      busy = false;
    }
  }

  onMount(load);
</script>

<section class="card">
  <header>
    <div>
      <h2>Backups</h2>
      <p class="hint">
        Your library database is backed up automatically before every update to its format and once a day when
        Choumai starts. The last 7 of each are kept. Manual and before-restore backups are never deleted automatically.
      </p>
    </div>
    <button class="btn primary" onclick={backupNow} disabled={busy}>
      <Icon name="download" size={16} />
      {busy ? "Backing up…" : "Back up now"}
    </button>
  </header>

  <p class="hint loc">
    <span class="mono">{backupsDir}</span> · {backups.length} {backups.length === 1 ? "backup" : "backups"}, {formatBytes(total)}
  </p>

  <p class="hint import">
    Moving from another Choumai data folder (e.g. the development build's <span class="mono">dev-data</span>)?
    <button class="link" onclick={() => (importing = true)}>Import a library…</button> (only while your library here is empty)
  </p>

  {#if loading}
    <p class="hint">Loading…</p>
  {:else if backups.length === 0}
    <p class="hint empty">No backups yet. The first daily backup is made the next time Choumai starts.</p>
  {:else}
    <div class="table">
      {#each backups as b (b.fileName)}
        <div class="tr">
          <span class="when">{formatDateTime(b.createdAt)}</span>
          <span class="reason">{reasonLabel(b.reason)}</span>
          <span class="meta">
            {formatBytes(b.sizeBytes)} · {b.schemaVersion == null ? "unreadable" : `schema v${b.schemaVersion}`}
          </span>
          <span class="act">
            <button
              class="btn small"
              disabled={b.schemaVersion == null || b.schemaVersion > schemaVersion}
              title={b.schemaVersion != null && b.schemaVersion > schemaVersion ? "Made by a newer version of Choumai" : ""}
              onclick={() => (restoring = b)}><Icon name="restore" size={14} /> Restore</button
            >
            <button class="icon-btn" title="Delete backup" aria-label="Delete backup" onclick={() => (deleting = b)}>
              <Icon name="trash" size={16} />
            </button>
          </span>
        </div>
      {/each}
    </div>
  {/if}
</section>

{#if restoring}
  {@const b = restoring}
  <ConfirmDialog
    title="Restore this backup?"
    message={`Your library will be replaced with the backup from ${formatDateTime(b.createdAt)} (${reasonLabel(b.reason)}). Games, installs, labels and playtime added or changed since then will be gone.\n\nYour current library is backed up first ("Before restore"), so you can undo this by restoring that backup.`}
    confirmLabel="Restore backup"
    danger
    oncancel={() => (restoring = null)}
    onconfirm={async () => {
      await api.restoreBackup(b.fileName);
      // Everything on screen may be stale now; start fresh.
      window.location.reload();
    }}
  />
{/if}

{#if importing}
  <ImportLibraryDialog initial={null} onclose={() => (importing = false)} />
{/if}

{#if deleting}
  {@const b = deleting}
  <ConfirmDialog
    title="Delete this backup?"
    message={`The backup from ${formatDateTime(b.createdAt)} (${reasonLabel(b.reason)}) will be deleted permanently.`}
    confirmLabel="Delete"
    danger
    oncancel={() => (deleting = null)}
    onconfirm={async () => {
      await api.deleteBackup(b.fileName);
      deleting = null;
      await load();
    }}
  />
{/if}

<style>
  .import .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: inherit;
  }
  .import .link:hover {
    text-decoration: underline;
  }
  header {
    display: flex;
    align-items: flex-start;
    gap: 20px;
  }
  header > div {
    flex: 1;
  }
  .loc {
    margin: 4px 0 14px;
  }
  .empty {
    padding: 16px 0;
  }
  .table {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .tr {
    display: grid;
    grid-template-columns: 1.2fr 1.3fr 1fr auto;
    align-items: center;
    gap: 12px;
    padding: 8px 8px 8px 14px;
    border-bottom: 1px solid var(--border);
  }
  .tr:last-child {
    border-bottom: none;
  }
  .when {
    color: var(--text-strong);
  }
  .meta {
    color: var(--muted);
    font-size: 12px;
  }
  .act {
    display: flex;
    align-items: center;
    gap: 4px;
  }
</style>
