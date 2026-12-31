import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { gunzipSync, gzipSync } from "node:zlib";
import { parsePack, rebrandEngine } from "./rebrand-engine.mjs";

const OLD = "Ar" + "dia";
const STORE = `for (const CHROME_NAME_REGEX of []) el.nodeValue.replace(CHROME_NAME_REGEX, '${OLD}'); location = '${OLD.toLowerCase()}://x';`;

const pack = (texts, encoding = 1, aliases = []) => {
  const parts = texts.map(([, data]) => Buffer.from(data));
  const table = Buffer.alloc(12 + (texts.length + 1) * 6 + aliases.length * 4);
  table.writeUInt32LE(5, 0);
  table[4] = encoding;
  table.writeUInt16LE(texts.length, 8);
  table.writeUInt16LE(aliases.length, 10);
  let offset = table.length;
  texts.forEach(([id], at) => {
    table.writeUInt16LE(id, 12 + at * 6);
    table.writeUInt32LE(offset, 14 + at * 6);
    offset += parts[at].length;
  });
  table.writeUInt32LE(offset, 14 + texts.length * 6);
  aliases.forEach(([id, index], at) => {
    table.writeUInt16LE(id, 12 + (texts.length + 1) * 6 + at * 4);
    table.writeUInt16LE(index, 14 + (texts.length + 1) * 6 + at * 4);
  });
  return Buffer.concat([table, ...parts]);
};
const textsOf = (file) => Object.fromEntries(parsePack(readFileSync(file)).entries.map(({ id, data }) => [id, data.toString("utf8")]));

const engine = (layout, script = gzipSync(STORE)) => {
  const root = mkdtempSync(join(tmpdir(), "rebrand-engine-"));
  const place = (name) => (layout === "mac" ? join(root, `${name}.lproj`, "locale.pak") : join(root, "locales", `${name}.pak`));
  const english = layout === "mac" ? "en" : "en-US";
  const put = (name, data) => {
    mkdirSync(join(place(name), ".."), { recursive: true });
    writeFileSync(place(name), data);
  };
  put(english, pack([[1, `Add to ${OLD}`], [2, `${OLD} Apps`], [3, `Open an ${OLD} tab`], [4, "Nothing"], [5, `${OLD} Safe Storage`]], 1, [[9, 0]]));
  put("de", pack([[1, `Zu ${OLD} hinzufügen`], [2, `${OLD}-Apps`], [3, `Sende es an ${OLD}`], [4, `<b>${OLD}</b> ${OLD}-Profil`]]));
  writeFileSync(join(root, "resources.pak"), pack([[7, Buffer.from([0x89, 0x50, 0xff, 0x00])], [8, script], [9, `var a = "${OLD}Core";`]], 0));
  return { root, place, english, end: () => rmSync(root, { recursive: true, force: true }) };
};

for (const layout of ["mac", "other"]) {
  test(`texts and the store button change, folders and secrets keep their names (${layout})`, () => {
    const made = engine(layout);
    assert.deepEqual(rebrandEngine(made.root), { files: 3, texts: 6 });
    assert.deepEqual(textsOf(made.place(made.english)), { 1: "Add to Gaz", 2: `${OLD} Apps`, 3: "Open a Gaz tab", 4: "Nothing", 5: `${OLD} Safe Storage` });
    assert.deepEqual(textsOf(made.place("de")), { 1: "Zu Gaz hinzufügen", 2: `${OLD}-Apps`, 3: "Sende es an Gaz", 4: "<b>Gaz</b> Gaz-Profil" });
    const { entries } = parsePack(readFileSync(join(made.root, "resources.pak")));
    assert.equal(gunzipSync(entries[1].data).toString(), STORE.replace(`'${OLD}'`, "'Gaz'"));
    assert.deepEqual([...entries[0].data], [0x89, 0x50, 0xff, 0x00]);
    assert.equal(entries[2].data.toString(), `var a = "${OLD}Core";`);
    const alias = readFileSync(made.place(made.english)).subarray(12 + 6 * 6, 12 + 6 * 6 + 4);
    assert.deepEqual([alias.readUInt16LE(0), alias.readUInt16LE(2)], [9, 0]);
    assert.deepEqual(rebrandEngine(made.root), { files: 0, texts: 0 }, "a second run finds nothing to do");
    made.end();
  });
}

test("it stops, with nothing written, when the store script has moved", () => {
  for (const script of [gzipSync("other"), gzipSync("CHROME_NAME_REGEX; brand = NAME")]) {
    const made = engine("mac", script);
    const before = readFileSync(made.place("en"));
    assert.throws(() => rebrandEngine(made.root), /Chrome Web Store/);
    assert.deepEqual(readFileSync(made.place("en")), before);
    made.end();
  }
});

test("a pack it doesn't know is refused", () => {
  const whole = pack([[1, "a"]]);
  assert.throws(() => parsePack(whole.subarray(0, -1)), /size/);
  const other = Buffer.from(whole);
  other.writeUInt32LE(4, 0);
  assert.throws(() => parsePack(other), /version 5/);
});
