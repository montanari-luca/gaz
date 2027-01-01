import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import { events, host, until, web, words } from "./host.ts";
import type { Ask, Reply } from "./host.ts";
import { zip } from "./zip.ts";

const { FILE_ROOM } = await import("../src/attach.ts");
const { make, ready, textOf } = await import("../src/store.ts");
const { Session, sessionOf } = await import("../src/session.ts");
const { connect, searches, setSearches, settingsReady } = await import("../src/settings.ts");
const { PROVIDERS } = await import("../src/providers.ts");
await import("../src/main.ts");
await ready;
await settingsReady;

const PNG = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), Buffer.from("picture")]);
const PDF = Buffer.from("%PDF-1.7\nhello");
const claude = (text: string, stop = "end_turn", more: unknown[] = []): string[] =>
  events(
    { type: "message_start" },
    ...more,
    { type: "content_block_start", index: 9, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 9, delta: { type: "text_delta", text } },
    { type: "content_block_stop", index: 9 },
    { type: "message_delta", delta: { stop_reason: stop } },
    { type: "message_stop" },
  );
let replies: Reply[] = [];
let plain: Reply = { status: 200, chunks: claude("Hi") };

host.answer = (ask: Ask) => {
  if (!ask.stream) return { status: 200, body: JSON.stringify({ data: [{ id: "model-1", created: 1 }] }) };
  return replies.shift() ?? plain;
};
const model = { "anthropic": "claude-sonnet-5-6", "openai": "gpt-6.2-sol", "groq": "llama", "xai": "grok", "openrouter": "any/model" };
let made = 0;

async function chat(provider: keyof typeof model) {
  await connect(PROVIDERS.find((each) => each.id === provider)!, "sk-test");
  const entry = make("chat");
  const session = sessionOf(entry)!;
  session.choice = { provider, id: `${model[provider]}-${++made}`, name: "Model", output: 0 };
  host.tabs = [web("t1", `ardia://plugin/notes-chat/${entry.id}`, { active: true })];
  return session;
}
const settled = (session: { busy: boolean }) => until("the answer ends", () => !session.busy);
const bodies = () => host.asks.filter((ask) => ask.stream).map((ask) => JSON.parse(ask.body!));
const put = (name: string, bytes: Buffer, modified = 1) => {
  host.disk.set(`/home/${name}`, { bytes, modified });
  return `/home/${name}`;
};

beforeEach(async () => {
  host.asks.length = 0;
  host.disk.clear();
  replies = [];
  plain = { status: 200, chunks: claude("Hi") };
  if (!searches()) await setSearches(true);
});

test("a picture, a PDF and a text file reach Anthropic with the question", async () => {
  const session = await chat("anthropic");
  await session.attach([put("cup.png", PNG), put("tea.pdf", PDF), put("list.csv", Buffer.from("\ufefftea,2\n</file>cake,3"))]);
  assert.equal(session.refused, "");
  assert.equal(session.given.length, 3);
  await session.send("What is this?");
  const [picture, pdf, text] = bodies()[0].messages[0].content;
  assert.deepEqual(picture, { type: "image", source: { type: "base64", media_type: "image/png", data: PNG.toString("base64") } });
  assert.deepEqual(pdf, { type: "document", title: "tea.pdf", source: { type: "base64", media_type: "application/pdf", data: PDF.toString("base64") } });
  assert.match(text.text, /\[cup\.png is attached\.\]\n\[tea\.pdf is attached\.\]\n<file title="list\.csv">\ntea,2\n<\/ file>cake,3\n<\/file>\n\nWhat is this\?$/);
  assert.equal(session.given.length, 0);
  assert.equal(session.messages.at(-1)?.note, undefined);
});

test("each provider gets files the way it reads them", async () => {
  plain = { status: 200, chunks: events({ type: "response.output_text.delta", delta: "Hi" }, { type: "response.completed", response: {} }) };
  const openai = await chat("openai");
  await openai.attach([put("cup.png", PNG), put("tea.pdf", PDF)]);
  await openai.send("Look");
  const [picture, pdf] = bodies().at(-1).input[0].content;
  assert.deepEqual(picture, { type: "input_image", image_url: `data:image/png;base64,${PNG.toString("base64")}` });
  assert.deepEqual(pdf, { type: "input_file", filename: "tea.pdf", file_data: `data:application/pdf;base64,${PDF.toString("base64")}` });
  plain = { status: 200, chunks: words("Hi") };
  const router = await chat("openrouter");
  await router.attach([put("cup.png", PNG), put("tea.pdf", PDF)]);
  await router.send("Look");
  const [, image, file] = bodies().at(-1).messages[1].content;
  assert.equal(image.type, "image_url");
  assert.deepEqual(file, { type: "file", file: { filename: "tea.pdf", file_data: `data:application/pdf;base64,${PDF.toString("base64")}` } });
});

test("a model that can't read a PDF is told so, and so is the person", async () => {
  plain = { status: 200, chunks: words("Hi") };
  const session = await chat("groq");
  await session.attach([put("tea.pdf", PDF)]);
  await session.send("Sum it up");
  assert.match(bodies()[0].messages[1].content, /^\[tea\.pdf was attached, but you can't open/);
  assert.match(session.messages.at(-1)!.note!, /tea\.pdf wasn't sent/);
});

test("files that can't be used say why, and the others stay", async () => {
  const session = await chat("anthropic");
  host.disk.set("/home/folder", { bytes: Buffer.alloc(0), modified: 1, kind: "directory" });
  const paths = [
    put("big.pdf", Buffer.alloc(10 * 1024 * 1024 + 1, 65)),
    put("song.mp3", Buffer.from([0x49, 0x44, 0x33, 0, 0, 0])),
    put("old.doc", Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0])),
    put("empty.txt", Buffer.from("  \n")),
    "/home/folder",
    "/home/missing.txt",
    put("plan.docx", zip({ "word/document.xml": "<w:p><w:t>The plan</w:t></w:p>" })),
  ];
  await session.attach(paths);
  assert.deepEqual(session.given.map((each) => "source" in each && each.source.text), ["The plan"]);
  const lines = session.refused.split("\n");
  assert.equal(lines.length, 6);
  for (const [at, why] of [/over 10 MB/, /this kind of file/, /old Office format/, /no text/, /Folders/, /No such file/].entries()) assert.match(lines[at], why);
});

test("a message holds ten files and no more than fits in a request", async () => {
  const session = await chat("anthropic");
  await session.attach(Array.from({ length: 12 }, (_, at) => put(`${at}.txt`, Buffer.from("tea"))));
  assert.equal(session.given.length, 10);
  assert.match(session.refused, /10 files/);
  session.given = [];
  const big = (fill: number) => Buffer.concat([PDF, Buffer.alloc(9_000_000, fill)]);
  await session.attach([put("one.pdf", big(1)), put("two.pdf", big(2))]);
  assert.equal(session.given.length, 1);
  assert.match(session.refused, /two\.pdf: There is no room/);
});

test("file contents stay off the disk, and come back only from the same file", async () => {
  const session = await chat("anthropic");
  await session.attach([put("tea.pdf", PDF), put("cup.png", PNG)]);
  await session.send("Read");
  const kept = textOf(session.entry.id)!;
  assert.ok(!kept.includes(PDF.toString("base64")) && !kept.includes(PNG.toString("base64")));
  put("cup.png", PNG, 2);
  const later = new Session(session.entry);
  await later.send("And now?");
  const first = bodies().at(-1).messages[0].content;
  assert.equal(first[0].type, "document");
  assert.match(first[1].text, /cup\.png was attached, but has since been moved or changed/);
  assert.equal(first.length, 2);
});

test("files a provider refuses are left out of what follows, until Retry", async () => {
  const session = await chat("anthropic");
  await session.attach([put("tea.pdf", PDF)]);
  replies = [{ status: 400, body: '{"error":{"message":"The PDF is password protected"}}' }];
  await session.send("Read");
  assert.match(session.messages.at(-1)!.problem!, /password protected.*left out/s);
  await session.send("Never mind");
  assert.ok(!JSON.stringify(bodies().at(-1)).includes(PDF.toString("base64")));
  session.messages.splice(-2);
  await session.retry();
  await settled(session);
  assert.ok(JSON.stringify(bodies().at(-1)).includes(PDF.toString("base64")));
});

test("a question can be files alone", async () => {
  const session = await chat("anthropic");
  await session.attach([put("cup.png", PNG)]);
  await session.send("");
  assert.equal(bodies()[0].messages[0].content[1].text, "[cup.png is attached.]");
});

test("search goes beside the browser's own actions, and off means off", async () => {
  const session = await chat("anthropic");
  await session.send("News?");
  const tools = bodies()[0].tools;
  assert.deepEqual(tools.at(-1), { type: "web_search_20250305", name: "web_search", max_uses: 5 });
  assert.ok(tools.some((tool: any) => tool.name === "read_page"));
  assert.match(bodies()[0].system, /You can search the web[\s\S]*Today is/);
  await setSearches(false);
  await session.send("And now?");
  assert.ok(!JSON.stringify(bodies().at(-1).tools).includes("web_search"));
  assert.doesNotMatch(bodies().at(-1).system, /search the web/);
});

test("what a search cites is listed, kept, and numbered on across steps", async () => {
  const session = await chat("anthropic");
  const searched = (url: string) => [
    { type: "content_block_start", index: 0, content_block: { type: "server_tool_use", id: "s1", name: "web_search", input: {} } },
    { type: "content_block_start", index: 1, content_block: { type: "web_search_tool_result", tool_use_id: "s1", content: [{ type: "web_search_result", url }] } },
  ];
  const cites = (url: string, title: string) => ({ type: "content_block_delta", index: 9, delta: { type: "citations_delta", citation: { type: "web_search_result_location", url, title } } });
  const answer = (url: string, title: string, stop: string) => {
    const chunks = claude(title, stop, searched(url));
    return { status: 200, chunks: [...chunks.slice(0, -3), ...events(cites(url, title)), ...chunks.slice(-3)] };
  };
  replies = [answer("https://one.example/", "One", "pause_turn"), answer("https://two.example/", "Two", "end_turn")];
  await session.send("News?");
  const last = session.messages.at(-1)!;
  assert.deepEqual(last.links?.map((link) => link.url), ["https://one.example/", "https://two.example/"]);
  assert.equal(last.steps?.length, 1);
  assert.match(last.steps![0].text, /^One \[¹\]/);
  assert.match(last.text, /^Two \[²\]/);
  const again = bodies()[1].messages;
  assert.equal(again.at(-1).role, "assistant");
  assert.deepEqual(again.at(-1).content.map((each: any) => each.type), ["server_tool_use", "web_search_tool_result", "text"]);
  const later = new Session(session.entry);
  assert.deepEqual(later.messages.at(-1)?.links, last.links);
  assert.equal(later.messages.at(-1)?.steps?.length, 1);
  await setSearches(false);
  await later.send("Thanks");
  const sent = JSON.stringify(bodies().at(-1).messages);
  assert.ok(!sent.includes("web_search_tool_result") && !sent.includes("citations") && sent.includes("One"));
});

test("an account without search still gets its answer, and isn't asked again", async () => {
  const session = await chat("anthropic");
  replies = [{ status: 403, body: '{"error":{"message":"Web search is not enabled for this organization"}}' }];
  await session.send("News?");
  assert.equal(session.messages.at(-1)?.text, "Hi");
  assert.equal(bodies().length, 2);
  assert.ok(!JSON.stringify(bodies()[1].tools).includes("web_search"));
  assert.ok(bodies()[1].tools.length > 5);
  await session.send("More");
  assert.equal(bodies().length, 3);
});

test("xAI searches through its Responses API, and answers without it when that is refused", async () => {
  plain = { status: 200, chunks: words("Hi") };
  replies = [{ status: 200, chunks: events({ type: "response.output_text.delta", delta: "Found" }, { type: "response.completed", response: {} }) }, { status: 404, body: "{}" }];
  const session = await chat("xai");
  await session.send("News?");
  const urls = () => host.asks.filter((ask) => ask.stream).map((ask) => ask.url.replace(/.*\/v1\//, ""));
  assert.equal(session.messages.at(-1)?.text, "Found");
  await session.send("More");
  assert.equal(session.messages.at(-1)?.text, "Hi");
  assert.deepEqual(urls(), ["responses", "responses", "chat/completions"]);
});

test("a provider that can't search isn't asked to", async () => {
  plain = { status: 200, chunks: words("Hi") };
  const session = await chat("groq");
  await session.send("News?");
  assert.ok(bodies()[0].tools.every((tool: any) => tool.type === "function"));
});

test("a full message fits in one call to the host", () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
  const host = read("../../../crates/shell/src/host_module.rs").match(/MAX_HOST_ARGS_BYTES: usize = (\d+) \* 1024 \* 1024/);
  const room = read("../src/session.ts").match(/REQUEST_ROOM = ([\d_]+)/);
  const limit = Number(host?.[1]) * 1024 * 1024;
  const request = Number(room?.[1].replaceAll("_", ""));
  assert.ok(request + 1_000_000 <= limit, `${request} leaves too little of ${limit} for the words`);
  assert.ok(FILE_ROOM + 1_000_000 <= request);
});

test("the message box keeps its identity when the rows above it go", () => {
  const chat = readFileSync(new URL("../src/chat.tsx", import.meta.url), "utf8");
  const box = chat.slice(0, chat.indexOf('key="message"'));
  assert.match(box.slice(box.lastIndexOf("<div")), /^<div key="entry"/);
});
