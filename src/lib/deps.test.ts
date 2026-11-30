// Run with `npm run test:ui`. Guards the dev-server fixes in vite.config.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..", "..");
const config = readFileSync(join(root, "vite.config.ts"), "utf8");

function sourceFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return sourceFiles(p);
    return /\.(ts|svelte)$/.test(e.name) && !e.name.endsWith(".test.ts") ? [p] : [];
  });
}

/** Bare module specifiers imported anywhere in src/ (static, side-effect and dynamic imports). */
function bareImports(): Set<string> {
  const out = new Set<string>();
  const re = /(?:\bfrom\s*|\bimport\s*\(\s*|^\s*import\s+)["']([^"'./][^"']*)["']/gm;
  const pkg = /^(@[\w.-]+\/)?[\w.-]+(\/[\w.-]+)*$/;
  for (const f of sourceFiles(join(root, "src"))) {
    const text = readFileSync(f, "utf8");
    // In components, only the <script> blocks hold imports (markup can say "from …").
    const code = f.endsWith(".svelte") ? [...text.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g)].map((m) => m[1]).join("\n") : text;
    for (const m of code.matchAll(re)) if (!m[1].startsWith("node:") && pkg.test(m[1])) out.add(m[1]);
  }
  return out;
}

test("APP_DEPS lists exactly the bare imports in src/, so Vite never discovers one mid-session", () => {
  const list = config.match(/APP_DEPS = \[([^\]]*)\]/);
  assert.ok(list, "APP_DEPS not found in vite.config.ts");
  const deps = new Set([...list[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]));
  const used = bareImports();
  assert.deepEqual([...used].filter((d) => !deps.has(d)).sort(), [], "imported but missing from APP_DEPS");
  assert.deepEqual([...deps].filter((d) => !used.has(d)).sort(), [], "in APP_DEPS but no longer imported");
});

test("dev injects component CSS (no separate style modules); builds emit a CSS file", () => {
  assert.match(config, /emitCss:\s*command === "build"/);
  assert.match(config, /include:\s*APP_DEPS/);
});
