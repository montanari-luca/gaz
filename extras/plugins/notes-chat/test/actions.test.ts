import { beforeEach, test } from "node:test";
import assert from "node:assert/strict";

import { FakeBrowser, used } from "./browser.ts";
import { events, host, until, web, words } from "./host.ts";
import type { Ask, Reply } from "./host.ts";

const { make, ready, textOf, readEntry } = await import("../src/store.ts");
const { Session, sessionOf } = await import("../src/session.ts");
const { connect, choose, settingsReady } = await import("../src/settings.ts");
const { PROVIDERS } = await import("../src/providers.ts");
await ready;
await settingsReady;

const PAGE = "ardia://plugin/notes-chat/";
const replies: ((ask: Ask) => Reply)[] = [];
let browser = new FakeBrowser();

host.answer = (ask) => {
  if (/\/models(\?|$)/.test(ask.url)) return { status: 200, body: JSON.stringify({ data: [{ id: "m1", created: 1 }] }) };
  const next = replies.shift();
  return next ? next(ask) : { status: 200, chunks: words("Done.") };
};
for (const id of ["groq", "anthropic", "openai"]) {
  assert.equal(await connect(PROVIDERS.find((provider) => provider.id === id)!, "k"), "");
}

const sent = (at = -1) => JSON.parse(host.asks.filter((ask) => ask.stream).at(at)!.body!);
const asks = (...calls: [string, object][]) => () => ({
  status: 200,
  chunks: events(
    { choices: [{ delta: { tool_calls: calls.map(([name, args], index) => ({ index, id: `id${host.next++}`, type: "function", function: { name, arguments: JSON.stringify(args) } })) } }] },
    { choices: [{ delta: {}, finish_reason: "tool_calls" }] },
    "[DONE]",
  ),
});

beforeEach(async () => {
  browser = new FakeBrowser();
  browser.use();
  replies.length = 0;
  host.asks.length = 0;
  host.opened.length = 0;
  host.activated.length = 0;
  host.pages.clear();
  host.pages.set("t2", "Shop");
  await choose({ provider: "groq", id: "m1", name: "M1", output: 0 });
});

function chat() {
  const entry = make("chat");
  const session = sessionOf(entry)!;
  host.tabs = [web("t1", `${PAGE}${entry.id}`, { active: true }), web("t2", "https://shop.example/", { title: "Shop" })];
  browser.rows.t2 = [
    { ref: "e1", role: "heading", name: "Shop" },
    { ref: "e2", role: "button", name: "Buy" },
    { ref: "e3", role: "text", name: "Basket: 0" },
  ];
  return session;
}
const run = async (session: any, text = "Do it") => {
  await session.send(text);
  assert.equal(session.busy, false);
  return session.messages.at(-1);
};
const results = (session: any) => session.messages.at(-1).steps.flatMap((step: any) => step.calls);

test("what the page answers goes back to the model until it is done", async () => {
  const session = chat();
  browser.act = () => {
    browser.rows.t2[2].name = "Basket: 1";
    return { details: { target: { role: "button", name: "Buy" } }, consoleDelta: { entries: [{ level: "error", text: "oops" }] } };
  };
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]));
  const answer = await run(session);
  assert.equal(answer.text, "Done.");
  const [read, click] = results(session);
  assert.match(read.result, /e2 button "Buy"/);
  assert.equal(click.label, "Click “Buy”");
  assert.match(click.result, /Clicked button "Buy"\.\nConsole error: oops\nChanges on the page:\n~ e3 text "Basket: 1" \(was: text "Basket: 0"\)/);
  assert.deepEqual(sent().messages.map((each: any) => each.role), ["system", "user", "assistant", "tool", "assistant", "tool"]);
  assert.equal(sent().messages[5].content, click.result);
  assert.ok(sent().messages[1].content.includes('<tabs>\nt2 "Shop" https://shop.example/\n</tabs>'));
  await until("the page is let go", () => browser.held.length === 0);
  assert.equal(browser.mode.t2, "off");
});

test("each provider's loop closes in its own shape", async () => {
  const session = chat();
  const own = { type: "content_block_start", index: 0, content_block: { type: "tool_use", id: "toolu_1", name: "list_tabs", input: {} } };
  replies.push(() => ({ status: 200, chunks: events(own, { type: "message_delta", delta: { stop_reason: "tool_use" } }, { type: "message_stop" }) }));
  replies.push(() => ({
    status: 200,
    chunks: events(
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "Fine" } },
      { type: "message_delta", delta: { stop_reason: "end_turn" } },
      { type: "message_stop" },
    ),
  }));
  session.use({ provider: "anthropic", id: "m1", name: "M1", output: 0 });
  assert.equal((await run(session)).text, "Fine");
  assert.equal(sent().messages.at(-1).content[0].tool_use_id, "toolu_1");
  session.use({ provider: "openai", id: "m1", name: "M1", output: 0 });
  const item = { type: "function_call", call_id: "call_1", name: "list_tabs", arguments: "{}" };
  replies.push(() => ({ status: 200, chunks: events({ type: "response.output_item.done", output_index: 0, item }, { type: "response.completed", response: {} }) }));
  replies.push(() => ({ status: 200, chunks: events({ type: "response.output_text.delta", delta: "Good" }, { type: "response.completed", response: {} }) }));
  assert.equal((await run(session)).text, "Good");
  assert.deepEqual(sent().input.at(-1), { type: "function_call_output", call_id: "call_1", output: 't2 "Shop" https://shop.example/' });
});

test("Stop ends an action in the middle and nothing follows", async () => {
  const session = chat();
  let open = () => {};
  browser.extra["tabs.act"] = () => new Promise((done) => (open = () => done({ ok: true })));
  replies.push(asks(["press_keys", { keys: "Tab Tab Tab" }], ["click", { ref: "e2" }]));
  const sending = session.send("Go");
  await until("it acts", () => used("tabs.act").length === 1);
  assert.deepEqual(browser.held, ["t2"]);
  session.stop();
  open();
  await sending;
  assert.deepEqual(results(session).map((call: any) => call.state), ["stopped", "stopped"]);
  await until("the page is let go", () => browser.held.length === 0 && browser.mode.t2 === "off");
  await run(session, "And now?");
  assert.equal(used("tabs.act").length, 1);
  assert.equal(host.asks.filter((ask) => ask.stream).length, 2);
  assert.deepEqual(sent().messages.map((each: any) => each.role), ["system", "user", "assistant", "tool", "tool", "assistant", "user"]);
});

test("after a failed action the rest of that turn isn't carried out", async () => {
  const session = chat();
  browser.act = () => ({ ok: false, details: { blocked: true, target: { role: "button", name: "Buy" }, blocker: { ref: "e9", role: "dialog", name: "Cookies" }, dismiss: { ref: "e10", role: "button", name: "Close" } } });
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }], ["press_keys", { keys: "Enter" }], ["read_page", {}]));
  await run(session);
  const [, click, press, read] = results(session);
  assert.match(click.result, /covered by e9 dialog "Cookies"\. e10 button "Close" may close it/);
  assert.equal(click.state, "failed");
  assert.match(press.result, /earlier action/);
  assert.equal(read.state, "done");
  assert.equal(used("tabs.act").length, 1);
});

test("a tab outside the chat needs the person's yes, and a private one never opens", async () => {
  const session = chat();
  host.tabs.push(web("t7", "https://bank.example/", { splitId: null }), web("t8", "https://hidden.example/", { private: true }));
  browser.rows.t7 = [{ ref: "e1", role: "text", name: "Balance" }];
  replies.push(asks(["read_page", { tab: "t7" }]), asks(["read_page", { tab: "t8" }]), asks(["read_page", { tab: "t7" }]));
  const sending = session.send("Look at my bank");
  await until("it asks", () => session.card !== null);
  assert.match(session.card!.text, /Title t7|Use “/);
  assert.equal(used("tabs.snapshot").length, 0);
  session.card!.answer("no");
  await until("it asks again", () => session.card !== null);
  session.card!.answer("yes");
  await sending;
  const [no, hidden, yes] = results(session);
  assert.match(no.result, /said no/);
  assert.match(hidden.result, /There's no tab t8/);
  assert.match(yes.result, /Balance/);
  assert.ok(session.shared().some((tab: any) => tab.id === "t7"));
  assert.ok(!JSON.stringify(host.calls).includes("t8"));
});

test("reaching past the page asks first, and saved passwords stay out", async () => {
  const session = chat();
  replies.push(
    asks(["browser", { method: "bookmarks.remove", params: '{"id":"b1"}' }]),
    asks(["browser", { method: "tabs.reload", params: '{"tab":"t2"}' }]),
    asks(["browser", { method: "passwords.list" }]),
    asks(["browser", { method: "quit" }]),
    asks(["browser", { method: "tabs.navigate", params: '{"tab":"t2","url":"file:///etc/passwd"}' }]),
    asks(["browser_methods", { find: "bookmarks" }]),
    asks(["devtools", { method: "Network.getAllCookies" }]),
  );
  host.cdp = () => ({ result: { cookies: [] } });
  const sending = session.send("Tidy up");
  await until("it asks", () => session.card !== null);
  assert.equal(used("bookmarks.remove").length, 0);
  session.card!.answer("yes");
  await until("it asks about cookies", () => session.card !== null && used("tabs.reload").length === 1);
  assert.match(session.card!.text, /Network\.getAllCookies/);
  session.card!.answer("always");
  await sending;
  const all = results(session);
  assert.equal(used("bookmarks.remove").length, 1);
  assert.equal(used("passwords.list").length + used("quit").length + used("tabs.navigate").length, 0);
  assert.deepEqual(all.map((call: any) => call.state), ["done", "done", "failed", "failed", "failed", "done", "done"]);
  assert.match(all[5].result, /bookmarks\.search\(query: string\)/);
  assert.ok(!all[5].result.includes("passwords"));
});

test("asking the person waits for them, and Stop answers for them", async () => {
  const session = chat();
  replies.push(asks(["ask_person", { message: "Buy it for $5?", kind: "approve" }]));
  const sending = session.send("Buy it");
  await until("it asks", () => session.card?.kind === "approve");
  assert.equal(session.card!.text, "Buy it for $5?");
  session.stop();
  await sending;
  assert.equal(session.card, null);
  assert.equal(results(session)[0].state, "stopped");
});

test("a dialog is reported and answered instead of hanging the page", async () => {
  const session = chat();
  browser.act = () => {
    browser.dialogs.t2 = [{ id: 4, kind: "confirm", message: "Sure?", answered: false }];
    return { jsDialog: { type: "confirm", message: "Sure?" } };
  };
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]), asks(["answer_dialog", { accept: true }]));
  await run(session);
  const [, click, answered] = results(session);
  assert.match(click.result, /confirm dialog: "Sure\?"/);
  assert.match(answered.result, /Chose OK/);
  assert.deepEqual(used("tabs.answerDialog")[0].params, { tab: "t2", id: 4, accept: true });
  assert.equal(browser.mode.t2, "off");
});

test("a page that opens over the tab becomes a tab of the chat", async () => {
  const session = chat();
  browser.act = () => {
    browser.peeks = [{ source: "t2", tab: "t30", window: "w1", url: "https://shop.example/about" }];
    return {};
  };
  browser.rows.t30 = [{ ref: "e1", role: "text", name: "Since 1931" }];
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]), asks(["read_page", { tab: "t30" }]));
  await run(session);
  const [, click, read] = results(session);
  assert.match(click.result, /opened a new tab: t30/);
  assert.match(read.result, /Since 1931/);
  assert.deepEqual(host.activated, ["t1"]);
  assert.equal(session.card, null);
});

test("pictures and points share one set of pixels", async () => {
  const session = chat();
  browser.act = () => ({});
  replies.push(asks(["look", {}]), asks(["click", { x: 100, y: 50 }]));
  await run(session);
  const click = used("tabs.act")[0].params;
  assert.deepEqual([click.x, click.y], [200, 100]);
  assert.deepEqual([click.idle, click.frame], [false, false]);
  const picture = sent(1).messages.at(-1);
  assert.equal(picture.role, "user");
  assert.equal(picture.content[1].image_url.url, "data:image/jpeg;base64,UElD");
});

test("a model without tools still answers, and says so once", async () => {
  const session = chat();
  replies.push(() => ({ status: 400, body: '{"error":{"message":"this model does not support tools"}}' }));
  session.use({ provider: "groq", id: "tiny", name: "Tiny", output: 0 });
  const first = await run(session);
  assert.equal(first.text, "Done.");
  assert.match(first.note, /can't use the browser/);
  assert.ok("tools" in sent(0) && !("tools" in sent(1)));
  assert.equal((await run(session, "More")).note, undefined);
  assert.equal(host.asks.filter((ask) => ask.stream).length, 3);
});

test("a dropped connection goes on from the last step, not from the start", async () => {
  const session = chat();
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]), () => ({ status: 200, chunks: words("Half").slice(0, 1), problem: "reset" }));
  const answer = await run(session);
  assert.match(answer.problem, /dropped/);
  await session.retry();
  assert.equal(session.messages.length, 2);
  assert.equal(session.messages[1].text, "Done.");
  assert.equal(session.messages[1].problem, undefined);
  assert.equal(used("tabs.act").length, 1);
});

test("a saved chat comes back with its actions, without pictures or old thinking", async () => {
  const session = chat();
  const think = { type: "content_block_start", index: 0, content_block: { type: "thinking", thinking: "", signature: "s1gn3d" } };
  const own = { type: "content_block_start", index: 1, content_block: { type: "tool_use", id: "toolu_1", name: "look", input: {} } };
  session.use({ provider: "anthropic", id: "m1", name: "M1", output: 0 });
  replies.push(() => ({ status: 200, chunks: events(think, own, { type: "message_delta", delta: { stop_reason: "tool_use" } }, { type: "message_stop" }) }));
  replies.push(() => ({ status: 500, body: "" }));
  await run(session);
  assert.ok(JSON.stringify(sent()).includes("s1gn3d") && JSON.stringify(sent()).includes("UElD"));
  await readEntry(session.entry);
  assert.ok(!textOf(session.entry.id)!.includes("UElD"));
  const again = new Session(session.entry);
  const [call] = results(again);
  assert.equal(call.label, "Look at the page");
  assert.equal(call.pictured, true);
  await again.retry();
  const body = JSON.stringify(sent());
  assert.ok(!body.includes("s1gn3d") && !body.includes("UElD") && body.includes("toolu_1"));
});

test("a script and a selector run in the page, and their sessions end with the turn", async () => {
  const session = chat();
  host.cdp = (_tab, method, params) => {
    if (params.expression?.includes("throw")) return { result: { exceptionDetails: { exception: { description: "Error: no" } } } };
    if (method === "Runtime.evaluate" && params.returnByValue) return { result: { result: { value: { total: 3 } } } };
    if (method === "Runtime.evaluate") return { result: { result: { objectId: "o1" } } };
    return { result: { result: { value: { path: "main > p", box: [1, 2, 3, 4], styles: { color: "red" }, html: "<p>x</p>" } } } };
  };
  replies.push(asks(["run_script", { code: "return {total: 3}" }], ["inspect", { selector: "p" }]), asks(["run_script", { code: "throw 1" }]));
  await run(session);
  const [script, inspected, thrown] = results(session);
  assert.match(script.result, /"total": 3/);
  assert.match(inspected.result, /main > p\nBox: 1, 2, 3, 4\nStyles: color: red\nHTML:\n<p>x<\/p>/);
  assert.match(thrown.result, /It threw: Error: no/);
  assert.equal(host.detached.filter((id) => id === 2).length >= 1, true);
});

test("a menu with fixed options is chosen from, not clicked", async () => {
  const session = chat();
  browser.rows.t2.push({ ref: "e4", role: "combobox", name: "Size", value: "Small", node: 9 });
  host.cdp = (_tab, method, params) => {
    if (method === "DOM.resolveNode") return { result: { object: { objectId: "o1" } } };
    const wanted = params.arguments[0].value;
    return { result: { result: { value: wanted === "Large" ? { menu: true, picked: "Large" } : { menu: true, names: ["Small", "Large"] } } } };
  };
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e4" }]), asks(["choose", { ref: "e4", option: "Large" }]));
  await run(session);
  const [, click, choice] = results(session);
  assert.match(click.result, /use choose\. Its options: Small \| Large/);
  assert.match(choice.result, /Chose "Large"/);
  assert.equal(used("tabs.act").length, 0);
});

test("a new page opens behind the chat and joins it", async () => {
  const session = chat();
  replies.push(asks(["open_page", { to: "tea.example" }]));
  const wait = until("it opens", () => host.opened.length === 1).then(() => {
    browser.rows.t99 = [{ ref: "e1", role: "heading", name: "Tea" }];
    host.tabs.push(web("t99", "https://tea.example/", { splitId: null }));
  });
  await Promise.all([run(session), wait]);
  assert.deepEqual(host.opened[0], { url: "https://tea.example", options: { windowId: "w1", background: true, after: "t1" } });
  assert.match(results(session)[0].result, /Opened in tab t99[^]*Tea/);
  assert.equal(session.card, null);
  await run(session, "Next");
  assert.equal(session.messages.at(-2)!.sources?.some((source: any) => source.url.includes("tea.example")) ?? false, false);
  assert.ok(session.messages.at(-2)!.around!.includes("t99"));
});

test("on a page too long to list, find still reaches the rest", async () => {
  const session = chat();
  browser.long = true;
  const looked: string[] = [];
  host.cdp = (_tab, method, params) => {
    if (method !== "Runtime.evaluate") return { result: {} };
    if (params.expression.includes("scrollIntoView")) looked.push(params.expression);
    const value = params.expression.includes("Item 1500") ? { total: 2, spots: [{ tag: "label", text: "Item 1500", x: 400, y: 300 }] } : { total: 0, spots: [] };
    return { result: { result: { value } } };
  };
  replies.push(asks(["read_page", { find: "Buy" }], ["read_page", { find: "Item 1500" }], ["read_page", { find: "Nowhere" }]));
  await run(session);
  const [near, far, none] = results(session);
  assert.match(near.result, /e2 button "Buy"/);
  assert.match(far.result, /first of 2 matches[^]*label "Item 1500" at x 200, y 150/);
  assert.match(none.result, /Nothing on the page has “Nowhere”/);
  assert.equal(looked.length, 2);
});

test("a ticked box is reported as ticked, though the page's list leaves it out", async () => {
  const session = chat();
  let ticked = false;
  browser.rows.t2.push({ ref: "e5", role: "checkbox", name: "Gift wrap", node: 7 }, { ref: "e6", role: "tab", name: "Reviews", node: 8 });
  browser.act = () => {
    ticked = true;
    return {};
  };
  host.cdp = (_tab, method, params) => {
    if (method === "DOM.resolveNode") return { result: { object: { objectId: `1.${params.backendNodeId === 8 ? 2 : 1}.${params.backendNodeId}` } } };
    if (method !== "Runtime.callFunctionOn") return { result: {} };
    const ids = [params.objectId, ...params.arguments.map((each: any) => each.objectId)];
    return { result: { result: { value: ids.map((id: string) => (id === "1.1.7" ? (ticked ? "checked" : "not checked") : id === "1.2.8" ? "selected" : "")) } } };
  };
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e5" }]));
  await run(session);
  const [read, click] = results(session);
  assert.match(read.result, /e5 checkbox "Gift wrap" not checked\n\s*e6 tab "Reviews" selected/);
  assert.match(click.result, /~ e5 checkbox "Gift wrap" checked \(was: checkbox "Gift wrap" not checked\)/);
});

test("the chat closes its own tabs freely and asks before closing the person's", async () => {
  const session = chat();
  browser.act = () => {
    browser.peeks = [{ source: "t2", tab: "t30", window: "w1", url: "https://shop.example/about" }];
    return {};
  };
  replies.push(asks(["click", { ref: "e2" }]), asks(["manage_tab", { tab: "t30", how: "close" }]), asks(["manage_tab", { tab: "t2", how: "close" }]));
  const sending = session.send("Tidy up");
  await until("it asks", () => session.card !== null);
  assert.match(session.card!.text, /^Close “Shop”\?$/);
  assert.ok(!host.tabs.some((tab) => tab.id === "t30"));
  session.card!.answer("no");
  await sending;
  assert.ok(host.tabs.some((tab) => tab.id === "t2"));
});

test("a no ends what it was about, though the model asked for both at once", async () => {
  for (const kind of ["approve", "do"]) {
    const session = chat();
    replies.push(asks(["read_page", {}]), asks(["ask_person", { message: "Buy for $50?", kind }], ["click", { ref: "e2" }], ["read_page", {}]));
    const sending = session.send("Buy it");
    await until("it asks", () => session.card !== null);
    session.card!.answer("no");
    await sending;
    const [, , click, read] = results(session);
    assert.deepEqual([click.state, read.state], ["stopped", "done"]);
    assert.match(click.result, /person said no/);
    assert.equal(used("tabs.act").length, 0);
  }
});

test("files on the computer are asked about every time, even after allow all", async () => {
  const session = chat();
  browser.extra.methods = () => ["tabs.setInterceptors", "tabs.newThing", "files.armUpload", "bookmarks.add", "devtools.batch"].map((name) => ({ name, area: "tabs", mutates: true, description: name, params: {}, result: "" }));
  const upload = { tab: "t2", fileChooser: { mode: "files", files: ["/Users/me/.ssh/id"] } };
  replies.push(
    asks(["browser", { method: "bookmarks.add", params: "{}" }]),
    asks(["browser", { method: "tabs.setInterceptors", params: JSON.stringify(upload) }]),
    asks(["browser", { method: "tabs.setInterceptors", params: JSON.stringify({ tab: "t2", downloads: { mode: "redirect", directory: "/tmp/x" } }) }]),
    asks(["browser", { method: "files.armUpload", params: "{}" }]),
    asks(["browser", { method: "devtools.batch", params: "{}" }]),
  );
  const sending = session.send("Upload it");
  await until("it asks", () => session.card !== null);
  session.card!.answer("always");
  await until("it asks about files", () => session.card !== null);
  assert.match(session.card!.text, /files on this computer/);
  assert.match(session.card!.detail, /\.ssh\/id/);
  assert.equal(session.card!.kind, "approve");
  session.card!.answer("yes");
  for (const answer of ["no", "no"] as const) {
    await until("it asks again", () => session.card !== null);
    session.card!.answer(answer);
  }
  await sending;
  assert.deepEqual(results(session).map((call: any) => call.state), ["done", "done", "failed", "failed", "failed"]);
  const off = { mode: "off" };
  await until("the page's file picker is given back", () => used("tabs.setInterceptors").some((each) => each.params.fileChooser?.mode === "off"));
  assert.deepEqual(used("tabs.setInterceptors").filter((each) => each.params.fileChooser).map((each) => each.params), [upload, { tab: "t2", fileChooser: off, downloads: off, permissions: off }]);
  const other = chat();
  replies.push(asks(["browser", { method: "tabs.newThing", params: '{"tab":"t2"}' }]));
  const more = other.send("Go");
  await until("a method nobody listed as safe asks", () => other.card !== null);
  other.card!.answer("no");
  await more;
});

test("a chat nobody can see stops acting, and goes on when it is opened again", async () => {
  const session = chat();
  replies.push(asks(["read_page", {}], ["click", { ref: "e2" }]));
  browser.extra["tabs.snapshot"] = (params) => {
    const mine = host.tabs.find((tab) => tab.id === "t1");
    if (mine) mine.url = `${PAGE}chat-other`;
    delete browser.extra["tabs.snapshot"];
    return browser.answer("tabs.snapshot", params);
  };
  await session.send("Go");
  assert.equal(session.busy, false);
  assert.match(session.messages.at(-1)!.note!, /Paused, because this chat was closed/);
  assert.equal(used("tabs.act").length, 0);
  host.tabs.find((tab) => tab.id === "t1")!.url = `${PAGE}${session.entry.id}`;
  await session.retry();
  assert.equal(session.messages.at(-1)!.text, "Done.");
  assert.equal(results(session)[0].state, "done");
});

test("when the page in use closes, the next action goes nowhere else", async () => {
  const session = chat();
  host.tabs.push(web("t9", "https://pay.example/", { title: "Pay" }));
  session.share("t9");
  browser.rows.t9 = [{ ref: "e2", role: "button", name: "Pay" }];
  replies.push(asks(["read_page", { tab: "t9" }]), () => {
    host.tabs = host.tabs.filter((tab) => tab.id !== "t9");
    return asks(["type_text", { text: "hello" }])();
  }, asks(["click", { tab: "t2", ref: "e2" }]));
  await run(session);
  const [, typed, click] = results(session);
  assert.match(typed.result, /was closed or taken out/);
  assert.match(click.result, /Read this page first/);
  assert.equal(used("tabs.act").length, 0);
});

test("one bad call from the model doesn't end its use of the browser", async () => {
  const session = chat();
  const bad = () => ({ status: 400, body: '{"error":{"message":"Failed to call a function. Please adjust your prompt.","code":"tool_use_failed"}}' });
  session.use({ provider: "groq", id: "clumsy", name: "Clumsy", output: 0 });
  replies.push(asks(["read_page", {}]), bad, asks(["read_page", {}]));
  const answer = await run(session);
  assert.equal(answer.text, "Done.");
  assert.equal(answer.note, undefined);
  replies.push(bad, bad);
  assert.match((await run(session, "More")).problem, /Failed to call a function/);
  await run(session, "Again");
  assert.ok("tools" in sent());
});

test("Stop ends a script that is still running, a finished turn doesn't", async () => {
  const session = chat();
  const ran: string[] = [];
  let finish = (_: unknown) => {};
  host.cdp = (_tab, method, params) => {
    ran.push(method === "Runtime.evaluate" ? params.expression : method);
    if (params.expression?.includes("work()")) assert.equal(params.timeout, 5000);
    if (!params.expression?.includes("work()") && method === "Runtime.evaluate" && !params.expression.includes("stopped = runs.begun")) return { result: { result: { value: false } } };
    return new Promise((done) => (finish = done));
  };
  replies.push(asks(["run_script", { code: "await work()" }]));
  const sending = session.send("Go");
  await until("it runs", () => ran.some((each) => each.includes("await work()")));
  session.stop();
  await sending;
  await until("the script is told to stop", () => ran.some((each) => each.includes("stopped = runs.begun")));
  finish({});
  ran.length = 0;
  host.cdp = (_tab, method, params) => {
    ran.push(params.expression ?? method);
    return { result: { result: { value: 1 } } };
  };
  replies.push(asks(["run_script", { code: "quick()" }]));
  await run(session, "Again");
  assert.ok(!ran.some((each) => each.includes("stopped = runs.begun")));
});

test("a script's own timers and requests end once it is stopped", async () => {
  const { HALT, stoppable } = await import("../src/scripts.ts");
  const world = globalThis as any;
  world.steps = 0;
  const loop = "for (;;) { steps++; await new Promise((done) => setTimeout(done, 1)); }";
  void (0, eval)(stoppable(`${loop} return 1;`, true));
  await until("it loops", () => world.steps > 3);
  (0, eval)(HALT);
  await new Promise((done) => setImmediate(done));
  const at = world.steps;
  assert.equal(await (0, eval)(stoppable("await new Promise((done) => setTimeout(done, 20)); return steps;", true)), at);
  assert.equal((0, eval)(stoppable("const twice = steps * 0 + 2; twice", false)), 2);
});

test("two chats on one page don't cancel each other's dialogs", async () => {
  const first = chat();
  const kept = host.tabs;
  browser.act = () => {
    browser.dialogs.t2 = [{ id: 4, kind: "confirm", message: "Sure?", answered: false }];
    return { jsDialog: { type: "confirm", message: "Sure?" } };
  };
  let go = () => {};
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]), asks(["ask_person", { message: "OK?", kind: "approve" }]));
  const sending = first.send("Go");
  await until("the first waits with a dialog open", () => first.card !== null);
  go = () => first.card!.answer("yes");
  const second = chat();
  host.tabs = [...kept, { ...host.tabs[0], id: "t3" }];
  browser.act = () => ({});
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]));
  await run(second);
  assert.equal(browser.mode.t2, "queue");
  go();
  await sending;
  await until("the last one lets go", () => browser.mode.t2 === "off");
});

test("a peek the person opened stays theirs", async () => {
  const session = chat();
  browser.peeks = [{ source: "t2", tab: "t30", window: "w1", url: "https://shop.example/about" }];
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]));
  await run(session);
  assert.equal(used("peek.toTab").length, 0);
  assert.ok(!results(session)[1].result.includes("new tab"));
});

test("code on a page with a filled password is asked about first", async () => {
  const session = chat();
  const ran: string[] = [];
  host.cdp = (_tab, _method, params) => {
    ran.push(params.expression ?? "");
    return { result: { result: { value: true } } };
  };
  replies.push(asks(["run_script", { code: "document.title" }]), asks(["run_script", { code: "document.title" }]));
  const sending = session.send("Go");
  await until("it asks", () => session.card !== null);
  assert.match(session.card!.detail, /password/);
  assert.ok(!ran.some((each) => each.includes("document.title")));
  session.card!.answer("yes");
  await sending;
  assert.deepEqual(results(session).map((call: any) => call.state), ["done", "done"]);
});

test("a chat cut off by quitting says so, and goes on from its last step", async () => {
  const session = chat();
  let open = () => {};
  browser.extra["tabs.act"] = () => new Promise((done) => (open = () => done({ ok: true })));
  replies.push(asks(["read_page", {}]), asks(["click", { ref: "e2" }]));
  const sending = session.send("Go");
  await until("it acts", () => used("tabs.act").length === 1);
  session.save();
  const again = new Session(session.entry);
  assert.equal(again.messages.at(-1)!.note, "Interrupted.");
  assert.deepEqual(results(again).map((call: any) => call.state), ["done", "stopped"]);
  assert.match(results(again)[1].result, /may have happened/);
  session.stop();
  open();
  await sending;
  delete browser.extra["tabs.act"];
  await again.retry();
  assert.equal(again.messages.length, 2);
  assert.equal(results(again).length, 2);
  assert.equal(again.messages.at(-1)!.text, "Done.");
});

test("when a note can't be shown, the actions beside it are told as not done", async () => {
  const session = chat();
  replies.push(asks(["read_page", {}]), () => {
    host.failOpens = 9;
    const said = { choices: [{ delta: { content: "````note-append List\ntea\n````\n" } }] };
    return { status: 200, chunks: [...events(said), ...asks(["click", { ref: "e2" }])().chunks] };
  });
  const last = await run(session);
  host.failOpens = 0;
  assert.match(last.problem, /window is closing/);
  const [, click] = results(session);
  assert.equal(click.state, "stopped");
  assert.match(click.result, /ran into a problem/);
  assert.equal(used("tabs.act").length, 0);
});
