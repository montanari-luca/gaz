import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { host, until, web, words } from "./host.ts";

const store = await import("../src/store.ts");
const { sessionOf } = await import("../src/session.ts");
const { connect, settingsReady } = await import("../src/settings.ts");
const { PROVIDERS } = await import("../src/providers.ts");
await import("../src/main.ts");
await store.ready;
await settingsReady;

const page = (id: string) => `${store.PAGES}${id}`;
const groq = PROVIDERS.find((provider) => provider.id === "groq")!;
const pane = () => host.tabs.find((tab) => tab.id === "t2");
const fill = (command: string) => host.fired.ring({ command: `notes-chat.${command}`, windowId: "w1", tabId: "t2" });
const filled = (what: string) => until(what, () => pane().url.startsWith(store.PAGES));

host.answer = (ask) =>
  ask.url.endsWith("/models") ? { status: 200, body: JSON.stringify({ data: [{ id: "gpt-6-luna", created: 1 }] }) } : { status: 200, chunks: words("It says hi") };

beforeEach(async () => {
  host.tabs = [];
  for (const entry of [...store.entries("note"), ...store.entries("chat")]) await store.remove(entry);
  host.tabs = [web("t1", "https://a.b"), web("t2", "", { active: true })];
  host.pages.set("t1", "The page's words");
  host.opened.length = 0;
  host.activated.length = 0;
  host.asks.length = 0;
});

test("a chat fills the empty pane it was picked in", async () => {
  fill("new-chat");
  await filled("the chat");
  const [chat] = store.entries("chat");
  assert.equal(pane().url, page(chat.id));
  assert.deepEqual(host.opened, [], "no pane is added");
});

test("the latest note fills the pane, or the next one when that is already beside it", async () => {
  const [older, latest] = [store.make("note", "Older"), store.make("note", "Latest")];
  older.updated = 1;
  latest.updated = 2;
  fill("latest-note");
  await filled("the latest note");
  assert.equal(pane().url, page(latest.id));
  host.tabs = [web("t1", page(latest.id)), web("t2", "ardia://newtab", { active: true })];
  fill("latest-note");
  await filled("the note before it");
  assert.equal(pane().url, page(older.id));
});

test("without a note, the latest note is a new one", async () => {
  fill("latest-note");
  await filled("a new note");
  assert.equal(pane().url, page(store.entries("note")[0].id));
});

test("a pane that has moved on to a page is left alone", async () => {
  pane().url = "https://c.d";
  fill("new-chat");
  await until("the chat opens beside it", () => host.opened.length > 0);
  assert.equal(pane().url, "https://c.d");
  assert.equal(host.opened[0].options.split, "right");
});

test("a summary waits as a draft without a model", async () => {
  fill("summarize");
  await filled("the chat");
  const session = sessionOf(store.entries("chat")[0])!;
  await until("the question is there", () => session.draft !== "");
  assert.equal(session.draft, "Summarize this page");
  assert.equal(host.asks.length, 0);
});

test("a summary asks about the page beside it", async () => {
  assert.equal(await connect(groq, "sk-test"), "");
  host.asks.length = 0;
  fill("summarize");
  await filled("the chat");
  const session = sessionOf(store.entries("chat")[0])!;
  await until("the answer ends", () => session.messages.length === 2 && !session.busy);
  assert.equal(session.messages[0].text, "Summarize this page");
  assert.equal(session.messages[0].sources?.[0]?.url, "https://a.b");
  assert.equal(session.draft, "");
});
