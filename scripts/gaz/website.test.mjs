import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../..");
const READS = /["'`]((?:\.\.\/)+(?:(?:apps|infra)\/)?site\/[^"'`$\s]+)["'`]/g;
const WEBSITE = /^(?:apps|infra)\/site\//;
const WEBSITE_TOOLS = /^apps\/videos\/scripts\/features\//;
const ENDINGS = ["", ".ts", ".tsx", ".mjs", ".js", "/index.ts"];

const exists = (path) => ENDINGS.some((ending) => statSync(join(ROOT, path + ending), { throwIfNoEntry: false }));

const websiteReads = (path, source) =>
  [...source.matchAll(READS)].map(([, read]) => posix.join(posix.dirname(path), read)).filter((read) => WEBSITE.test(read));

test("a read of a website file is found from the file that names it", () => {
  assert.deepEqual(websiteReads("apps/dashboard/src/server/sql.ts", 'import { a } from "../../../site/src/data/telemetry.ts";'), ["apps/site/src/data/telemetry.ts"]);
  assert.deepEqual(websiteReads("infra/feedback/test/a.mjs", 'new URL("../../site/nginx.conf", import.meta.url)'), ["infra/site/nginx.conf"]);
  assert.deepEqual(websiteReads("crates/ui/src/a.rs", 'include_str!("../../../apps/site/a.txt"); "../site/b"'), ["apps/site/a.txt"]);
});

test("nothing reads a file of Ardia's website, which this repo leaves out", () => {
  const listed = execFileSync("git", ["-C", ROOT, "ls-files", "-z", "--", "*.ts", "*.tsx", "*.js", "*.mjs", "*.cjs", "*.rs"], { encoding: "utf8", maxBuffer: 1 << 28 });
  const own = "scripts/gaz/website.test.mjs";
  const missing = listed.split("\0").filter((path) => path && path !== own && !WEBSITE.test(path) && !WEBSITE_TOOLS.test(path) && exists(path)).flatMap((path) =>
    websiteReads(path, readFileSync(join(ROOT, path), "utf8")).filter((read) => !exists(read)).map((read) => `${path} reads ${read}`));
  assert.deepEqual(missing, [], "drop the read, or add the file to the exceptions in scripts/gaz/not-from-upstream and bring it back");
});
