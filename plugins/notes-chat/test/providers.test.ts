import { test } from "node:test";
import assert from "node:assert/strict";

import {
  PROVIDERS,
  checkedBase,
  cleanKey,
  customProvider,
  endingNote,
  explain,
  firstModel,
  isThisComputer,
  modelsRequest,
  parseModels,
  unreachable,
} from "../src/providers.ts";
import type { Provider } from "../src/providers.ts";

const named = (id: string): Provider => {
  const found = PROVIDERS.find((provider) => provider.id === id);
  assert.ok(found, id);
  return found;
};
const event = (value: unknown): string => JSON.stringify(value);

test("every provider has its own id and a safe address", () => {
  assert.equal(new Set(PROVIDERS.map((provider) => provider.id)).size, PROVIDERS.length);
  for (const provider of PROVIDERS) {
    assert.match(provider.id, /^[a-z]{1,40}$/);
    assert.ok(!provider.base.endsWith("/"), provider.id);
    if (provider.local) assert.ok(isThisComputer(provider.base), provider.id);
    else {
      assert.match(provider.base, /^https:\/\//);
      assert.match(provider.keys, /^https:\/\//);
    }
  }
});

test("model lists are read from every shape in use", () => {
  const google = parseModels(named("google"), {
    data: [{ id: "models/gemini-helium" }, { id: "models/text-embedding-9" }, { id: "models/veo-9" }],
  });
  assert.deepEqual(google.map((model) => model.id), ["gemini-helium"]);
  const together = parseModels(named("together"), [
    { id: "a/chat", display_name: "Chat A", type: "chat", created: 5 },
    { id: "a/pic", type: "image" },
    { id: "a/new", type: "chat", created: 9 },
  ]);
  assert.deepEqual(together.map((model) => model.name), ["a/new", "Chat A"]);
  const own = parseModels(named("anthropic"), {
    data: [{ type: "model", id: "claude-opus-5-6", display_name: "Claude Opus 5.6", max_tokens: 128_000, created_at: "2026-10-01T00:00:00Z" }],
  });
  assert.equal(own[0].output, 128_000);
  assert.equal(own[0].name, "Claude Opus 5.6");
  for (const odd of [null, 7, "x", {}, { data: "x" }, { data: [null, 3, { id: 4 }, { id: "" }] }]) {
    assert.deepEqual(parseModels(named("openai"), odd), []);
  }
});

test("a new key starts on the suggested model, else the newest", () => {
  const model = (id: string) => ({ id, name: id, created: 0, output: 0 });
  assert.equal(firstModel(named("anthropic"), [model("x"), model("claude-opus-5-6")])?.id, "claude-opus-5-6");
  assert.equal(firstModel(named("anthropic"), [model("x")])?.id, "x");
  assert.equal(firstModel(named("groq"), []), null);
});

test("problems say what to do and never repeat the key", () => {
  const openai = named("openai");
  const said = (message: string) => event({ error: { message } });
  assert.match(explain(openai, 401, said("Bad key")), /didn't accept your key.*Bad key/);
  assert.match(explain(named("google"), 400, event([{ error: { message: "Please pass a valid API key" } }])), /didn't accept your key/);
  assert.match(explain(openai, 402, ""), /out of credit/);
  assert.match(explain(openai, 403, ""), /isn't allowed/);
  assert.match(explain(openai, 404, ""), /doesn't have that model/);
  assert.match(explain(openai, 429, ""), /limit/);
  assert.match(explain(openai, 503, "<html>"), /having trouble \(503\)/);
  assert.match(explain(openai, 418, ""), /418/);
  assert.ok(explain(openai, 400, said("x".repeat(9000))).length < 600);
  assert.match(unreachable(named("ollama"), "refused"), /Start it on this computer/);
  assert.match(unreachable(openai, "refused"), /Check your connection/);
  assert.equal(endingNote("end_turn"), "");
  assert.match(endingNote("length"), /length limit/);
  assert.match(endingNote("refusal"), /safety filter/);
});

test("a custom server needs https unless it is this computer", () => {
  assert.deepEqual(checkedBase(" example.com/v1/ "), { base: "https://example.com/v1" });
  assert.deepEqual(checkedBase("https://a.example/v1/chat/completions"), { base: "https://a.example/v1" });
  for (const fine of ["https://desk-api.example.com/v1", "https://a.example/v1beta/openai", "https://a.example/accounts/0123456789abcdef0123456789abcdef/ai/v1"]) {
    assert.deepEqual(checkedBase(fine), { base: fine });
  }
  for (const leaky of [
    "http://127.0.0.1:1234/v1made-up",
    "https://a.example/v1sk-abc",
    "https://a.example/v1?key=abc",
    "https://user:abc@a.example/v1",
    "https://a.example/v1#abc",
  ]) {
    const checked = checkedBase(leaky);
    assert.ok("problem" in checked, leaky);
  }
  assert.deepEqual(checkedBase("http://127.0.0.1:8080/v1"), { base: "http://127.0.0.1:8080/v1" });
  for (const refused of ["", "http://example.com/v1", "http://localhost.example.com", "http://127.0.0.1.example.com", "https://", "ftp://x", "https://user:pw@host/v1"]) {
    assert.ok("problem" in checkedBase(refused), refused);
  }
  assert.equal(customProvider("http://localhost:9/v1").local, true);
  assert.equal(customProvider("https://example.com/v1").local, false);
});

test("a pasted key is trimmed and checked", () => {
  assert.deepEqual(cleanKey("  sk-abc\n"), { key: "sk-abc" });
  for (const refused of ["", "  ", "two words", "a\nb", "clé", "x".repeat(5000)]) assert.ok("problem" in cleanKey(refused));
});
