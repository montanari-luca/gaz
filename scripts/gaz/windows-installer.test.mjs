import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { requirePackage } from "../lib/packages.cjs";
import { rebrand } from "./rebrand.mjs";

const YAML = requirePackage("yaml");
const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const read = (path) => readFileSync(join(ROOT, path), "utf8");
const WORKFLOW = ".github/workflows/windows.yml";
const { on, jobs } = YAML.parse(read(WORKFLOW));

const ran = (build, version, installer) => {
  const outputs = { package_build: "true", arm64_build: "true", full: "true" };
  const needs = {};
  for (const [id, job] of Object.entries(jobs)) {
    const js = job.if.replace(/^\$\{\{|\}\}$/g, "").replaceAll("!cancelled()", "true").replace(/\bneeds\.([\w-]+)/g, 'needs["$1"]');
    const runs = new Function("needs", "inputs", "github", `return (${js});`)(needs, { build, version, installer }, { event_name: "workflow_dispatch" });
    needs[id] = { result: runs ? "success" : "skipped", outputs };
  }
  return Object.keys(needs).filter((id) => needs[id].result === "success");
};

test("Windows builds use only GitHub's runners, also after a pull from Ardia", () => {
  assert.doesNotMatch(read(WORKFLOW), /blacksmith/);
  const theirs = "    runs-on: ${{ a && 'blacksmith-16vcpu-windows-2025' || 'ubuntu-24.04' }}\n    timeout-minutes: 45\n";
  assert.equal(rebrand(WORKFLOW, theirs), "    runs-on: ${{ a && 'windows-latest' || 'ubuntu-24.04' }}\n    timeout-minutes: 300\n");
});

test("a build job that fetches more sources after its checkout can sign in to this private repository", () => {
  const fetching = Object.keys(jobs).filter((id) => jobs[id].steps.some(({ run = "" }) => run.includes("sparse-checkout")));
  assert.deepEqual(fetching, ["gpui-x64-build", "gpui-arm64-build"]);
  for (const id of fetching) {
    const { with: options } = jobs[id].steps.find(({ uses = "" }) => uses.startsWith("actions/checkout@"));
    assert.equal(options["persist-credentials"], true, id);
    assert.equal(jobs[id].permissions.contents, "read", id);
  }
});

test("the Gaz installer runs after an x64 app build with a version, and no other packaging job runs with it", () => {
  assert.equal(on.workflow_dispatch.inputs.installer.default, false);
  assert.deepEqual(ran("x64-app", "1.2.3", true), ["identity", "gpui-x64-build", "gaz-x64-installer"]);
  assert.deepEqual(ran("x64-app", "1.2.3", false), ["identity", "gpui-x64-build"]);
  assert.deepEqual(ran("x64-app", "", true), ["identity", "gpui-x64-build"]);
  assert.ok(jobs["gaz-x64-installer"].needs.includes("gpui-x64-build"), "it holds no runner while the app compiles");
});

test("the installer is made only from an app that opened, then installed and updated itself", () => {
  const steps = jobs["gaz-x64-installer"].steps.map(({ run = "" }) => run);
  const at = (script) => steps.findIndex((run) => run.includes(script));
  assert.ok(at("smoke-gpui.ps1") >= 0 && at("smoke-gpui.ps1") < at("make-installer.ps1"));
  assert.ok(at("make-installer.ps1") < at("installer-check.ps1"));
  assert.doesNotMatch(read(WORKFLOW), /ARDIA_UPDATE_FEED|sign-update/);
  const { with: options } = jobs["gaz-x64-installer"].steps.find(({ uses = "" }) => uses.startsWith("actions/checkout@"));
  for (const [, path] of read("scripts/dev/verify-packaged-features.mjs").matchAll(/new URL\("\.\.\/([^"]+)"/g)) {
    assert.ok(options["sparse-checkout"].split("\n").includes(`/${path}`), `the feature check reads ${path}`);
  }
  assert.match(steps[at("installer-check.ps1")], / -Shard 1,7$/, "a fresh install and an update");
  assert.match(read("scripts/build/windows/installer-check.ps1"), /--only "updates\.configured,adblock\.settings" --expect-updates auto /);
});

test("Windows installs Gaz.exe into a Gaz folder and moves an earlier copy only when it was Gaz's", () => {
  const setup = read("packaging/windows/installer/Ardia.iss");
  assert.match(setup, /^DefaultDirName=\{code:InstallFolder\}\nUsePreviousAppDir=no$/m);
  assert.match(setup, /Result := ExpandConstant\('\{localappdata\}\\Programs\\Gaz'\);/);
  assert.doesNotMatch(setup, /Ardia\.exe|Programs\\Ardia/);
  const [, id] = setup.match(/^AppId=\{(\{[0-9A-F-]+\})$/m);
  assert.ok(setup.includes(`Uninstall\\${id}_is1'`), "the earlier copy is found under this app's own uninstall entry");
  assert.match(setup, /CompareText\(PreviousFolder, EarlierDefaultFolder\) = 0\) and RegQueryStringValue\(HKCU, UninstallEntryKey, 'DisplayName', Name\) and \(Name = 'Gaz'\)/);
  const removal = setup.slice(setup.indexOf("procedure RemoveEarlierFolder"), setup.indexOf("procedure NoteInstalledShells"));
  assert.doesNotMatch(removal, /DelTree/, "files that aren't Gaz's stay");
  assert.ok(removal.indexOf("next install removes them") < removal.indexOf("MovingValue"), "an unfinished move is finished by the next install");
  assert.match(setup, /UpdateLoginItems;\n    RepointEarlierShortcuts;\n#ifdef RetiredList\n    RemoveEarlierFolder;/);
  assert.match(read("scripts/build/windows/layout.ps1"), /^  Launcher = "Gaz\.exe"$/m);
  const check = read("scripts/build/windows/installer-check.ps1");
  assert.match(check, /Add-EarlierCopy\n[^]*"the installer"\n  Check-EarlierCopyMoved/);
});

test("Windows shows the program as Gaz", () => {
  const identity = read("scripts/build/windows/launcher-identity.ps1");
  for (const key of ["FileDescription", "ProductName", "CompanyName"]) assert.match(identity, new RegExp(`^  ${key} = "Gaz"$`, "m"));
});

test("no Windows script, installer or workflow still expects Ardia.exe in any spelling", () => {
  const scripts = ["scripts/build/windows", "packaging/windows/installer"].flatMap((folder) =>
    readdirSync(join(ROOT, folder), { withFileTypes: true }).filter((entry) => entry.isFile()).map(({ name }) => `${folder}/${name}`),
  );
  assert.ok(scripts.includes("scripts/build/windows/pe-imports.test.ps1"));
  const paths = [...scripts, WORKFLOW, ".github/workflows/film-windows.yml", "third_party/gpui/gpui_windows/src/taskbar_icon.rs"];
  assert.deepEqual(paths.filter((path) => /ardia\\*\.exe/i.test(read(path))), []);
});
