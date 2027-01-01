import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const host = `${app}/plugins/v3/host/browser.rs`;
const env = `${app}/plugins/v3/env.rs`;

test("a plugin that turns a tab to another address also loads it", () => {
  assert.doesNotMatch(production(read(host)), /Action::Navigate/, "dispatching it only writes the address down: the tab keeps showing its old page");
  assert.match(production(read(host)), /\.env\.navigate\(/);
  const coordinator = production(read(env)).split("impl V3Env for CoordinatorV3Env")[1];
  assert.match(functionBody(coordinator, "navigate"), /coordinator\.post\(move \|c\| \{\s*done\(\s*c\.dispatch_action\(Action::Navigate \{ tab, input \}\)/, "dispatch_action loads the page, dispatch_to_store doesn't");
});
