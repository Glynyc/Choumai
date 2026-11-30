#!/usr/bin/env node
// `npm run tauri …`: runs the Tauri CLI. For `tauri dev`, everything it prints (Vite, cargo,
// the app) also goes to dev-data/dev.log, so an intermittent error is saved in full. The
// previous run's log is kept as dev-data/dev.prev.log. Colours stay on in the terminal and
// are stripped from the file.
import { spawn } from "node:child_process";
import { createWriteStream, existsSync, mkdirSync, renameSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const cli = join(root, "node_modules", "@tauri-apps", "cli", "tauri.js");
const logging = args[0] === "dev";

let log = null;
if (logging) {
  const dir = join(root, "dev-data");
  mkdirSync(dir, { recursive: true });
  const file = join(dir, "dev.log");
  if (existsSync(file)) renameSync(file, join(dir, "dev.prev.log"));
  log = createWriteStream(file);
  log.write(`[choumai] tauri ${args.join(" ")} · started ${new Date().toString()}\n`);
}

// ANSI colour/cursor codes and OSC 8 hyperlinks (cargo prints those).
const ANSI = /\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g;

const child = spawn(process.execPath, [cli, ...args], {
  cwd: root,
  stdio: ["inherit", logging ? "pipe" : "inherit", logging ? "pipe" : "inherit"],
  env: logging ? { ...process.env, FORCE_COLOR: process.env.FORCE_COLOR ?? "1", CLICOLOR_FORCE: "1" } : process.env,
});
if (logging) {
  for (const [from, to] of [
    [child.stdout, process.stdout],
    [child.stderr, process.stderr],
  ]) {
    from.on("data", (d) => {
      to.write(d);
      log.write(d.toString().replace(ANSI, ""));
    });
  }
}

// Ctrl+C reaches the CLI through the terminal's process group; just wait for it to finish.
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(sig, () => {});
child.on("exit", (code, sig) => {
  const done = () => process.exit(code ?? (sig ? 1 : 0));
  if (log) {
    log.write(`[choumai] tauri exited (${sig ?? `code ${code}`}) · ${new Date().toString()}\n`);
    log.end(done);
  } else done();
});
