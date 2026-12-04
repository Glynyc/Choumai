// Checks which glibc an extracted AppImage needs (used by scripts/release.mjs).
//
// Every ELF file in the AppImage (our binary and each bundled library) lists the symbol versions
// it needs from other libraries in its `.gnu.version_r` section. Only those requirements matter:
// a library's own version definitions (`.gnu.version_d`) are what it offers, not what it needs.
// A requirement on GLIBC_2.43 or on one of glibc's ABI markers (e.g. GLIBC_ABI_GNU2_TLS) makes
// the AppImage fail to start on any system with an older glibc.
import { execFileSync } from "node:child_process";
import { lstatSync, openSync, readSync, closeSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";

/** The newest glibc the AppImage may need: Ubuntu 22.04's. */
export const MAX_GLIBC = "2.35";

/** Symbol versions required by one file, from `readelf -V` output (`.gnu.version_r` only). */
export function requiredVersions(readelfOutput) {
  const out = new Set();
  let inNeeds = false;
  for (const line of readelfOutput.split("\n")) {
    if (/^Version (needs|definition|symbols) section/.test(line)) {
      inNeeds = line.startsWith("Version needs section");
      continue;
    }
    if (!inNeeds) continue;
    const m = line.match(/\bName:\s+(\S+)/);
    if (m) out.add(m[1]);
  }
  return [...out];
}

function compareVersions(a, b) {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  return 0;
}

/**
 * Checks the requirements of several files: `{ file: [versions] }`. Returns the newest glibc
 * needed and every requirement that's too new (newer than `max`, or a GLIBC_ABI_* marker).
 */
export function checkRequirements(byFile, max = MAX_GLIBC) {
  let highest = null;
  const problems = [];
  for (const [file, versions] of Object.entries(byFile)) {
    for (const v of versions) {
      if (v.startsWith("GLIBC_ABI_")) {
        problems.push({ file, version: v });
        continue;
      }
      const m = v.match(/^GLIBC_(\d+(?:\.\d+)+)$/);
      if (!m) continue;
      if (!highest || compareVersions(m[1], highest) > 0) highest = m[1];
      if (compareVersions(m[1], max) > 0) problems.push({ file, version: v });
    }
  }
  problems.sort((a, b) => a.file.localeCompare(b.file) || a.version.localeCompare(b.version));
  return { highest, problems };
}

function isElf(path) {
  const fd = openSync(path, "r");
  try {
    const buf = Buffer.alloc(4);
    return readSync(fd, buf, 0, 4, 0) === 4 && buf.equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46]));
  } finally {
    closeSync(fd);
  }
}

/** Every regular ELF file under `dir` (symlinks aren't followed). */
export function elfFiles(dir) {
  const out = [];
  const walk = (d) => {
    for (const name of readdirSync(d)) {
      const p = join(d, name);
      const st = lstatSync(p);
      if (st.isDirectory()) walk(p);
      else if (st.isFile() && st.size >= 4 && isElf(p)) out.push(p);
    }
  };
  walk(dir);
  return out;
}

/** Runs `readelf -V` on every ELF file under `dir` (an extracted AppImage) and checks them. */
export function checkTree(dir, max = MAX_GLIBC) {
  const byFile = {};
  for (const file of elfFiles(dir)) {
    const text = execFileSync("readelf", ["-V", "-W", file], { encoding: "utf8", maxBuffer: 64 << 20 });
    byFile[relative(dir, file)] = requiredVersions(text);
  }
  return { files: Object.keys(byFile).length, ...checkRequirements(byFile, max) };
}
