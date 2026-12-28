import { test } from "node:test";
import assert from "node:assert/strict";

import { host, until } from "./host.ts";

test("a notes list that can't be read is retried and never written over", async () => {
  host.files.set("note-1.md", "Keep me");
  host.storage.set("index", { next: 2, entries: [{ id: "note-1", kind: "note", title: "Kept", updated: 1 }] });
  host.failReads = 1;
  const store = await import("../src/store.ts");
  await until("the problem shows", () => store.loadProblem() !== "");
  assert.equal(store.entries("note").length, 0);
  await store.ready;
  assert.equal(store.loadProblem(), "");
  assert.equal(store.make("note").id, "note-2");
  assert.deepEqual(store.entries("note").map((entry) => entry.id).sort(), ["note-1", "note-2"]);
  assert.equal(host.files.get("note-1.md"), "Keep me");
});

test("notes missing from a lost list come back from their files", async () => {
  host.files.set("note-7.md", "Found");
  host.storage.delete("index");
  const store = await import("../src/store.ts?again" as string);
  await store.ready;
  assert.ok(store.entryOf("note-7"));
  assert.equal(store.make("note").id, "note-8");
});
