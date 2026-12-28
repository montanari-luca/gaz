import { test } from "node:test";
import assert from "node:assert/strict";

import type { Row } from "../src/rows.ts";

const { changes, heldKeys, lineFor, listed, markable, pieces, placeFor, pointsIn, pressesIn, seenIn } = await import("../src/rows.ts");

test("what a model gives as a place is an address, a path on the page, or a search", () => {
  const page = "https://shop.example/tea/green/?size=2#top";
  const url = (typed: string, from = page) => (placeFor(typed, from) as { url?: string }).url;
  assert.equal(url("https://a.example/x?y#z"), "https://a.example/x?y#z");
  assert.equal(url("tea.example/menu"), "https://tea.example/menu");
  assert.equal(url("localhost:3000/a"), "http://localhost:3000/a");
  assert.equal(url("127.0.0.1:8080"), "http://127.0.0.1:8080");
  assert.equal(url("/about"), "https://shop.example/about");
  assert.equal(url("?size=3"), "https://shop.example/tea/green/?size=3");
  assert.equal(url("#reviews"), "https://shop.example/tea/green/?size=2#reviews");
  assert.equal(url("./oolong"), "https://shop.example/tea/green/oolong");
  assert.equal(url("../black"), "https://shop.example/tea/black");
  assert.equal(url("../../../../x"), "https://shop.example/x");
  assert.equal(url("//cdn.example/a"), "https://cdn.example/a");
  assert.equal(url("/about", "https://shop.example"), "https://shop.example/about");
  assert.deepEqual(placeFor("/about"), { words: "/about" });
  for (const words of ["green tea", "what is tea.", "/ or \\ in paths", "3.5"]) assert.deepEqual(placeFor(words, page), { words });
  for (const bad of ["file:///etc/passwd", "javascript:alert(1)", " JavaScript:alert(1)", "data:text/html,x", "gaz://settings", "ardia://plugin", "chrome://flags", "view-source:https://a.example", "about:blank", "ftp://a.example", ""]) {
    assert.ok("problem" in placeFor(bad, page), bad);
  }
});

test("keys are read the way models write them", () => {
  assert.deepEqual(pressesIn("Tab Tab Enter", true), [
    { key: "Tab", modifiers: 0 },
    { key: "Tab", modifiers: 0 },
    { key: "Enter", modifiers: 0 },
  ]);
  assert.deepEqual(pressesIn("Mod+a", true), [{ key: "a", code: "KeyA", modifiers: 4 }]);
  assert.deepEqual(pressesIn("Mod+a", false), [{ key: "a", code: "KeyA", modifiers: 2 }]);
  assert.deepEqual(pressesIn("shift+cmd+Z", true), [{ key: "Z", code: "KeyZ", modifiers: 12 }]);
  assert.deepEqual(pressesIn("Ctrl++ + esc F5 space", true), [
    { key: "+", modifiers: 2 },
    { key: "+", modifiers: 0 },
    { key: "Escape", modifiers: 0 },
    { key: "F5", modifiers: 0 },
    { key: " ", modifiers: 0 },
  ]);
  assert.equal(pressesIn("Tab Banana", true), "Banana");
  assert.equal(pressesIn("hyper+a", true), "hyper+a");
  assert.equal(heldKeys("Shift, Alt", true), 9);
  assert.equal(heldKeys("Shift+Moon", true), null);
});

test("only what changed on a page is told", () => {
  const rows: Row[] = [
    { ref: "e1", role: "heading", name: "Shop" },
    { ref: "e2", role: "text", name: "0" },
    { ref: "e3", role: "generic" },
  ];
  const before = seenIn(rows);
  assert.equal(changes(before, rows, 1000), "");
  const after: Row[] = [rows[0], { ref: "e4", role: "text", name: "1" }, { ref: "e5", role: "checkbox", name: "Gift", checked: "checked" }];
  assert.equal(changes(before, after, 1000), '+ e4 text "1"\n+ e5 checkbox "Gift" checked\n- e2 text "0"');
  const many: Row[] = Array.from({ length: 50 }, (_, at) => ({ ref: `e${at + 10}`, role: "text", name: `Row ${at}` }));
  assert.match(changes(new Map(), many, 200), /and \d+ more changes\. Use read_page/);
});

test("rows say what matters and never a hidden value", () => {
  const secret: Row = { ref: "e1", role: "textbox", name: "Password", value: "hunter2", redacted: true, depth: 4 };
  assert.equal(lineFor(secret, 1, false, 4), 'e1 textbox "Password" (value hidden)');
  const covered: Row = { ref: "e2", role: "button", name: "Buy", disabled: true, focused: true, occludedBy: "e9", box: [2, 4, 6, 8], depth: 5 };
  assert.equal(lineFor(covered, 0.5, true, 4), ' e2 button "Buy" disabled [focused] [covered by e9] [1,2,3,4]');
  assert.equal(listed(["a", "b", "c"], 1, 3, (next) => `next ${next}`), "b\nnext 2");
});

test("ticked states are read for what is on screen first", () => {
  const rows: Row[] = [
    { ref: "e1", role: "button", node: 1, offscreen: true },
    { ref: "e2", role: "button", node: 2 },
    { ref: "e3", role: "checkbox", node: 3, offscreen: true },
    { ref: "e4", role: "checkbox" },
    { ref: "e5", role: "link", node: 5 },
    { ref: "e6", role: "radio", node: 6, checked: true },
    { ref: "e7", role: "checkbox", node: 7 },
  ];
  assert.deepEqual(markable(rows).map((row) => row.ref), ["e7", "e2", "e3", "e1"]);
  const many: Row[] = Array.from({ length: 900 }, (_, at) => ({ ref: `e${at}`, role: "checkbox", node: at + 1, offscreen: at !== 700 }));
  assert.equal(markable(many).length, 150);
  assert.equal(markable(many)[0].ref, "e700");
});

test("a state that only just became readable isn't told as a change", () => {
  const row = (checked?: string, more: Partial<Row> = {}): Row => ({ ref: "e1", role: "checkbox", name: "Gift checked", checked, ...more });
  const told = (was: Row, now: Row) => changes(seenIn([was]), [now], 1000);
  assert.equal(told(row(), row("not checked")), "");
  assert.equal(told(row("checked"), row()), "");
  assert.match(told(row("not checked"), row("checked")), /^~ e1 .* checked \(was: .* not checked\)$/);
  assert.equal(told(row(undefined, { disabled: true }), row("pressed", { disabled: true })), "");
  assert.match(told(row(undefined, { disabled: true }), row("pressed")), /^~ /);
  assert.match(told({ ref: "e1", role: "text", name: "Not" }, { ref: "e1", role: "text", name: "Not checked" }), /^~ /);
});

test("long text is cut between letters, by bytes", () => {
  const text = "é🙂a".repeat(10);
  const cut = pieces(text, 9);
  assert.equal(cut.join(""), text);
  assert.ok(cut.every((piece) => new TextEncoder().encode(piece).length <= 9));
  assert.deepEqual(pieces("", 9), [""]);
  assert.deepEqual(pointsIn("10,20 30.5, 40; -1,2"), [{ x: 10, y: 20 }, { x: 30.5, y: 40 }, { x: -1, y: 2 }]);
});
