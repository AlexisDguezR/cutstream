#!/usr/bin/env node
// Fails unless CHANGELOG.md and CHANGELOG.es.md both say what a release
// changed: a "## vX.Y.Z" section (a date after it is fine) or, failing that,
// a "## Unreleased" one, with at least one line in it.
//
//   node scripts/check-changelog.mjs                 version from tauri.conf.json
//   node scripts/check-changelog.mjs v1.0.8          that version
//   node scripts/check-changelog.mjs --ref <commit>  files as they are in a commit
//
// Run by the pre-push hook (.githooks/pre-push) before main is pushed, and by
// the release workflow before it tags.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const args = process.argv.slice(2);
const at = args.indexOf("--ref");
const ref = at >= 0 ? args.splice(at, 2)[1] : null;

const read = (file) => {
  try {
    return ref ? execFileSync("git", ["show", `${ref}:${file}`], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }) : readFileSync(file, "utf8");
  } catch {
    return "";
  }
};

let version = args[0];
if (!version) {
  version = JSON.parse(read("src-tauri/tauri.conf.json") || "{}").version;
  if (!version) {
    console.error("check-changelog: no version in src-tauri/tauri.conf.json");
    process.exit(1);
  }
}
const tag = version.startsWith("v") ? version : `v${version}`;

/** The lines under "## <name>" (or "## <name> · date"), up to the next "## ". */
function section(text, name) {
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((l) => {
    const h = l.trim();
    return h === `## ${name}` || h.startsWith(`## ${name} `);
  });
  if (start < 0) return "";
  const end = lines.findIndex((l, i) => i > start && /^## /.test(l));
  return lines.slice(start + 1, end < 0 ? undefined : end).join("\n").trim();
}

const missing = ["CHANGELOG.md", "CHANGELOG.es.md"].filter((file) => {
  const text = read(file);
  return !section(text, tag) && !section(text, "Unreleased");
});

if (missing.length) {
  console.error(`\n✗ No changelog for ${tag} in ${missing.join(" and ")}.`);
  console.error(`  Add a "## ${tag} · YYYY-MM-DD" section listing what changed for people who use the app,`);
  console.error("  in English (CHANGELOG.md) and Spanish (CHANGELOG.es.md), then push again.\n");
  process.exit(1);
}
console.log(`✓ Changelog for ${tag} in English and Spanish.`);
