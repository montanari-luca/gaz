import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { host, until, web } from "./host.ts";

const store = await import("../src/store.ts");
await store.ready;

const page = (id: string) => `${store.PAGES}${id}`;
const slot = (id: string) => host.slots.findIndex((made) => made.key === `notes-chat/${id}`) + 1;

beforeEach(async () => {
  host.tabs = [];
  for (const entry of [...store.entries("note"), ...store.entries("chat")]) await store.remove(entry);
  host.opened.length = 0;
  host.activated.length = 0;
  host.removed.length = 0;
});

for (const kind of ["note", "chat"] as const) {
  test(`deleting the open ${kind} keeps its panel and shows the latest other one`, async () => {
    const [older, latest, open] = [store.make(kind, "Older"), store.make(kind, "Latest"), store.make(kind, "Open")];
    older.updated = 1;
    latest.updated = 2;
    host.tabs = [web("t1", "https://a.b"), web("t2", page(open.id), { active: true })];
    await store.mount(open);
    const gone = slot(open.id);
    const removing = store.remove(open);
    assert.ok(store.entryOf(open.id), "the page still draws while its panel moves on");
    assert.ok(!store.entries(kind).includes(open), "the list drops it at once");
    await removing;
    assert.deepEqual(host.tabs.map((tab) => tab.url), ["https://a.b", page(latest.id)]);
    assert.equal(store.entryOf(open.id), undefined);
    assert.equal(host.labels.at(-1).title, "Latest");
    assert.equal(store.opensListed(latest.id), true, "the list stays up");
    assert.equal(store.opensListed(latest.id), false);
    await until("the old page is let go", () => host.removed.includes(gone));
  });

  test(`deleting the only ${kind} leaves its panel on a new one`, async () => {
    const only = store.make(kind, "Only", "text");
    host.tabs = [web("t2", page(only.id))];
    await store.remove(only);
    const [fresh] = store.entries(kind);
    assert.notEqual(fresh.id, only.id);
    assert.deepEqual(host.tabs.map((tab) => tab.url), [page(fresh.id)]);
    assert.equal(store.opensListed(fresh.id), false, "it opens ready to write");
    assert.equal([...host.files.keys()].some((name) => name.startsWith(`${only.id}.`)), false);
  });
}

test("a panel that can't move on stays open and the note still goes", async () => {
  const [note] = [store.make("note", "Stuck"), store.make("note", "Other")];
  host.tabs = [web("t2", page(note.id))];
  Object.defineProperty(host.tabs[0], "url", { get: () => page(note.id), set: () => { throw new Error("stuck"); } });
  await store.remove(note);
  assert.equal(host.tabs.length, 1);
  assert.equal(store.entryOf(note.id), undefined);
  assert.equal(host.removed.includes(slot(note.id)), false, "its page still says that it was deleted");
});

test("picking a note turns the panel, or goes to it when it is already beside", async () => {
  const [one, two] = [store.make("note", "One"), store.make("note", "Two")];
  host.tabs = [web("t1", "https://a.b"), web("t2", page(one.id), { active: true })];
  await store.pick(two, store.tabShowing(one.id));
  assert.deepEqual(host.tabs.map((tab) => tab.url), ["https://a.b", page(two.id)]);
  host.tabs.push(web("t3", page(one.id)));
  await store.pick(one, store.tabShowing(two.id));
  assert.deepEqual(host.activated, ["t3"]);
  assert.equal(host.tabs[1].url, page(two.id));
  assert.equal(host.opened.length, 0);
});

test("a tab that comes back on a deleted note has a page", async () => {
  await store.adopt(web("t9", page("note-999")));
  assert.notEqual(slot("note-999"), 0);
});

test("a page and its header show the same panel, and forget it once closed", () => {
  const note = store.make("note", "Shared");
  let told = 0;
  store.watch({ viewId: 1, notify: () => void told++ } as any, note.id);
  host.tabs = [web("t1", page(note.id))];
  store.turnPanel(note.id, "read");
  assert.equal(store.panelOf(note.id), "read");
  store.turnPanel(note.id, "list");
  assert.equal(store.panelOf(note.id), "list");
  store.turnPanel(note.id, "list");
  assert.equal(store.panelOf(note.id), "", "pressing its button again goes back");
  store.showPanel(note.id, "");
  assert.equal(told, 3);
  store.showPanel(note.id, "read");
  store.tidy();
  assert.equal(store.panelOf(note.id), "read");
  host.tabs = [];
  store.tidy();
  assert.equal(store.panelOf(note.id), "");
});
