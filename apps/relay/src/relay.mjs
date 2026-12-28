const VERSION = 1;
const MAX_FILE = 4_000_000;
const PIECE = 1_900_000;
const MAX_CHUNK = PIECE;
const MAX_MAIL = 16_384;
const MAX_CHUNKS = 64;
const DROPS_LIMIT = 900_000_000;
const MAX_JSON = 65_536;
const BATCH_BYTES = 8_000_000;
const MAX_IDS = 500;
const PAGE = 4_000;
const REMEMBER_REMOVALS = 5_000;
const MAIL_LIFE = 5 * 60_000;
const MAX_ASKS = 8;
const MAX_MAIL_KEPT = 64;
const DROP_LIFE = 7 * 86_400_000;
const MAX_SOCKETS = 64;
const TAG = /^[a-z2-7]{26}$/;
const STEPS = new Set(["ask", "commit", "nonce", "reveal", "grant"]);

const SCHEMA = `
  CREATE TABLE IF NOT EXISTS facts (name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
  CREATE TABLE IF NOT EXISTS files (scope TEXT NOT NULL, id TEXT NOT NULL, seq INTEGER NOT NULL, size INTEGER NOT NULL,
    made INTEGER NOT NULL, gone INTEGER NOT NULL, PRIMARY KEY (scope, id)) WITHOUT ROWID;
  CREATE UNIQUE INDEX IF NOT EXISTS files_by_seq ON files (seq);
  CREATE TABLE IF NOT EXISTS media (scope TEXT NOT NULL, id TEXT NOT NULL, piece INTEGER NOT NULL, bytes BLOB NOT NULL,
    PRIMARY KEY (scope, id, piece));
  CREATE TABLE IF NOT EXISTS mail (id TEXT NOT NULL, step TEXT NOT NULL, until INTEGER NOT NULL, bytes BLOB NOT NULL,
    PRIMARY KEY (id, step));
  CREATE TABLE IF NOT EXISTS drops (id TEXT NOT NULL, part INTEGER NOT NULL, until INTEGER NOT NULL, size INTEGER NOT NULL,
    bytes BLOB NOT NULL, PRIMARY KEY (id, part));
`;

class Refusal extends Error {
  constructor(status, code) {
    super(code);
    this.status = status;
    this.code = code;
  }
}

const refuse = (status, code) => {
  throw new Refusal(status, code);
};

const json = (value, status = 200) =>
  new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });

const binary = (bytes) =>
  new Response(bytes, { headers: { "content-type": "application/octet-stream", "cache-control": "no-store" } });

const tagged = (value) => (TAG.test(value ?? "") ? value : refuse(400, "bad-request"));

const whole = (value, most) => {
  const number = /^\d{1,15}$/.test(value ?? "") ? Number(value) : -1;
  return number >= 0 && number <= most ? number : refuse(400, "bad-request");
};

function failure(problem) {
  if (problem instanceof Refusal) return json({ error: problem.code }, problem.status);
  const text = String(problem?.message ?? problem);
  if (/free tier|daily|exceeded allowed/i.test(text)) return json({ error: "day-limit" }, 429);
  if (/SQLITE_FULL|database or disk is full|storage limit/i.test(text)) return json({ error: "full" }, 507);
  return json({ error: "failed" }, 500);
}

async function body(request, most) {
  if (Number(request.headers.get("content-length") ?? 0) > most) refuse(413, "too-large");
  if (!request.body) return new Uint8Array();
  const parts = [];
  let size = 0;
  for await (const part of request.body) {
    size += part.byteLength;
    if (size > most) refuse(413, "too-large");
    parts.push(part);
  }
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const part of parts) {
    bytes.set(part, at);
    at += part.byteLength;
  }
  return bytes;
}

async function wants(request) {
  let value;
  try {
    value = JSON.parse(new TextDecoder().decode(await body(request, MAX_JSON)));
  } catch (problem) {
    if (problem instanceof Refusal) throw problem;
    refuse(400, "bad-request");
  }
  const { ids, most = BATCH_BYTES } = value ?? {};
  if (!Array.isArray(ids) || ids.length > MAX_IDS || !Number.isSafeInteger(most)) refuse(400, "bad-request");
  return { ids: [...new Set(ids.map(tagged))], most: Math.min(most, BATCH_BYTES) };
}

const same = (left, right) => {
  const [a, b] = [new Uint8Array(left), new Uint8Array(right)];
  let difference = a.byteLength ^ b.byteLength;
  for (let at = 0; at < a.byteLength; at++) difference |= a[at] ^ (b[at] ?? 0);
  return difference === 0;
};

async function allowed(request, env) {
  const token = /^Bearer ([A-Za-z0-9_-]{43})$/.exec(request.headers.get("authorization") ?? "")?.[1];
  const wanted = env.TOKEN_HASH ?? "";
  if (!token || !/^[0-9a-f]{64}$/.test(wanted)) return false;
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token));
  return same(
    hash,
    Uint8Array.from(wanted.match(/../g), (pair) => Number.parseInt(pair, 16)),
  );
}

export class Relay {
  static limits = { MAX_FILE, MAX_CHUNK, DROPS_LIMIT };

  constructor(ctx, _env, now = Date.now) {
    this.ctx = ctx;
    this.sql = ctx.storage.sql;
    this.now = now;
    this.sql.exec(SCHEMA);
    if (typeof WebSocketRequestResponsePair !== "undefined")
      ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  rows(query, ...values) {
    return this.sql.exec(query, ...values).toArray();
  }

  together(work) {
    return this.ctx.storage.transactionSync(work);
  }

  fact(name) {
    return this.rows("SELECT value FROM facts WHERE name = ?", name)[0]?.value ?? null;
  }

  remember(name, value) {
    this.sql.exec("INSERT OR REPLACE INTO facts (name, value) VALUES (?, ?)", name, String(value));
  }

  seq() {
    return Number(this.fact("seq") ?? 0);
  }

  media(scope, id, size) {
    const bytes = new Uint8Array(size);
    let at = 0;
    for (const row of this.rows("SELECT bytes FROM media WHERE scope = ? AND id = ? ORDER BY piece", scope, id)) {
      const piece = new Uint8Array(row.bytes);
      if (at + piece.byteLength > size) return null;
      bytes.set(piece, at);
      at += piece.byteLength;
    }
    return at === size ? bytes : null;
  }

  live(chain) {
    if (this.rows("SELECT 1 FROM facts WHERE name = ?", `deleted:${tagged(chain)}`).length) refuse(410, "chain-deleted");
    if (this.fact("chain") !== chain) refuse(404, "chain-missing");
  }

  async fetch(request) {
    try {
      const url = new URL(request.url);
      const [kind, ...rest] = url.pathname.split("/").slice(2);
      const handler = this[`${request.method} ${kind}`];
      if (!handler) refuse(404, "unknown");
      return await handler.call(this, request, rest, url.searchParams);
    } catch (problem) {
      return failure(problem);
    }
  }

  "GET state"() {
    return json({ version: VERSION, chain: this.fact("chain"), seq: this.seq(), maxFile: MAX_FILE });
  }

  "PUT chain"(_request, [chain]) {
    this.together(() => {
      if (this.fact(`deleted:${tagged(chain)}`)) refuse(410, "chain-deleted");
      const current = this.fact("chain");
      if (current && current !== chain) refuse(409, "other-chain");
      if (current) return;
      this.remember("chain", chain);
      this.remember("epoch", crypto.randomUUID());
    });
    return json({ ok: true });
  }

  "DELETE chain"(_request, [chain]) {
    this.together(() => {
      this.remember(`deleted:${tagged(chain)}`, this.now());
      if (this.fact("chain") !== chain) return;
      this.sql.exec("DELETE FROM files");
      this.sql.exec("DELETE FROM media");
      this.sql.exec("DELETE FROM facts WHERE name = 'chain'");
      const seq = this.seq() + 1;
      this.remember("seq", seq);
      this.remember("floor", seq);
    });
    this.tell(null);
    return json({ ok: true });
  }

  "GET changes"(_request, [chain], params) {
    this.live(chain);
    const after = whole(params.get("after") ?? "0", Number.MAX_SAFE_INTEGER);
    const seq = this.seq();
    const floor = Number(this.fact("floor") ?? 0);
    const listing = params.get("listing");
    const epoch = this.fact("epoch");
    const reset =
      after > seq ||
      (after > 0 && params.get("epoch") !== epoch) ||
      (after > 0 && (listing === null ? after < floor : listing !== String(floor)));
    const from = reset ? 0 : after;
    const found = this.rows(
      `SELECT scope, id, seq, size, made, gone FROM files WHERE seq > ? ORDER BY seq LIMIT ${PAGE + 1}`,
      from,
    );
    const page = found.slice(0, PAGE);
    const more = found.length > PAGE;
    const now = this.now();
    return json({
      seq: more ? page.at(-1).seq : seq,
      epoch,
      floor,
      more,
      reset,
      files: page.map((row) =>
        row.gone ? [row.scope, row.id] : [row.scope, row.id, row.size, Math.max(0, now - row.made)],
      ),
    });
  }

  async "PUT file"(request, [chain, scope, id]) {
    this.live(chain);
    tagged(scope);
    tagged(id);
    const bytes = await body(request, MAX_FILE);
    if (!bytes.byteLength) refuse(400, "bad-request");
    const seq = this.together(() => {
      this.live(chain);
      const [known] = this.rows("SELECT gone, size FROM files WHERE scope = ? AND id = ?", scope, id);
      if (known) {
        const kept = known.gone ? null : this.media(scope, id, known.size);
        if (!kept || !same(kept, bytes)) refuse(409, "exists");
        return null;
      }
      const next = this.seq() + 1;
      this.remember("seq", next);
      for (let piece = 0; piece * PIECE < bytes.byteLength; piece++) {
        const part = bytes.slice(piece * PIECE, (piece + 1) * PIECE).buffer;
        this.sql.exec("INSERT INTO media (scope, id, piece, bytes) VALUES (?, ?, ?, ?)", scope, id, piece, part);
      }
      this.sql.exec(
        "INSERT INTO files (scope, id, seq, size, made, gone) VALUES (?, ?, ?, ?, ?, 0)",
        scope,
        id,
        next,
        bytes.byteLength,
        this.now(),
      );
      return next;
    });
    if (seq !== null) this.tell(request.headers.get("x-gaz-device"));
    return json({ ok: true });
  }

  async "POST read"(request, [chain, scope]) {
    tagged(scope);
    const { ids: wanted, most } = await wants(request);
    this.live(chain);
    const parts = [];
    let size = 0;
    for (const id of wanted) {
      const [row] = this.rows("SELECT size FROM files WHERE scope = ? AND id = ? AND gone = 0", scope, id);
      if (!row) continue;
      if (parts.length && size + row.size > most) break;
      const bytes = this.media(scope, id, row.size);
      if (!bytes) continue;
      const head = new Uint8Array(30);
      head.set(new TextEncoder().encode(id));
      new DataView(head.buffer).setUint32(26, bytes.byteLength);
      parts.push(head, bytes);
      size += bytes.byteLength;
    }
    return binary(new Blob(parts));
  }

  async "POST remove"(request, [chain, scope]) {
    tagged(scope);
    const { ids: wanted } = await wants(request);
    const removed = this.together(() => {
      this.live(chain);
      let seq = this.seq();
      const before = seq;
      for (const id of wanted) {
        const [row] = this.rows("SELECT gone FROM files WHERE scope = ? AND id = ?", scope, id);
        if (!row || row.gone) continue;
        seq += 1;
        this.sql.exec("UPDATE files SET gone = 1, size = 0, seq = ? WHERE scope = ? AND id = ?", seq, scope, id);
        this.sql.exec("DELETE FROM media WHERE scope = ? AND id = ?", scope, id);
      }
      if (seq === before) return false;
      this.remember("seq", seq);
      const forgotten = Number(this.fact("forgotten") ?? 0) + seq - before;
      if (forgotten >= REMEMBER_REMOVALS) this.forget(seq);
      else this.remember("forgotten", forgotten);
      return true;
    });
    if (removed) this.tell(request.headers.get("x-gaz-device"));
    return json({ ok: true });
  }

  forget(seq) {
    const floor = seq - REMEMBER_REMOVALS / 2;
    this.sql.exec("DELETE FROM files WHERE gone = 1 AND seq <= ?", floor);
    this.remember("floor", floor);
    this.remember("forgotten", REMEMBER_REMOVALS / 2);
  }

  "GET live"(request, [chain]) {
    this.live(chain);
    if (request.headers.get("upgrade")?.toLowerCase() !== "websocket") refuse(426, "upgrade");
    if (this.ctx.getWebSockets().length >= MAX_SOCKETS) refuse(429, "busy");
    const device = request.headers.get("x-gaz-device") ?? "";
    const pair = new WebSocketPair();
    this.ctx.acceptWebSocket(pair[1], [device.slice(0, 64) || "unnamed"]);
    pair[1].send(JSON.stringify({ seq: this.seq() }));
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  tell(device, about = {}) {
    const own = new Set(device ? this.ctx.getWebSockets(device.slice(0, 64)) : []);
    const text = JSON.stringify({ seq: this.seq(), ...about });
    for (const socket of this.ctx.getWebSockets()) {
      if (own.has(socket)) continue;
      try {
        socket.send(text);
      } catch {
        socket.close(1011, "unreachable");
      }
    }
  }

  webSocketMessage(socket) {
    socket.close(1008, "listen-only");
  }

  webSocketClose(socket, code) {
    try {
      socket.close(code === 1005 || code === 1006 ? 1000 : code);
    } catch {
      return;
    }
  }

  async post(request, [id, step], fromOutside) {
    tagged(id);
    if (step !== "gift" && !STEPS.has(step)) refuse(400, "bad-request");
    const outside = step === "ask" || step === "nonce";
    if (outside !== fromOutside) refuse(403, "denied");
    const bytes = await body(request, MAX_MAIL);
    if (!bytes.byteLength) refuse(400, "bad-request");
    const now = this.now();
    this.together(() => {
      this.sql.exec("DELETE FROM mail WHERE until <= ?", now);
      const [known] = this.rows("SELECT bytes FROM mail WHERE id = ? AND step = ?", id, step);
      if (known) {
        if (!same(known.bytes, bytes)) refuse(409, "exists");
        return;
      }
      const [{ asks, kept }] = this.rows("SELECT COALESCE(SUM(step = 'ask'), 0) AS asks, COUNT(*) AS kept FROM mail");
      if (kept >= MAX_MAIL_KEPT || (step === "ask" && asks >= MAX_ASKS)) refuse(429, "busy");
      const [first] = this.rows("SELECT until FROM mail WHERE id = ? ORDER BY until LIMIT 1", id);
      if (step !== "ask" && step !== "gift" && !first) refuse(404, "expired");
      this.sql.exec(
        "INSERT INTO mail (id, step, until, bytes) VALUES (?, ?, ?, ?)",
        id,
        step,
        first?.until ?? now + MAIL_LIFE,
        bytes.buffer,
      );
    });
    await this.wake();
    if (outside) this.tell(null, { mail: id });
    return json({ ok: true });
  }

  "PUT mail"(request, rest) {
    return this.post(request, rest, false);
  }

  "PUT door"(request, rest) {
    return this.post(request, rest, true);
  }

  "GET mail"() {
    return json({
      asks: this.rows(
        "SELECT id FROM mail WHERE step = 'ask' AND until > ? AND id NOT IN (SELECT id FROM mail WHERE step = 'grant')",
        this.now(),
      ).map((row) => row.id),
    });
  }

  letter([id, step], steps) {
    tagged(id);
    if (!steps.includes(step)) refuse(403, "denied");
    return this.together(() => {
      const [row] = this.rows("SELECT bytes FROM mail WHERE id = ? AND step = ? AND until > ?", id, step, this.now());
      if (!row) refuse(404, "none");
      if (step === "gift") this.sql.exec("DELETE FROM mail WHERE id = ?", id);
      return binary(row.bytes);
    });
  }

  "GET letter"(_request, rest) {
    return this.letter(rest, ["ask", "nonce"]);
  }

  "GET door"(_request, rest) {
    return this.letter(rest, ["commit", "reveal", "grant", "gift"]);
  }

  "DELETE mail"(_request, [id]) {
    this.sql.exec("DELETE FROM mail WHERE id = ?", tagged(id));
    return json({ ok: true });
  }

  async "PUT drop"(request, [id, part]) {
    tagged(id);
    const at = whole(part, MAX_CHUNKS - 1);
    const bytes = await body(request, MAX_CHUNK);
    if (!bytes.byteLength) refuse(400, "bad-request");
    const now = this.now();
    this.together(() => {
      this.sql.exec("DELETE FROM drops WHERE until <= ?", now);
      const [known] = this.rows("SELECT bytes FROM drops WHERE id = ? AND part = ?", id, at);
      if (known) {
        if (!same(known.bytes, bytes)) refuse(409, "exists");
        return;
      }
      const [{ size }] = this.rows("SELECT COALESCE(SUM(size), 0) AS size FROM drops");
      if (size + bytes.byteLength > DROPS_LIMIT) refuse(507, "full");
      this.sql.exec(
        "INSERT INTO drops (id, part, until, size, bytes) VALUES (?, ?, ?, ?, ?)",
        id,
        at,
        now + DROP_LIFE,
        bytes.byteLength,
        bytes.buffer,
      );
    });
    await this.wake();
    return json({ ok: true });
  }

  "GET drop"(_request, [id, part]) {
    const [row] = this.rows(
      "SELECT bytes FROM drops WHERE id = ? AND part = ? AND until > ?",
      tagged(id),
      whole(part, MAX_CHUNKS - 1),
      this.now(),
    );
    return row ? binary(row.bytes) : refuse(404, "none");
  }

  "DELETE drop"(_request, [id]) {
    this.sql.exec("DELETE FROM drops WHERE id = ?", tagged(id));
    return json({ ok: true });
  }

  async wake() {
    const next = [
      ...this.rows("SELECT MIN(until) AS at FROM mail"),
      ...this.rows("SELECT MIN(until) AS at FROM drops"),
    ]
      .map((row) => row.at)
      .filter((at) => at !== null);
    if (next.length) await this.ctx.storage.setAlarm(Math.min(...next));
  }

  async alarm() {
    const now = this.now();
    this.sql.exec("DELETE FROM mail WHERE until <= ?", now);
    this.sql.exec("DELETE FROM drops WHERE until <= ?", now);
    await this.wake();
  }
}

const DOOR = new Set(["GET door", "PUT door"]);

export default {
  async fetch(request, env) {
    const [version, kind] = new URL(request.url).pathname.split("/").slice(1);
    if (version === "" && request.method === "GET") return json({ relay: "gaz", version: VERSION });
    if (version !== "v1") return json({ error: "unknown" }, 404);
    if (!DOOR.has(`${request.method} ${kind}`) && !(await allowed(request, env))) return json({ error: "denied" }, 401);
    const place = kind === "drop" ? "drops" : "chain";
    try {
      return await env.RELAY.get(env.RELAY.idFromName(place)).fetch(request);
    } catch (problem) {
      return failure(problem);
    }
  },
};
