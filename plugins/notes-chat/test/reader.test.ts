import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { host, until, web } from "./host.ts";

const store = await import("../src/store.ts");
const { SIZES, followPages, look, newReader, readersReady, readingOf, setLook } = await import("../src/article.ts");
const article = await import("../src/article.ts");
await import("../src/main.ts");
await store.ready;
await readersReady;

const LONG = "Words. ".repeat(400);
let read: (tab: string) => unknown = () => ({});
const settings: Record<string, unknown> = { readerTextSize: "large", readerFont: "sans" };
const reads = () => host.calls.filter((call) => call.method === "tabs.article").length;
const answer = (more: object = {}) => ({ url: "https://a.example/one", title: "One", minutes: 3, article: true, markdown: LONG, ...more });
host.browser = (method, params) => {
  if (method === "tabs.article") return read(params.tab);
  if (method === "settings.get") return { ...settings };
  if (method === "settings.set") Object.assign(settings, params.values);
  return {};
};
let made = 0;

beforeEach(() => {
  host.tabs = [];
  followPages();
  host.opened.length = 0;
  host.activated.length = 0;
  host.calls.length = 0;
  read = () => answer();
});

async function opened(page = web("t1", "https://a.example/one", { active: true }), others: any[] = []) {
  host.tabs = [page, ...others];
  await newReader("w1", page.id);
  const url = (host.opened.at(-1) as any).url as string;
  const id = store.pageOf({ url });
  made++;
  host.tabs.push(web(`r${made}`, url, { title: "Plugin page" }));
  const reading = readingOf(id);
  reading.follow();
  return { id, page, reading };
}

test("Reader opens beside the page, reads it and takes its name", async () => {
  const { id, reading } = await opened();
  assert.match(id, /^reader-\d+$/);
  assert.equal(store.kindOf(id), "reader");
  assert.equal((host.opened.at(-1) as any).options.split, "right");
  assert.ok(host.slots.some((slot) => slot.key === `notes-chat/${id}` && slot.view === "src/reader.tsx"));
  await until("the article arrives", () => reading.article !== null);
  assert.equal(reading.article!.title, "One");
  await until("the tab is named", () => host.labels.at(-1)?.title === "One");
  assert.equal(JSON.stringify([...host.storage.values()]).includes("Words."), false, "page text is never kept");
  assert.deepEqual((host.storage.get("readers") as any).places[id], { tab: "t1", url: "https://a.example/one", title: "One" });
});

test("picking Reader again goes to the one that is already beside the page", async () => {
  const { page } = await opened();
  await newReader("w1", page.id);
  assert.deepEqual(host.activated, [host.tabs[1].id]);
  assert.equal(host.opened.length, 1);
});

test("private pages and pages of the browser are never read", async () => {
  for (const page of [web("t1", "https://a.example", { private: true }), web("t1", "ardia://settings"), web("t1", "chrome://version")]) {
    host.tabs = [page];
    await newReader("w1", "t1");
  }
  assert.equal(host.opened.length, 0);
  assert.equal(reads(), 0);
});

test("it follows its page, waits for it to load and leaves a jump within it alone", async () => {
  const { page, reading } = await opened();
  await until("the article arrives", () => reading.article !== null);
  page.url = "https://a.example/one#part";
  followPages();
  assert.ok(reading.article, "the same page");
  Object.assign(page, { url: "https://a.example/two", loading: true });
  read = () => answer({ url: "https://a.example/two", title: "Two" });
  const readsOf = (tab: string) => host.calls.filter((call) => call.method === "tabs.article" && call.params.tab === tab).length;
  const before = readsOf("t1");
  followPages();
  assert.equal(reading.article, null, "the old text goes at once");
  const later = await opened(web("t2", "https://b.example/"), [...host.tabs]);
  await until("a reader that started later is done", () => later.reading.article !== null);
  assert.equal(readsOf("t1"), before, "not while it loads");
  Object.assign(page, { loading: false });
  followPages();
  followPages();
  await until("the next article arrives", () => reading.article?.title === "Two");
  assert.equal(readsOf("t1"), before + 1, "read once");
  page.url = "ardia://history";
  followPages();
  assert.equal(reading.article, null);
  assert.match(reading.problem, /nothing to read/);
});

test("an answer about a page that has gone is dropped", async () => {
  const { page, reading } = await opened();
  let free: null | (() => void) = null;
  read = () => new Promise((done) => (free = () => done(answer({ title: "Late" }))));
  await until("the first read is under way", () => free !== null);
  page.url = "https://a.example/two";
  read = () => answer({ title: "Two" });
  followPages();
  free!();
  await until("the next article arrives", () => reading.article !== null);
  assert.equal(reading.article!.title, "Two");
});

test("a page that fills in late is read a second time", async () => {
  read = () => answer({ article: false, markdown: "Loading" });
  const { reading } = await opened();
  await until("something shows", () => reading.article !== null);
  read = () => answer();
  await until("the whole text shows", () => reading.article!.markdown === LONG);
});

test("a page that can't be read says so and can be tried again", async () => {
  read = () => {
    throw new Error("no page");
  };
  const { reading } = await opened();
  await until("it says so", () => reading.problem !== "");
  assert.equal(reads(), 2);
  read = () => answer();
  reading.again();
  await until("the article arrives", () => reading.article !== null);
  assert.equal(reading.problem, "");
});

test("after a restart it finds its page by address, and offers to open one that was closed", async () => {
  const { reading, id } = await opened();
  await until("the article arrives", () => reading.article !== null);
  host.tabs = [];
  followPages();
  host.tabs = [web("t7", "https://a.example/one"), web("r7", `${store.PAGES}${id}`)];
  const back = readingOf(id);
  assert.notEqual(back, reading);
  assert.equal(back.page()?.id, "t7");
  host.tabs.shift();
  assert.equal(back.page(), undefined);
  assert.equal(back.place?.url, "https://a.example/one");
  await back.reopen();
  assert.equal((host.opened.at(-1) as any).url, "https://a.example/one");
  assert.equal(back.place?.tab, "t99");
});

test("closing the panel stops what it was doing", async () => {
  const { reading, id } = await opened();
  await until("the article arrives", () => reading.article !== null);
  host.tabs = host.tabs.slice(0, 1);
  followPages();
  assert.notEqual(readingOf(id), reading);
});

test("text size and font are the ones Reader already has", async () => {
  await opened();
  await until("the look arrives", () => article.look.font === "sans");
  assert.equal(article.look.size, "large");
  await setLook({ size: SIZES[4] });
  assert.deepEqual(settings, { readerTextSize: "largest", readerFont: "sans" });
  assert.notEqual(look, undefined);
});

test("the title shows once, also when the page repeats it", () => {
  const show = (title: string, markdown: string) => article.titled({ title, markdown });
  assert.equal(show("Tea *time*", "First.\n\nSecond."), "# Tea \\*time\\*\n\nFirst.\n\nSecond.");
  assert.equal(show("Tea *time*", "Tea \\*time\\*\n\nFirst."), "# Tea \\*time\\*\n\nFirst.");
  assert.equal(show("Tea <b>", "## Tea <b>\n\nFirst."), "# Tea \\<b\\>\n\nFirst.");
  assert.equal(show("", "First."), "First.");
});
