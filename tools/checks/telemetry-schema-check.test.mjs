import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { checkQuery, checkRepository, parseSchema } from "./telemetry-schema-check.mjs";

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
const manifest = read("crates/telemetry/schema.toml");
const schema = parseSchema(manifest);
const queries = "infra/queries.sql";

test("the schema names every property the ClickHouse queries read", () => {
  const { reads } = checkRepository();
  assert.ok(reads > 0);
  assert.equal(schema.get("app_freeze").get("signature"), "HashedBucket");
  assert.equal(schema.get("daily_active").has("$session_id"), false);
  assert.equal(schema.get("app_crashed").get("reason"), "SafeEnum");
  assert.equal(schema.get("$exception").get("$exception_list"), "Diagnostic");
});

test("the production p95 query has both the slot and metric in the key", () => {
  const query = "SELECT quantile(0.95)(toFloat64OrZero(properties['frame_main_frame_p95_ms'])) FROM telemetry.events WHERE event = 'perf_gpui'";
  assert.equal(checkQuery(schema, queries, query), 1);
  assert.throws(() => checkQuery(schema, queries, query.replace("main_frame", "main")), /queries\.sql:1 .*frame_main_p95_ms/);
  assert.throws(() => checkQuery(schema, queries, query.replace("perf_gpui", "perf_launch")), /frame_main_frame_p95_ms/);
  assert.throws(() => checkQuery(schema, queries, query.replace("frame_main_frame_p95_ms", "p95_ms")), /p95_ms/);
});

test("SQL, OTel, map helpers and template substitutions cannot silently read missing fields", () => {
  for (const access of [
    "LogAttributes [ 'bogus' ]", 'e.properties["bogus"]', "properties.bogus", "e.properties.bogus",
    "e.`properties`['bogus']", 'e."LogAttributes"[\'bogus\']', "properties.`bogus`",
    "mapContains(LogAttributes, 'bogus')", "arrayElementOrNull(e.properties, 'bogus')",
    "mapGetOrDefault(properties, 'bogus', 0)", "JSON_VALUE(properties, '$.bogus')",
    "JSONExtractString(properties, 'bogus')", "properties['${field}']", "LogAttributes[key]",
  ]) {
    assert.throws(() => checkQuery(schema, "infra/test.sql", `SELECT\n${access} FROM telemetry.events`), /infra\/test.sql:2/);
  }
  assert.equal(checkQuery(schema, queries, "SELECT JSON_VALUE(properties, '$.launch_ms'), e.properties.`launch_ms` WHERE e.event = 'perf_launch'"), 2);
  assert.equal(checkQuery(schema, queries, "const field = 'launch_ms'; SELECT properties['${field}'] WHERE event = 'perf_launch'"), 1);
  assert.throws(() => checkQuery(schema, queries, "SELECT LogAttributes['$session_id'] WHERE Event = 'daily_active'"), /session_id/);
  assert.equal(checkQuery(schema, "scripts/dev/symbols/job.mjs", read("scripts/dev/symbols/job.mjs")), 7);
});

test("identifier quotes and parentheses keep telemetry reads scoped to their event", () => {
  for (const filter of [
    "WHERE (Event = 'daily_active')",
    `PREWHERE "Event" = 'daily_active'`,
    "WHERE 1 AND e.`Event` IN ('daily_active')",
    `WHERE (("e"."Event" == 'daily_active'))`,
  ]) {
    const query = `SELECT e.LogAttributes['$session_id'] FROM telemetry.otel_logs e ${filter}`;
    assert.throws(() => checkQuery(schema, queries, query), /undeclared.*session_id/, filter);
    assert.equal(checkQuery(schema, queries, query.replace("$session_id", "weekly")), 1);
  }
  const mixed = `SELECT properties['launch_ms'] WHERE (event = 'daily_active' OR "event" = 'perf_launch')`;
  assert.equal(checkQuery(schema, queries, mixed), 1);
  assert.throws(() => checkQuery(schema, queries, mixed.replace("launch_ms", "crash_thread")), /crash_thread/);
  for (const filter of ["site OR (event = '$exception')", "(event = '$exception' OR site)"]) {
    assert.equal(checkQuery(schema, queries, `SELECT properties['outcome'] WHERE ${filter}`), 1);
  }
});

test("the manifest rejects duplicate properties, unit drift and unknown classes", () => {
  assert.throws(() => parseSchema('[app_freeze]\nSafeCount = ["foo", "foo"]'), /Duplicate property/);
  assert.throws(() => parseSchema('[app_freeze]\nSafeCount = ["freeze_ms"]'), /Check units/);
  assert.throws(() => parseSchema('[app_freeze]\nFreeText = ["url"]'), /Unknown privacy/);
});

test("phone and desktop crash schemas cannot substitute for one another", () => {
  for (const [event, field] of [["app_crashed", "reason"], ["$exception", "crash_thread"]]) {
    const query = `SELECT LogAttributes['${field}'] FROM telemetry.otel_logs WHERE Event = '${event}'`;
    assert.equal(checkQuery(schema, queries, query), 1);
    const other = event === "app_crashed" ? "$exception" : "app_crashed";
    assert.throws(() => checkQuery(schema, queries, query.replace(event, other)), /undeclared/);
  }
});
