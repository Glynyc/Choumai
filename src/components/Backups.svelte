<script lang="ts">
  import { onMount } from "svelte";
  import { api, errorText, pickBackupFile } from "../lib/api";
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
  /** An import or restore is replacing the library: every action here waits for it. */
  let working = $state<"" | "import" | "restore">("");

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

  /** Phase 6: a backup file from another computer (e.g. Fedora → Windows) replaces this library. */
  async function importBackupFile() {
    const path = await pickBackupFile();
    if (!path) return;
    const ok = await ui.confirm({
      title: "Replace your library with this backup?",
      message:
        `Your library here will be replaced with the one in\n${path}\n\n` +
        'Your current library is backed up first ("Before restore"). Images aren\'t in a backup: they download again from VNDB.',
      confirmLabel: "Import backup",
      danger: true,
    });
    if (!ok) return;
    busy = true;
    working = "import";
    try {
      const r = await api.importBackupFile(path);
      working = "";
      const lines = [`${r.games} ${r.games === 1 ? "game" : "games"} imported. Covers and other images are downloading again.`];
      if (r.archivedLinux)
        lines.push(`${r.archivedLinux} Linux-only ${r.archivedLinux === 1 ? "install was" : "installs were"} archived; ${r.archivedLinux === 1 ? "its" : "their"} playtime still counts.`);
      if (r.missingInstalls)
        lines.push(`${r.missingInstalls} ${r.missingInstalls === 1 ? "install points" : "installs point"} to a launcher that isn't on this computer. Fix them in Settings → Fix install paths.`);
      await ui.confirm({ title: "Library imported", message: lines.join("\n\n"), confirmLabel: "Reload" });
      window.location.reload();
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      busy = false;
      working = "";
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
    <button class="link" onclick={() => (importing = true)} disabled={busy}>Import a library…</button> (only while your library here is empty)
  </p>
  <p class="hint import">
    Moving from another computer? Make a backup there with “Back up now”, copy the file over, then
    <button class="link" onclick={importBackupFile} disabled={busy}>Import a backup file…</button> Images download again
    from VNDB.
  </p>
  {#if working}
    <p class="hint working" role="status">
      <span class="spinner" aria-hidden="true"></span>
      {working === "import" ? "Importing the backup…" : "Restoring the backup…"} This can take a moment for a large library.
    </p>
  {/if}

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
              disabled={busy || b.schemaVersion == null || b.schemaVersion > schemaVersion}
              title={b.schemaVersion != null && b.schemaVersion > schemaVersion ? "Made by a newer version of Choumai" : ""}
              onclick={() => (restoring = b)}><Icon name="restore" size={14} /> Restore</button
            >
            <button class="icon-btn" title="Delete backup" aria-label="Delete backup" disabled={busy} onclick={() => (deleting = b)}>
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
      busy = true;
      working = "restore";
      try {
        await api.restoreBackup(b.fileName);
      } catch (e) {
        busy = false;
        working = "";
        throw e; // the dialog shows it
      }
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
  .import .link:hover:not(:disabled) {
    text-decoration: underline;
  }
  .import .link:disabled {
    color: var(--muted);
    cursor: default;
  }
  .working {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-strong);
  }
  .spinner {
    width: 14px;
    height: 14px;
    flex: none;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spinner {
      animation: none;
    }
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
