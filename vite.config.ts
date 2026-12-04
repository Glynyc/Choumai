import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const host = process.env.TAURI_DEV_HOST;

// Dev server only: `/__dev/hold?ms=N` answers after N ms (max 5 s) with a 1×1 GIF.
// `?mock&layoutcheck` loads it to hold the page's load event until its layout check
// has drawn a banner, so `firefox --headless --screenshot` captures the result.
const devHold: Plugin = {
  name: "choumai-dev-hold",
  apply: "serve",
  configureServer(server) {
    server.middlewares.use("/__dev/hold", (req, res) => {
      const ms = Math.min(
        5000,
        Number(new URL(req.url ?? "", "http://x").searchParams.get("ms")) || 0,
      );
      setTimeout(() => {
        res.setHeader("Content-Type", "image/gif");
        res.end(Buffer.from("R0lGODlhAQABAAAAACwAAAAAAQABAAA=", "base64"));
      }, ms);
    });
  },
};

/** A request for a component's emitted-CSS module (`X.svelte?svelte&type=style&lang.css`). */
export const STYLE_MODULE_RE = /\.svelte\?(?:[^#]*&)?svelte&type=style/;

/**
 * Dev server only, for the webview's sake:
 * - Every response is `Cache-Control: no-store`. Vite sends `no-cache` (revalidate), but
 *   WebKitGTK's network cache also remembers each page's subresources and re-requests them
 *   speculatively on the next load ("speculative revalidation"), even ones the new code no
 *   longer imports. That is how a style URL from a session before the emitCss fix reached
 *   PostCSS again: nothing in the page asked for it. With no-store there is nothing to replay.
 * - Style-module requests are never handed to Vite (it would read the raw .svelte file as CSS).
 *   Each one is logged with the headers that say who sent it, recorded in `api.styleRequests`
 *   (check:grid fails if any arrive) and answered with 404.
 */
const devGuard: Plugin & { api: { styleRequests: string[] } } = {
  name: "choumai-dev-guard",
  apply: "serve",
  api: { styleRequests: [] },
  configureServer(server) {
    server.middlewares.use((req, res, next) => {
      const setHeader = res.setHeader.bind(res);
      res.setHeader = (name, value) =>
        setHeader(name, name.toLowerCase() === "cache-control" ? "no-store" : value);
      const writeHead = res.writeHead.bind(res) as (...a: unknown[]) => typeof res;
      res.writeHead = ((...args: unknown[]) => {
        for (const a of args)
          if (a && typeof a === "object" && !Array.isArray(a))
            for (const k of Object.keys(a)) if (k.toLowerCase() === "cache-control") delete (a as Record<string, unknown>)[k];
        setHeader("Cache-Control", "no-store");
        return writeHead(...args);
      }) as typeof res.writeHead;
      setHeader("Cache-Control", "no-store");

      if (req.url && STYLE_MODULE_RE.test(req.url)) {
        const h = req.headers;
        const from = [`referer ${h.referer ?? "none"}`, `accept ${h.accept ?? "none"}`, `dest ${h["sec-fetch-dest"] ?? "none"}`, `purpose ${h.purpose ?? h["sec-purpose"] ?? "none"}`];
        devGuard.api.styleRequests.push(req.url);
        server.config.logger.warn(
          `[choumai] Ignored a request for an emitted-CSS module, which dev never serves: ${req.url} (${from.join(", ")}). ` +
            `Components inject their own CSS in dev, so this is a stale request (e.g. replayed from the webview's cache); the page is unaffected.`,
          { timestamp: true },
        );
        res.statusCode = 404;
        res.setHeader("Content-Type", "text/plain");
        res.end("Component CSS is injected by the component's JS in dev.");
        return;
      }
      next();
    });
  },
};

/**
 * Every bare import in src/ (checked by src/lib/deps.test.ts). Pre-bundled when the dev
 * server starts, so Vite never discovers a dependency mid-session and force-reloads the page
 * (that reload is what broke a check:grid case). vite-plugin-svelte adds Svelte's internals.
 */
export const APP_DEPS = [
  "svelte",
  "svelte/transition",
  "@tauri-apps/api/core",
  "@tauri-apps/api/event",
  "@tauri-apps/api/mocks",
  "@tauri-apps/plugin-dialog",
  "@tauri-apps/plugin-opener",
];

// Tauri expects a fixed port and shouldn't have the terminal cleared.
export default defineConfig(({ command }) => ({
  // A Vite process other than `tauri dev` (check:grid, headless screenshots) uses its own
  // cache dir, so it can never rewrite the optimized deps a running dev server is serving.
  cacheDir: process.env.CHOUMAI_VITE_CACHE_DIR || "node_modules/.vite",
  plugins: [
    svelte({
      // Dev: each component injects its own CSS from its JS module. With emitted CSS, styles
      // are separate `X.svelte?svelte&type=style&lang.css` modules whose content exists only
      // in vite-plugin-svelte's in-memory cache, filled when that component's JS is compiled
      // in the same server process. Any style request that misses the cache (a compile error
      // during an edit, or a request that reaches a fresh or restarted server before the
      // component's JS) makes Vite read the raw .svelte file as CSS: "[postcss] Unknown word
      // untrack" (GameModal's first import), or a component whose styles never load (the
      // one-column grid). Builds compile in one pass, so they keep a real CSS file.
      emitCss: command === "build",
    }),
    devHold,
    devGuard,
  ],
  optimizeDeps: {
    // Scan all of src (not just what index.html reaches), and pre-bundle the known deps.
    entries: ["index.html", "src/**/*.svelte", "src/**/*.ts", "!src/**/*.test.ts"],
    include: APP_DEPS,
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**", "**/dev-data/**", "**/.container/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
}));
