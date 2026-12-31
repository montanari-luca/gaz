#!/usr/bin/env node
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, matchesGlob } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = join(dirname(fileURLToPath(import.meta.url)), "../..");
export const { from: FROM, to: TO, text: TEXT, strings: STRINGS, lines: LINES, exact: EXACT, keep: KEEP, ours: OURS, keepLines: KEEP_LINES } = JSON.parse(
  readFileSync(join(REPO, "scripts/gaz/rebrand.json"), "utf8"),
);

const WORD = new RegExp(
  `(?:(?<![A-Za-z0-9_./\\\\:@$=-])|(?<=(?<!\\\\)\\\\[nt])|(?<=Name=))${FROM}(?![A-Za-z0-9_/]|\\.[A-Za-z]|-[A-Za-z{$]|::| Safe Storage| Crash Reports)`,
  "g",
);
const KEPT_LINES = KEEP_LINES.map((line) => new RegExp(line));

const matches = (path, globs) => globs.some((glob) => matchesGlob(path, glob));

const exactFor = (path) => EXACT.filter(({ files }) => matches(path, files));

export const modeOf = (path) => {
  const any = (globs) => matches(path, globs);
  if (any(TEXT)) return "text";
  if (LINES.some(([glob]) => matchesGlob(path, glob))) return "lines";
  return any(STRINGS) ? "strings" : null;
};

export const ARTICLE = new RegExp(`\\b([Aa])n (\\*\\*|\`)?(?=${TO}\\b)`, "g");

const rename = (text) => text.replace(WORD, TO).replace(ARTICLE, "$1 $2");

const LITERAL =
  /\/\/[^\n]*|\/\*[\s\S]*?\*\/|'(?:\\.|[^'\\\n])'|\br(#*)"[\s\S]*?"\1|"""[\s\S]*?"""|"(?:\\[\s\S]|[^"\\])*"/g;

const TEMPLATE = new RegExp(`${LITERAL.source}|\`(?:\\\\[\\s\\S]|[^\`\\\\])*\``, "g");

const renameLiterals = (path, source) =>
  source.replace(/\.tsx?$/.test(path) ? TEMPLATE : LITERAL, (token) =>
    token.startsWith("/") || token.startsWith("'") ? token : rename(token),
  );

const renameLines = (path, source) => {
  const wanted = LINES.filter(([glob]) => matchesGlob(path, glob)).map(([, line]) => new RegExp(line));
  return source
    .split("\n")
    .map((line) => (wanted.some((want) => want.test(line)) ? rename(line) : line))
    .join("\n");
};

const keepLines = (before, after) => {
  if (before === after) return after;
  const old = before.split("\n");
  return after
    .split("\n")
    .map((line, at) => (line !== old[at] && KEPT_LINES.some((kept) => kept.test(old[at])) ? old[at] : line))
    .join("\n");
};

const words = (path, source) => {
  const mode = modeOf(path);
  if (!mode) return source;
  const renamed = { text: () => rename(source), lines: () => renameLines(path, source), strings: () => renameLiterals(path, source) };
  return keepLines(source, renamed[mode]());
};

const wanted = (path) => !matches(path, KEEP) && (modeOf(path) !== null || exactFor(path).length > 0);

export const rebrand = (path, source) => {
  if (!wanted(path)) return source;
  return exactFor(path).reduce((text, { from, to }) => text.replaceAll(from, to), words(path, source));
};

const tracked = () =>
  execFileSync("git", ["ls-files", "-z"], { cwd: REPO, maxBuffer: 1 << 28 }).toString().split("\0").filter(Boolean);

const readText = (file) => {
  const bytes = readFileSync(file);
  return bytes.includes(0) ? null : bytes.toString("utf8");
};

const run = (paths, write) => {
  const changed = [];
  for (const path of paths) {
    if (!wanted(path)) continue;
    const file = join(REPO, path);
    let source;
    try {
      source = readText(file);
    } catch {
      continue;
    }
    if (source === null) continue;
    const next = rebrand(path, source);
    if (next === source) continue;
    changed.push(path);
    if (write) writeFileSync(file, next);
  }
  return changed;
};

const merge = ([base, ours, theirs, path]) => {
  const sides = [base, theirs].map((side) => [side, readText(side)]);
  if (matches(path, OURS) || readText(ours) === null || sides.some(([, source]) => source === null)) {
    console.error(`rebrand: kept our ${path}, which ${FROM} changed too`);
    return 0;
  }
  for (const [side, source] of sides) writeFileSync(side, rebrand(path, source));
  const labels = ["-L", TO, "-L", "base", "-L", FROM];
  return spawnSync("git", ["merge-file", ...labels, ours, base, theirs], { stdio: "inherit" }).status ?? 255;
};

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const [command, ...rest] = process.argv.slice(2);
  if (command === "--merge" && rest.length === 4) {
    process.exit(Math.min(merge(rest), 127));
  } else if (command === "--write" || command === "--check") {
    const changed = run(rest.length ? rest : tracked(), command === "--write");
    if (changed.length) console.log(changed.join("\n"));
    if (command === "--check" && changed.length) {
      console.error(`rebrand: ${changed.length} file(s) still show ${FROM}; run node scripts/gaz/rebrand.mjs --write`);
      process.exit(1);
    }
  } else {
    console.error("usage: rebrand.mjs --write [path...] | --check [path...] | --merge <base> <ours> <theirs> <path>");
    process.exit(64);
  }
}
