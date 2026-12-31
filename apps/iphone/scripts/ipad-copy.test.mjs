import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const IPHONE = join(dirname(fileURLToPath(import.meta.url)), "..");
const SOURCES = ["ArdiaUI/Sources", "ArdiaRuntime/Sources", "App", "Extensions"];
const NOT_SENTENCES = [/^Mozilla\//, /^iPhone[\d,]*$/];
const NAMES_THIS_PHONE = /iPhone|left the phone|Your phone/;
const SHARE_ONLY = "ArdiaUI/Sources/ArdiaSystem/ShareViews/";

function literal(text, start) {
  let value = "";
  let at = start + 1;
  while (text[at] !== '"') {
    if (at >= text.length) throw new Error("a string literal never ends");
    if (text[at] === "\\" && text[at + 1] === "(") {
      let depth = 1;
      at += 2;
      while (depth > 0) {
        if (text[at] === "(") depth++;
        else if (text[at] === ")") depth--;
        else if (text[at] === '"') at = literal(text, at).end - 1;
        at++;
      }
      value += "%@";
    } else if (text[at] === "\\") {
      value += text[at + 1];
      at += 2;
    } else {
      value += text[at++];
    }
  }
  return { value, end: at + 1 };
}

export function sentencesNamingThisPhone(text) {
  const found = [];
  for (let at = text.indexOf('"'); at >= 0; at = text.indexOf('"', at)) {
    if (text.startsWith('"""', at)) {
      at = text.indexOf('"""', at + 3) + 3;
      continue;
    }
    const before = text.slice(Math.max(0, at - 120), at);
    const { value, end } = literal(text, at);
    at = end;
    if (NAMES_THIS_PHONE.test(value) && !NOT_SENTENCES.some((pattern) => pattern.test(value))) {
      found.push({ value, translates: /(localized:\s*|(Text|Label|Button|Toggle|accessibility\w+)\((Text\()?|case \.\w+: )$/.test(before) });
    }
  }
  return found;
}

function swiftFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return ["Demo", "Debug", ".build"].includes(entry.name) ? [] : swiftFiles(path);
    return entry.name.endsWith(".swift") && !entry.name.startsWith("Demo") ? [path] : [];
  });
}

const catalog = (path) => JSON.parse(readFileSync(join(IPHONE, path), "utf8")).strings;
const onPad = (entry) => entry?.localizations.en.variations?.device.ipad?.stringUnit.value;
const elsewhere = (entry) => entry?.localizations.en.variations?.device.other?.stringUnit.value;
const placeholders = (text) => text.match(/%(?:\d+\$)?(?:@|lld)/g) ?? [];

test("the reader finds sentences with values, quotes and parentheses inside", () => {
  const source = 'Text("\\(name(of: "a)b")) is on this iPhone.") + String(localized: "Your phone is full.") + load("iPhone 9") + "Mozilla/5.0 (iPhone)"';
  assert.deepEqual(sentencesNamingThisPhone(source), [
    { value: "%@ is on this iPhone.", translates: true },
    { value: "Your phone is full.", translates: true },
    { value: "iPhone 9", translates: false },
  ]);
});

test("every sentence that names this iPhone has its own words on iPad", () => {
  const app = catalog("App/Localizable.xcstrings");
  const share = catalog("Extensions/Share/Localizable.xcstrings");
  const used = new Set();
  const problems = [];
  for (const file of SOURCES.flatMap((dir) => swiftFiles(join(IPHONE, dir)))) {
    const path = relative(IPHONE, file);
    for (const { value, translates } of sentencesNamingThisPhone(readFileSync(file, "utf8"))) {
      used.add(value);
      if (!translates) problems.push(`${path}: "${value}" is fixed text; use String(localized:) so the iPad can show its own`);
      const catalogs = path.startsWith(SHARE_ONLY) ? [["App", app], ["Extensions/Share", share]] : [["App", app]];
      for (const [name, strings] of catalogs) {
        if (!onPad(strings[value])) problems.push(`${path}: add "${value}" to ${name}/Localizable.xcstrings with an ipad variation`);
      }
    }
  }
  assert.deepEqual(problems, []);
  for (const [key, entry] of [...Object.entries(app), ...Object.entries(share)]) {
    assert.ok(used.has(key), `no code shows "${key}" any more: remove it from the catalog`);
    assert.equal(elsewhere(entry), key, "the iPhone keeps the sentence in the code");
    assert.doesNotMatch(onPad(entry), NAMES_THIS_PHONE);
    assert.deepEqual(placeholders(onPad(entry)), placeholders(key), `"${key}" fills in the same values on iPad`);
  }
});
