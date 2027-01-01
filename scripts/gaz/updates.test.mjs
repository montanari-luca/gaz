import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const FEED_TOOL = join(ROOT, "scripts/gaz/feed.py");
const DOWNLOADS = "https://github.com/montanari-luca/MintFlow-Releases/releases/download/gaz-v0.3.1";
const onMac = { skip: process.platform !== "darwin" && "it packages a Mac app" };
const read = (path) => readFileSync(join(ROOT, path), "utf8");

function folder(t) {
  const dir = mkdtempSync(join(tmpdir(), "gaz-updates-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

const item = ({ build = "20", version = "0.3.1", url = `${DOWNLOADS}/Gaz-0.3.1.zip`, length = 3, signature = "abc" } = {}) =>
  `<item><sparkle:version>${build}</sparkle:version><sparkle:shortVersionString>${version}</sparkle:shortVersionString><enclosure url="${url}" length="${length}" sparkle:edSignature="${signature}"/></item>`;

function check(t, items, { signed = true } = {}) {
  const dir = folder(t);
  writeFileSync(join(dir, "Gaz-0.3.1.zip"), "zip");
  const feed = join(dir, "feed.xml");
  writeFileSync(feed, `<?xml version="1.0"?><rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel>${items.join("")}</channel></rss>${signed ? "<!-- sparkle-signatures:\nedSignature: x\n-->" : ""}`);
  return spawnSync("python3", ["-I", FEED_TOOL, "check", feed, "0.3.1", "20", DOWNLOADS, dir], { encoding: "utf8" });
}

test("a feed is published only when it is signed and offers this release's own files", (t) => {
  assert.equal(check(t, [item()]).status, 0);
  for (const [items, options, problem] of [
    [[item()], { signed: false }, /isn't signed/],
    [[item({ signature: "" })], {}, /isn't signed/],
    [[item({ length: 4 })], {}, /isn't as long/],
    [[item({ url: "https://github.com/someone/else/Gaz-0.3.1.zip" })], {}, /isn't one of this release's files/],
    [[item({ version: "0.3.0" })], {}, /isn't called 0\.3\.1/],
    [[item(), item({ build: "21" })], {}, /doesn't offer build 20/],
  ]) {
    const { status, stderr } = check(t, items, options);
    assert.notEqual(status, 0);
    assert.match(stderr, problem);
  }
});

test("gaz.json has the same fields as the other apps in MintFlow-Releases", () => {
  const made = execFileSync("python3", ["-I", FEED_TOOL, "manifest", "0.3.1", `${DOWNLOADS}/Gaz-0.3.1.dmg`, `${DOWNLOADS}/Gaz-0.3.1-x64-setup.exe`], { encoding: "utf8" });
  assert.deepEqual(JSON.parse(made), { latest: "0.3.1", windows: `${DOWNLOADS}/Gaz-0.3.1-x64-setup.exe`, macos: `${DOWNLOADS}/Gaz-0.3.1.dmg`, linux: "" });
});

test("the Windows feed is published only when installed copies would take exactly this installer from it", (t) => {
  const dir = folder(t);
  const installer = join(dir, "Gaz-0.3.1-x64-setup.exe");
  writeFileSync(installer, "setup");
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const key = publicKey.export({ type: "spki", format: "der" }).subarray(12).toString("base64");
  const tool = (...args) => spawnSync(process.execPath, [join(ROOT, "scripts/gaz/windows-feed.mjs"), ...args]);
  const manifest = join(dir, "manifest.json");
  writeFileSync(manifest, tool("manifest", "0.3.1", "20", DOWNLOADS, installer).stdout);
  const feed = join(dir, "windows.feed");
  const facts = [key, "0.3.1", "20", DOWNLOADS, installer];
  const made = tool("envelope", manifest, sign(null, readFileSync(manifest), privateKey).toString("base64"));
  writeFileSync(feed, made.stdout);
  const good = tool("check", feed, ...facts);
  assert.equal(good.status, 0, String(good.stderr));
  const other = generateKeyPairSync("ed25519").publicKey.export({ type: "spki", format: "der" }).subarray(12).toString("base64");
  assert.match(String(tool("check", feed, other, ...facts.slice(1)).stderr), /signature doesn't verify/);
  assert.match(String(tool("check", feed, key, "0.3.1", "21", DOWNLOADS, installer).stderr), /the feed offers/);
  writeFileSync(installer, "SETUP");
  assert.match(String(tool("check", feed, ...facts).stderr), /the feed offers/);
  writeFileSync(installer, "setup");
  const changed = Buffer.from(made.stdout);
  changed[changed.length - 5] ^= 1;
  writeFileSync(feed, changed);
  assert.notEqual(tool("check", feed, ...facts).status, 0);
});

test("the Mac feed is Gaz's own and must be signed", () => {
  const settings = read("scripts/gaz/updates.plist");
  assert.match(settings, /<key>SUFeedURL<\/key>\n\t<string>https:\/\/raw\.githubusercontent\.com\/montanari-luca\/MintFlow-Releases\/main\/gaz-appcast\.xml<\/string>/);
  for (const key of ["SURequireSignedFeed", "SUVerifyUpdateBeforeExtraction"]) {
    assert.match(settings, new RegExp(`<key>${key}</key>\\n\\t<true/>`));
  }
});

test("a release reaches the feed last, after its uploads were downloaded and compared", () => {
  const script = read("scripts/gaz/release");
  const order = ["gh release create", "cmp -s", "put_file gaz-appcast.xml", "put_file gaz/windows-update-stable.feed", "put_file gaz.json"].map((step) => script.lastIndexOf(step));
  assert.ok(order.every((at) => at > 0));
  assert.deepEqual(order, order.toSorted((a, b) => a - b));
});

test("another app's latest release stays the latest after Gaz is published", (t) => {
  const body = read("scripts/gaz/release").match(/^latest_release\(\) \{\n[\s\S]*?^\}\n\nkeep_latest\(\) \{\n[\s\S]*?^\}\n/m)?.[0];
  assert.ok(body);
  const dir = folder(t);
  for (const [before, now, marked] of [
    ["sting-v0.2.0", "gaz-v0.3.2", "sting-v0.2.0"],
    ["sting-v0.2.0", "sting-v0.2.0", ""],
    ["gaz-v0.3.1", "gaz-v0.3.2", ""],
    ["", "gaz-v0.3.2", ""],
  ]) {
    const log = join(dir, "marked");
    writeFileSync(log, "");
    const gh = `gh() { if [[ "$2" == list ]]; then echo "$NOW"; else [[ "$*" == *" --latest" ]] && printf %s "$3" > "$LOG"; fi; }`;
    const { status, stderr } = spawnSync("bash", ["-c", `set -euo pipefail\nreleases=someone/releases\n${gh}\n${body}keep_latest "$BEFORE"`], { encoding: "utf8", env: { ...process.env, BEFORE: before, NOW: now, LOG: log } });
    assert.equal(status, 0, stderr);
    assert.equal(stderr, "");
    assert.equal(readFileSync(log, "utf8"), marked, `${before} then ${now}`);
  }
});

test("an app without an update key stays as it was", onMac, (t) => {
  const dir = folder(t);
  const contents = join(dir, "Gaz.app/Contents");
  mkdirSync(contents, { recursive: true });
  const info = `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.3.0</string></dict></plist>\n`;
  writeFileSync(join(contents, "Info.plist"), info);
  const settings = join(dir, "updates.plist");
  writeFileSync(settings, `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>SUPublicEDKey</key><string></string></dict></plist>\n`);
  const { status, stderr } = spawnSync(join(ROOT, "scripts/gaz/add-updater"), [join(dir, "Gaz.app"), "0.3.1"], { encoding: "utf8", env: { ...process.env, GAZ_UPDATES_PLIST: settings } });
  assert.equal(status, 0, stderr);
  assert.match(stderr, /won't update itself/);
  assert.equal(readFileSync(join(contents, "Info.plist"), "utf8"), info);
});
