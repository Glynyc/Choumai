<script lang="ts">
  import { errorText } from "../lib/api";
  import Dialog from "./Dialog.svelte";

  let {
    title,
    message,
    confirmLabel = "Confirm",
    danger = false,
    onconfirm,
    oncancel,
  }: {
    title: string;
    message: string;
    confirmLabel?: string;
    danger?: boolean;
    /** May be async; the dialog shows its error and stays open if it throws. */
    onconfirm: () => unknown;
    oncancel: () => void;
  } = $props();

  let busy = $state(false);
  let error = $state("");

  async function confirm() {
    busy = true;
    error = "";
    try {
      await onconfirm();
    } catch (e) {
      error = errorText(e);
      busy = false;
    }
  }
</script>

<Dialog {title} onclose={() => !busy && oncancel()} width={460}>
  {#each message.split("\n\n") as p, i (i)}<p class="msg">{p}</p>{/each}
  {#if error}<p class="error">{error}</p>{/if}
  {#snippet footer()}
    <span class="grow"></span>
    <button class="btn" onclick={oncancel} disabled={busy}>Cancel</button>
    <button class="btn primary" class:danger onclick={confirm} disabled={busy}>
      {busy ? "Working…" : confirmLabel}
    </button>
  {/snippet}
</Dialog>

<style>
  .msg {
    margin: 0 0 10px;
    line-height: 1.55;
  }
  .error {
    margin: 8px 0 0;
    padding: 10px 12px;
    border-radius: 8px;
    background: rgba(220, 80, 80, 0.15);
    color: #ffb4b4;
  }
  .grow {
    flex: 1;
  }
</style>
