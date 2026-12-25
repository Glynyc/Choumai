#!/usr/bin/env node
// Inner half of `npm run check:grid`. Don't run this directly: scripts/check-grid.mjs
// starts it inside dbus-run-session with a throwaway HOME/XDG_* environment, and
// this script refuses to run anywhere else (see assertIsolated).
//
// Starts the Vite dev server (demo data via `?mock`) and a headless kwin_wayland
// on a private socket, then loads the page in WebKitGTK at several window sizes
// and scenarios and asserts: a multi-column CSS grid, every card the same size,
// the expected number of columns, rows aligned, nothing wider than its column.
// Scenario "modal" checks the detail modal's right panel instead (src/dev/layout-check.ts).
// Scenario "confirm" checks confirm dialogs asked in quick succession (src/dev/confirm-check.ts).

import { spawn } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const screens = join(root, "dev-data", "screens");
const SOCKET = "wayland-check";

// Must match CoverGrid.svelte: minmax(var(--tile), 1fr), column gap 22px; App's .content pads 28px each side.
// Tile sizes: library.svelte.ts TILE_DEFAULT / TILE_MIN / TILE_MAX (the toolbar slider).
const MIN_CARD = 168;
const TILE_MIN = 120;
const TILE_MAX = 280;
const GAP = 22;
const PAD = 28 * 2;
const SCROLLBAR = 10;

const CASES = [
  { w: 1320, h: 840, scenario: "initial" }, // default window size
  { w: 1320, h: 840, scenario: "switch" },
  { w: 1320, h: 840, scenario: "long" },
  { w: 900, h: 700, scenario: "initial" },
  { w: 1900, h: 1000, scenario: "initial" },
  // Tile size slider at both ends (set through the mock backend's settings).
  { w: 1320, h: 840, scenario: "initial", tile: TILE_MIN },
  { w: 1320, h: 840, scenario: "initial", tile: TILE_MAX },
  { w: 900, h: 700, scenario: "initial", tile: TILE_MAX },
  // Detail modal right panel (src/dev/layout-check.ts): one scroll area, nothing overlapping.
  { w: 1320, h: 840, scenario: "modal" },
  { w: 1000, h: 700, scenario: "modal" },
  { w: 1000, h: 560, scenario: "modal" },
  { w: 2560, h: 1440, scenario: "modal" },
  // A confirm that follows another at once is a usable dialog of its own (src/dev/confirm-check.ts).
  { w: 1320, h: 840, scenario: "confirm" },
  // Hovering a card must not change how its neighbours are drawn (scripts/grid_hover.py).
  { w: 1320, h: 840, scenario: "hover" },
];
// CHOUMAI_GRID_ONLY=hover,hover:noglow,… runs just those scenarios (at 1320×840 if not listed above).
const ONLY = (process.env.CHOUMAI_GRID_ONLY ?? "").split(",").filter(Boolean);
const RUN = ONLY.length ? ONLY.map((s) => CASES.find((c) => c.scenario === s && !c.tile) ?? { w: 1320, h: 840, scenario: s }) : CASES;
const isHover = (s) => s.split(":")[0] === "hover";

const near = (a, b) => Math.abs(a - b) <= 1;
const tracksOf = (r) => r.columns.split(" ").filter(Boolean).length;

function check(r, scenario, minCard = MIN_CARD) {
  const errors = [];
  if (r.error) return [r.error];
  if (scenario === "modal" || scenario === "confirm") return r.errors;
  if (isHover(scenario)) {
    // The hovered card's glow may tint a neighbour's edge faintly; anything stronger means the
    // neighbour itself was drawn differently (WebKitGTK redrew it a pixel larger while composited).
    const errors = [...r.errors];
    if (!errors.length && r.blank) errors.push("the captured frames are blank: nothing to compare");
    if (!errors.length && r.noise > 50) errors.push(`the page wasn't still before the hover (${r.noise} px changed)`);
    for (const f of r.frames ?? [])
      for (const [name, d] of Object.entries(f.frames))
        if (d.cover.strong > 0)
          errors.push(`card ${f.who} of the hovered one (image ${f.natural?.join("×")}) changed while it was hovered: ${d.cover.strong} px by up to ${d.cover.max}/255 at "${name}", box ${JSON.stringify(d.cover.bbox)} of ${d.cover.size.join("×")} (left half ${d.cover.left}, right half ${d.cover.right})`);
    return errors;
  }
  // NSFW blur must survive other cover filters (e.g. the "Not installed" dimming once replaced it).
  for (const [i, k] of r.cards.entries()) {
    if (k.blurred && !/blur\(/.test(k.filter)) errors.push(`card ${i}: blurred cover has no blur filter (filter: ${k.filter})`);
    if (k.blurred && !k.framed) errors.push(`card ${i}: blurred cover isn't in a clipping frame on its own layer`);
  }
  if (!r.cards.some((k) => k.blurred)) errors.push("no blurred cover: the demo data should blur some (NSFW blur on by default)");
  const cards = r.cards;
  if (r.display !== "grid") errors.push(`grid container has display: ${r.display}`);
  if (cards.length < 2) return [...errors, `only ${cards.length} card(s) rendered`];

  const tracks = r.columns.split(" ").filter(Boolean).length;
  const width = r.viewport[0] - PAD;
  const expected = Math.max(1, Math.floor((width - SCROLLBAR + GAP) / (minCard + GAP)));
  const most = Math.max(1, Math.floor((width + GAP) / (minCard + GAP)));
  if (tracksOf(r) > most) errors.push(`${tracksOf(r)} column tracks, at most ${most} fit cards of at least ${minCard}px`);
  if (r.cards[0] && r.cards[0].card.w < minCard - 1) errors.push(`cards are ${r.cards[0].card.w.toFixed(1)}px, narrower than the tile size ${minCard}px`);
  if (tracks < expected) errors.push(`${tracks} column track(s), expected at least ${expected} (columns: ${r.columns})`);

  const firstTop = cards[0].card.y;
  const firstRow = cards.filter((k) => near(k.card.y, firstTop)).length;
  if (firstRow < Math.min(expected, cards.length)) errors.push(`first row holds ${firstRow} card(s), expected ${Math.min(expected, cards.length)}`);

  const { w, h } = cards[0].card;
  const ch = cards[0].cover.h;
  cards.forEach((k, i) => {
    if (!near(k.card.w, w) || !near(k.card.h, h)) errors.push(`card ${i} is ${k.card.w.toFixed(1)}×${k.card.h.toFixed(1)}, card 0 is ${w.toFixed(1)}×${h.toFixed(1)}`);
    if (!near(k.cover.h, ch)) errors.push(`cover ${i} is ${k.cover.h.toFixed(1)}px tall, cover 0 is ${ch.toFixed(1)}px`);
    if (!near(k.cover.h, k.cover.w * 1.5)) errors.push(`cover ${i} is not 2:3 (${k.cover.w.toFixed(1)}×${k.cover.h.toFixed(1)})`);
  });
  if (w > width / Math.max(1, tracks) + 1) errors.push(`cards (${w.toFixed(1)}px) are wider than a column`);
  const lefts = new Set(cards.map((k) => Math.round(k.card.x)));
  if (lefts.size !== Math.min(tracks, cards.length)) errors.push(`cards sit at ${lefts.size} x position(s), grid has ${tracks} column(s)`);
  return errors;
}

function run(cmd, args, env) {
  return new Promise((resolve, reject) => {
    const p = spawn(cmd, args, { env: { ...process.env, ...env }, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    p.on("error", reject);
    p.on("close", (code) => (code === 0 ? resolve(out) : reject(new Error(`${cmd} exited with ${code}\n${err.slice(-2000)}`))));
  });
}

async function waitForSocket(runtimeDir, kwin) {
  for (let i = 0; i < 100; i++) {
    if (existsSync(join(runtimeDir, SOCKET))) return;
    if (kwin.exitCode !== null) throw new Error(`kwin_wayland exited early (${kwin.exitCode})`);
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("kwin_wayland didn't create its socket within 10s");
}

/** The outer script sets CHOUMAI_GRID_SANDBOX to the temp root and points HOME/XDG_* inside it. */
function assertIsolated() {
  const box = process.env.CHOUMAI_GRID_SANDBOX;
  const inside = (v) => !!box && !!process.env[v] && process.env[v].startsWith(box + "/");
  const vars = ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR"];
  const bad = vars.filter((v) => !inside(v));
  if (!process.env.DBUS_SESSION_BUS_ADDRESS) bad.push("DBUS_SESSION_BUS_ADDRESS (no private bus)");
  if (process.env.DBUS_SESSION_BUS_ADDRESS === process.env.CHOUMAI_GRID_HOST_BUS) bad.push("DBUS_SESSION_BUS_ADDRESS (desktop bus)");
  for (const v of ["WAYLAND_DISPLAY", "DISPLAY", "WAYLAND_SOCKET"]) if (process.env[v]) bad.push(v);
  if (bad.length) {
    console.error(`check-grid-inner: not isolated (${bad.join(", ")}). Run \`npm run check:grid\` instead.`);
    process.exit(2);
  }
}

async function main() {
  assertIsolated();
  mkdirSync(screens, { recursive: true });
  const runtimeDir = process.env.XDG_RUNTIME_DIR;
  // Its own Vite cache inside the sandbox: never rewrites (or reads a half-written) cache that a
  // running `tauri dev` is serving from, and starts from a known state on every run.
  const server = await createServer({
    root,
    logLevel: "error",
    cacheDir: join(process.env.CHOUMAI_GRID_SANDBOX, "vite-cache"),
    server: { port: 0, strictPort: false },
  });
  // Count the full-page reloads Vite sends (e.g. after re-optimizing dependencies): a case
  // that saw one is re-run instead of failing with "Completion handler … no longer reachable".
  let reloads = 0;
  for (const channel of [server.ws, server.environments?.client?.hot]) {
    if (!channel?.send) continue;
    const send = channel.send.bind(channel);
    channel.send = (payload, ...rest) => {
      if (payload?.type === "full-reload") reloads++;
      return send(payload, ...rest);
    };
  }
  let kwin;
  try {
    await server.listen();
    // Wait until the dependency scan and pre-bundling are done before the first page loads.
    const optimizer = server.environments?.client?.depsOptimizer;
    await optimizer?.scanProcessing;
    await server.warmupRequest?.("/src/main.ts");
    // The pre-bundle is committed shortly after the scan: wait until nothing is pending.
    for (let i = 0; optimizer && i < 150; i++) {
      const m = optimizer.metadata;
      if (Object.keys(m.optimized).length > 0 && Object.keys(m.discovered).length === 0) break;
      await new Promise((r) => setTimeout(r, 100));
    }
    const url = `${server.resolvedUrls.local[0]}?mock`;

    kwin = spawn("kwin_wayland", ["--virtual", "--no-lockscreen", "--socket", SOCKET, "--width", "2600", "--height", "1500"], {
      env: process.env,
      stdio: "ignore",
    });
    kwin.on("error", (e) => console.error(`Can't start kwin_wayland: ${e.message}`));
    await waitForSocket(runtimeDir, kwin);

    let failed = 0;
    for (const c of RUN) {
      const name = `${c.scenario.replaceAll(":", "-")}-${c.w}x${c.h}${c.tile ? `-tile${c.tile}` : ""}`;
      const png = join(screens, `check-grid-${name}.png`);
      const probe = () =>
        run("python3", [join(root, "scripts", "grid_probe.py"), c.tile ? `${url}&set=tile_size:${c.tile}` : isHover(c.scenario) ? `${url}&set=nsfw_blur:false` : url, c.w, c.h, c.scenario, isHover(c.scenario) ? png.replace(/\.png$/, "") : png].map(String), {
          WAYLAND_DISPLAY: SOCKET,
          GDK_BACKEND: "wayland",
        });
      const before = reloads;
      let out;
      try {
        out = await probe();
      } catch (e) {
        if (reloads === before) throw e;
      }
      if (reloads !== before) {
        console.log(`  (Vite reloaded the page during ${name}; running it again)`);
        out = await probe();
      }
      const r = JSON.parse(out.trim().split("\n").at(-1));
      const errors = check(r, c.scenario, c.tile ?? MIN_CARD);
      const tracks = r.columns?.split(" ").filter(Boolean).length ?? 0;
      if (errors.length) {
        failed++;
        console.log(`✗ ${name}: ${errors.length} problem(s)`);
        for (const e of errors.slice(0, 8)) console.log(`    ${e}`);
        if (isHover(c.scenario)) console.log(`    frames: ${png.replace(/\.png$/, "")}-<before|in-mid|on|out-mid|after>.png`);
        if (c.scenario === "modal" && r.panel)
          console.log(`    measured: panel ${r.panel.h}px, fixed part ${r.fixed.h}px, runner area ${r.scroll.h}px (content ${r.scroll.content}px)${r.compact ? ", collapsed" : ""}`);
        if (!isHover(c.scenario)) console.log(`    screenshot: ${png}`);
      } else if (isHover(c.scenario)) {
        const faint = Math.max(0, ...r.frames.flatMap((f) => Object.values(f.frames).map((d) => d.cover.max)));
        console.log(`✓ ${name}: ${r.frames.length} neighbours unchanged while card ${r.target} lifts and settles (${r.hover} hover; glow tint at most ${faint}/255)`);
      } else if (c.scenario === "confirm") {
        console.log(`✓ ${name}: every confirm dialog could be answered (${r.cases.join(", ")})`);
      } else if (c.scenario === "modal") {
        console.log(`✓ ${name}: one scroll area, no overlap (fixed ${r.fixed.h}px, runner area ${r.scroll.h}px${r.compact ? ", runner settings collapsed" : ""})`);
      } else {
        console.log(`✓ ${name}: ${tracks} columns, ${r.cards.length} equal cards (${r.cards[0].card.w.toFixed(0)}×${r.cards[0].card.h.toFixed(0)})`);
      }
    }
    // Dev injects component CSS from each component's JS (vite.config.ts), so the page must
    // never request an emitted-CSS module. The dev guard records any that arrive.
    const styleRequests = server.config.plugins.find((p) => p.name === "choumai-dev-guard")?.api?.styleRequests;
    if (!styleRequests) {
      failed++;
      console.log("✗ dev guard: the choumai-dev-guard plugin isn't loaded (vite.config.ts)");
    } else if (styleRequests.length) {
      failed++;
      console.log(`✗ dev CSS: the page requested ${styleRequests.length} emitted-CSS module(s), e.g. ${styleRequests[0]}`);
    } else {
      console.log("✓ dev CSS: no ?svelte&type=style requests");
    }
    if (failed) {
      console.log(`\nGrid check failed (${failed} problem case(s); ${RUN.length} layout cases ran).`);
      process.exitCode = 1;
    } else {
      console.log(`\nGrid and modal layout checks passed (WebKitGTK, ${RUN.length} cases).`);
    }
  } finally {
    // The outer script also kills everything left in the sandbox and deletes it.
    kwin?.kill();
    await server.close();
  }
}

main().catch((e) => {
  console.error(e.message ?? e);
  process.exit(1);
});
