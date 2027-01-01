import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const TABS_RS = "crates/sync/src/adapters/tabs.rs";

function checkDeviceTabsValue(source) {
  const body = functionBody(production(source), "listed_tabs");
  assert.ok(body, `${TABS_RS} must define listed_tabs`);
  assert.doesNotMatch(
    body,
    /&&\s*!\s*\w+\.page\.is_asleep\(\)/,
    "listed_tabs must not filter out all sleeping tabs",
  );
  assert.match(
    body,
    /!\(\s*(\w+)\.page\.is_asleep\(\)\s*&&\s*state\.in_pinned_container\(\s*\1\.id\.as_str\(\)\s*\)\s*\)/,
    "listed_tabs must exclude sleeping tabs only when inside a pinned container",
  );
  assert.match(
    body,
    /\.sort_by_key\(\s*\|(\w+)\|\s*\(\s*\1\.page\.is_asleep\(\)\s*,\s*[^)]*Reverse\(\s*\1\.last_active_at\s*\)\s*\)\s*\)/,
    "listed_tabs must sort awake tabs before sleeping tabs, then by Reverse(last_active_at)",
  );
  assert.match(
    body,
    /\.take\(\s*MAX_DEVICE_TABS\s*\)/,
    "listed_tabs must keep the MAX_DEVICE_TABS cap",
  );
}

test("device_tabs_value keeps ordinary sleeping tabs and sorts awake tabs first (#20579)", () => {
  checkDeviceTabsValue(read(TABS_RS));
});

test("the device tabs invariant catches sleeping-tab exclusion, pinned leakage, sort order, and cap regressions", () => {
  const source = read(TABS_RS);
  const pinnedGuard = "!(t.page.is_asleep() && state.in_pinned_container(t.id.as_str()))";
  const sortLine = "open.sort_by_key(|t| (t.page.is_asleep(), std::cmp::Reverse(t.last_active_at)));";
  const mutations = [
    [pinnedGuard, "!t.page.is_asleep()"],
    [`&& ${pinnedGuard}`, ""],
    [sortLine, "open.sort_by_key(|t| std::cmp::Reverse(t.last_active_at));"],
    [
      "(t.page.is_asleep(), std::cmp::Reverse(t.last_active_at))",
      "(std::cmp::Reverse(t.last_active_at), t.page.is_asleep())",
    ],
    [".take(MAX_DEVICE_TABS)", ""],
  ];
  for (const [from, to] of mutations) {
    const mutated = source.replace(from, to);
    assert.notEqual(mutated, source, `mutation target missing: ${from}`);
    assert.throws(() => checkDeviceTabsValue(mutated), assert.AssertionError);
  }
});
