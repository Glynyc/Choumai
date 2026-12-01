#!/usr/bin/env node
// `npm run release`: builds the packages for publishing: RPM and AppImage on Linux, the NSIS
// installer and MSI on Windows (pass other tauri build arguments after `--`, e.g.
// `npm run release -- --bundles rpm`).
//
// Rust embeds source paths in release binaries (panic locations of every dependency), which
// would publish the build machine's home folder and username. RUSTFLAGS remaps them to
// neutral paths, and the built binary is checked afterwards: the build fails if the home
// folder, the project folder or the username still appears in it.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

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
const extra = process.argv.slice(2);
const defaultBundles = windows ? "nsis,msi" : "rpm,appimage";
const args = ["build", ...(extra.some((a) => a.startsWith("--bundles")) ? [] : ["--bundles", defaultBundles]), ...extra];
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

const binary = join(root, "src-tauri", "target", "release", windows ? "choumai.exe" : "choumai");
const bytes = readFileSync(binary);
// Windows paths can be embedded with either separator (and as UTF-16 in resources).
const variants = (s) => [s, s.replaceAll("\\", "/"), s.replaceAll("/", "\\")];
const needles = [...new Set([...variants(home), ...variants(root), `/${user}/`, `\\${user}\\`])];
const leaks = needles.filter(
  (needle) => bytes.includes(Buffer.from(needle)) || (windows && bytes.includes(Buffer.from(needle, "utf16le"))),
);
if (leaks.length) {
  console.error(`\n[choumai] The release binary still contains build-machine paths: ${leaks.join(", ")}. Don't publish it.`);
  process.exit(1);
}
console.log("\n[choumai] Binary checked: no home folder, project path or username in it.");

const bundles = join(root, "src-tauri", "target", "release", "bundle");
for (const kind of ["rpm", "appimage", "deb", "nsis", "msi"]) {
  const dir = join(bundles, kind);
  if (!existsSync(dir)) continue;
  for (const f of readdirSync(dir).filter((f) => /\.(rpm|AppImage|deb|exe|msi)$/.test(f))) {
    const p = join(dir, f);
    const sha = createHash("sha256").update(readFileSync(p)).digest("hex");
    console.log(`  ${p}\n    sha256 ${sha}`);
  }
}
