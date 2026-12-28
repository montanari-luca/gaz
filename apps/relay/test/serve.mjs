import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { host } from "./host.mjs";

const Plain = globalThis.Response;
globalThis.Response = class extends Plain {
  constructor(body, init) {
    super(body, init?.status === 101 ? { ...init, status: 200 } : init);
    this.webSocket = init?.webSocket;
  }
};
globalThis.WebSocketPair = class {
  constructor() {
    const waiting = [];
    this[0] = { waiting, deliver: (text) => waiting.push(text), end() {} };
    this[1] = {
      send: (text) => this[0].deliver(text),
      close: (code) => this[0].end(code),
    };
    this[0].other = this[1];
  }
};

const relay = host(process.argv[2]);
if (process.argv[3]) relay.env.TOKEN_HASH = process.argv[3];

function frame(kind, payload) {
  const head = payload.length < 126 ? [0x80 | kind, payload.length] : [0x80 | kind, 126, payload.length >> 8, payload.length & 255];
  return Buffer.concat([Buffer.from(head), payload]);
}

function readFrames(socket, on) {
  let held = Buffer.alloc(0);
  socket.on("data", (data) => {
    held = Buffer.concat([held, data]);
    while (held.length >= 6) {
      const size = held[1] & 127;
      if (size > 125) return socket.destroy();
      if (held.length < 6 + size) return;
      const mask = held.subarray(2, 6);
      on(held[0] & 15, held.subarray(6, 6 + size).map((byte, at) => byte ^ mask[at & 3]));
      held = held.subarray(6 + size);
    }
  });
}

const asRequest = (request, body) =>
  new Request(`http://${request.headers.host}${request.url}`, {
    method: request.method,
    headers: Object.entries(request.headers).filter(([name]) => !["connection", "content-length"].includes(name)),
    body: ["GET", "HEAD"].includes(request.method) ? undefined : body,
  });

const server = createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const reply = await relay.fetch(asRequest(request, Buffer.concat(parts)));
  response.writeHead(reply.status, Object.fromEntries(reply.headers));
  response.end(Buffer.from(await reply.arrayBuffer()));
});

server.on("upgrade", async (request, socket) => {
  const reply = await relay.fetch(asRequest(request));
  if (!reply.webSocket) return socket.end(`HTTP/1.1 ${reply.status} No\r\ncontent-length: 0\r\nconnection: close\r\n\r\n`);
  const accept = createHash("sha1").update(`${request.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest("base64");
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: Upgrade\r\nsec-websocket-accept: ${accept}\r\n\r\n`);
  const { other: own, waiting } = reply.webSocket;
  reply.webSocket.deliver = (text) => socket.write(frame(1, Buffer.from(text)));
  reply.webSocket.end = () => socket.end(frame(8, Buffer.from([3, 232])));
  for (const text of waiting) reply.webSocket.deliver(text);
  const gone = () => {
    own.closed ??= 1006;
  };
  readFrames(socket, (kind, payload) => {
    if (kind === 1 && payload.toString() === "ping") return socket.write(frame(1, Buffer.from("pong")));
    if (kind === 1) return relay.place("chain").webSocketMessage(own, payload.toString());
    if (kind === 8) socket.end(frame(8, payload));
  });
  socket.on("close", gone);
  socket.on("error", gone);
});

server.listen(0, "127.0.0.1", () => console.log(server.address().port));
process.stdin.on("end", () => process.exit(0)).resume();
