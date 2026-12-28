import assert from "node:assert/strict";
import { test } from "node:test";
import worker, * as exported from "../src/relay.mjs";
import { CHAIN, SCOPE, host, tag } from "./host.mjs";

const { MAX_FILE } = exported.Relay.limits;
const bytes = (text) => new TextEncoder().encode(text);
const file = (n) => `/v1/file/${CHAIN}/${SCOPE}/${tag(n)}`;
const epochs = new WeakMap();
const changes = async (relay, after, listing = "") => {
  const reply = await relay.call("GET", `/v1/changes/${CHAIN}?after=${after}&epoch=${epochs.get(relay)}${listing}`);
  if (reply.json.epoch) epochs.set(relay, reply.json.epoch);
  delete reply.json.epoch;
  if (reply.json.floor === 0) delete reply.json.floor;
  return reply;
};

async function joined() {
  const relay = host();
  assert.equal((await relay.call("PUT", `/v1/chain/${CHAIN}`)).status, 200);
  await changes(relay, 0);
  return relay;
}

function unpack(packed) {
  const found = new Map();
  for (let at = 0; at < packed.length; ) {
    const id = new TextDecoder().decode(packed.slice(at, at + 26));
    const size = new DataView(packed.buffer, packed.byteOffset + at + 26).getUint32(0);
    found.set(id, new TextDecoder().decode(packed.slice(at + 30, at + 30 + size)));
    at += 30 + size;
  }
  return found;
}

test("the Worker exports only what Cloudflare accepts from a main module", () => {
  assert.deepEqual(Object.keys(exported).sort(), ["Relay", "default"]);
  assert.equal(typeof exported.Relay, "function");
  assert.deepEqual(Object.keys(worker), ["fetch"]);
});

test("only the owner's token reaches stored data", async () => {
  const relay = await joined();
  for (const token of [null, "", "x".repeat(43), "t".repeat(42), "t".repeat(44)])
    for (const [method, path] of [
      ["GET", "/v1/state"],
      ["GET", `/v1/changes/${CHAIN}?after=0`],
      ["PUT", file(1)],
      ["DELETE", `/v1/chain/${CHAIN}`],
      ["GET", "/v1/mail"],
      ["GET", `/v1/letter/${tag(1)}/ask`],
      ["PUT", `/v1/mail/${tag(1)}/gift`],
      ["PUT", `/v1/drop/${tag(1)}/0`],
    ])
      assert.equal((await relay.call(method, path, { token, body: method === "PUT" ? bytes("x") : undefined })).status, 401);
  relay.env.TOKEN_HASH = undefined;
  assert.equal((await relay.call("GET", "/v1/state")).status, 401);
});

test("a stored file is listed, read back and announced to every other device", async () => {
  const relay = await joined();
  const [mine, other] = [relay.listen("a"), relay.listen("b")];
  assert.equal((await relay.call("PUT", file(1), { body: bytes("one"), device: "a" })).status, 200);
  relay.clock.now += 500;
  const listed = (await changes(relay, 0)).json;
  assert.deepEqual(listed, { seq: 1, more: false, reset: false, files: [[SCOPE, tag(1), 3, 500]] });
  const read = await relay.call("POST", `/v1/read/${CHAIN}/${SCOPE}`, { body: { ids: [tag(1), tag(2)] } });
  assert.deepEqual([...unpack(read.bytes)], [[tag(1), "one"]]);
  assert.deepEqual(mine.sent, []);
  assert.deepEqual(other.sent, [{ seq: 1 }]);
});

test("a file never changes once written, and a repeated upload counts once", async () => {
  const relay = await joined();
  assert.equal((await relay.call("PUT", file(1), { body: bytes("one") })).status, 200);
  assert.equal((await relay.call("PUT", file(1), { body: bytes("one") })).status, 200);
  assert.equal((await changes(relay, 0)).json.seq, 1);
  assert.equal((await relay.call("PUT", file(1), { body: bytes("two") })).json.error, "exists");
  await relay.call("POST", `/v1/remove/${CHAIN}/${SCOPE}`, { body: { ids: [tag(1)] } });
  assert.equal((await relay.call("PUT", file(1), { body: bytes("one") })).json.error, "exists");
});

test("removals reach a device that already knew the file", async () => {
  const relay = await joined();
  await relay.call("PUT", file(1), { body: bytes("one") });
  await relay.call("PUT", file(2), { body: bytes("two") });
  for (let round = 0; round < 2; round++)
    assert.equal((await relay.call("POST", `/v1/remove/${CHAIN}/${SCOPE}`, { body: { ids: [tag(1), tag(9)] } })).status, 200);
  assert.deepEqual((await changes(relay, 2)).json, {
    seq: 3,
    more: false,
    reset: false,
    files: [[SCOPE, tag(1)]],
  });
});

test("every device ends with the same listing however far behind it was", async () => {
  const relay = await joined();
  const storage = relay.storage("chain");
  storage.transactionSync(() => {
    for (let n = 1; n <= 9_000; n++) {
      const id = tag(`${n}`);
      storage.sql.exec(
        "INSERT INTO files (scope, id, seq, size, made, gone) VALUES (?, ?, ?, 1, 0, ?)",
        SCOPE,
        `${id.slice(0, 20)}${n.toString(6).padStart(6, "0").replace(/./g, (d) => "abcdef"[d])}`,
        n,
        n <= 5_000 ? 1 : 0,
      );
    }
    storage.sql.exec("INSERT OR REPLACE INTO facts (name, value) VALUES ('seq', '9000')");
  });
  relay.place("chain").forget(5_000);
  const catchUp = async (after, known) => {
    let [listing, floor] = [after === 0, 0];
    for (let turn = 0; ; turn++) {
      assert.ok(turn < 10, "the listing never ended");
      const page = (await changes(relay, after, listing ? `&listing=${floor}` : "")).json;
      if (page.reset) {
        known.clear();
        listing = true;
      }
      floor = page.floor ?? 0;
      for (const [, id, size] of page.files) size === undefined ? known.delete(id) : known.add(id);
      after = page.seq;
      if (!page.more) return known;
    }
  };
  const fresh = await catchUp(0, new Set());
  assert.equal(fresh.size, 4_000);
  for (const after of [1, 2_499, 2_500, 6_000, 20_000]) {
    const known = new Set(after < 6_000 ? ["stale"] : fresh);
    const found = await catchUp(after, known);
    found.delete(after === 2_500 ? "stale" : "");
    assert.deepEqual([...found].sort(), [...fresh].sort(), `after ${after}`);
  }
});

test("a deleted chain is told apart from a missing one and never comes back", async () => {
  const relay = await joined();
  const other = "d".repeat(26);
  assert.equal((await relay.call("GET", `/v1/changes/${other}`)).json.error, "chain-missing");
  assert.equal((await relay.call("PUT", `/v1/chain/${other}`)).json.error, "other-chain");
  await relay.call("PUT", file(1), { body: bytes("one") });
  assert.equal((await relay.call("DELETE", `/v1/chain/${CHAIN}`)).status, 200);
  assert.equal((await changes(relay, 0)).json.error, "chain-deleted");
  assert.equal((await relay.call("PUT", file(2), { body: bytes("late") })).json.error, "chain-deleted");
  assert.equal((await relay.call("PUT", `/v1/chain/${CHAIN}`)).json.error, "chain-deleted");
  assert.equal((await relay.call("PUT", `/v1/chain/${other}`)).status, 200);
  assert.deepEqual((await relay.call("GET", `/v1/changes/${other}`)).json.files, []);
});

test("a rebuilt relay is never mistaken for the one a device knew", async () => {
  const [old, rebuilt] = [await joined(), await joined()];
  for (const relay of [old, rebuilt]) await relay.call("PUT", file(1), { body: bytes("one") });
  assert.equal((await changes(old, 1)).json.reset, false);
  epochs.set(rebuilt, epochs.get(old));
  const page = (await changes(rebuilt, 1)).json;
  assert.deepEqual([page.reset, page.files.length], [true, 1]);
});

test("bad names, empty files and oversized files are refused", async () => {
  const relay = await joined();
  for (const path of [`/v1/file/${CHAIN}/${SCOPE}/../x`, `/v1/file/${CHAIN}/${SCOPE}/${"A".repeat(26)}`, `/v1/file/${CHAIN}/${SCOPE}/`])
    assert.equal((await relay.call("PUT", path, { body: bytes("x") })).status >= 400, true);
  assert.equal((await relay.call("PUT", file(1), { body: new Uint8Array() })).status, 400);
  assert.equal((await relay.call("PUT", file(1), { body: new Uint8Array(MAX_FILE + 1) })).json.error, "too-large");
  assert.equal((await relay.call("PUT", file(1), { body: new Uint8Array(MAX_FILE) })).status, 200);
  for (const body of ["no", { ids: "x" }, { ids: ["x"] }, { ids: Array(501).fill(tag(1)) }])
    assert.equal((await relay.call("POST", `/v1/read/${CHAIN}/${SCOPE}`, { body })).status, 400);
  assert.equal((await relay.call("GET", "/v2/state")).status, 404);
  assert.equal((await relay.call("GET", "/v1/constructor")).status, 404);
});

test("a large read is cut into batches that lose nothing", async () => {
  const relay = await joined();
  const wanted = [1, 2, 3, 4, 5].map(tag);
  for (const n of [1, 2, 3, 4, 5]) await relay.call("PUT", file(n), { body: new Uint8Array(3_000_000).fill(n) });
  const found = new Set();
  let asks = 0;
  while (found.size < 5) {
    asks += 1;
    const left = wanted.filter((id) => !found.has(id));
    const { bytes: packed } = await relay.call("POST", `/v1/read/${CHAIN}/${SCOPE}`, { body: { ids: left } });
    for (const id of unpack(packed).keys()) found.add(id);
  }
  assert.equal(asks, 3);
  const slow = await relay.call("POST", `/v1/read/${CHAIN}/${SCOPE}`, { body: { ids: wanted, most: 1 } });
  assert.equal(unpack(slow.bytes).size, 1);
});

test("a full store and a spent daily limit are named, and leave nothing half written", async () => {
  const relay = await joined();
  const storage = relay.storage("chain");
  for (const [problem, status, code] of [
    ["database or disk is full: SQLITE_FULL", 507, "full"],
    ["Exceeded allowed rows written in Durable Objects free tier.", 429, "day-limit"],
    ["boom", 500, "failed"],
  ]) {
    storage.failWith = problem;
    const reply = await relay.call("PUT", file(1), { body: bytes("one") });
    assert.deepEqual([reply.status, reply.json.error], [status, code]);
    storage.failWith = null;
    assert.deepEqual((await changes(relay, 0)).json, { seq: 0, more: false, reset: false, files: [] });
  }
  relay.env.RELAY.get = () => ({
    fetch: async () => {
      throw new Error("Exceeded allowed duration in Durable Objects free tier.");
    },
  });
  assert.equal((await relay.call("GET", "/v1/state")).json.error, "day-limit");
});
