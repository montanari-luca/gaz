import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { requirePackage } from "../lib/packages.cjs";

const YAML = requirePackage("yaml");
const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const read = (path) => readFileSync(join(ROOT, path), "utf8");
const WORKFLOW = ".github/workflows/gaz-windows.yml";
const { on, jobs } = YAML.parse(read(WORKFLOW));

test("Gaz for Windows builds only when asked, on GitHub's own runners", () => {
  assert.deepEqual(Object.keys(on), ["workflow_dispatch"]);
  assert.equal(on.workflow_dispatch.inputs.version.required, true);
  assert.deepEqual(Object.values(jobs).map((job) => job["runs-on"]), ["windows-latest", "windows-latest"]);
  assert.equal(jobs.installer.needs, "build", "it holds no runner while the app compiles");
  assert.match(read("scripts/gaz/release"), /gh workflow run gaz-windows\.yml -R "\$source_repo" --ref main -f "version=\$version" >/);
});

test("the installer carries the build number a Mac release of the same commit has", () => {
  const { steps } = jobs.build;
  assert.equal(steps[0].with["fetch-depth"], 0, "the count needs every commit");
  assert.match(steps.find(({ id }) => id === "identity").run, /git rev-list --count HEAD/);
  assert.match(read("scripts/build/macos.sh"), /rev-list --count HEAD/);
  assert.equal(jobs.installer.env.BUILD, "${{ needs.build.outputs.build }}");
});

test("the installer is made only from an app that opened, then installed and updated itself", () => {
  const steps = jobs.installer.steps.map(({ run = "" }) => run);
  const at = (script) => steps.findIndex((run) => run.includes(script));
  assert.ok(at("/smoke.ps1") >= 0 && at("/smoke.ps1") < at("make-installer.ps1"));
  assert.ok(at("make-installer.ps1") < at("installer-check.ps1"));
  assert.doesNotMatch(read(WORKFLOW), /ARDIA_UPDATE_FEED|sign-update/);
  assert.match(steps[at("installer-check.ps1")], / -Shard 1,6,7$/, "a fresh install, a blocked update and an update");
  assert.match(read("scripts/build/windows/installer-check.ps1"), /--only "updates\.configured,adblock\.settings" --expect-updates auto /);
  for (const [, script] of steps.join("\n").matchAll(/(scripts\/[\w/-]+\.\w+)/g)) assert.ok(read(script), script);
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

test("the blocked update check looks where Gaz installs and lists its files in the order Windows sorts them", () => {
  const blocked = read("packaging/windows/installer/blocked.test.ps1");
  const [, folder] = read("packaging/windows/installer/Ardia.iss").match(/Result := ExpandConstant\('\{localappdata\}\\(Programs\\[^'{]+)'\);/);
  assert.ok(blocked.includes(`$folder = Join-Path $env:LOCALAPPDATA "${folder}"`));
  const lists = [...blocked.match(/\$expected = (.+)/)[1].matchAll(/"([^"]+)"/g)].map(([, names]) => names.split(", "));
  assert.equal(lists.length, 2);
  for (const names of lists) assert.deepEqual(names, names.toSorted((a, b) => a.localeCompare(b, "en")));
});

test("every repository file the Windows build scripts name exists, and the app and its installer share Gaz's icon", () => {
  const named = (path) => [...read(path).matchAll(/Join-Path \$repository "([^"$]+)"/g)].map(([, file]) => file.replaceAll("\\", "/"));
  const scripts = readdirSync(join(ROOT, "scripts/build/windows")).filter((name) => name.endsWith(".ps1")).map((name) => `scripts/build/windows/${name}`);
  assert.deepEqual(scripts.flatMap((path) => named(path).filter((file) => !existsSync(join(ROOT, file))).map((file) => `${path}: ${file}`)), []);
  for (const script of ["assemble", "make-installer"]) {
    assert.ok(named(`scripts/build/windows/${script}.ps1`).includes("crates/app/resources/windows-app.ico"), script);
  }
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
  const paths = [...scripts, WORKFLOW, "third_party/gpui/gpui_windows/src/taskbar_icon.rs"];
  assert.deepEqual(paths.filter((path) => /ardia\\*\.exe/i.test(read(path))), []);
});
