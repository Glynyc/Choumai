<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorText } from "../lib/api";
  import type { GameDetail } from "../lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Dialog from "./Dialog.svelte";

  let {
    game,
    onclose,
    onsaved,
    ondeleted,
  }: { game: GameDetail; onclose: () => void; onsaved: () => Promise<void>; ondeleted: () => Promise<void> } = $props();

  // Draft copy taken when the dialog opens; nothing is saved until "Save".
  const initial = untrack(() => ({ title: game.title, originalTitle: game.originalTitle ?? "", notes: game.notes }));
  let title = $state(initial.title);
  let originalTitle = $state(initial.originalTitle);
  let notes = $state(initial.notes);
  let saving = $state(false);
  let error = $state("");
  let confirmDelete = $state(false);

  const installCount = $derived(game.installs.length);

  async function save() {
    saving = true;
    error = "";
    try {
      await api.updateGame(game.id, { title, originalTitle: originalTitle.trim() || null, notes });
      await onsaved();
      onclose();
    } catch (e) {
      error = errorText(e);
      saving = false;
    }
  }
</script>

<Dialog title="Edit game" {onclose}>
  {#if error}<p class="error-box">{error}</p>{/if}
  <label class="field">
    <span>Title</span>
    <input bind:value={title} />
  </label>
  <label class="field">
    <span>Original title</span>
    <input bind:value={originalTitle} placeholder="optional" />
  </label>
  <label class="field">
    <span>Notes</span>
    <textarea bind:value={notes} placeholder="Anything you want to remember about this game"></textarea>
  </label>
  {#snippet footer()}
    <button class="btn danger-ghost" onclick={() => (confirmDelete = true)}>Remove from library</button>
    <span class="grow"></span>
    <button class="btn" onclick={onclose}>Cancel</button>
    <button class="btn primary" onclick={save} disabled={saving}>{saving ? "Saving…" : "Save"}</button>
  {/snippet}
</Dialog>

{#if confirmDelete}
  <ConfirmDialog
    title="Remove this game?"
    message={`"${game.title}" will be removed from your library together with its ${installCount} ${installCount === 1 ? "install" : "installs"} and all recorded play sessions.\n\nThe game's files on disk are not touched. Your daily backup still has the old data if you change your mind.`}
    confirmLabel="Remove game"
    danger
    oncancel={() => (confirmDelete = false)}
    onconfirm={async () => {
      await api.deleteGame(game.id);
      await ondeleted();
    }}
  />
{/if}

<style>
  .grow {
    flex: 1;
  }
</style>
