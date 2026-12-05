<script lang="ts">
  // Sessions of one game (0.3.0): list, add manual playtime, edit and delete.
  // Running sessions can't be changed; failed ones only show on request.
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import { formatDateTime, formatPlaytime } from "../lib/format";
  import { badges, blankForm, formFromSession, toInput, visibleSessions, type SessionForm } from "../lib/sessionForm";
  import { ui } from "../lib/stores/ui.svelte";
  import type { GameDetail, SessionInfo } from "../lib/types";
  import Dialog from "./Dialog.svelte";

  let {
    game,
    onclose,
    onchanged,
    startAdding = false,
  }: { game: GameDetail; onclose: () => void; onchanged: () => Promise<void>; startAdding?: boolean } = $props();

  let list = $state<SessionInfo[] | null>(null);
  let loadError = $state("");
  let showFailed = $state(false);
  /** "new" while adding, a session ID while editing that row, else null. */
  let editing = $state<"new" | number | null>(null);
  let form = $state<SessionForm>(blankForm(null));
  let formError = $state("");
  let saving = $state(false);

  const failedCount = $derived(list?.filter((s) => s.status === "failed").length ?? 0);
  const shown = $derived(list ? visibleSessions(list, showFailed) : []);

  $effect(() => {
    const id = game.id;
    untrack(() => load(id));
  });

  $effect(() => {
    if (startAdding) untrack(() => startAdd());
  });

  async function load(id: number) {
    try {
      list = await api.listSessions(id);
    } catch (e) {
      loadError = errorText(e);
    }
  }

  function startAdd() {
    // Manual playtime is mostly played elsewhere: no install unless the user picks one.
    form = blankForm(null);
    formError = "";
    editing = "new";
  }

  function startEdit(s: SessionInfo) {
    form = formFromSession(s);
    formError = "";
    editing = s.id;
  }

  async function save() {
    const r = toInput(form);
    if (!r.ok) {
      formError = r.error;
      return;
    }
    saving = true;
    formError = "";
    try {
      list = editing === "new" ? await api.addManualSession(game.id, r.input) : await api.updateSession(editing as number, r.input);
      editing = null;
      await onchanged();
    } catch (e) {
      formError = errorText(e);
    } finally {
      saving = false;
    }
  }

  async function remove(s: SessionInfo) {
    const ok = await ui.confirm({
      title: "Delete this session?",
      message: `${formatDateTime(s.startedAt)}, ${formatPlaytime(s.durationS)}${s.manual ? " (manual)" : ""}.\n\n${
        s.status === "failed" ? "It didn't count as playtime." : "Its time no longer counts towards the game's playtime."
      } Your daily backup still has it if you change your mind.`,
      confirmLabel: "Delete session",
      danger: true,
    });
    if (!ok) return;
    try {
      list = await api.deleteSession(s.id);
      if (editing === s.id) editing = null;
      await onchanged();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  function installText(s: SessionInfo): string {
    if (s.installId == null) return s.manual ? "Played elsewhere" : "No install";
    return s.installName ?? "Removed install";
  }
</script>

{#snippet editor()}
  <div class="editor" role="group" aria-label={editing === "new" ? "New session" : "Edit session"}>
    <div class="row">
      <label class="field">
        <span>Date</span>
        <input type="date" bind:value={form.date} required />
      </label>
      <label class="field">
        <span>Start time</span>
        <input type="time" bind:value={form.time} />
      </label>
      <label class="field num">
        <span>Hours</span>
        <input type="number" min="0" max="24" step="1" bind:value={form.hours} />
      </label>
      <label class="field num">
        <span>Minutes</span>
        <input type="number" min="0" max="59" step="1" bind:value={form.minutes} />
      </label>
    </div>
    <label class="field">
      <span>Install</span>
      <select bind:value={form.installId}>
        <option value={null}>No install (played elsewhere)</option>
        {#each game.installs as i (i.id)}
          <option value={i.id}>{i.name}{i.archived ? " (archived)" : ""}</option>
        {/each}
      </select>
    </label>
    {#if formError}<p class="error-box" role="alert">{formError}</p>{/if}
    <div class="actions">
      <button class="btn" onclick={() => (editing = null)} disabled={saving}>Cancel</button>
      <button class="btn primary" onclick={save} disabled={saving}>
        {saving ? "Saving…" : editing === "new" ? "Add session" : "Save"}
      </button>
    </div>
  </div>
{/snippet}

<Dialog title={`Sessions · ${game.title}`} {onclose} width={640}>
  <p class="intro">
    Sessions Choumai tracked, and playtime you add by hand (for example played on another computer or before Choumai). Manual
    sessions count like tracked ones and are marked <span class="badge">Manual</span>.
  </p>

  {#if editing === "new"}
    {@render editor()}
  {:else}
    <button class="btn" onclick={startAdd}>+ Add session</button>
  {/if}

  {#if loadError}
    <p class="error-box">{loadError}</p>
  {:else if list === null}
    <p class="muted">Loading…</p>
  {:else if shown.length === 0}
    <p class="muted">{list.length ? "Only failed sessions so far." : "No sessions yet."}</p>
  {:else}
    <ul class="list">
      {#each shown as s (s.id)}
        <li class:failed={s.status === "failed"}>
          {#if editing === s.id}
            {@render editor()}
          {:else}
            <div class="main">
              <span class="when">{formatDateTime(s.startedAt)}</span>
              <span class="dur">{s.status === "running" ? "Running" : formatPlaytime(s.durationS)}</span>
            </div>
            <div class="sub">
              <span class="inst">{installText(s)}</span>
              {#each badges(s) as b (b)}<span class="badge" class:warn={b === "Failed"}>{b}</span>{/each}
              <span class="grow"></span>
              {#if s.status !== "running"}
                <button class="linkish" onclick={() => startEdit(s)} aria-label={`Edit session of ${formatDateTime(s.startedAt)}`}>Edit</button>
                <button class="linkish danger" onclick={() => remove(s)} aria-label={`Delete session of ${formatDateTime(s.startedAt)}`}>Delete</button>
              {/if}
            </div>
            {#if s.status === "failed" && s.error}<p class="err">{s.error}</p>{/if}
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if failedCount > 0}
    <label class="check">
      <input type="checkbox" bind:checked={showFailed} />
      Show failed sessions ({failedCount}). They don't count as playtime; give one a duration to count it.
    </label>
  {/if}

  {#snippet footer()}
    <span class="grow"></span>
    <button class="btn" onclick={onclose}>Close</button>
  {/snippet}
</Dialog>

<style>
  .intro {
    margin: 0 0 14px;
    color: var(--muted);
    font-size: 13px;
  }
  .muted {
    color: var(--muted);
    font-size: 13px;
  }
  .grow {
    flex: 1;
  }
  .list {
    margin: 14px 0 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--border);
    border-radius: 10px;
    overflow: hidden;
  }
  .list li {
    padding: 9px 12px;
    border-bottom: 1px solid var(--border);
  }
  .list li:last-child {
    border-bottom: none;
  }
  .list li.failed {
    opacity: 0.75;
  }
  .main {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    color: var(--text-strong);
    font-size: 14px;
  }
  .dur {
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .sub {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
    color: var(--muted);
    font-size: 12px;
  }
  .inst {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(111, 139, 179, 0.2);
    color: var(--accent-strong);
    font-size: 11px;
    font-weight: 600;
  }
  .badge.warn {
    background: rgba(243, 140, 116, 0.15);
    color: #f3b4a4;
  }
  .err {
    margin: 4px 0 0;
    color: #f3b4a4;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .linkish {
    padding: 0 2px;
    border: none;
    background: none;
    color: var(--accent-strong);
    font-size: 12px;
    text-decoration: underline;
  }
  .linkish.danger {
    color: #f3a08c;
  }
  .editor {
    padding: 12px;
    border: 1px solid var(--border-strong);
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.03);
  }
  .list .editor {
    margin: 2px 0;
  }
  .row {
    display: grid;
    grid-template-columns: 1.4fr 1fr 0.7fr 0.7fr;
    gap: 10px;
  }
  .row .field {
    margin-bottom: 10px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-top: 12px;
    color: var(--muted);
    font-size: 12px;
  }
</style>
