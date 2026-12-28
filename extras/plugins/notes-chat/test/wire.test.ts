import { test } from "node:test";
import assert from "node:assert/strict";

import { events } from "./host.ts";
import type { Provider } from "../src/providers.ts";
import type { Call, Turn } from "../src/transcript.ts";

const { PROVIDERS, modelsRequest } = await import("../src/providers.ts");
const { TOOLS, argsFor, schemaOf, toolNamed } = await import("../src/tools.ts");
const { WHOLE, adjusted, chatRequest, prepared, readerFor } = await import("../src/wire.ts");

const named = (id: string): Provider => PROVIDERS.find((provider) => provider.id === id)!;
const MODEL = { id: "m", output: 0 };
const call = (more: Partial<Call> = {}): Call => ({
  id: "call-1",
  name: "click",
  input: '{"ref":"e1"}',
  label: "Click",
  result: "Clicked.",
  state: "done",
  ...more,
});
const body = (id: string, turns: Turn[], shape = WHOLE) => JSON.parse(chatRequest(named(id), "k", MODEL, "sys", turns, shape).body ?? "");
const hi: Turn = { role: "user", text: "hi" };
const read = (id: string, ...values: unknown[]) => {
  const reader = readerFor(named(id));
  for (const line of events(...values)) reader.take(line.slice(6).trim());
  return reader;
};

test("a key only travels in the header its provider reads", () => {
  for (const provider of PROVIDERS) {
    const asked = chatRequest(provider, "sekret", MODEL, "be kind", [hi], WHOLE);
    for (const request of [asked, modelsRequest(provider, "sekret")]) {
      assert.ok(request.url.startsWith(`${provider.base}/`));
      assert.ok(!request.url.includes("sekret") && !(request.body ?? "").includes("sekret"));
      const own = provider.kind === "anthropic";
      assert.equal(own ? request.headers["x-api-key"] : request.headers.authorization, own ? "sekret" : "Bearer sekret");
    }
  }
  assert.deepEqual(modelsRequest(named("ollama"), "").headers, {});
});

test("each provider gets its own request shape, with tools and no sampling settings", () => {
  const own = JSON.parse(chatRequest(named("anthropic"), "k", { id: "claude-opus-5-6", output: 128_000 }, "sys", [hi], WHOLE).body ?? "");
  assert.equal(own.system, "sys");
  assert.equal(own.max_tokens, 64_000);
  assert.deepEqual(own.messages, [{ role: "user", content: "hi" }]);
  assert.equal(own.tools.length, TOOLS.length);
  assert.ok(own.tools.every((tool: any) => tool.eager_input_streaming && tool.input_schema.type === "object"));
  const responses = body("openai", [hi]);
  assert.equal(responses.instructions, "sys");
  assert.equal(responses.store, false);
  assert.deepEqual(responses.input, [{ role: "user", content: [{ type: "input_text", text: "hi" }] }]);
  assert.equal(responses.tools[0].name, TOOLS[0].name);
  const chat = body("groq", [hi]);
  assert.deepEqual(chat.messages, [{ role: "system", content: "sys" }, { role: "user", content: "hi" }]);
  assert.equal(chat.tools[0].function.name, TOOLS[0].name);
  for (const sent of [own, responses, chat]) {
    for (const refused of ["temperature", "top_p", "top_k", "tool_choice"]) assert.ok(!(refused in sent), refused);
  }
  for (const id of ["anthropic", "openai", "groq"]) {
    const plain = body(id, [hi], { ...WHOLE, tools: false });
    assert.ok(!("tools" in plain) && !("context_management" in plain));
  }
});

test("turns alternate and begin with the person", () => {
  const said = prepared(named("groq"), "m", [
    { role: "assistant", text: "lost" },
    { role: "user", text: "a" },
    { role: "assistant", text: "  " },
    { role: "user", text: "b" },
    { role: "assistant", text: "c" },
  ], WHOLE);
  assert.deepEqual(said.map((turn) => [turn.role, turn.text]), [["user", "a\n\nb"], ["assistant", "c"]]);
});

test("Anthropic's answer goes back whole, with its results first", () => {
  const reader = read(
    "anthropic",
    { type: "content_block_start", index: 0, content_block: { type: "thinking", thinking: "", signature: "" } },
    { type: "content_block_delta", index: 0, delta: { type: "signature_delta", signature: "sig" } },
    { type: "content_block_start", index: 1, content_block: { type: "text", text: "" } },
    { type: "content_block_delta", index: 1, delta: { type: "text_delta", text: "On it." } },
    { type: "content_block_start", index: 2, content_block: { type: "tool_use", id: "toolu_1", name: "click", input: {} } },
    { type: "content_block_delta", index: 2, delta: { type: "input_json_delta", partial_json: '{"ref":' } },
    { type: "content_block_delta", index: 2, delta: { type: "input_json_delta", partial_json: '"e1"}' } },
    { type: "message_delta", delta: { stop_reason: "tool_use" } },
    { type: "message_stop" },
  );
  assert.equal(reader.text, "On it.");
  assert.ok(reader.runs);
  assert.deepEqual(reader.calls(), [{ id: "toolu_1", name: "click", input: '{"ref":"e1"}' }]);
  const content = reader.raw();
  assert.deepEqual(content, [
    { type: "thinking", thinking: "", signature: "sig" },
    { type: "text", text: "On it." },
    { type: "tool_use", id: "toolu_1", name: "click", input: { ref: "e1" } },
  ]);
  const raw = { provider: "anthropic", model: "other", content };
  const picture = { data: "AAAA", type: "image/jpeg" };
  const turns: Turn[] = [hi, { role: "assistant", text: "On it.", calls: [call({ id: "toolu_1", picture, state: "failed" })], raw }, { role: "user", text: "and?" }];
  const [, back, results] = body("anthropic", turns).messages;
  assert.deepEqual(back, { role: "assistant", content });
  assert.deepEqual(results.content, [
    {
      type: "tool_result",
      tool_use_id: "toolu_1",
      content: [{ type: "text", text: "Clicked." }, { type: "image", source: { type: "base64", media_type: "image/jpeg", data: "AAAA" } }],
      is_error: true,
    },
    { type: "text", text: "and?" },
  ]);
  assert.ok(!JSON.stringify(body("anthropic", turns, { ...WHOLE, thinking: false })).includes("thinking"));
});

test("a broken or cut action is never run", () => {
  const start = { type: "content_block_start", index: 0, content_block: { type: "tool_use", id: "t", name: "click", input: {} } };
  const half = { type: "content_block_delta", index: 0, delta: { type: "input_json_delta", partial_json: '{"ref":"e' } };
  for (const stop of ["max_tokens", "refusal", "schema_enforcement_failed"]) {
    const reader = read("anthropic", start, half, { type: "message_delta", delta: { stop_reason: stop } }, { type: "message_stop" });
    assert.equal(reader.runs, false, stop);
  }
  const broken = read("anthropic", start, half, { type: "message_delta", delta: { stop_reason: "tool_use" } }, { type: "message_stop" });
  assert.deepEqual((broken.raw() as any)[0].input, { INVALID_JSON: '{"ref":"e' });
  assert.ok("problem" in argsFor(toolNamed("click")!, broken.calls()[0].input));
  const asked = { index: 0, id: "a", function: { name: "click", arguments: '{"ref":"e1"}' } };
  assert.equal(read("groq", { choices: [{ delta: { tool_calls: [asked] }, finish_reason: "length" }] }).runs, false);
  assert.equal(read("groq", { choices: [{ delta: { tool_calls: [asked] } }] }).runs, false);
  assert.equal(read("groq", { choices: [{ delta: { tool_calls: [asked] }, finish_reason: "stop" }] }).runs, true);
});

test("OpenAI's items go back in order, without what it can't read again", () => {
  const reasoning = { type: "reasoning", id: "rs_1", encrypted_content: "xyz", summary: [] };
  const asked = { type: "function_call", id: "fc_1", call_id: "call_9", name: "look", arguments: "{}" };
  const reader = read(
    "openai",
    { type: "response.output_item.added", output_index: 0, item: { type: "reasoning" } },
    { type: "response.output_item.done", output_index: 0, item: reasoning },
    { type: "response.output_text.delta", delta: "Looking" },
    { type: "response.output_item.done", output_index: 1, item: asked },
    { type: "response.completed", response: { output: [] } },
  );
  assert.equal(reader.text, "Looking");
  assert.ok(reader.runs);
  assert.deepEqual(reader.raw(), [reasoning, asked]);
  const raw = { provider: "openai", model: "m", content: reader.raw() };
  const picture = { data: "AAAA", type: "image/jpeg" };
  const { input } = body("openai", [hi, { role: "assistant", text: "Looking", calls: [call({ id: "call_9", picture })], raw }]);
  assert.deepEqual(input.slice(1, 3), [reasoning, asked]);
  assert.equal(input[3].type, "function_call_output");
  assert.equal(input[3].call_id, "call_9");
  assert.deepEqual(input[3].output[1], { type: "input_image", image_url: "data:image/jpeg;base64,AAAA" });
  const unsealed = read(
    "openai",
    { type: "response.output_item.done", output_index: 0, item: { type: "reasoning", id: "rs_2", summary: [] } },
    { type: "response.output_item.done", output_index: 1, item: asked },
    { type: "response.completed", response: {} },
  );
  assert.deepEqual(unsealed.raw(), [{ type: "function_call", call_id: "call_9", name: "look", arguments: "{}" }]);
  const cut = read("openai", { type: "response.incomplete", response: { incomplete_details: { reason: "max_output_tokens" } } });
  assert.equal(cut.stop, "max_output_tokens");
  assert.equal(read("openai", { type: "response.failed", response: { error: { message: "Down" } } }).problem, "Down");
  assert.equal(read("openai", { type: "error", message: "Bad" }).problem, "Bad");
});

test("other providers' calls are put together however they are cut", () => {
  const delta = (value: unknown, stop: string | null = null) => ({ choices: [{ delta: value, finish_reason: stop }] });
  const pieces = read(
    "groq",
    delta({ role: "assistant", content: "", reasoning: "Let me " }),
    delta({ reasoning: "see" }),
    delta({ tool_calls: [{ index: 0, id: "a", type: "function", function: { name: "click", arguments: "" } }] }),
    delta({ tool_calls: [{ index: 0, function: { arguments: '{"ref":' } }] }),
    delta({ tool_calls: [{ index: 1, id: "b", type: "function", function: { name: "look", arguments: "{}" } }] }),
    delta({ tool_calls: [{ index: 0, function: { arguments: '"e1"}' } }] }),
    delta({}, "tool_calls"),
    "[DONE]",
  );
  assert.deepEqual(pieces.calls(), [{ id: "a", name: "click", input: '{"ref":"e1"}' }, { id: "b", name: "look", input: "{}" }]);
  assert.equal((pieces.raw() as any).reasoning, "Let me see");
  const whole = read(
    "google",
    delta({
      tool_calls: [
        { index: 0, id: "a", extra_content: { google: { thought_signature: "s1" } }, function: { name: "click", arguments: "{}" } },
        { index: 0, id: "b", function: { name: "look", arguments: {} } },
      ],
    }, "stop"),
  );
  assert.deepEqual(whole.calls().map((each) => each.id), ["a", "b"]);
  assert.deepEqual((whole.raw() as any).tool_calls[0].extra_content, { google: { thought_signature: "s1" } });
  const nameless = read("ollama", delta({ tool_calls: [{ function: { name: "look", arguments: "{}" } }] }), delta({ tool_calls: [{ function: { name: "click", arguments: "{}" } }] }, "stop"));
  const ids = nameless.calls().map((each) => each.id);
  assert.equal(new Set(ids).size, 2);
  assert.ok(ids.every((id) => /^[a-z0-9]{9}$/.test(id)));
  assert.deepEqual(nameless.calls().map((each) => each.id), ids);
  const parts = read("mistral", delta({ content: [{ type: "thinking", thinking: [{ type: "text", text: "h" }] }] }), delta({ content: [{ type: "thinking", thinking: [{ type: "text", text: "m" }] }] }), delta({ content: "Yo" }, "stop"));
  assert.equal(parts.text, "Yo");
  assert.deepEqual((parts.raw() as any).content, [{ type: "thinking", thinking: [{ type: "text", text: "hm" }] }, { type: "text", text: "Yo" }]);
  const details = read("openrouter", delta({ reasoning_details: [{ type: "reasoning.text", index: 0, text: "a" }] }), delta({ reasoning_details: [{ type: "reasoning.text", index: 0, text: "b", signature: "s" }] }));
  assert.deepEqual((details.raw() as any).reasoning_details, [{ type: "reasoning.text", index: 0, text: "ab", signature: "s" }]);
  assert.equal(details.phase, "thinking");
  assert.equal(read("groq", { choices: [{ finish_reason: "error" }], error: { message: "Down" } }).problem, "Down");
  for (const odd of ["", "{", "null", "[]", "7", { choices: [] }, { choices: [null] }]) assert.equal(read("groq", odd).text, "");
});

test("a chat can move to another provider in the middle", () => {
  const raw = { provider: "anthropic", model: "m", content: [{ type: "thinking", signature: "s" }] };
  const picture = { data: "AAAA", type: "image/jpeg" };
  const turns: Turn[] = [hi, { role: "assistant", text: "", calls: [call({ id: "toolu:1", picture }), call({ id: "x", name: "look" })], raw }];
  const chat = body("groq", turns).messages;
  assert.deepEqual(chat.slice(2).map((message: any) => message.role), ["assistant", "tool", "tool", "user"]);
  assert.deepEqual(chat[2].tool_calls.map((each: any) => each.id), ["c00000001", "c00000002"]);
  assert.equal(chat[3].tool_call_id, "c00000001");
  assert.equal(chat[5].content[1].image_url.url, "data:image/jpeg;base64,AAAA");
  const mistral = body("mistral", [...turns, { role: "user", text: "next" }]).messages;
  assert.deepEqual(mistral.slice(2).map((message: any) => message.role), ["assistant", "tool", "tool", "assistant", "user"]);
  assert.equal(mistral[3].content[1].image_url, "data:image/jpeg;base64,AAAA");
  assert.equal(body("deepseek", turns).messages[2].reasoning_content, " ");
  assert.ok(!JSON.stringify([chat, mistral]).includes("signature"));
  for (const shape of [{ ...WHOLE, past: false }, { ...WHOLE, tools: false }]) {
    const flat = body("groq", turns, shape).messages;
    assert.deepEqual(flat.map((message: any) => message.role), ["system", "user", "assistant", "user"]);
    assert.ok(flat[3].content.includes("click") && flat[3].content.includes("Clicked."));
  }
});

test("only the newest pictures go to providers that take few", () => {
  const picture = { data: "AAAA", type: "image/jpeg" };
  const turns: Turn[] = [hi, ...[1, 2, 3].map((at): Turn => ({ role: "assistant", text: "", calls: [call({ id: `p${at}`, picture })] }))];
  assert.equal(JSON.stringify(body("groq", turns)).split("AAAA").length - 1, 2);
  assert.equal(JSON.stringify(body("anthropic", turns)).split("AAAA").length - 1, 3);
  const blind = JSON.stringify(body("groq", turns, { ...WHOLE, pictures: false }));
  assert.ok(!blind.includes("AAAA") && blind.includes("isn't included"));
});

test("a refused request says what to leave out next time", () => {
  const picture = { data: "AAAA", type: "image/jpeg" };
  const acted: Turn[] = [hi, { role: "assistant", text: "", calls: [call()] }];
  const seen: Turn[] = [hi, { role: "assistant", text: "", calls: [call({ picture })] }];
  const said = (message: string) => JSON.stringify({ error: { message } });
  const next = (id: string, status: number, message: string, turns: Turn[], shape = WHOLE) => adjusted(named(id), "m1", status, said(message), turns, shape);
  assert.equal(next("ollama", 400, "registry.ollama.ai/library/tiny does not support tools", [hi])?.tools, false);
  assert.equal(next("openrouter", 404, "No endpoints found that support tool use.", [hi])?.tools, false);
  assert.equal(next("openrouter", 404, "No endpoints found that support image input", seen)?.pictures, false);
  assert.equal(next("groq", 400, "messages.4.content must be a string", seen)?.pictures, false);
  assert.equal(next("anthropic", 400, "Invalid signature in thinking block", acted)?.thinking, false);
  assert.equal(next("google", 400, "Function call is missing a thought_signature", acted)?.past, false);
  assert.equal(next("groq", 400, "Please reduce the length: maximum context length is 8192 tokens, tools included", acted), null);
  assert.equal(next("groq", 401, "tools", [hi]), null);
  assert.equal(next("groq", 429, "tools", [hi]), null);
  assert.equal(next("groq", 400, "does not support tools", [hi], { ...WHOLE, tools: false }), null);
  for (const words of [
    "`tool calling` is not supported with this model",
    "tools param requires --jinja flag",
    "Unsupported parameter: 'tools'",
    "tools: Extra inputs are not permitted",
    "This model doesn't support function calling",
  ]) {
    assert.equal(next("openrouter", 500, words, [hi])?.tools, false, words);
  }
  for (const words of ["Failed to call a function. Please adjust your prompt.", "Invalid schema for tool click", "The tool server is busy"]) {
    assert.equal(next("groq", 400, words, [hi]), null, words);
  }
  const worked: Turn[] = [hi, { role: "assistant", text: "", calls: [call()], raw: { provider: "groq", model: "m1", content: {} } }];
  assert.equal(next("groq", 400, "does not support tools", worked, { ...WHOLE, past: false }), null);
});

test("a call cut in the middle is told back as valid JSON", () => {
  const cut = '{"ref": "e1';
  const reader = readerFor(named("groq"));
  reader.take(JSON.stringify({ choices: [{ delta: { tool_calls: [{ index: 0, id: "c1", type: "function", function: { name: "click", arguments: cut } }] } }] }));
  const kept = { provider: "groq", model: "m1", content: reader.raw() };
  const turns = (raw?: typeof kept): Turn[] => [hi, { role: "assistant", text: "", calls: [call({ id: "c1", name: "click", input: cut })], ...(raw ? { raw } : {}) }];
  for (const [id, history] of [["groq", turns(kept)], ["groq", turns()], ["openai", turns()]] as const) {
    const sent = JSON.stringify(body(id, history));
    const args = [...sent.matchAll(/"arguments":("(?:[^"\\]|\\.)*")/g)].map((found) => JSON.parse(JSON.parse(found[1])));
    assert.deepEqual(args, [{ INVALID_JSON: cut }]);
  }
  const flat = JSON.stringify(body("groq", turns(kept), { ...WHOLE, past: false }));
  assert.ok(!flat.includes("tool_calls") && flat.includes("What your browser actions returned"));
});

test("tools are named and described the way every provider accepts", () => {
  assert.equal(new Set(TOOLS.map((tool) => tool.name)).size, TOOLS.length);
  for (const tool of TOOLS) {
    assert.match(tool.name, /^[a-z][a-z_]{1,40}$/);
    const schema: any = schemaOf(tool);
    assert.equal(schema.type, "object");
    for (const [name, field] of Object.entries<any>(schema.properties)) {
      assert.match(name, /^[a-z_]+$/);
      assert.ok(["string", "number", "boolean"].includes(field.type) && field.description, `${tool.name}.${name}`);
    }
    for (const name of schema.required ?? []) assert.ok(name in schema.properties);
  }
});

test("arguments are checked and gently corrected", () => {
  const click = toolNamed("click")!;
  assert.deepEqual(argsFor(click, '{"x":"12","y":4,"force":"true","button":" Left ","ref":null,"odd":1}'), {
    args: { x: 12, y: 4, force: true, button: "left" },
  });
  for (const bad of ["[1]", "7", "{", '{"x":"wide"}', '{"button":"fourth"}', '{"force":3}']) assert.ok("problem" in argsFor(click, bad), bad);
  assert.match((argsFor(toolNamed("type_text")!, "{}") as any).problem, /text is missing/);
  assert.deepEqual(argsFor(toolNamed("type_text")!, '{"text":""}'), { args: { text: "" } });
  assert.deepEqual(argsFor(toolNamed("devtools")!, '{"method":"DOM.getDocument","params":{"depth":2}}'), {
    args: { method: "DOM.getDocument", params: '{"depth":2}' },
  });
  assert.deepEqual(argsFor(toolNamed("read_page")!, ""), { args: {} });
});
