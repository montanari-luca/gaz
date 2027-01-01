import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const TOOLS = ["scripts/dev/agent/sync-upstream", "scripts/gaz/merge-attributes", "scripts/gaz/not-from-upstream", "scripts/gaz/rebrand.json", "scripts/gaz/rebrand.mjs"];
const lines = (name) => Array.from({ length: 30 }, (_, at) => `${name} line ${at}\n`).join("");
const SHOTS = ["assets", "shots"].join("/");
const picture = (seed) => Buffer.from(Array.from({ length: 4000 }, (_, at) => (at * seed + (at >> 3)) % 256));

const env = {
  ...process.env,
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_SYSTEM: "/dev/null",
  GIT_AUTHOR_NAME: "t",
  GIT_AUTHOR_EMAIL: "t@example.com",
  GIT_COMMITTER_NAME: "t",
  GIT_COMMITTER_EMAIL: "t@example.com",
};

const repository = (at) => {
  const file = (path) => join(at, path);
  const git = (...args) => {
    const { status, stdout, stderr } = spawnSync("git", ["-C", at, ...args], { encoding: "utf8", env });
    assert.equal(status, 0, `git ${args.join(" ")}: ${stderr}`);
    return stdout;
  };
  return {
    at,
    git,
    has: (path) => existsSync(file(path)),
    read: (path) => readFileSync(file(path)),
    text: (path) => readFileSync(file(path), "utf8"),
    remove: (path) => rmSync(file(path), { recursive: true }),
    write: (path, text) => {
      mkdirSync(dirname(file(path)), { recursive: true });
      writeFileSync(file(path), text);
    },
    move: (from, to) => {
      mkdirSync(dirname(file(to)), { recursive: true });
      renameSync(file(from), file(to));
    },
    commit: (message) => {
      git("add", "-A");
      git("commit", "-q", "-m", message);
    },
  };
};

const world = (t) => {
  const home = mkdtempSync(join(tmpdir(), "sync-upstream-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  mkdirSync(join(home, "ardia"));
  const ardia = repository(join(home, "ardia"));
  ardia.git("init", "-q", "-b", "main");
  ardia.write("crates/ardia-ui/src/lib.rs", 'const NAME: &str = "Hello";\n');
  ardia.write("apps/site/src/pages/index.astro", lines("home"));
  ardia.write("apps/site/src/pages/old.astro", lines("old"));
  ardia.write("apps/site/src/data/shared.ts", lines("shared"));
  ardia.write("apps/site/src/data/telemetry.ts", lines("telemetry"));
  ardia.write("apps/site/src/data/versions.ts", lines("versions"));
  ardia.write("apps/site/src/content/release-notes/0.1.0.md", "first\n");
  ardia.write("apps/site/src/assets/shots/window.webp", picture(7));
  ardia.write("apps/site/src/assets/shots/split.webp", picture(11));
  ardia.write("apps/site/src/assets/shots/pip.webp", picture(13));
  ardia.write("infra/site/nginx.conf", lines("nginx"));
  ardia.commit("start");

  spawnSync("git", ["clone", "-q", ardia.at, join(home, "gaz")], { env });
  const gaz = repository(join(home, "gaz"));
  for (const tool of TOOLS) {
    mkdirSync(dirname(join(gaz.at, tool)), { recursive: true });
    copyFileSync(join(ROOT, tool), join(gaz.at, tool));
  }
  for (const name of ["window", "split", "pip"]) gaz.move(`apps/site/src/assets/shots/${name}.webp`, `${SHOTS}/${name}.webp`);
  gaz.remove("apps/site/src/pages");
  gaz.remove("apps/site/src/data/shared.ts");
  gaz.remove("infra/site");
  gaz.commit("no website");
  spawnSync("git", ["clone", "-q", "--bare", gaz.at, join(home, "origin")], { env });
  gaz.git("remote", "set-url", "origin", join(home, "origin"));
  gaz.git("remote", "add", "upstream", ardia.at);

  const sync = (...args) => {
    const { status, stdout, stderr } = spawnSync(join(gaz.at, "scripts/dev/agent/sync-upstream"), args, { encoding: "utf8", env });
    return { status, said: stdout + stderr };
  };
  return { ardia, gaz, sync };
};

test("a pull leaves every kind of website change out and takes the rest", (t) => {
  const { ardia, gaz, sync } = world(t);
  const window = gaz.read(`${SHOTS}/window.webp`);
  ardia.write("apps/site/src/pages/index.astro", `${lines("home")}changed\n`);
  ardia.remove("apps/site/src/pages/old.astro");
  ardia.write("apps/site/src/pages/new.astro", lines("new"));
  ardia.write("apps/site/src/assets/shots/fresh.webp", picture(17));
  ardia.write("apps/site/src/assets/shots/window.webp", picture(19));
  ardia.remove("apps/site/src/assets/shots/split.webp");
  ardia.move("apps/site/src/assets/shots/pip.webp", "apps/site/src/assets/screens/pip.webp");
  ardia.write("infra/site/nginx.conf", `${lines("nginx")}changed\n`);
  ardia.write("infra/site/new.conf", "new\n");
  ardia.write("apps/site/src/data/telemetry.ts", `${lines("telemetry")}changed\n`);
  ardia.write("apps/site/src/data/versions.ts", `${lines("versions")}changed\n`);
  ardia.write("apps/site/src/content/release-notes/0.2.0.md", "second\n");
  ardia.write("crates/ardia-ui/src/lib.rs", 'const NAME: &str = "Hello from Ardia";\n');
  ardia.commit("a busy day");

  const { status, said } = sync();
  assert.equal(status, 0, said);
  assert.match(said, /left out Ardia's changes to \d+ website file\(s\)/);
  assert.equal(gaz.git("status", "--porcelain"), "");
  assert.deepEqual(gaz.git("ls-files", "apps", "infra", "assets", "crates").trim().split("\n"), [
    "apps/site/src/content/release-notes/0.1.0.md",
    "apps/site/src/content/release-notes/0.2.0.md",
    "apps/site/src/data/telemetry.ts",
    "apps/site/src/data/versions.ts",
    `${SHOTS}/pip.webp`,
    `${SHOTS}/split.webp`,
    `${SHOTS}/window.webp`,
    "crates/ardia-ui/src/lib.rs",
  ]);
  assert.ok(gaz.read(`${SHOTS}/window.webp`).equals(window));
  assert.equal(gaz.text("apps/site/src/data/telemetry.ts"), lines("telemetry"));
  assert.match(gaz.text("apps/site/src/data/versions.ts"), /changed/);
  assert.equal(gaz.text("crates/ardia-ui/src/lib.rs"), 'const NAME: &str = "Hello from Gaz";\n');
  assert.match(sync().said, /already up to date/);
});

test("--to stops at an earlier commit of Ardia's main and the next pull takes the rest", (t) => {
  const { ardia, gaz, sync } = world(t);
  ardia.write("first.txt", "first\n");
  ardia.commit("first");
  const first = ardia.git("rev-parse", "HEAD").trim();
  ardia.write("second.txt", "second\n");
  ardia.commit("second");
  assert.equal(sync("--to").status, 64);
  assert.match(sync("--to", "nowhere").said, /there is no commit nowhere/);
  assert.match(sync("--to", "HEAD").said, /isn't on Ardia's main/);

  const { status, said } = sync("--to", first);
  assert.equal(status, 0, said);
  assert.ok(gaz.has("first.txt") && !gaz.has("second.txt"));
  assert.match(sync("--to", first).said, /already up to date/);
  assert.equal(sync().status, 0);
  assert.ok(gaz.has("second.txt"));
});

test("a website of our own in the same folder is never touched", (t) => {
  const { ardia, gaz, sync } = world(t);
  gaz.write("apps/site/src/pages/index.astro", "our own page\n");
  gaz.write("apps/site/package.json", "{}\n");
  gaz.commit("our website");
  gaz.git("push", "-q", "origin", "main");
  ardia.write("apps/site/src/pages/index.astro", `${lines("home")}changed\n`);
  ardia.write("apps/site/package.json", '{ "name": "theirs" }\n');
  ardia.commit("their website");

  const { status, said } = sync();
  assert.equal(status, 0, said);
  assert.equal(gaz.text("apps/site/src/pages/index.astro"), "our own page\n");
  assert.equal(gaz.text("apps/site/package.json"), "{}\n");
});

test("a file Ardia moves out of its website comes along", (t) => {
  const { ardia, gaz, sync } = world(t);
  ardia.move("apps/site/src/data/shared.ts", "packages/core/src/shared.ts");
  ardia.commit("share it");

  const { status, said } = sync();
  assert.equal(status, 0, said);
  assert.match(said, /took packages\/core\/src\/shared\.ts/);
  assert.equal(gaz.text("packages/core/src/shared.ts"), lines("shared"));
  assert.ok(!gaz.has("apps/site/src/data/shared.ts"));
});

test("a clash in the app still stops the pull, with the website already left out", (t) => {
  const { ardia, gaz, sync } = world(t);
  gaz.write("crates/ardia-ui/src/lib.rs", 'const NAME: &str = "Ours";\n');
  gaz.commit("ours");
  gaz.git("push", "-q", "origin", "main");
  ardia.write("crates/ardia-ui/src/lib.rs", 'const NAME: &str = "Theirs";\n');
  ardia.write("apps/site/src/pages/index.astro", `${lines("home")}changed\n`);
  ardia.commit("theirs");

  const { status, said } = sync();
  assert.equal(status, 1, said);
  assert.match(said, /git merge --abort:\ncrates\/ardia-ui\/src\/lib\.rs\n$/);
  assert.ok(!gaz.has("apps/site/src/pages/index.astro"));
});
