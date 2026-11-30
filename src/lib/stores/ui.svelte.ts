import { ConfirmQueue, type ConfirmOptions } from "../confirm";

export type Page = "library" | "stats" | "friends" | "settings";

interface Toast {
  id: number;
  text: string;
  kind: "info" | "error";
}

class Ui {
  page = $state<Page>("library");
  toasts = $state<Toast[]>([]);
  /** The open in-app confirmation (shown by ConfirmHost in App.svelte). */
  confirmRequest = $state<ConfirmOptions | null>(null);
  #confirms = new ConfirmQueue(() => (this.confirmRequest = this.#confirms.current));

  /** Asks in Choumai's own dialog. Resolves true only on the confirm button; Cancel, Esc and ✕ give false. */
  confirm(options: ConfirmOptions): Promise<boolean> {
    return this.#confirms.ask(options);
  }

  answerConfirm(ok: boolean) {
    this.#confirms.answer(ok);
  }
  #next = 0;

  toast(text: string, kind: Toast["kind"] = "info", ms?: number) {
    const id = ++this.#next;
    this.toasts = [...this.toasts, { id, text, kind }];
    setTimeout(() => this.dismiss(id), ms ?? (kind === "error" ? 7000 : 3500));
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }
}

export const ui = new Ui();
