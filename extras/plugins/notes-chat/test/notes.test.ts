import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { edit, editElsewhere, host, until, web } from "./host.ts";

let launches = 0;
async function launch() {
  const store = await import(`../src/store.ts?launch=${++launches}` as string);
  await store.ready;
  return store as typeof import("../src/store.ts");
}
const texts = (): string[] => [...host.items.values()].flatMap((item) => (item.value ? [item.value.text] : [])).sort();
const rest = (ms = 60) => new Promise((done) => setTimeout(done, ms));

beforeEach(() => {
  host.items.clear();
  host.files.clear();
  host.storage.clear();
  host.tabs = [];
  host.failItems = 0;
  host.failWrites = 0;
  host.slowGets = null;
});

const older = () => {
  host.files.set("note-1.md", "First text");
  host.files.set("note-3.md", "Third text");
  host.files.set("chat-2.json", '{"messages":[]}');
  host.storage.set("index", {
    next: 4,
    entries: [
      { id: "note-1", kind: "note", title: "First", updated: 100 },
      { id: "chat-2", kind: "chat", title: "Asked", updated: 200 },
      { id: "note-3", kind: "note", title: "", updated: 300 },
      { id: "note-4", kind: "note", title: "Only a title", updated: 400 },
    ],
  });
};

test("notes from before syncing move over once, with their pages, titles and order", async () => {
  older();
  const store = await launch();
  const shown = () => store.entries("note").map((entry) => [entry.id, store.shownTitle(entry), store.textOf(entry.id)]);
  const all = [
    ["note-4", "Only a title", ""],
    ["note-3", "Third text", "Third text"],
    ["note-1", "First", "First text"],
  ];
  assert.deepEqual(shown(), all);
  assert.deepEqual([...host.files.keys()], ["chat-2.json"], "chats stay in their files");
  assert.deepEqual(texts(), ["", "First text", "Third text"]);
  assert.ok([...host.items.keys()].every((key) => /^note-[a-z0-9]{12,}$/.test(key)), "no key is one another computer could use too");
  await until("the list is saved", () => !JSON.stringify((host.storage.get("index") as any).entries).includes("note-"));

  const again = await launch();
  assert.deepEqual(again.entries("note").map((entry) => entry.id), all.map(([id]) => id));
  assert.equal(host.items.size, 3);
  assert.equal(again.entries("chat")[0].title, "Asked");
});

test("a copied profile that moves the same notes over does it under the same keys", async () => {
  older();
  await launch();
  const first = [...host.items.keys()].sort();
  host.items.clear();
  host.files.clear();
  older();
  host.files.set("note-3.md", "Third text, changed there");
  await launch();
  const second = [...host.items.keys()].sort();
  assert.equal(second.length, 3);
  assert.equal(second.filter((key) => first.includes(key)).length, 2, "only the changed one is a note of its own");
});

test("a move cut off at any step loses nothing and doubles nothing", async () => {
  for (const fail of ["item", "file", "index"] as const) {
    host.items.clear();
    host.files.clear();
    host.storage.clear();
    older();
    if (fail === "item") host.failItems = 2;
    if (fail === "index") host.failWrites = 1;
    const removeFile = host.files.delete;
    if (fail === "file") host.files.delete = () => { throw new Error("busy"); };
    const store = await launch();
    host.files.delete = removeFile;
    const ids = () => store.entries("note").map((entry) => entry.id);
    assert.deepEqual(ids(), ["note-4", "note-3", "note-1"], fail);
    for (const entry of store.entries("note")) await store.readEntry(entry);
    assert.equal(store.textOf("note-3"), "Third text", fail);
    await rest(400);
    const again = await launch();
    assert.deepEqual(again.entries("note").map((entry) => entry.id), ["note-4", "note-3", "note-1"], fail);
    assert.deepEqual(texts(), ["", "First text", "Third text"], fail);
    assert.deepEqual([...host.files.keys()], ["chat-2.json"], fail);
  }
});

test("a note file changed by an older version comes back as a note of its own", async () => {
  older();
  await launch();
  await rest(400);
  host.files.set("note-1.md", "Written by an older version");
  const store = await launch();
  assert.equal(store.textOf("note-1"), "First text");
  assert.ok(texts().includes("Written by an older version"));
  assert.equal(host.files.has("note-1.md"), false);
});

test("another computer's edit, new note and deletion show without touching anything else", async () => {
  const store = await launch();
  const note = store.make("note", "List", "Milk");
  await until("it is saved", () => host.items.get(note.id)?.value.text === "Milk");
  editElsewhere(note.id, { title: "Shopping", text: "Milk and bread" });
  await until("the edit shows", () => store.textOf(note.id) === "Milk and bread");
  assert.equal(note.title, "Shopping");
  editElsewhere("note-fromthedesk", { title: "Desk", text: "New" });
  await until("the new note shows", () => store.entryOf("note-fromthedesk") !== undefined);
  assert.equal(store.shownTitle(store.entryOf("note-fromthedesk")!), "Desk");
  editElsewhere(note.id, null);
  await until("the deletion shows", () => store.entryOf(note.id) === undefined);
  assert.deepEqual(store.entries("note").map((entry) => entry.id), ["note-fromthedesk"]);
  store.putText(store.entryOf("note-fromthedesk")!, "New and mine");
  await until("a later edit is saved", () => texts().includes("New and mine"));
  assert.equal([...host.items.keys()].some((key) => key.startsWith("copy-")), false, "nothing was edited twice");
});

test("a note a later version keeps in another form stays as it was, and no edit is lost", async () => {
  const store = await launch();
  const note = store.make("note", "Plan", "Readable");
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  editElsewhere("folder-1", { name: "A folder" });
  editElsewhere(note.id, { blocks: ["Unreadable"] });
  await rest();
  assert.deepEqual(store.entries("note").map((entry) => store.textOf(entry.id)), ["Readable"]);
  store.putText(note, "Readable too");
  await until("the edit is saved", () => host.items.get(note.id).value.text === "Readable too");
  assert.ok([...host.items.values()].some((item) => item.value?.blocks), "the other form is kept as a copy");
});

test("typing while another computer's edit arrives keeps both", async () => {
  const store = await launch();
  const note = store.make("note", "Plan", "Plan");
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  edit(note.id, { title: "Plan", text: "Plan from the desk" }, "Desk");
  store.putText(note, "Plan from here");
  host.synced.ring({ keys: [note.id] });
  await until("both are kept", () => store.entries("note").length === 2);
  assert.equal(store.textOf(note.id), "Plan from here");
  const copy = store.entries("note").find((entry) => entry !== note)!;
  assert.equal(store.textOf(copy.id), "Plan from the desk");
  assert.equal(store.shownTitle(copy), "Plan (from Desk)");
  store.putText(copy, "Plan from the desk, read");
  await until("a copy you edit is a plain note", () => store.shownTitle(copy) === "Plan");
});

test("a letter typed just before the other text is drawn doesn't undo it", async () => {
  const store = await launch();
  const note = store.make("note", "Plan", "Buy milk");
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  editElsewhere(note.id, { title: "Plan", text: "Buy milk, bread and a much longer list" });
  await until("the other text is here", () => store.textOf(note.id)!.includes("bread"));
  store.putText(note, "Buy milks");
  await until("both are kept", () => texts().length === 2);
  assert.deepEqual(texts(), ["Buy milk, bread and a much longer list", "Buy milks"]);

  editElsewhere(note.id, { title: "Plan", text: "Buy milks and tea" });
  await until("the next edit is here", () => store.textOf(note.id) === "Buy milks and tea");
  store.putText(note, "Buy milks and tea!");
  await until("typing on it goes on from it", () => host.items.get(note.id).value.text === "Buy milks and tea!");
  assert.equal(texts().length, 2);
});

test("an answer that is older than the latest save is asked for again", async () => {
  const store = await launch();
  const note = store.make("note", "", "One");
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  let go = () => {};
  host.slowGets = new Promise((done) => (go = done));
  host.synced.ring({ keys: [note.id] });
  await rest(5);
  store.putText(note, "Two");
  await until("the save lands first", () => host.items.get(note.id).value.text === "Two");
  await rest(300);
  host.slowGets = null;
  go();
  await rest(50);
  assert.equal(store.textOf(note.id), "Two");
});

test("a note deleted here that was edited elsewhere at once comes back", async () => {
  const store = await launch();
  const note = store.make("note", "Keep", "Mine");
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  await store.remove(note);
  await rest(20);
  assert.equal(store.entryOf(note.id), undefined);
  editElsewhere(note.id, { title: "Keep", text: "Edited at the desk" });
  await until("it is back", () => store.textOf(note.id) === "Edited at the desk");
});

test("a page showing a note deleted elsewhere says so and its tab stays", async () => {
  const store = await launch();
  const note = store.make("note", "Shown", "text");
  host.tabs = [web("t1", `${store.PAGES}${note.id}`)];
  await store.adopt(host.tabs[0]);
  await until("it is saved", () => host.items.has(note.id));
  await rest(300);
  editElsewhere(note.id, null);
  await until("it is gone", () => store.entryOf(note.id) === undefined);
  assert.equal(host.tabs.length, 1);
  const slot = host.slots.findIndex((made) => made.key === `notes-chat/${note.id}`) + 1;
  assert.equal(host.removed.includes(slot), false);
});

test("chats and their keys never reach the synced items", async () => {
  const store = await launch();
  const chat = store.make("chat", "Private", '{"messages":[{"role":"user","text":"secret"}]}');
  store.rename(chat, "Private question");
  await until("the chat is in its file", () => host.files.has(`${chat.id}.json`));
  await rest(300);
  assert.equal(host.items.size, 0);
});
