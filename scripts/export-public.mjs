#!/usr/bin/env node
// `npm run export:public`: writes the public source tree to .public-staging/ from HEAD:
// tracked files only (never dev-data, caches or local tool settings), minus the private
// working notes below. Then scans every exported file for personal details and fails if
// any is found. The patterns are the home folder, the username, and each line of
// `.private-patterns` (gitignored; a regular expression per line, `#` for comments).
// Without that file, or with no pattern in it, nothing is exported: the scan would look
// complete while checking only the home folder and the username.
// Committing and pushing the export is left to the maintainer.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, mkdirSync, statSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, ".public-staging");
/** Private working notes, never published. */
const PRIVATE = ["CLAUDE.md", "brief.md"];

const patternsFile = join(root, ".private-patterns");
if (!existsSync(patternsFile)) {
  console.error(
    `[choumai] ${patternsFile} is missing, so the export can't be checked for personal details. Nothing was exported.\n` +
      "  Create it with one regular expression per line (`#` starts a comment): VNDB usernames and IDs,\n" +
      "  the machine name, email addresses, session links, games from your own library.",
  );
  process.exit(1);
}
const privatePatterns = readFileSync(patternsFile, "utf8")
  .split("\n")
  .map((l) => l.trim())
  .filter((l) => l && !l.startsWith("#"));
if (!privatePatterns.length) {
  console.error(`[choumai] ${patternsFile} has no patterns in it (only blank lines or comments). Nothing was exported.`);
  process.exit(1);
}

if (existsSync(out) && readdirSync(out).length) {
  console.error(`${out} isn't empty. Move or delete it first.`);
  process.exit(1);
}
const dirty = execFileSync("git", ["status", "--porcelain", "--untracked-files=no"], { cwd: root, encoding: "utf8" });
if (dirty.trim()) console.warn("[choumai] Note: uncommitted changes aren't exported (the export is HEAD).");

mkdirSync(out, { recursive: true });
const archive = execFileSync("git", ["archive", "--format=tar", "HEAD"], { cwd: root, maxBuffer: 1 << 30 });
execFileSync("tar", ["-x", "-C", out], { input: archive });
for (const f of PRIVATE) rmSync(join(out, f), { force: true });

const patterns = [
  new RegExp(escape(homedir())),
  new RegExp(`/${escape(userInfo().username)}\\b`),
  ...privatePatterns.map((l) => new RegExp(l, "i")),
];

const hits = [];
(function walk(dir) {
  for (const e of readdirSync(dir)) {
    const p = join(dir, e);
    if (statSync(p).isDirectory()) walk(p);
    else {
      const text = readFileSync(p).toString("latin1");
      for (const re of patterns) if (re.test(text)) hits.push(`${relative(out, p)}: matches ${re}`);
    }
  }
})(out);

if (hits.length) {
  console.error(`[choumai] Personal details found in the export:\n  ${hits.join("\n  ")}`);
  process.exit(1);
}
console.log(`[choumai] Exported HEAD to ${out} without ${PRIVATE.join(", ")}; ${patterns.length} privacy patterns, no matches.`);

function escape(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
