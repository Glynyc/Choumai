// Run with `npm run test:ui`.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { ConfirmQueue, confirmThen } from "./confirm.ts";

const opts = { title: "Disconnect?", message: "Sure?", danger: true };

test("a cancelled confirm never runs the action", async () => {
  for (const how of ["cancel", "esc", "close"]) {
    const q = new ConfirmQueue();
    let ran = 0;
    const done = confirmThen(() => q.ask(opts), () => ran++);
    assert.equal(q.current?.title, "Disconnect?");
    q.answer(false); // Cancel, Esc and the close button all answer false
    assert.equal(await done, false, how);
    assert.equal(ran, 0, how);
    assert.equal(q.current, null);
  }
});

test("confirming runs the action once; a newer request cancels a pending one", async () => {
  const q = new ConfirmQueue();
  let ran = 0;
  const first = confirmThen(() => q.ask(opts), () => ran++);
  const second = confirmThen(() => q.ask({ ...opts, title: "Second" }), () => (ran += 10));
  assert.equal(await first, false, "superseded");
  q.answer(true);
  q.answer(true); // a double click must not run it twice
  assert.equal(await second, true);
  assert.equal(ran, 10);
});

test("a truthy non-boolean (like a native confirm Promise) is not a yes", async () => {
  let ran = false;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  assert.equal(await confirmThen(async () => Promise.resolve({}) as any, () => (ran = true)), false);
  assert.equal(ran, false);
});

test("no native confirm() anywhere in the app", () => {
  const root = join(import.meta.dirname, "..");
  const offenders: string[] = [];
  const walk = (dir: string) => {
    for (const f of readdirSync(dir)) {
      const p = join(dir, f);
      if (statSync(p).isDirectory()) walk(p);
      else if (/\.(svelte|ts)$/.test(f) && !f.endsWith(".test.ts")) {
        readFileSync(p, "utf8")
          .split("\n")
          .forEach((line, i) => {
            const code = line.trim();
            if (code.startsWith("//") || code.startsWith("*")) return;
            if (/^(async\s+)?confirm\(.*\{$/.test(code)) return; // a method definition, e.g. ui.confirm itself
            if (/(?<![.\w]|function )confirm\(/.test(code)) offenders.push(`${p}:${i + 1}: ${line.trim()}`);
          });
      }
    }
  };
  walk(root);
  assert.deepEqual(offenders, [], "use ui.confirm() (in-app dialog) instead");
});

// 0.5.0 (found in the real app): "Import a backup file…" asks, imports, then shows its summary
// through ui.confirm() again. The import took 177 ms, the first dialog's closing animation
// 140 ms: Svelte hadn't destroyed the closing dialog yet, so the summary was shown in the same
// ConfirmDialog instance, still in its "Working…" state (buttons disabled, ✕ and Esc ignored),
// and the window was stuck. Every request must get a dialog of its own.
test("every request has its own id, so a dialog is never reused for the next one", async () => {
  const q = new ConfirmQueue();
  const first = q.ask(opts);
  const firstId = q.id;
  q.answer(true);
  assert.equal(await first, true);
  const second = q.ask(opts); // the same options object, straight after the first answer
  assert.notEqual(q.id, firstId);
  const secondId = q.id;
  q.ask(opts); // superseding a pending request is a new request too
  assert.equal(await second, false);
  assert.notEqual(q.id, secondId);
});

test("ConfirmHost creates a new dialog per request (keyed by the request id)", () => {
  const host = readFileSync("src/components/ConfirmHost.svelte", "utf8");
  assert.match(host, /\{#key ui\.confirmId\}\s*<ConfirmDialog[\s\S]*?\/>\s*\{\/key\}/);
  const store = readFileSync("src/lib/stores/ui.svelte.ts", "utf8");
  assert.match(store, /this\.confirmId = this\.#confirms\.id/);
});
