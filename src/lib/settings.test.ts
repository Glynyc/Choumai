// Run with `npm run test:ui`. The backend only stores settings keys on its allow-list
// (src-tauri/src/db/settings.rs ALLOWED); a key missing there fails silently in the real
// app while the browser mock accepts anything (Continue playing's collapsed state once did).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..", "..");
const read = (p: string) => readFileSync(join(root, p), "utf8");

function allowed(): Set<string> {
  const m = read("src-tauri/src/db/settings.rs").match(/const ALLOWED: &\[&str\] = &\[([\s\S]*?)\];/);
  assert.ok(m, "ALLOWED not found");
  return new Set([...m[1].matchAll(/^\s*"([a-z_]+)"/gm)].map((x) => x[1]));
}

/** Keys the frontend writes: the typed key unions of the stores, and literal setSetting calls. */
function written(): Set<string> {
  const keys = new Set<string>();
  const union = (text: string, fn: string) => {
    const m = text.match(new RegExp(`${fn}\\(\\s*key:\\s*((?:"[a-z_]+"\\s*\\|?\\s*)+)`));
    assert.ok(m, `${fn}(key: …) union not found`);
    for (const k of m[1].matchAll(/"([a-z_]+)"/g)) keys.add(k[1]);
  };
  union(read("src/lib/stores/library.svelte.ts"), "savePref");
  union(read("src/lib/stores/vndb.svelte.ts"), "save");
  for (const f of ["src/components/VndbAccount.svelte", "src/components/WindowSettings.svelte"]) {
    for (const m of read(f).matchAll(/setSetting\("([a-z_]+)"/g)) keys.add(m[1]);
    for (const m of read(f).matchAll(/save\("([a-z_]+)"/g)) keys.add(m[1]);
  }
  return keys;
}

test("every settings key the frontend saves is allowed by the backend", () => {
  const ok = allowed();
  assert.deepEqual([...written()].filter((k) => !ok.has(k)).sort(), []);
  assert.ok(ok.has("continue_collapsed"));
  for (const k of ["start_maximized", "tray_enabled", "tray_close", "tray_minimize"]) assert.ok(written().has(k), k);
});
