#!/usr/bin/env node
// `npm run check:grid`: WebKitGTK regression check for the library cover grid.
// The test itself is scripts/check-grid-inner.mjs; this wrapper isolates it from
// your desktop so a headless kwin_wayland can't reach your real session:
//
//   - a throwaway root with its own HOME, XDG_CONFIG/DATA/CACHE/STATE_HOME and
//     XDG_RUNTIME_DIR, deleted afterwards
//   - an allowlisted environment: your desktop's DBUS_SESSION_BUS_ADDRESS,
//     WAYLAND_DISPLAY, DISPLAY, XAUTHORITY, SESSION_MANAGER, KDE_* are not passed on
//   - a private D-Bus session (dbus-run-session), so kwin can't register with
//     your kglobalaccel, KWin or portals
//   - its own process group plus an env marker; on exit, failure or Ctrl+C every
//     process it started is killed, including ones D-Bus activated
//   - afterwards, your KDE config files are compared against before the run
//
// Needs kwin_wayland, dbus-run-session, python3-gobject and webkit2gtk4.1.
// Screenshots: dev-data/screens/check-grid-*.png

import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const inner = join(root, "scripts", "check-grid-inner.mjs");
const marker = randomBytes(8).toString("hex");

// Files on the real desktop the check must never touch.
const realHome = homedir();
const WATCHED = [
  ".config/kwinrc",
  ".config/kglobalshortcutsrc",
  ".config/kwinrulesrc",
  ".config/kwinoutputconfig.json",
  ".config/kdeglobals",
  ".local/state/kglobalshortcutsstaterc",
  ".local/share/grid_probe.py",
  ".cache/grid_probe.py",
].map((p) => join(realHome, p));

function snapshot() {
  return new Map(
    WATCHED.map((p) => {
      try {
        const s = statSync(p);
        return [p, `${s.mtimeMs}:${s.size}`];
      } catch {
        return [p, "absent"];
      }
    }),
  );
}

// Wayland socket paths are limited to 108 bytes: keep the runtime dir short.
const base = tmpdir().length < 60 ? tmpdir() : "/tmp";
const box = mkdtempSync(join(base, "chg-"));
const dirs = { HOME: "home", XDG_CONFIG_HOME: "config", XDG_DATA_HOME: "data", XDG_CACHE_HOME: "cache", XDG_STATE_HOME: "state", XDG_RUNTIME_DIR: "run" };
for (const d of Object.values(dirs)) mkdirSync(join(box, d), { mode: 0o700 });

const KEEP = ["PATH", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "NO_COLOR", "FORCE_COLOR", "CHOUMAI_GRID_ONLY"];
const env = Object.fromEntries(KEEP.filter((k) => process.env[k] !== undefined).map((k) => [k, process.env[k]]));
for (const [k, d] of Object.entries(dirs)) env[k] = join(box, d);
Object.assign(env, {
  CHOUMAI_GRID_SANDBOX: box,
  CHOUMAI_GRID_RUN: marker,
  // Only a hash, so the inner script can prove it isn't on the desktop bus without being able to reach it.
  CHOUMAI_GRID_HOST_BUS: createHash("sha256").update(process.env.DBUS_SESSION_BUS_ADDRESS ?? "").digest("hex"),
  KDE_DEBUG: "1", // no KCrash/DrKonqi
  // No accessibility bus in the throwaway session: without these, GTK/WebKit and Qt try
  // org.a11y.Bus and log "Permission denied" warnings. Nothing here needs a screen reader.
  NO_AT_BRIDGE: "1",
  GTK_A11Y: "none",
  QT_ACCESSIBILITY: "0",
  QT_LINUX_ACCESSIBILITY_ALWAYS_ON: "0",
});

/** PIDs of our UID whose environment carries this run's marker. */
function markedPids() {
  const needle = Buffer.from(`CHOUMAI_GRID_RUN=${marker}\0`);
  const pids = [];
  for (const name of readdirSync("/proc")) {
    if (!/^\d+$/.test(name) || Number(name) === process.pid) continue;
    try {
      if (readFileSync(`/proc/${name}/environ`).includes(needle)) pids.push(Number(name));
    } catch {
      // Gone, or not ours.
    }
  }
  return pids;
}

let child;
let cleaned = false;
function killAll(signal) {
  if (child?.pid) {
    try {
      process.kill(-child.pid, signal); // whole process group
    } catch {}
  }
  for (const pid of markedPids()) {
    try {
      process.kill(pid, signal);
    } catch {}
  }
}

async function cleanup() {
  if (cleaned) return;
  cleaned = true;
  killAll("SIGTERM");
  for (let i = 0; i < 30 && markedPids().length; i++) await new Promise((r) => setTimeout(r, 100));
  killAll("SIGKILL");
  rmSync(box, { recursive: true, force: true });
}

// Last resort if something exits without going through cleanup().
process.on("exit", () => {
  if (cleaned) return;
  killAll("SIGKILL");
  rmSync(box, { recursive: true, force: true });
});
for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(sig, async () => {
    console.error(`\ncheck:grid interrupted (${sig}), cleaning up…`);
    await cleanup();
    process.exit(130);
  });
}

const before = snapshot();
let code = 1;
try {
  child = spawn("dbus-run-session", ["--", process.execPath, inner], { cwd: root, env, stdio: "inherit", detached: true });
  code = await new Promise((resolve) => {
    child.on("error", (e) => {
      console.error(`Can't start dbus-run-session: ${e.message}`);
      resolve(1);
    });
    child.on("exit", (c, s) => resolve(c ?? (s ? 1 : 0)));
  });
} finally {
  await cleanup();
}

const leftover = markedPids();
const after = snapshot();
const changed = WATCHED.filter((p) => before.get(p) !== after.get(p));
if (leftover.length) console.error(`check:grid: processes still running after cleanup: ${leftover.join(", ")}`);
if (changed.length) {
  console.error(`check:grid: desktop files changed during the run (if not by your own desktop, this is a bug):\n  ${changed.join("\n  ")}`);
} else {
  console.log("Cleanup: no desktop config touched, every started process stopped, temp HOME removed.");
}
process.exit(code || (leftover.length || changed.length ? 1 : 0));
