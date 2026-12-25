// Dev only: checks that an in-app confirmation is always usable, however soon it follows
// the last one. Used by `npm run check:grid` (scenario "confirm", in WebKitGTK) and by
// `?mock&confirmcheck`, which shows the result as a banner for browser screenshots.
//
// Why (0.5.0, found in the real app): "Import a backup file…" confirms, imports, then shows
// its summary through ui.confirm() again. The import took 177 ms, the first dialog's closing
// animation 140 ms, and the summary came up in that same, still closing dialog: buttons
// disabled on "Working…", ✕ and Esc ignored, the window stuck. This replays that sequence
// with several gaps between the answer and the next request, the overlay of an import
// (ui.replacing) in between, and tries every way of answering the second dialog.

import { ui } from "../lib/stores/ui.svelte";

export interface ConfirmCheck {
  errors: string[];
  /** One line per case, for the result banner and check:grid's output. */
  cases: string[];
}

/** Gaps between answering one confirm and asking the next (ms): at once, inside the closing
 *  animation (140 ms), and after it. */
const GAPS = [0, 60, 400];

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function waitFor<T>(what: () => T | null | undefined, ms = 3000): Promise<T | null> {
  const until = Date.now() + ms;
  for (;;) {
    const v = what();
    if (v) return v;
    if (Date.now() > until) return null;
    await sleep(20);
  }
}

/** The open dialog with this title (a closing one may still be in the page next to it). */
function dialog(title: string): HTMLElement | null {
  return [...document.querySelectorAll<HTMLElement>(".dialog")].find((d) => d.querySelector("h2")?.textContent === title) ?? null;
}

const primary = (d: HTMLElement) => d.querySelector<HTMLButtonElement>("footer .btn.primary");
const cancel = (d: HTMLElement) => d.querySelector<HTMLButtonElement>("footer .btn:not(.primary)");

/** Headless compositors can throttle animation frames: finish what's running, so "is the old
 *  dialog gone?" doesn't depend on how fast this machine animates. */
function finishAnimations() {
  for (const a of document.getAnimations()) {
    try {
      a.finish();
    } catch {
      /* an infinite animation (a spinner): leave it */
    }
  }
}

type Answer = "confirm" | "cancel" | "close" | "escape";

/** Asks, answers with the confirm button, waits `gap` ms (with the import overlay up), asks
 *  again and answers the second dialog with `how`. */
async function sequence(gap: number, how: Answer, errors: string[]): Promise<void> {
  const name = `gap ${gap} ms, second answered with ${how}`;
  const fail = (text: string) => void errors.push(`${name}: ${text}`);

  const first = ui.confirm({ title: `First (${name})`, message: "Replace your library?", confirmLabel: "Import backup", danger: true });
  const d1 = await waitFor(() => dialog(`First (${name})`));
  if (!d1) return fail("the first dialog never appeared");
  primary(d1)?.click();
  const went = await Promise.race([first, sleep(500).then(() => null)]);
  if (went !== true) {
    fail(went === null ? `its confirm button didn't answer the first dialog (it says "${primary(d1)?.textContent?.trim()}"${primary(d1)?.disabled ? ", disabled" : ""})` : "the first confirm didn't resolve true");
    ui.answerConfirm(false);
    return;
  }

  // What the import does in between: the overlay covers the app, then goes away.
  ui.replacing = "import";
  await sleep(gap);
  ui.replacing = "";

  let answered: boolean | null = null;
  const second = ui.confirm({ title: `Second (${name})`, message: "Library imported.", confirmLabel: "Reload" }).then((ok) => (answered = ok));
  const d2 = await waitFor(() => dialog(`Second (${name})`));
  if (!d2) return fail("the second dialog never appeared");
  await sleep(60); // let it render its buttons

  const ok = primary(d2);
  const no = cancel(d2);
  if (!ok || !no) return fail("the second dialog has no buttons");
  if (ok.textContent?.trim() !== "Reload") fail(`the confirm button says "${ok.textContent?.trim()}", not "Reload" (a reused dialog still "Working…"?)`);
  if (ok.disabled) fail("the confirm button is disabled");
  if (no.disabled) fail("the Cancel button is disabled");
  if (document.querySelector(".overlay")) fail("the import overlay is still up");

  if (how === "confirm") ok.click();
  else if (how === "cancel") no.click();
  else if (how === "close") d2.querySelector<HTMLButtonElement>("header .close")?.click();
  else window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));

  await Promise.race([second, sleep(500)]);
  if (answered === null) {
    fail(`${how} didn't answer the second dialog: it's stuck`);
    ui.answerConfirm(false); // don't leave it open for the next case
    await second;
  } else if (answered !== (how === "confirm")) {
    fail(`${how} answered ${answered}`);
  }
}

/** Runs every case. Waits for the app first (ConfirmHost renders the dialogs). */
export async function checkConfirmDialogs(): Promise<ConfirmCheck> {
  const errors: string[] = [];
  const cases: string[] = [];
  if (!(await waitFor(() => document.querySelector("#app")?.firstElementChild, 10000))) return { errors: ["the app didn't mount"], cases };

  const answers: Answer[] = ["confirm", "cancel", "close", "escape"];
  for (const [i, gap] of GAPS.entries()) {
    // Every gap with the confirm button; the other ways of answering take turns.
    for (const how of new Set<Answer>(["confirm", answers[1 + (i % 3)]])) {
      const before = errors.length;
      await sequence(gap, how, errors);
      cases.push(`${errors.length === before ? "✓" : "✗"} ${gap} ms/${how}`);
      // Once dialogs are stuck every later case fails the same way: stop, the point is made.
      if (errors.length >= 3) return { errors, cases: [...cases, "stopped after 3 problems"] };
    }
  }

  // Closed dialogs are destroyed, not left behind.
  await sleep(200);
  finishAnimations();
  await sleep(100);
  const left = document.querySelectorAll(".dialog").length;
  if (left) errors.push(`${left} dialog(s) still in the page after every confirm was answered`);
  if (ui.confirmRequest) errors.push("a confirm request is still open");
  return { errors, cases };
}

/** `?confirmcheck`: run the check and show the result as a banner. */
export async function showConfirmCheck() {
  const r = await checkConfirmDialogs();
  const el = document.createElement("div");
  el.id = "confirm-check";
  el.textContent = (r.errors.length ? `✗ ${r.errors.join(" | ")}` : "✓ confirm dialogs OK") + ` · ${r.cases.join(", ")}`;
  Object.assign(el.style, {
    position: "fixed", left: "0", right: "0", bottom: "0", zIndex: "9999", padding: "6px 12px",
    font: "13px monospace", color: "#fff", background: r.errors.length ? "#a33" : "#2a6",
  });
  document.body.append(el);
  console.info("[choumai] confirm check", r);
}
