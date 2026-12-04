#!/usr/bin/env node
// Builds the AppImage inside a rootless Podman container running Ubuntu 22.04
// (container/appimage.Containerfile), so it needs glibc 2.35 instead of the build machine's.
// Called by scripts/release.mjs; extra arguments are passed on to `tauri build`.
//
// Everything stays inside the project folder (all gitignored):
//   .container/cargo-home, .container/npm-cache, .container/home (Tauri's linuxdeploy download)
//   .container/node_modules   the container's own node_modules (host binaries aren't shared)
//   src-tauri/target-appimage the container's Cargo target dir; the AppImage ends up in
//                             src-tauri/target-appimage/release/bundle/appimage/
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const targetDir = join(root, "src-tauri", "target-appimage");
const containerfile = join(root, "container", "appimage.Containerfile");
const inside = "/build/choumai";

function run(cmd, args) {
  return new Promise((done) => {
    const child = spawn(cmd, args, { cwd: root, stdio: "inherit" });
    child.on("error", (e) => {
      console.error(`[choumai] can't run ${cmd}: ${e.message}`);
      done(1);
    });
    child.on("exit", (c) => done(c ?? 1));
  });
}

/** Builds the AppImage; resolves to the exit code. */
export async function buildAppImage(extraArgs = []) {
  if (spawnSync("podman", ["--version"], { stdio: "ignore" }).status !== 0) {
    console.error("[choumai] Podman is needed to build the AppImage: sudo dnf install podman");
    return 1;
  }
  const hash = createHash("sha256").update(readFileSync(containerfile)).digest("hex").slice(0, 12);
  const image = `localhost/choumai-appimage:${hash}`;
  if (spawnSync("podman", ["image", "exists", image]).status !== 0) {
    console.log(`[choumai] Building the Ubuntu 22.04 build image ${image} (first time only)…`);
    const code = await run("podman", ["build", "-t", image, "-f", containerfile, join(root, "container")]);
    if (code !== 0) return code;
  }

  for (const d of ["cargo-home", "npm-cache", "home", "node_modules"]) mkdirSync(join(root, ".container", d), { recursive: true });
  mkdirSync(join(root, "node_modules"), { recursive: true });

  const lockHash = createHash("sha256").update(readFileSync(join(root, "package-lock.json"))).digest("hex");
  const rustflags = [`--remap-path-prefix=${inside}/.container/cargo-home=/build/cargo`, `--remap-path-prefix=${inside}=/build/choumai`].join(" ");
  const quoted = extraArgs.map((a) => `'${a.replaceAll("'", `'\\''`)}'`).join(" ");
  // npm ci only when the lockfile changed since the container's last install.
  const script = [
    "set -e",
    `stamp=node_modules/.choumai-lock-${lockHash}`,
    'if [ ! -e "$stamp" ]; then npm ci && touch "$stamp"; fi',
    `node node_modules/@tauri-apps/cli/tauri.js build --bundles appimage ${quoted}`,
  ].join("\n");

  console.log("[choumai] Building the AppImage in the Ubuntu 22.04 container…");
  return run("podman", [
    "run", "--rm", "--userns=keep-id", "--security-opt", "label=disable",
    "-v", `${root}:${inside}`,
    "-v", `${join(root, ".container", "node_modules")}:${inside}/node_modules`,
    "-w", inside,
    "-e", `HOME=${inside}/.container/home`,
    "-e", `CARGO_HOME=${inside}/.container/cargo-home`,
    "-e", `CARGO_TARGET_DIR=${inside}/src-tauri/target-appimage`,
    "-e", `npm_config_cache=${inside}/.container/npm-cache`,
    "-e", `RUSTFLAGS=${rustflags}`,
    "-e", "APPIMAGE_EXTRACT_AND_RUN=1",
    image, "bash", "-c", script,
  ]);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(await buildAppImage(process.argv.slice(2)));
}
