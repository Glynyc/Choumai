#!/usr/bin/env node
// `npm run release`: builds the packages for publishing: RPM and AppImage on Linux, the NSIS
// installer and MSI on Windows (pass other tauri build arguments after `--`, e.g.
// `npm run release -- --bundles rpm`).
//
// Linux: the RPM is built here (Fedora). The AppImage is built in an Ubuntu 22.04 container
// (scripts/appimage.mjs) so it runs on older distributions, and the build fails if anything in
// it needs a glibc newer than 2.35 (scripts/glibc-check.mjs).
//
// Rust embeds source paths in release binaries (panic locations of every dependency), which
// would publish the build machine's home folder and username. RUSTFLAGS remaps them to
// neutral paths, and the built binary is checked afterwards: the build fails if the home
// folder, the project folder or the username still appears in it.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir, userInfo } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildAppImage, targetDir as appImageTarget } from "./appimage.mjs";
import { MAX_GLIBC, checkTree } from "./glibc-check.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const home = homedir();
const user = userInfo().username;
const cargoHome = process.env.CARGO_HOME ? resolve(root, process.env.CARGO_HOME) : join(home, ".cargo");

// When several prefixes match, rustc applies the last one: most specific last.
const remaps = [
  [home, "/home/builder"],
  [cargoHome, "/build/cargo"],
  [root, "/build/choumai"],
];
const rustflags = [process.env.RUSTFLAGS ?? "", ...remaps.map(([from, to]) => `--remap-path-prefix=${from}=${to}`)]
  .join(" ")
  .trim();

const windows = process.platform === "win32";
// `--bundles a,b` or `--bundles=a,b` from the user narrows the build; the rest goes to tauri.
const argv = process.argv.slice(2);
let requested = windows ? "nsis,msi" : "rpm,appimage";
const extra = [];
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === "--bundles" || argv[i] === "-b") requested = argv[++i] ?? "";
  else if (argv[i].startsWith("--bundles=")) requested = argv[i].slice("--bundles=".length);
  else extra.push(argv[i]);
}
const wanted = requested.split(",").map((b) => b.trim()).filter(Boolean);
const containerAppImage = !windows && wanted.includes("appimage");
const hostBundles = containerAppImage ? wanted.filter((b) => b !== "appimage") : wanted;

if (containerAppImage && spawnSync("readelf", ["--version"], { stdio: "ignore" }).status !== 0) {
  console.error("[choumai] readelf is needed to check the AppImage's glibc: sudo dnf install binutils");
  process.exit(1);
}

const binaries = [];
if (hostBundles.length) {
  const args = ["build", "--bundles", hostBundles.join(","), ...extra];
  console.log(`[choumai] tauri ${args.join(" ")} (build paths remapped)`);
  const env = { ...process.env, RUSTFLAGS: rustflags };
  // Never bake a dev-data path into a published build (see src-tauri/src/import.rs).
  delete env.CHOUMAI_DEV_IMPORT_DIR;
  const code = await new Promise((done) => {
    const child = spawn(process.execPath, [join(root, "node_modules", "@tauri-apps", "cli", "tauri.js"), ...args], {
      cwd: root,
      stdio: "inherit",
      env,
    });
    child.on("exit", (c) => done(c ?? 1));
  });
  if (code !== 0) process.exit(code);
  binaries.push(join(root, "src-tauri", "target", "release", windows ? "choumai.exe" : "choumai"));
}
if (containerAppImage) {
  const code = await buildAppImage(extra);
  if (code !== 0) process.exit(code);
  binaries.push(join(appImageTarget, "release", "choumai"));
}

// Windows paths can be embedded with either separator (and as UTF-16 in resources).
const variants = (s) => [s, s.replaceAll("\\", "/"), s.replaceAll("/", "\\")];
const needles = [...new Set([...variants(home), ...variants(root), `/${user}/`, `\\${user}\\`])];
for (const binary of binaries) {
  const bytes = readFileSync(binary);
  const leaks = needles.filter(
    (needle) => bytes.includes(Buffer.from(needle)) || (windows && bytes.includes(Buffer.from(needle, "utf16le"))),
  );
  if (leaks.length) {
    console.error(`\n[choumai] ${binary} still contains build-machine paths: ${leaks.join(", ")}. Don't publish it.`);
    process.exit(1);
  }
}
console.log(`\n[choumai] Binary checked (${binaries.length}): no home folder, project path or username in it.`);

if (containerAppImage) {
  const dir = join(appImageTarget, "release", "bundle", "appimage");
  const images = existsSync(dir) ? readdirSync(dir).filter((f) => f.endsWith(".AppImage")) : [];
  if (!images.length) {
    console.error(`[choumai] No AppImage found in ${dir}.`);
    process.exit(1);
  }
  for (const f of images) {
    const tmp = mkdtempSync(join(tmpdir(), "choumai-appimage-"));
    try {
      const x = spawnSync(join(dir, f), ["--appimage-extract"], { cwd: tmp, stdio: "ignore" });
      if (x.status !== 0) {
        console.error(`[choumai] Couldn't extract ${f} to check it.`);
        process.exit(1);
      }
      const r = checkTree(join(tmp, "squashfs-root"));
      if (r.problems.length) {
        console.error(`\n[choumai] ${f} needs a glibc newer than ${MAX_GLIBC}, so it won't start on older systems. Don't publish it.`);
        for (const p of r.problems) console.error(`  ${p.file}: ${p.version}`);
        process.exit(1);
      }
      console.log(`[choumai] ${f}: ${r.files} ELF files checked, needs glibc ${r.highest ?? "(none)"} (at most ${MAX_GLIBC} allowed).`);
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
  }
}

// The packages built by this run, with their SHA-256 for the release notes.
const hostBundleDir = join(root, "src-tauri", "target", "release", "bundle");
const outputs = [
  ...hostBundles.map((kind) => join(hostBundleDir, kind)),
  ...(containerAppImage ? [join(appImageTarget, "release", "bundle", "appimage")] : []),
];
for (const dir of outputs) {
  if (!existsSync(dir)) continue;
  for (const f of readdirSync(dir).filter((f) => /\.(rpm|AppImage|deb|exe|msi)$/.test(f))) {
    const p = join(dir, f);
    const sha = createHash("sha256").update(readFileSync(p)).digest("hex");
    console.log(`  ${p}\n    sha256 ${sha}`);
  }
}
