import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { host } from "./host.mjs";
import { serve } from "./http.mjs";

const [, , mode = "", TOKEN = "test-token-0123456789"] = process.argv;
const ACCOUNT = "0123456789abcdef0123456789abcdef";
const SOURCE = readFileSync(new URL("../src/relay.mjs", import.meta.url), "utf8");
const asked = [];
let subdomain = mode === "named" ? "someone" : null;
let script = null;
let taken = mode === "taken" ? 1 : 0;

const good = (result) => [200, { success: true, errors: [], messages: [], result }];
const bad = (status, code, message) => [status, { success: false, errors: [{ code, message }], messages: [], result: null }];

async function upload(request, body) {
  const form = await new Response(body, { headers: { "content-type": request.headers["content-type"] } }).formData();
  const metadata = JSON.parse(form.get("metadata"));
  const module = form.get(metadata.main_module);
  if (module?.type !== "application/javascript+module" || (await module.text()) !== SOURCE) return bad(400, 10021, "the script can't be read");
  const [place, hash, ...more] = metadata.bindings;
  const wellFormed =
    more.length === 0 &&
    /^\d{4}-\d\d-\d\d$/.test(metadata.compatibility_date) &&
    place.type === "durable_object_namespace" &&
    place.name === "RELAY" &&
    place.class_name === "Relay" &&
    hash.type === "plain_text" &&
    hash.name === "TOKEN_HASH" &&
    /^[0-9a-f]{64}$/.test(hash.text) &&
    metadata.migrations.new_tag === "v1" &&
    metadata.migrations.old_tag === undefined &&
    JSON.stringify(metadata.migrations.steps) === '[{"new_sqlite_classes":["Relay"]}]';
  if (!wellFormed) return bad(400, 10021, "the metadata is wrong");
  if (script) return bad(412, 10079, "the migration tag is already applied");
  const relay = host("unused");
  relay.env.TOKEN_HASH = hash.text;
  script = { served: await serve(relay), isPublic: false };
  return good({ id: "gaz-relay" });
}

async function answer(request, body) {
  const url = new URL(request.url, "http://localhost");
  if (url.pathname === "/test") return [200, { asked, port: script?.served.port ?? null, isPublic: script?.isPublic ?? false, subdomain }];
  asked.push(`${request.method} ${url.pathname.replace(`/client/v4/accounts/${ACCOUNT}`, "")}${url.search}`);
  if (request.headers.authorization !== `Bearer ${TOKEN}`) return bad(400, 6003, "Invalid request headers");
  if (url.pathname === "/client/v4/accounts") {
    const accounts = { none: [], two: [{ id: ACCOUNT }, { id: ACCOUNT.replace("0", "f") }] };
    return good(accounts[mode] ?? [{ id: ACCOUNT, name: "Someone" }]);
  }
  const path = url.pathname.replace(`/client/v4/accounts/${ACCOUNT}/workers`, "");
  if (mode === "read-only" && request.method !== "GET") return bad(403, 10000, "Authentication error");
  switch (`${request.method} ${path}`) {
    case "GET /scripts":
      return good(script ? [{ id: "other" }, { id: "gaz-relay" }] : [{ id: "other" }]);
    case "GET /subdomain":
      return subdomain ? good({ subdomain }) : bad(404, 10007, "This account has no subdomain");
    case "PUT /subdomain":
      if (taken-- > 0) return bad(409, 10031, "Subdomain is unavailable");
      subdomain = JSON.parse(body).subdomain;
      return good({ subdomain });
    case "PUT /scripts/gaz-relay":
      return upload(request, body);
    case "POST /scripts/gaz-relay/subdomain":
      if (mode === "hidden") return bad(500, 10013, "An unknown error has occurred");
      script.isPublic = JSON.parse(body).enabled;
      return good({ enabled: script.isPublic, previews_enabled: false });
    case "DELETE /scripts/gaz-relay":
      if (!script) return bad(404, 10007, "This Worker does not exist");
      if (url.searchParams.get("force") !== "true") return bad(400, 10064, "The Worker still holds Durable Objects");
      script.served.close();
      script = null;
      return good(null);
  }
  return bad(404, 7003, "No route for that URI");
}

const api = createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const [status, reply] = await answer(request, Buffer.concat(parts));
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(reply));
});

api.listen(0, "127.0.0.1", () => console.log(api.address().port));
process.stdin.on("end", () => process.kill(process.pid, "SIGTERM")).resume();
