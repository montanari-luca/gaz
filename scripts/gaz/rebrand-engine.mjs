#!/usr/bin/env node
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";
import { ARTICLE, FROM, TO } from "./rebrand.mjs";

const VERSION = 5;
const HEADER = 12;
const ENTRY = 6;
const ALIAS = 4;
const WORD = new RegExp(`(?<![/\\\\])${FROM}(?!\\w*[/\\\\:]\\/| Safe Storage| Crash Reports)`, "g");
const SCRIPT_WORD = new RegExp(`(?<=['"\`])${FROM}(?=['"\`:])`, "g");
const FOLDER = new RegExp(`^${FROM} Apps(?: > \\$1)?$`);
const STORE_SCRIPT = "CHROME_NAME_REGEX";

export const parsePack = (pack) => {
  if (pack.length < HEADER || pack.readUInt32LE(0) !== VERSION) throw new Error(`not a version ${VERSION} data pack`);
  const [count, aliases] = [pack.readUInt16LE(8), pack.readUInt16LE(10)];
  const start = HEADER + (count + 1) * ENTRY + aliases * ALIAS;
  const at = (index) => pack.readUInt32LE(HEADER + index * ENTRY + 2);
  if (at(0) !== start || at(count) !== pack.length) throw new Error("the data pack's table doesn't match its size");
  const entries = Array.from({ length: count }, (_, index) => ({
    id: pack.readUInt16LE(HEADER + index * ENTRY),
    data: pack.subarray(at(index), at(index + 1)),
  }));
  return { encoding: pack[4], entries };
};

export const editPack = (pack, edit) => {
  const { entries } = parsePack(pack);
  let changed = 0;
  const parts = entries.map(({ id, data }) => {
    const next = edit(id, data) ?? data;
    if (next !== data) changed++;
    return next;
  });
  if (!changed) return { pack, changed };
  const table = Buffer.from(pack.subarray(0, HEADER + (entries.length + 1) * ENTRY + pack.readUInt16LE(10) * ALIAS));
  let offset = table.length;
  parts.forEach((part, index) => {
    table.writeUInt32LE(offset, HEADER + index * ENTRY + 2);
    offset += part.length;
  });
  table.writeUInt32LE(offset, HEADER + entries.length * ENTRY + 2);
  return { pack: Buffer.concat([table, ...parts]), changed };
};

export const renameText = (text, english) => {
  const renamed = text.replace(WORD, TO);
  return english ? renamed.replace(ARTICLE, "$1 $2") : renamed;
};

export const folderNames = (english) =>
  new Set(parsePack(english).entries.filter(({ data }) => FOLDER.test(data.toString("utf8"))).map(({ id }) => id));

export const renameLocale = (pack, kept, english) => {
  if (parsePack(pack).encoding !== 1) throw new Error("the language pack isn't UTF-8");
  return editPack(pack, (id, data) => {
    if (kept.has(id) || !data.includes(FROM)) return null;
    const text = data.toString("utf8");
    const next = renameText(text, english);
    return next === text ? null : Buffer.from(next, "utf8");
  });
};

export const renameScripts = (pack) => {
  let store = false;
  const edited = editPack(pack, (_, data) => {
    const zipped = data[0] === 0x1f && data[1] === 0x8b;
    const plain = zipped ? gunzipSync(data) : data;
    const found = plain.includes(STORE_SCRIPT);
    if (!found && !plain.includes(FROM)) return null;
    const text = plain.toString("utf8");
    if (Buffer.compare(Buffer.from(text, "utf8"), plain) !== 0) return null;
    const next = text.replace(SCRIPT_WORD, TO);
    if (found) store = new RegExp(`${STORE_SCRIPT}, ?['"]${TO}['"]`).test(next);
    if (next === text) return null;
    const bytes = Buffer.from(next, "utf8");
    return zipped ? gzipSync(bytes, { level: 9 }) : bytes;
  });
  if (!store) {
    throw new Error(`the script that says "Add to ${TO}" in the Chrome Web Store isn't in resources.pak. Find where the engine moved it and update scripts/gaz/rebrand-engine.mjs`);
  }
  return edited;
};

const localesIn = (folder) => {
  const beside = join(folder, "locales");
  if (existsSync(beside)) return readdirSync(beside).filter((name) => name.endsWith(".pak")).map((name) => ({ name: name.slice(0, -4), file: join(beside, name) }));
  return readdirSync(folder)
    .filter((name) => name.endsWith(".lproj") && existsSync(join(folder, name, "locale.pak")))
    .map((name) => ({ name: name.slice(0, -6), file: join(folder, name, "locale.pak") }));
};

export const rebrandEngine = (folder) => {
  const locales = localesIn(folder);
  const english = locales.find(({ name }) => name === "en" || name === "en-US");
  if (!english) throw new Error(`no English language pack in ${folder}`);
  const kept = folderNames(readFileSync(english.file));
  const resources = join(folder, "resources.pak");
  const edits = [{ file: resources, ...renameScripts(readFileSync(resources)) }];
  for (const { name, file } of locales) edits.push({ file, ...renameLocale(readFileSync(file), kept, /^en(?![a-z])/i.test(name)) });
  const changed = edits.filter((edit) => edit.changed > 0);
  for (const { file, pack } of changed) writeFileSync(file, pack);
  return { files: changed.length, texts: changed.reduce((sum, edit) => sum + edit.changed, 0) };
};

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const [folder, ...rest] = process.argv.slice(2);
  if (!folder || rest.length > 0) {
    console.error("usage: rebrand-engine.mjs <the copied engine's resources folder>");
    process.exit(64);
  }
  try {
    const { files, texts } = rebrandEngine(folder);
    console.log(`rebrand-engine: ${texts} texts in ${files} files now say ${TO}`);
  } catch (error) {
    console.error(`rebrand-engine: ${error.message}`);
    process.exit(1);
  }
}
