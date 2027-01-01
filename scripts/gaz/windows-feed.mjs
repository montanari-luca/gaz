#!/usr/bin/env node
import { createHash } from "node:crypto";
import { readFileSync, realpathSync } from "node:fs";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";
import { checkWindowsFeed } from "../release/windows-feed-check.mjs";
import { windowsEnvelope } from "../build/windows/sign-update.mjs";

const USAGE = `usage: node scripts/gaz/windows-feed.mjs manifest <version> <build> <download folder> <installer>
       node scripts/gaz/windows-feed.mjs envelope <manifest> <signature> > <feed>
       node scripts/gaz/windows-feed.mjs check <feed> <public key> <version> <build> <download folder> <installer>

Makes and checks Gaz's Windows update feed for scripts/gaz/release. manifest prints what sign_update signs, envelope
joins it with that signature (base64), and check fails unless installed copies would take the feed's update and it
names exactly that installer. The public key is the base64 SUPublicEDKey in scripts/gaz/updates.plist.`;

export function manifest(version, build, downloads, installer) {
  const bytes = readFileSync(installer);
  const x64 = { url: `${downloads}/${basename(installer)}`, sha256: createHash("sha256").update(bytes).digest("hex"), bytes: bytes.length };
  return `${JSON.stringify({ version, build: Number(build), x64 })}\n`;
}

export function pem(key) {
  return `-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA${key}\n-----END PUBLIC KEY-----\n`;
}

export function check(feed, key, version, build, downloads, installer) {
  const publishedUnder = `${downloads.slice(0, downloads.lastIndexOf("/"))}/`;
  const offered = checkWindowsFeed(feed, { publicKey: pem(key), channel: "stable", publishedUnder });
  const expected = JSON.parse(manifest(version, build, downloads, installer));
  const { x64, ...others } = offered.installers;
  const found = { version: offered.version, build: offered.build, x64, ...others };
  if (JSON.stringify(found) !== JSON.stringify(expected)) throw new Error(`the feed offers ${JSON.stringify(found)}, not ${JSON.stringify(expected)}`);
}

const COMMANDS = {
  manifest: [4, (...facts) => process.stdout.write(manifest(...facts))],
  envelope: [2, (path, signature) => process.stdout.write(windowsEnvelope(readFileSync(path), Buffer.from(signature, "base64")))],
  check: [6, (path, ...facts) => check(readFileSync(path), ...facts)],
};

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [name, ...given] = process.argv.slice(2);
  const [count, run] = COMMANDS[name] ?? [];
  if (!run || given.length !== count) {
    console.error(USAGE);
    process.exit(2);
  }
  try {
    run(...given);
  } catch (error) {
    console.error(`windows-feed: ${error.message}`);
    process.exit(1);
  }
}
