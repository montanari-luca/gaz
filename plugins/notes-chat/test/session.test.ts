import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { events, host, until, web, words } from "./host.ts";
import type { Ask, Reply } from "./host.ts";

const { make, entryOf, isNew, ready, textOf, putText, rename, remove, saveProblem, entries } = await import("../src/store.ts");
const { sessionOf, forget } = await import("../src/session.ts");
const { connect, connectCustom, disconnect, isOn, lastChoice, settingsReady, turnedOn } = await import("../src/settings.ts");
const { PROVIDERS } = await import("../src/providers.ts");
const { choices } = await import("../src/context.ts");
await import("../src/main.ts");
await ready;
await settingsReady;

const groq = PROVIDERS.find((provider) => provider.id === "groq")!;
const NOTE_PAGE = "ardia://plugin/notes-chat/";
let reply: (ask: Ask) => Reply = () => ({ status: 200, chunks: words("Hi") });

host.answer = (ask) => {
  if (ask.url.endsWith("/models")) {
    return { status: 200, body: JSON.stringify({ data: [{ id: "gpt-6.2-sol", created: 1 }, { id: "gpt-6-luna", created: 2 }] }) };
  }
  return reply(ask);
};

beforeEach(async () => {
  host.tabs = [];
  host.asks.length = 0;
  host.closed.length = 0;
  host.opened.length = 0;
  host.pages.clear();
  reply = () => ({ status: 200, chunks: words("Hi") });
  if (!isOn("groq")) assert.equal(await connect(groq, " sk-test \n"), "");
});

function chat() {
  const entry = make("chat");
  const session = sessionOf(entry);
  assert.ok(session);
  host.tabs.push(web("t1", `${NOTE_PAGE}${entry.id}`, { active: true }));
  return session;
}
const settled = (session: { busy: boolean }) => until("the answer ends", () => !session.busy);
const sent = (at = -1) => JSON.parse(host.asks.filter((ask) => ask.stream).at(at)!.body!);

test("a key is checked, kept in the password store and never in settings", async () => {
  assert.equal(host.secrets.get("key-groq"), "sk-test");
  assert.deepEqual(lastChoice(), { provider: "groq", id: "gpt-6-luna", name: "gpt-6-luna", output: 0 });
  assert.ok(!JSON.stringify([...host.storage.values(), ...host.files.values()]).includes("sk-test"));
});

test("a refused key isn't kept", async () => {
  const before = host.answer;
  host.answer = () => ({ status: 401, body: '{"error":{"message":"nope"}}' });
  const mistral = PROVIDERS.find((provider) => provider.id === "mistral")!;
  assert.match(await connect(mistral, "bad"), /didn't accept your key/);
  assert.equal(host.secrets.has("key-mistral"), false);
  assert.equal(isOn("mistral"), false);
  host.answer = () => ({ status: 0 });
  assert.match(await connect(mistral, "bad"), /Couldn't reach Mistral/);
  assert.equal(isOn("mistral"), false);
  host.answer = before;
});

test("OpenRouter's key is checked where a wrong one is refused", async () => {
  const before = host.answer;
  host.answer = (ask) => (ask.url.endsWith("/key") ? { status: 401, body: "{}" } : { status: 200, body: '{"data":[{"id":"a"}]}' });
  const openrouter = PROVIDERS.find((provider) => provider.id === "openrouter")!;
  assert.match(await connect(openrouter, "bad"), /didn't accept/);
  host.answer = before;
});

test("a custom server's key never outlives its address", async () => {
  assert.equal(await connectCustom("https://one.example/v1", "one-key"), "");
  assert.equal(host.secrets.get("key-custom"), "one-key");
  assert.equal(await disconnect("custom"), "");
  assert.equal(host.secrets.has("key-custom"), false);
  assert.equal(await connectCustom("https://two.example/v1", ""), "");
  const asked = host.asks.filter((ask) => ask.url.startsWith("https://two.example"));
  assert.ok(asked.length > 0 && asked.every((ask) => !ask.headers.authorization));
  assert.equal(await disconnect("custom"), "");
  assert.deepEqual(turnedOn().map((provider) => provider.id), ["groq"]);
});

test("the pages beside the chat are read, sent once and named", async () => {
  const session = chat();
  host.tabs.push(web("t2", "https://tea.example/"), web("t3", "https://private.example/", { private: true }), web("t4", "https://apart.example/", { splitId: null }));
  host.pages.set("t2", "Tea is warm.");
  host.pages.set("t3", "secret");
  host.pages.set("t4", "elsewhere");
  await session.send("Summarize this page");
  await settled(session);
  assert.equal(session.messages.length, 2);
  assert.equal(session.messages[1].text, "Hi");
  assert.equal(session.entry.title, "Summarize this page");
  const first = JSON.stringify(sent().messages);
  assert.ok(first.includes("Tea is warm."));
  assert.ok(!first.includes("secret") && !first.includes("elsewhere"));
  await session.send("And again");
  await settled(session);
  assert.equal(JSON.stringify(sent()).split("Tea is warm.").length, 2);
  assert.deepEqual(sent().messages.map((each: any) => each.role), ["system", "user", "assistant", "user"]);
  assert.deepEqual(choices(session.entry.id, session.shared()).map((tab) => tab.id), ["t4"]);
});

test("a page taken off the chat isn't read, and one added is", async () => {
  const session = chat();
  host.tabs.push(web("t2", "https://tea.example/"), web("t4", "https://apart.example/", { splitId: null }));
  host.pages.set("t2", "Tea is warm.");
  host.pages.set("t4", "elsewhere");
  session.unshare("t2");
  session.share("t4");
  await session.send("Hello");
  await settled(session);
  const body = JSON.stringify(sent().messages);
  assert.ok(!body.includes("Tea is warm.") && body.includes("elsewhere"));
});

test("a page that can't be read is still named", async () => {
  const session = chat();
  host.tabs.push(web("t2", "https://tea.example/"));
  await session.send("Hello");
  await settled(session);
  assert.equal(session.messages[0].sources?.[0].text, "");
  assert.ok(JSON.stringify(sent()).includes("couldn't be read"));
});

test("text that comes before the request is known isn't lost", async () => {
  const session = chat();
  reply = () => ({ status: 200, chunks: words("One ", "two ", "three"), early: 2 });
  await session.send("Count");
  await settled(session);
  assert.equal(session.messages[1].text, "One two three");
});

test("each failure leaves a clear message and the question can be retried", async () => {
  const session = chat();
  const cases: [Reply, RegExp][] = [
    [{ status: 401, body: '{"error":{"message":"nope"}}' }, /didn't accept your key/],
    [{ status: 429, body: "" }, /limit/],
    [{ status: 0, problem: "the server couldn't be reached" }, /Couldn't reach Groq/],
    [{ status: 200, chunks: events({ choices: [{ delta: { content: "Par" } }] }), problem: "reset" }, /connection dropped/],
    [{ status: 200, chunks: events({ error: { message: "Overloaded" } }) }, /Overloaded/],
    [{ status: 200, chunks: ['data: {"error":{"message":"Late"}}'] }, /Late/],
    [{ status: 200, chunks: events("[DONE]") }, /empty answer/],
  ];
  reply = () => cases[0][0];
  await session.send("Hello");
  for (const [next, problem] of cases) {
    reply = () => next;
    await settled(session);
    await session.retry();
    await settled(session);
    assert.match(session.messages.at(-1)?.problem ?? "", problem);
    assert.deepEqual(session.messages.map((message) => message.role), ["user", "assistant"]);
  }
  reply = () => ({ status: 200, chunks: words("Fine") });
  await session.retry();
  await settled(session);
  assert.equal(session.messages.at(-1)?.text, "Fine");
  assert.equal(session.messages.at(-1)?.problem, undefined);
});

test("stopping keeps what came and ignores what comes after", async () => {
  const session = chat();
  reply = () => ({ status: 200, chunks: words("Some ").slice(0, 1), hold: true });
  const sending = session.send("Hello");
  await until("some text", () => session.messages.at(-1)?.text === "Some ");
  session.stop();
  await sending;
  assert.equal(session.busy, false);
  assert.equal(host.closed.length, 1);
  host.chunk.ring({ id: host.closed[0], data: words("more")[0] });
  host.end.ring({ id: host.closed[0], error: "closed" });
  assert.equal(session.messages.at(-1)?.text, "Some ");
  assert.equal(session.messages.at(-1)?.note, "Stopped.");
});

test("stopping while the pages are read sends nothing", async () => {
  const session = chat();
  host.tabs.push(web("t2", "https://tea.example/"));
  const sending = session.send("Hello");
  session.stop();
  await sending;
  assert.equal(host.asks.filter((ask) => ask.stream).length, 0);
  assert.equal(session.busy, false);
});

const WRITE = "Done.\n````note-append Tea\n- Warm\n````\n";

test("asking for a note writes the one beside the chat, and Undo puts it back", async () => {
  const session = chat();
  const note = make("note", "Mine", "Old");
  host.tabs.push(web("t2", `${NOTE_PAGE}${note.id}`));
  reply = () => ({ status: 200, chunks: words(...WRITE.match(/[^]{1,5}/g)!) });
  await session.send("Add it");
  await until("the note is written", () => textOf(note.id) === "Old\n\n- Warm");
  assert.ok(JSON.stringify(sent()).includes("<note title"));
  const answer = session.messages.at(-1)!;
  await until("the edit is kept", () => Boolean(answer.edits));
  assert.equal(note.title, "Mine");
  putText(note, "Old\n\n- Warm!");
  await session.undo(answer, 0);
  assert.equal(textOf(note.id), "Old\n\n- Warm!");
  assert.match(answer.note ?? "", /changed since/);
  putText(note, "Old\n\n- Warm");
  await session.undo(answer, 0);
  assert.equal(textOf(note.id), "Old");
  assert.equal(answer.edits?.[0].undone, true);
});

test("with no note beside it, a new one opens in the split and leaves the focus alone", async () => {
  const session = chat();
  reply = () => ({ status: 200, chunks: words(WRITE) });
  await session.send("Write a note");
  await until("a note opens", () => host.opened.length > 0);
  const [{ url, options }] = host.opened;
  assert.deepEqual(options, { windowId: "w1", background: true, split: "right" });
  const note = entryOf(url.slice(NOTE_PAGE.length))!;
  assert.equal(note.title, "Tea");
  assert.equal(textOf(note.id), "- Warm");
  assert.equal(isNew(note.id), false);
});

test("a note written while another tab is in front opens behind it", async () => {
  const session = chat();
  const mine = host.tabs.find((tab: any) => tab.url.includes("/chat-"))!;
  for (const tab of host.tabs) tab.active = false;
  host.tabs.push({ ...web("t50", "https://other.example/"), active: true, splitId: null });
  reply = () => ({ status: 200, chunks: words(WRITE) });
  await session.send("Write a note");
  await until("a note opens", () => host.opened.length > 0);
  assert.deepEqual(host.opened[0].options, { windowId: "w1", background: true, after: mine.id });
});

test("a stopped or cut-off note is never written", async () => {
  const session = chat();
  const note = make("note", "Mine", "Old");
  host.tabs.push(web("t2", `${NOTE_PAGE}${note.id}`));
  reply = () => ({ status: 200, chunks: words("````note-replace\nHalf") });
  await session.send("Rewrite it");
  await settled(session);
  reply = () => ({ status: 200, chunks: events({ choices: [{ delta: { content: WRITE } }] }), problem: "reset" });
  await session.retry();
  await settled(session);
  assert.equal(textOf(note.id), "Old");
});

test("notes and chats are saved, and a failed save is retried and shown", async () => {
  const note = make("note", "", "");
  const saved = () => host.items.get(note.id)?.value;
  putText(note, "First");
  await until("the note is on disk", () => saved()?.text === "First");
  host.failItems = 1;
  putText(note, "Second");
  await until("the problem shows", () => saveProblem() !== "");
  assert.match(saveProblem(), /disk is full/);
  await until("the note is on disk", () => saved()?.text === "Second");
  await until("the problem goes", () => saveProblem() === "");
  rename(note, "Named");
  await until("the title is saved", () => saved()?.title === "Named");
  const chat = make("chat", "Asked", "{}");
  await until("the chat is on disk", () => host.files.get(`${chat.id}.json`) === "{}");
  await until("the list is saved", () => JSON.stringify(host.storage.get("index")).includes("Asked"));
});

test("a deleted note is gone and doesn't come back", async () => {
  const note = make("note", "Bye", "text");
  await until("the note is on disk", () => host.items.has(note.id));
  putText(note, "text 2");
  forget(note.id);
  await remove(note);
  const later = make("note", "Later", "saved after it");
  await until("a later note is on disk", () => host.items.has(later.id));
  assert.equal(host.items.get(note.id).value, null);
  assert.equal(entries("note").includes(note), false);
});

test("the Add menu's commands open a page beside the tab", async () => {
  host.fired.ring({ command: "notes-chat.new-note", windowId: "w7" });
  await until("a note opens", () => host.opened.length === 1);
  assert.match(host.opened[0].url, /\/note-[a-z0-9]+$/);
  assert.deepEqual(host.opened[0].options, { windowId: "w7", split: "right" });
  const placed = host.slots.slice(-3);
  assert.deepEqual(placed.map(({ slot, view }) => [slot, view]), [
    ["page.root", "src/note.tsx"],
    ["page.header", "src/header.tsx"],
    ["page.backdrop", "src/backdrop.tsx"],
  ]);
  assert.equal(new Set(placed.map(({ key }) => key)).size, 1);
  await until("its tab is named", () => host.labels.some((label) => label.tab === "t99" && label.title === "Untitled Note" && label.icon === "symbol:note.text"));
});

test("a suggestion is sent without losing what was typed", async () => {
  const session = chat();
  session.draft = "half a thought";
  await session.send("Summarize this page");
  assert.equal(session.draft, "half a thought");
  await session.send(session.draft);
  assert.equal(session.draft, "");
});
