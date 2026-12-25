// In-app confirmations (never the native confirm(): in Tauri it can return a Promise,
// which is always truthy, so Cancel was ignored). Pure logic, tested in confirm.test.ts;
// `ui.confirm()` shows it with ConfirmDialog.

export interface ConfirmOptions {
  title: string;
  /** Paragraphs separated by a blank line. */
  message: string;
  confirmLabel?: string;
  /** The confirm button is red (destructive). */
  danger?: boolean;
}

export class ConfirmQueue {
  current: ConfirmOptions | null = null;
  /** Changes with every request. ConfirmHost keys the dialog on it, so a dialog (and its
   *  "Working…" state) is never reused for the next request, however soon that comes. */
  id = 0;
  #resolve: ((ok: boolean) => void) | null = null;
  #onChange: () => void;

  constructor(onChange: () => void = () => {}) {
    this.#onChange = onChange;
  }

  /** Resolves true only from `answer(true)`. A newer request cancels a pending one. */
  ask(options: ConfirmOptions): Promise<boolean> {
    this.answer(false);
    return new Promise<boolean>((resolve) => {
      this.current = options;
      this.id++;
      this.#resolve = resolve;
      this.#onChange();
    });
  }

  /** Confirm (true), or Cancel / Esc / closing the dialog (false). */
  answer(ok: boolean) {
    const resolve = this.#resolve;
    if (!resolve) return;
    this.#resolve = null;
    this.current = null;
    this.#onChange();
    resolve(ok);
  }
}

/** Runs `action` only after a confirmed `ask`. Returns whether it ran. */
export async function confirmThen(ask: () => Promise<boolean>, action: () => unknown): Promise<boolean> {
  if ((await ask()) !== true) return false;
  await action();
  return true;
}
