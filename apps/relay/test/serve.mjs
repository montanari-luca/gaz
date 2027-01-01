import { host } from "./host.mjs";
import { serve } from "./http.mjs";

const relay = host(process.argv[2]);
if (process.argv[3]) relay.env.TOKEN_HASH = process.argv[3];
console.log((await serve(relay)).port);
process.stdin.on("end", () => process.kill(process.pid, "SIGTERM")).resume();
