<!-- Settings → VNDB account (3b): connect with an API token (kept in the system keyring),
     show who's connected, import the list. Nothing here writes to VNDB. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, errorText } from "../lib/api";
  import { formatRelative } from "../lib/format";
  import { ui } from "../lib/stores/ui.svelte";
  import type { OutboxItem, VndbAccount } from "../lib/types";
  import { writeback } from "../lib/stores/writeback.svelte";
  import ImportPreview from "./ImportPreview.svelte";
  import PendingChanges from "./PendingChanges.svelte";

  let account = $state<VndbAccount | null>(null);
  let token = $state("");
  let busy = $state(false);
  let error = $state("");
  let importing = $state(false);
  let writeOn = $state(false);
  let pendingOpen = $state(import.meta.env.DEV && new URLSearchParams(location.search).has("pending"));
  let outbox = $state<OutboxItem[]>([]);
  const canWrite = $derived(!!account?.permissions.includes("listwrite"));

  async function loadOutbox() {
    outbox = await api.vndbOutbox().catch(() => outbox);
  }

  $effect(() => {
    writeback.outboxVersion;
    loadOutbox();
  });

  async function setWrite(on: boolean) {
    writeOn = on;
    try {
      await api.setSetting("vndb_writeback", String(on));
    } catch (e) {
      writeOn = !on;
      ui.toast(errorText(e), "error");
    }
  }

  async function retry(id: number) {
    try {
      const w = await api.vndbOutboxRetry(id);
      await writeback.confirmAndSend([w]);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
    loadOutbox();
  }

  async function discard(item: OutboxItem) {
    const ok = await ui.confirm({
      title: "Discard this VNDB update?",
      message: `${item.summary.join("\n")}\n\nThe change stays in Choumai; it just won't be sent to VNDB.`,
      confirmLabel: "Discard",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.vndbOutboxDiscard(item.id);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
    loadOutbox();
  }

  onMount(async () => {
    try {
      account = await api.vndbAccount();
      writeOn = (await api.getSettings()).vndb_writeback === "true";
    } catch (e) {
      error = errorText(e);
    }
    // Dev only: `?mock&settings&import` opens the import preview.
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("import")) importing = true;
  });

  async function connect(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = "";
    try {
      account = await api.vndbConnect(token);
      ui.toast(`Connected as ${account.username}.`);
    } catch (err) {
      error = errorText(err);
    } finally {
      // Don't keep the token in the page any longer than needed.
      token = "";
      busy = false;
    }
  }

  async function disconnect() {
    const ok = await ui.confirm({
      title: "Disconnect VNDB account?",
      message: "The token is removed from your system keyring. Your library stays as it is.",
      confirmLabel: "Disconnect",
      danger: true,
    });
    if (!ok) return;
    busy = true;
    error = "";
    try {
      account = await api.vndbDisconnect();
    } catch (err) {
      error = errorText(err);
      account = await api.vndbAccount().catch(() => account);
    } finally {
      busy = false;
    }
  }

  const PERMS: Record<string, string> = { listread: "Read my list", listwrite: "Change my list" };
</script>

<section class="card">
  <h2>VNDB account</h2>
  {#if error}<p class="error-box">{error}</p>{/if}

  {#if !account}
    <p class="hint">Loading…</p>
  {:else if !account.connected}
    <p class="hint">
      Connect your VNDB account to import your list (labels, scores, start/finish dates, notes and release ownership).
      Create a token on vndb.org under
      <button class="link" onclick={() => openUrl("https://vndb.org/u/tokens").catch(() => {})}>My Profile → Applications</button>
      with <strong>Access to my list</strong> ticked. Choumai only reads your list; changing it on VNDB comes in a later
      update and always asks first.
    </p>
    <form class="connect" onsubmit={connect}>
      <input
        class="input mono"
        type="password"
        autocomplete="off"
        spellcheck="false"
        bind:value={token}
        placeholder="xxxx-xxxxx-xxxxx-xxxx-xxxxx-xxxxx-xxxx"
        aria-label="VNDB API token"
      />
      <button class="btn primary" disabled={busy || token.trim().length < 16}>{busy ? "Checking…" : "Connect"}</button>
    </form>
    <p class="hint">The token is checked with VNDB, then kept only in your system keyring (KWallet), never in Choumai's files.</p>
  {:else}
    <dl class="who">
      <dt>Connected as</dt>
      <dd>
        <button class="link" onclick={() => openUrl(`https://vndb.org/${account!.userId}`).catch(() => {})}>{account.username}</button>
        <span class="muted mono">{account.userId}</span>
      </dd>
      <dt>Permissions</dt>
      <dd>
        {#each account.permissions as p (p)}<span class="chip">{PERMS[p] ?? p}</span>{/each}
      </dd>
      <dt>Token</dt>
      <dd>
        {#if account.storage.kind === "keyring"}
          Stored in your system keyring
        {:else}
          <span class="warn">Kept for this session only: no system keyring is available.</span>
        {/if}
      </dd>
      <dt>Last import</dt>
      <dd>{account.lastImport ? formatRelative(account.lastImport) : "Never"}</dd>
    </dl>
    {#if account.storage.kind === "session"}
      <p class="hint">
        {account.storage.keyringError ?? "The keyring couldn't be reached."} To keep the token between sessions, install
        KWallet's Secret Service and connect again: <span class="mono">sudo dnf install kf6-kwallet</span>
      </p>
    {/if}
    <div class="actions">
      <button class="btn primary" onclick={() => (importing = true)} disabled={busy}>Import my VNDB list…</button>
      <button class="btn danger-ghost" onclick={disconnect} disabled={busy}>Disconnect</button>
    </div>
    <p class="hint">Importing shows everything it would change first; nothing is applied until you confirm.</p>

    <h3>Write changes back to VNDB</h3>
    <label class="check">
      <input type="checkbox" checked={writeOn && canWrite} disabled={!canWrite} onchange={(e) => setWrite(e.currentTarget.checked)} />
      Offer to update my VNDB list when I change a score, start/finish date, VNDB label or release ownership
    </label>
    {#if !canWrite}
      <p class="hint">
        Your token can only read your list. To write back, create a token with <strong>Change my list</strong> ticked as
        well, then Disconnect and connect with it.
      </p>
    {:else}
      {#if writeOn}
        <button class="btn" onclick={() => (pendingOpen = true)}>Send my pending changes to VNDB…</button>
      {/if}
      <p class="hint">
        Every update asks first and shows exactly what will be sent; there's no "don't ask again". Local-only labels, store,
        DRM and notes are never sent. If VNDB can't be reached, the update waits in the outbox below.
      </p>
    {/if}
  {/if}

  {#if outbox.length}
    <h3>Outbox <span class="count">{outbox.length}</span></h3>
    <p class="hint">Updates that couldn't be sent. Your changes are kept in Choumai either way.</p>
    <ul class="outbox">
      {#each outbox as item (item.id)}
        <li>
          <div class="what">
            {#each item.summary as line, i (i)}<div class:head={i === 0}>{line}</div>{/each}
            {#if item.lastError}<small class="err">{item.lastError}</small>{/if}
          </div>
          <div class="acts">
            <button class="btn small" onclick={() => retry(item.id)} disabled={!account?.connected}>Retry…</button>
            <button class="btn small danger-ghost" onclick={() => discard(item)}>Discard</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#if pendingOpen}
  <PendingChanges onclose={() => (pendingOpen = false)} />
{/if}

{#if importing}
  <ImportPreview
    onclose={() => (importing = false)}
    onapplied={async () => (account = await api.vndbAccount().catch(() => account))}
  />
{/if}

<style>
  .connect {
    display: flex;
    gap: 8px;
    margin-top: 10px;
  }
  .connect .input {
    flex: 1;
  }
  .who {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px 12px;
    margin: 6px 0 14px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .chip {
    padding: 2px 9px;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 12px;
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
  }
  .warn {
    color: #f3cf74;
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
  }
  .link:hover {
    text-decoration: underline;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 20px 0 6px;
    color: var(--text-strong);
    font-size: 14px;
  }
  .count {
    padding: 0 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--muted);
    font-size: 12px;
  }
  .outbox {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .outbox li {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 8px 0;
    border-top: 1px solid var(--border);
    font-size: 13px;
  }
  .outbox .what {
    flex: 1;
    min-width: 0;
  }
  .outbox .head {
    color: var(--text-strong);
    font-weight: 600;
  }
  .err {
    color: #f3a874;
  }
  .acts {
    display: flex;
    gap: 6px;
  }
</style>
