<!-- Expanded release row: my ownership details, and its installs (or, for a patch, what it's applied to). -->
<script lang="ts">
  import { untrack } from "svelte";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, errorText, pickExecutable } from "../lib/api";
  import { installLabel, OWN_STATUS, storeOptions } from "../lib/releases";
  import { steamAppOf, steamLabel } from "../lib/steam";
  import { ui } from "../lib/stores/ui.svelte";
  import { writeback } from "../lib/stores/writeback.svelte";
  import type { GameDetail, Install, Ownership, ReleaseInfo } from "../lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import InstallDialog from "./InstallDialog.svelte";

  let {
    game,
    release,
    onchanged,
    onlaunch,
  }: {
    game: GameDetail;
    release: ReleaseInfo;
    onchanged: () => Promise<void>;
    onlaunch: (installId: number) => void;
  } = $props();

  const EMPTY: Ownership = { status: null, obtainedFromStore: null, obtainedFromUrl: null, notes: "", drm: null, drmNote: "" };
  let draft = $state<Ownership>(untrack(() => ({ ...EMPTY, ...release.ownership })));
  const stores = $derived(storeOptions(release.extlinks, draft.obtainedFromStore));
  // "Other…" = free text that isn't one of the release's store links.
  let otherStore = $state(untrack(() => !!release.ownership?.obtainedFromStore && !release.extlinks.some((l) => l.name === release.ownership?.obtainedFromStore)));
  const dirty = $derived(JSON.stringify(draft) !== JSON.stringify({ ...EMPTY, ...release.ownership }));
  let saving = $state(false);

  const active = $derived(game.installs.filter((i) => !i.archived));
  const linked = $derived(active.filter((i) => release.installIds.includes(i.id)));
  const shopLinks = $derived(stores.filter((s) => s.url));

  let editing = $state<Install | null>(null);
  let archiving = $state<Install | null>(null);

  async function save() {
    saving = true;
    try {
      const before = release.ownership?.status ?? null;
      await api.setOwnership(release.id, $state.snapshot(draft));
      await onchanged();
      ui.toast("Saved.");
      // Only the rlist status exists on VNDB (store, DRM and notes stay local).
      const after = draft.status ?? null;
      if (after !== before) writeback.offer([{ kind: "release", releaseId: release.id, status: after }]);
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      saving = false;
    }
  }

  function onStoreChange(value: string) {
    if (value === "__other") {
      otherStore = true;
      draft.obtainedFromStore = "";
    } else {
      otherStore = false;
      draft.obtainedFromStore = value || null;
    }
  }

  async function setLocation() {
    const exe = await pickExecutable();
    if (!exe) return;
    try {
      await api.addReleaseInstall(game.id, release.id, exe);
      await onchanged();
      ui.toast(`Added an install for ${release.title}.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  /** The Steam app this release is sold as (from its VNDB store link), if any. */
  const steamApp = $derived(steamAppOf(release.extlinks));

  /** 0.5.0: an install of this release that launches through Steam. */
  async function useSteam() {
    if (steamApp == null) return;
    try {
      await api.addSteamInstall(game.id, release.id, String(steamApp));
      await onchanged();
      ui.toast(`Added a Steam install for ${release.title}.`);
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  async function applyTo(value: string) {
    try {
      await api.setPatchApplied(game.id, release.id, value ? [Number(value)] : []);
      await onchanged();
    } catch (e) {
      ui.toast(errorText(e), "error");
    }
  }

  function open(url: string) {
    openUrl(url).catch((e) => ui.toast(errorText(e), "error"));
  }
</script>

<div class="details">
  {#if release.pkgfront}
    <div class="pkg"><Cover title={release.title} image={release.pkgfront} generated={false} retry /></div>
  {/if}
  <div class="cols">
    <div class="field">
      <label for="own-{release.id}">Ownership</label>
      <select id="own-{release.id}" class="input" bind:value={draft.status}>
        {#each OWN_STATUS as s (s.label)}<option value={s.value}>{s.label}</option>{/each}
      </select>
    </div>
    <div class="field">
      <label for="drm-{release.id}">DRM</label>
      <select id="drm-{release.id}" class="input" bind:value={draft.drm}>
        <option value={null}>Unknown</option>
        <option value={0}>DRM-free</option>
        <option value={1}>DRM</option>
      </select>
    </div>
    <div class="field">
      <label for="store-{release.id}">Obtained from</label>
      <select
        id="store-{release.id}"
        class="input"
        value={otherStore ? "__other" : (draft.obtainedFromStore ?? "")}
        onchange={(e) => onStoreChange(e.currentTarget.value)}
      >
        <option value="">—</option>
        {#each stores.filter((s) => s.url) as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
        <option value="__other">Other…</option>
      </select>
      {#if otherStore}
        <input class="input" placeholder="Where did you get it?" bind:value={draft.obtainedFromStore} />
      {/if}
    </div>
    <div class="field">
      <label for="drmnote-{release.id}">DRM note</label>
      <input id="drmnote-{release.id}" class="input" placeholder="e.g. Steam, DMM Game Player" bind:value={draft.drmNote} />
    </div>
  </div>
  <div class="field">
    <label for="url-{release.id}">Library / download link</label>
    <input id="url-{release.id}" class="input" placeholder="https://…" bind:value={draft.obtainedFromUrl} />
  </div>
  <div class="field">
    <label for="notes-{release.id}">Notes</label>
    <textarea id="notes-{release.id}" class="input" rows="2" bind:value={draft.notes}></textarea>
  </div>
  <div class="row-actions">
    {#if shopLinks.length}
      <span class="links">
        Store pages:
        {#each shopLinks as s (s.value)}<button class="link" onclick={() => open(s.url!)}>{s.label}</button>{/each}
      </span>
    {/if}
    <span class="grow"></span>
    <button class="btn primary small" onclick={save} disabled={!dirty || saving}>{saving ? "Saving…" : "Save"}</button>
  </div>

  <div class="installs">
    {#if release.patch}
      <div class="field inline">
        <label for="apply-{release.id}">Applied to</label>
        <select
          id="apply-{release.id}"
          class="input"
          value={release.appliedTo[0] != null ? String(release.appliedTo[0]) : ""}
          onchange={(e) => applyTo(e.currentTarget.value)}
          disabled={!active.length}
        >
          <option value="">{active.length ? "Not applied" : "No installs yet"}</option>
          {#each active as i (i.id)}<option value={String(i.id)}>{installLabel(i)}</option>{/each}
        </select>
      </div>
      <p class="hint">Patches don't get their own install; they show up in the install's name in the Launching selector.</p>
    {:else}
      {#each linked as i (i.id)}
        <div class="inst">
          <div class="inst-text">
            <span class="iname">{installLabel(i)}</span>
            {#if i.steamAppId != null}
              <span class="path mono">{steamLabel(i.steamAppId)}</span>
            {:else}
              <span class="path mono" title={i.exePath}>{i.exePath}</span>
            {/if}
          </div>
          <button class="btn small" onclick={() => onlaunch(i.id)}><Icon name="play" size={13} /> Launch this release</button>
          {#if i.steamAppId == null}
            <button class="icon-btn" title="Open folder" onclick={() => revealItemInDir(i.exePath).catch((e) => ui.toast(errorText(e), "error"))}>
              <Icon name="folder" size={16} />
            </button>
          {/if}
          <button class="icon-btn" title="Edit install" onclick={() => (editing = i)}><Icon name="edit" size={16} /></button>
          <button class="icon-btn" title="Archive" onclick={() => (archiving = i)}><Icon name="archive" size={16} /></button>
        </div>
      {/each}
      <button class="btn small" onclick={setLocation}>
        <Icon name="folder" size={14} />
        {linked.length ? "Add another install of this release" : "Set install location"}
      </button>
      {#if steamApp != null && !linked.some((i) => i.steamAppId === steamApp)}
        <button class="btn small" onclick={useSteam} title="Add an install that launches this release through Steam">
          <Icon name="play" size={13} /> Use Steam (app {steamApp})
        </button>
      {/if}
    {/if}
  </div>
</div>

{#if editing}
  <InstallDialog
    install={editing}
    onclose={() => (editing = null)}
    onsaved={() => onchanged()}
    onarchived={async () => {
      editing = null;
      await onchanged();
    }}
  />
{/if}

{#if archiving}
  {@const target = archiving}
  <ConfirmDialog
    title="Archive install?"
    message={`“${target.name}” will be hidden. Its playtime still counts towards the total.`}
    confirmLabel="Archive"
    onconfirm={async () => {
      await api.archiveInstall(target.id);
      archiving = null;
      await onchanged();
    }}
    oncancel={() => (archiving = null)}
  />
{/if}

<style>
  .details {
    padding: 12px 14px 14px;
    border-top: 1px solid var(--border);
    background: rgba(0, 0, 0, 0.12);
  }
  .pkg {
    position: relative;
    float: right;
    width: 96px;
    height: 136px;
    margin: 0 0 10px 14px;
    overflow: hidden;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--surface);
  }
  .installs,
  .row-actions {
    clear: both;
  }
  .cols {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0 14px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 10px;
  }
  .field label {
    color: var(--muted);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .field.inline {
    flex-direction: row;
    align-items: center;
    gap: 10px;
  }
  textarea {
    resize: vertical;
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    color: var(--muted);
    font-size: 12px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent-strong);
    text-decoration: underline;
    font-size: 12px;
  }
  .installs {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    margin-top: 12px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .inst {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
  }
  .inst-text {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
  }
  .iname {
    color: var(--text-strong);
    font-weight: 600;
  }
  .path {
    overflow: hidden;
    color: var(--muted);
    font-size: 11px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
