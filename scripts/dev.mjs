#!/usr/bin/env node
// `npm run dev` (also tauri dev's beforeDevCommand): starts Vite, first clearing its cache
// if the inputs it was built from changed since the last start.
//
// Vite re-optimizes on a lockfile change by itself; this also covers package.json, the
// Vite/Svelte configs and the installed versions of vite, svelte and vite-plugin-svelte
// (e.g. an `npm install` while a dev server was running), and states what it did, so a
// stale cache can't be the explanation for a broken dev page.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const cacheDir = process.env.CHOUMAI_VITE_CACHE_DIR || join(root, "node_modules", ".vite");
const stampFile = join(root, "node_modules", ".choumai-vite-stamp");

const read = (p) => (existsSync(join(root, p)) ? readFileSync(join(root, p)) : Buffer.from("missing"));
const version = (pkg) => {
  try {
    return JSON.parse(readFileSync(join(root, "node_modules", pkg, "package.json"), "utf8")).version;
  } catch {
    return "missing";
  }
};

const inputs = {
  files: ["package.json", "package-lock.json", "vite.config.ts", "svelte.config.js"].map(
    (f) => `${f}:${createHash("sha256").update(read(f)).digest("hex").slice(0, 16)}`,
  ),
  versions: ["vite", "svelte", "@sveltejs/vite-plugin-svelte"].map((p) => `${p}@${version(p)}`),
  node: process.version,
};
const stamp = JSON.stringify(inputs);
const previous = existsSync(stampFile) ? readFileSync(stampFile, "utf8") : null;

if (process.env.CHOUMAI_VITE_CACHE_DIR) {
  // A throwaway cache (check:grid, screenshots): nothing to guard.
} else if (previous !== stamp) {
  const why = previous === null ? "no record of the last start" : changed(JSON.parse(previous), inputs);
  rmSync(cacheDir, { recursive: true, force: true });
  writeFileSync(stampFile, stamp);
  console.log(`[choumai] Cleared the Vite cache (${why}).`);
} else {
  console.log("[choumai] Vite cache is current.");
}
console.log(`[choumai] ${inputs.versions.join(", ")}, node ${process.version}`);

function changed(a, b) {
  const diff = [...b.files, ...b.versions, b.node].filter((x) => ![...a.files, ...a.versions, a.node].includes(x));
  return `changed: ${diff.map((d) => d.replace(/:[0-9a-f]+$/, "")).join(", ")}`;
}

const vite = spawn(process.execPath, [join(root, "node_modules", "vite", "bin", "vite.js"), ...process.argv.slice(2)], {
  cwd: root,
  stdio: "inherit",
});
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(sig, () => vite.kill(sig));
vite.on("exit", (code, sig) => process.exit(code ?? (sig ? 1 : 0)));
