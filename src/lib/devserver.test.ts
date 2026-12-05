// Run with `npm run test:ui`. Starts the real dev server config (vite.config.ts, as `npm run dev`
// does under `tauri dev`) and checks that dev never relies on emitted-CSS modules.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { createServer, type ViteDevServer } from "vite";

const root = join(import.meta.dirname, "..", "..");
const cache = mkdtempSync(join(process.env.TMPDIR || tmpdir(), "choumai-devserver-test-"));
let server: ViteDevServer;
let base: string;

function components(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? components(join(dir, e.name)) : e.name.endsWith(".svelte") ? [join(dir, e.name)] : [],
  );
}

before(async () => {
  // What tauri sets for its beforeDevCommand; the config must not depend on it.
  Object.assign(process.env, { TAURI_ENV_PLATFORM: "linux", TAURI_ENV_DEBUG: "true", TAURI_ENV_FAMILY: "unix" });
  server = await createServer({
    root,
    configFile: join(root, "vite.config.ts"),
    cacheDir: cache,
    logLevel: "silent",
    server: { port: 0, strictPort: false, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true, include: [] },
  });
  await server.listen();
  // The address the server really bound, not "localhost": on Windows the server may bind
  // ::1 while fetch resolves localhost to 127.0.0.1 (nothing listens there: "fetch failed").
  const addr = server.httpServer!.address();
  assert.ok(addr && typeof addr === "object", "the dev server has no address");
  base = `http://${addr.family === "IPv6" ? `[${addr.address}]` : addr.address}:${addr.port}`;
});

after(async () => {
  await server?.close();
  rmSync(cache, { recursive: true, force: true });
});

test("in dev every component injects its own CSS and imports no ?svelte&type=style module", async () => {
  const files = components(join(root, "src"));
  assert.ok(files.length > 20);
  for (const f of files) {
    const url = "/" + relative(root, f);
    const r = await server.transformRequest(url);
    assert.ok(r, `${url} didn't transform`);
    assert.doesNotMatch(r.code, /type=style/, `${url} imports an emitted-CSS module`);
  }
  const modal = await server.transformRequest("/src/components/GameModal.svelte");
  assert.match(modal!.code, /append_styles/, "GameModal doesn't inject its CSS");
});

test("the dev guard answers style-module requests itself, records them, and sends no-store", async () => {
  const guard = server.config.plugins.find((p) => p.name === "choumai-dev-guard") as { api: { styleRequests: string[] } } | undefined;
  assert.ok(guard, "choumai-dev-guard isn't loaded");
  const url = "/src/components/GameModal.svelte?svelte&type=style&lang.css";
  const r = await fetch(base + url, { headers: { accept: "text/css,*/*;q=0.1" } });
  assert.equal(r.status, 404);
  assert.equal(r.headers.get("cache-control"), "no-store");
  assert.doesNotMatch(await r.text(), /untrack|postcss/i);
  assert.deepEqual(guard.api.styleRequests, [url]);

  // Vite's own no-cache / immutable headers are replaced, for modules and the page alike.
  for (const path of ["/", "/src/main.ts", "/src/components/GameModal.svelte"]) {
    const res = await fetch(base + path);
    assert.equal(res.status, 200, path);
    assert.equal(res.headers.get("cache-control"), "no-store", path);
    await res.arrayBuffer();
  }
});
