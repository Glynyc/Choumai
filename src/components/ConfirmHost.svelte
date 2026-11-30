<!-- Shows ui.confirm() requests in Choumai's own dialog (never the native one). -->
<script lang="ts">
  import { ui } from "../lib/stores/ui.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
</script>

{#if ui.confirmRequest}
  {@const r = ui.confirmRequest}
  <ConfirmDialog
    title={r.title}
    message={r.message}
    confirmLabel={r.confirmLabel ?? "Confirm"}
    danger={r.danger ?? false}
    onconfirm={() => ui.answerConfirm(true)}
    oncancel={() => ui.answerConfirm(false)}
  />
{/if}
