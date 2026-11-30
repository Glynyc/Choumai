// VNDB write-back (3c): after a local edit is saved, offer to write it to VNDB.
// Every write is shown exactly (method, path, body) and only sent on "Send to VNDB";
// Cancel, Esc and ✕ send nothing. Off unless enabled in Settings (and the token has listwrite).
import { api, errorText } from "../api";
import type { PlannedWrite, WriteChange, WritePlan } from "../types";
import { ui } from "./ui.svelte";

class Writeback {
  /** Writes waiting for the user's answer (shown by WriteConfirmHost). */
  request = $state<PlannedWrite[] | null>(null);
  /** Bumped when the outbox may have changed. */
  outboxVersion = $state(0);
  #resolve: ((ok: boolean) => void) | null = null;

  /** Call after the local change is saved. Never throws; local data is kept whatever happens. */
  async offer(changes: WriteChange[]) {
    if (!changes.length) return;
    let plan: WritePlan;
    try {
      plan = await api.vndbWritePlan(changes);
    } catch (e) {
      ui.toast(`Couldn't prepare the VNDB update: ${errorText(e)}`, "error");
      return;
    }
    // E.g. a cleared date: VNDB's API can't clear dates, so it's not offered at all.
    if (plan.notSent.length) ui.toast(plan.notSent.join("\n"), "info", 10000);
    if (plan.writes.length) await this.confirmAndSend(plan.writes);
  }

  /** Shows the writes; sends them only if confirmed. */
  async confirmAndSend(planned: PlannedWrite[]) {
    const ids = planned.map((w) => w.id);
    const ok = await this.#ask(planned);
    if (ok !== true) {
      api.vndbWriteCancel(ids).catch(() => {});
      return;
    }
    try {
      const res = await api.vndbWriteSend(ids);
      const failed = res.filter((r) => !r.ok);
      if (!failed.length) ui.toast(res.length === 1 ? "Updated on VNDB." : `Updated ${res.length} entries on VNDB.`);
      else ui.toast(`${failed.length} VNDB update(s) failed and were kept in the outbox (Settings → VNDB account): ${failed[0].error}`, "error");
    } catch (e) {
      ui.toast(errorText(e), "error");
    } finally {
      this.outboxVersion++;
    }
  }

  #ask(planned: PlannedWrite[]): Promise<boolean> {
    this.answer(false);
    return new Promise((resolve) => {
      this.request = planned;
      this.#resolve = resolve;
    });
  }

  /** Send (true) or Don't send / Esc / ✕ (false). */
  answer(ok: boolean) {
    const r = this.#resolve;
    this.#resolve = null;
    this.request = null;
    r?.(ok);
  }
}

export const writeback = new Writeback();
