import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("every desktop system can offer Ardia as the app for PDF files (#18296)", () => {
  const plist = read("crates/ardia-app/resources/Info.plist");
  const documents = /<key>CFBundleDocumentTypes<\/key>\s*<array>([\s\S]*?)<key>CFBundleExecutable<\/key>/.exec(plist)?.[1];
  assert.match(documents ?? "", /<string>com\.adobe\.pdf<\/string>/, "macOS: Info.plist");

  const mimeTypes = /MimeType=([^\\\n]*)/.exec(read("scripts/build/linux/linux_formats.py"))?.[1].split(";");
  assert.ok(mimeTypes?.includes("application/pdf"), "Linux: the desktop entry");

  const installer = read("packaging/windows/installer/Ardia.iss");
  const listed = (rows) => [...installer.matchAll(rows)].map(([, type, progId]) => `${type} ${progId}`).sort();
  const offered = listed(/Capabilities\\FileAssociations"; ValueType: string; ValueName: "(\.\w+)"; ValueData: "(\w+)"/g);
  const openWith = listed(/Software\\Classes\\(\.\w+)\\OpenWithProgids"; ValueType: string; ValueName: "(\w+)"/g);
  assert.ok(offered.includes(".pdf ArdiaPDF"), "Windows: Default apps");
  assert.deepEqual(openWith, offered, "Windows: Open with lists the same types as Default apps");
  const checked = [...read("scripts/build/windows/installer-check.ps1").matchAll(/"(\.\w+)" = "(\w+)"/g)].map(([, type, progId]) => `${type} ${progId}`).sort();
  assert.deepEqual(checked, offered, "installer-check.ps1 checks every type the installer registers");

  const [opens] = JSON.parse(read(`${app}/system_probe/windows_browser_registration.json`));
  for (const progId of new Set(offered.map((row) => row.split(" ")[1]))) {
    const command = opens[2].replaceAll('"', '""');
    assert.ok(installer.includes(`Subkey: "Software\\Classes\\${progId}\\shell\\open\\command"; ValueType: string; ValueName: ""; ValueData: "${command}"`), `${progId} opens Ardia`);
  }
});

test("every desktop system can also ask to become the app for PDF files, for the type it registers", () => {
  const source = (path) => production(read(`${app}/${path}`));
  const mac = source("system_probe/macos.rs");
  assert.match(mac, /typeWithIdentifier\(&NSString::from_str\("com\.adobe\.pdf"\)\)/, "macOS: the type");
  assert.match(mac, /toOpenContentType: &\*pdf/, "macOS: the request");
  assert.match(source("system_setup/linux.rs"), /"default", id, PDFS/, "Linux: the request");
  assert.match(source("system_setup/linux.rs"), /const PDFS: &str = "application\/pdf";/, "Linux: the type");
  assert.match(source("system_setup/windows.rs"), /current_choice\("\.pdf"\)/, "Windows: the type");
  assert.match(source("system_setup/mod.rs"), /const WINDOWS_PDF_PROG_ID: &str = "ArdiaPDF";/, "Windows: the installer's class");
});
