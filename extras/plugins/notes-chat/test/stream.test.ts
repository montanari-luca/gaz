import { test } from "node:test";
import assert from "node:assert/strict";

import { EventStream, MAX_LINE } from "../src/stream.ts";

const WHOLE = [
  ": OPENROUTER PROCESSING\r\n",
  "\r\n",
  "event: message\r\n",
  'data: {"a":1}\r\n',
  "\r\n",
  "data: one\n",
  "data:two\n",
  "\n",
  "id: 4\n",
  "data: caf\u00e9 \ud83d\ude00\n",
  "\n",
  "data: [DONE]\n",
  "\n",
].join("");
const EVENTS = ['{"a":1}', "one\ntwo", "caf\u00e9 \ud83d\ude00", "[DONE]"];

function read(parts: string[]): string[] {
  const events = new EventStream();
  return [...parts.flatMap((part) => events.push(part)), ...events.finish()];
}

test("the same events come out wherever the text is cut", () => {
  assert.deepEqual(read([WHOLE]), EVENTS);
  assert.deepEqual(read([...WHOLE]), EVENTS);
  for (let first = 0; first <= WHOLE.length; first++) {
    for (let second = first; second <= WHOLE.length; second++) {
      const parts = [WHOLE.slice(0, first), WHOLE.slice(first, second), WHOLE.slice(second)];
      assert.deepEqual(read(parts), EVENTS, `${first} ${second}`);
    }
  }
});

test("a last event without its blank line still counts", () => {
  assert.deepEqual(read(['data: {"error":{}}']), ['{"error":{}}']);
  assert.deepEqual(read(["data: x\n"]), ["x"]);
  assert.deepEqual(read(["<html>nope</html>"]), []);
});

test("a line without an end is refused instead of filling memory", () => {
  const events = new EventStream();
  assert.throws(() => events.push("x".repeat(MAX_LINE + 1)), /too long/);
});
