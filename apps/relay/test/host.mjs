import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import worker, { Relay } from "../src/relay.mjs";

export const TOKEN = "t".repeat(43);
export const CHAIN = "c".repeat(26);
export const SCOPE = "s".repeat(26);
export const tag = (n) => `f${String(n).replace(/[^2-7]/g, (d) => "abcdefghij"[d])}`.padEnd(26, "z").slice(0, 26);

class Socket {
  sent = [];
  closed = null;
  send(text) {
    if (this.closed) throw new Error("closed");
    this.sent.push(JSON.parse(text));
  }
  close(code) {
    this.closed = code;
  }
}

class Storage {
  #db = new DatabaseSync(":memory:");
  alarm = null;
  failWith = null;
  sql = {
    exec: (query, ...values) => {
      if (this.failWith && /^\s*INSERT/.test(query)) throw new Error(this.failWith);
      if (/;\s*\S/.test(query)) {
        this.#db.exec(query);
        return { toArray: () => [] };
      }
      if (values.some((value) => value?.byteLength > 2_000_000)) throw new Error("string or blob too big: SQLITE_TOOBIG");
      const rows = this.#db.prepare(query).all(...values.map((v) => (v instanceof ArrayBuffer ? new Uint8Array(v) : v)));
      return { toArray: () => rows };
    },
  };
  transactionSync(work) {
    this.#db.exec("BEGIN");
    try {
      const result = work();
      this.#db.exec("COMMIT");
      return result;
    } catch (problem) {
      this.#db.exec("ROLLBACK");
      throw problem;
    }
  }
  async setAlarm(at) {
    this.alarm = at;
  }
}

class Context {
  storage = new Storage();
  sockets = [];
  setWebSocketAutoResponse() {}
  acceptWebSocket(socket, tags) {
    this.sockets.push({ socket, tags });
  }
  getWebSockets(tag) {
    return this.sockets
      .filter((held) => !held.socket.closed && (tag === undefined || held.tags.includes(tag)))
      .map((held) => held.socket);
  }
}

export function host(token = TOKEN) {
  const clock = { now: 1_000_000 };
  const places = new Map();
  const contexts = new Map();
  const place = (name) => {
    if (!places.has(name)) {
      contexts.set(name, new Context());
      places.set(name, new Relay(contexts.get(name), {}, () => clock.now));
    }
    return places.get(name);
  };
  const env = {
    TOKEN_HASH: createHash("sha256").update(token).digest("hex"),
    RELAY: { idFromName: (name) => name, get: place },
  };
  const fetch = (request) => worker.fetch(request, env);
  const call = async (method, path, { body, token: shown = token, device, headers = {} } = {}) => {
    const init = { method, headers: { ...headers } };
    if (shown) init.headers.authorization = `Bearer ${shown}`;
    if (device) init.headers["x-gaz-device"] = device;
    if (body !== undefined) init.body = body instanceof Uint8Array ? body : JSON.stringify(body);
    const reply = await fetch(new Request(`https://relay.test${path}`, init));
    const bytes = new Uint8Array(await reply.arrayBuffer());
    const typed = reply.headers.get("content-type") === "application/json";
    return { status: reply.status, bytes, json: typed ? JSON.parse(new TextDecoder().decode(bytes)) : null };
  };
  const listen = (device) => {
    const socket = new Socket();
    place("chain");
    contexts.get("chain").acceptWebSocket(socket, [device]);
    return socket;
  };
  return { call, clock, env, fetch, listen, place, storage: (name) => (place(name), contexts.get(name).storage) };
}
