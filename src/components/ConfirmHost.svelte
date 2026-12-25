<!-- Shows ui.confirm() requests in Choumai's own dialog (never the native one). -->
<script lang="ts">
  import { ui } from "../lib/stores/ui.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
</script>

{#if ui.confirmRequest}
  {@const r = ui.confirmRequest}
  <!-- A new dialog per request. Without the key, a request that follows within the closing
       animation of the last one (a fast import, then its summary) was shown in that same
       dialog, still "Working…" with its buttons disabled: nothing could close it. -->
  {#key ui.confirmId}
    <ConfirmDialog
      title={r.title}
      message={r.message}
      confirmLabel={r.confirmLabel ?? "Confirm"}
      danger={r.danger ?? false}
      onconfirm={() => ui.answerConfirm(true)}
      oncancel={() => ui.answerConfirm(false)}
    />
  {/key}
{/if}
