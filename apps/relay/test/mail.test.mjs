import assert from "node:assert/strict";
import { test } from "node:test";
import { Relay } from "../src/relay.mjs";
import { host, tag } from "./host.mjs";

const { DROPS_LIMIT, MAX_CHUNK } = Relay.limits;
const bytes = (text) => new TextEncoder().encode(text);
const text = (reply) => new TextDecoder().decode(reply.bytes);
const outside = { token: null };

test("a new device pairs step by step, and each side can only send its own steps", async () => {
  const relay = host();
  const watching = relay.listen("mac");
  const id = tag(1);
  const door = (step, body) => relay.call("PUT", `/v1/door/${id}/${step}`, { ...outside, body: bytes(body) });
  const mail = (step, body) => relay.call("PUT", `/v1/mail/${id}/${step}`, { body: bytes(body) });
  assert.equal((await mail("commit", "early")).json.error, "expired");
  assert.equal((await door("ask", "key")).status, 200);
  assert.deepEqual(watching.sent.at(-1), { seq: 0, mail: id });
  assert.equal((await door("ask", "other")).json.error, "exists");
  assert.equal((await door("ask", "key")).status, 200, "the same letter again is no conflict");
  for (const step of ["commit", "reveal", "grant", "gift"]) assert.equal((await door(step, "x")).status, 403);
  for (const step of ["ask", "nonce"]) assert.equal((await mail(step, "x")).status, 403);
  assert.deepEqual((await relay.call("GET", "/v1/mail")).json, { asks: [id] });
  assert.equal(text(await relay.call("GET", `/v1/letter/${id}/ask`)), "key");
  for (const step of ["ask", "nonce"]) assert.equal((await relay.call("GET", `/v1/door/${id}/${step}`, outside)).status, 403);
  await mail("commit", "promise");
  assert.equal(text(await relay.call("GET", `/v1/door/${id}/commit`, outside)), "promise");
  await door("nonce", "n");
  await mail("reveal", "r");
  await mail("grant", "sealed");
  assert.equal(text(await relay.call("GET", `/v1/door/${id}/grant`, outside)), "sealed");
  assert.equal(text(await relay.call("GET", `/v1/door/${id}/grant`, outside)), "sealed", "a lost reply can be asked for again");
  assert.deepEqual((await relay.call("GET", "/v1/mail")).json, { asks: [] });
});

test("a scanned gift opens once and expires after five minutes", async () => {
  const relay = host();
  const give = (n) => relay.call("PUT", `/v1/mail/${tag(n)}/gift`, { body: bytes("sealed") });
  await give(1);
  assert.equal(text(await relay.call("GET", `/v1/door/${tag(1)}/gift`, outside)), "sealed");
  assert.equal((await relay.call("GET", `/v1/door/${tag(1)}/gift`, outside)).status, 404);
  await give(2);
  assert.equal(relay.storage("chain").alarm, relay.clock.now + 300_000);
  relay.clock.now += 300_000;
  assert.equal((await relay.call("GET", `/v1/door/${tag(2)}/gift`, outside)).status, 404);
});

test("strangers can't fill the mailbox for long or keep a request alive", async () => {
  const relay = host();
  for (let n = 0; n < 8; n++)
    assert.equal((await relay.call("PUT", `/v1/door/${tag(n)}/ask`, { ...outside, body: bytes("x") })).status, 200);
  assert.equal((await relay.call("PUT", `/v1/door/${tag(8)}/ask`, { ...outside, body: bytes("x") })).json.error, "busy");
  assert.equal((await relay.call("PUT", `/v1/door/${tag(8)}/ask`, { ...outside, body: new Uint8Array(16_385) })).status, 413);
  relay.clock.now += 200_000;
  await relay.call("PUT", `/v1/door/${tag(0)}/nonce`, { ...outside, body: bytes("n") });
  relay.clock.now += 100_000;
  assert.equal((await relay.call("PUT", `/v1/mail/${tag(0)}/reveal`, { body: bytes("late") })).json.error, "expired");
  assert.equal((await relay.call("PUT", `/v1/door/${tag(8)}/ask`, { ...outside, body: bytes("x") })).status, 200);
});

test("a dropped file is kept apart from sync, read in parts and gone after a week", async () => {
  const relay = host();
  const part = (n, at) => `/v1/drop/${tag(n)}/${at}`;
  assert.equal((await relay.call("PUT", part(1, 0), { body: bytes("a") })).status, 200);
  assert.equal((await relay.call("PUT", part(1, 0), { body: bytes("a") })).status, 200);
  assert.equal((await relay.call("PUT", part(1, 0), { body: bytes("b") })).json.error, "exists");
  assert.equal((await relay.call("PUT", part(1, 64), { body: bytes("b") })).status, 400);
  assert.equal((await relay.call("PUT", part(1, 1), { body: new Uint8Array(MAX_CHUNK + 1) })).status, 413);
  assert.equal(text(await relay.call("GET", part(1, 0))), "a");
  assert.equal((await relay.call("GET", part(1, 0), outside)).status, 401);
  relay.clock.now += 7 * 86_400_000;
  assert.equal((await relay.call("GET", part(1, 0))).status, 404);
  await relay.place("drops").alarm();
  assert.deepEqual(relay.storage("drops").sql.exec("SELECT COUNT(*) AS n FROM drops").toArray()[0].n, 0);
});

test("drops stop at their limit and free their space when deleted", async () => {
  const relay = host();
  relay.storage("drops").sql.exec(
    "INSERT INTO drops (id, part, until, size, bytes) VALUES (?, 0, ?, ?, ?)",
    tag(1),
    relay.clock.now + 1_000,
    DROPS_LIMIT,
    bytes("x"),
  );
  assert.equal((await relay.call("PUT", `/v1/drop/${tag(2)}/0`, { body: bytes("b") })).json.error, "full");
  await relay.call("DELETE", `/v1/drop/${tag(1)}`);
  assert.equal((await relay.call("PUT", `/v1/drop/${tag(2)}/0`, { body: bytes("b") })).status, 200);
});
