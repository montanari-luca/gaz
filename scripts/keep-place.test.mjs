import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const asset = (name) => readFileSync(fileURLToPath(new URL(`../crates/ardia-app/assets/keep-place/${name}`, import.meta.url)), "utf8");
const read = asset("read.js");
const restore = asset("restore.js");

const LINE = "It was the best of times, it was the worst of times";

const pageShowing = ({ inForm = false, editable = false, holdsField = false, position = "static", designMode = "off", media = [] } = {}) => {
  const style = { position, display: "block" };
  const block = { parentElement: null, isContentEditable: editable, childNodes: [1], style, closest: () => (inForm ? {} : null), querySelector: () => (holdsField ? {} : null) };
  const text = { nodeType: 3, data: LINE, parentElement: block };
  block.contains = (node) => node === text;
  const document = {
    designMode,
    documentElement: { scrollHeight: 6000 },
    elementFromPoint: () => block,
    caretRangeFromPoint: () => ({ startContainer: text, startOffset: 9 }),
    createRange: () => ({
      setStart(node, at) {
        this.text = node.data.slice(at);
      },
      setEnd() {},
      toString() {
        return this.text;
      },
    }),
    querySelectorAll: () => media,
  };
  let answer = null;
  vm.runInNewContext(read, { document, scrollX: 0, scrollY: 640, innerWidth: 1200, innerHeight: 800, getComputedStyle: (el) => el.style, post: (_, value) => (answer = JSON.parse(value)) });
  return answer;
};

test("a place is the scroll, the page's height and the first whole words shown", () => {
  assert.deepEqual(pageShowing(), { x: 0, y: 640, h: 5200, s: LINE.slice(7) });
});

test("forms, fields, editable text and floating bars never give a line", () => {
  for (const hidden of [{ inForm: true }, { editable: true }, { holdsField: true }, { position: "sticky" }, { position: "fixed" }]) {
    assert.equal(pageShowing(hidden).s, "", JSON.stringify(hidden));
  }
  assert.equal("s" in pageShowing({ designMode: "on" }), false);
});

test("neither script reads a field's value, storage or cookies", () => {
  for (const source of [read, restore]) assert.doesNotMatch(source, /\.value\b|innerText|innerHTML|cookie|Storage|indexedDB|fetch|XMLHttp/);
});

test("the media time is the playing video's, and never a short clip's or a live stream's", () => {
  const video = (duration, currentTime, paused = true) => ({ duration, currentTime, paused });
  const time = (...media) => pageShowing({ media }).m;
  assert.equal(time(video(600, 95.7)), 95);
  assert.equal(time(video(900, 300), video(600, 95, false)), 95);
  for (const skipped of [video(20, 10), video(Infinity, 95), video(NaN, 0), video(600, 2), video(600, 598)]) assert.equal(time(skipped), undefined);
});

const restoring = ({ origin = "https://story.example", readyState = "complete", media = [], late = false, scrollY = 0, touchedByHand = false } = {}) => {
  const touched = [];
  const listeners = new Map();
  const document = {
    readyState,
    documentElement: { scrollHeight: 6000 },
    querySelectorAll: () => media,
    addEventListener: (type, run) => listeners.set(type, run),
    removeEventListener: (type) => listeners.delete(type),
  };
  class HTMLMediaElement {}
  let answer = null;
  const page = {
    document,
    HTMLMediaElement,
    location: { origin, pathname: "/chapter", search: "" },
    performance: { now: () => 0 },
    innerHeight: 800,
    scrollX: 0,
    scrollY,
    navigator: { userActivation: { hasBeenActive: touchedByHand } },
    addEventListener() {},
    removeEventListener() {},
    setTimeout() {},
    scrollTo: (to) => touched.push(to.top),
    post: (_, value) => (answer = value),
  };
  const place = { o: "https://story.example", y: 640, h: 5200, s: LINE, m: 95, ...(late && { l: true }) };
  vm.runInNewContext(`${restore.trimEnd()}(${JSON.stringify(place)});`, page);
  return { answer, touched, listeners, page, HTMLMediaElement };
};

test("another site, and a page still loading, are left alone", () => {
  for (const left of [{ origin: "https://login.example" }, { readyState: "loading" }]) {
    const { answer, touched, listeners } = restoring(left);
    assert.deepEqual([answer, touched, listeners.size], ["false", [], 0]);
  }
});

test("the same layout goes back to the exact pixel", () => {
  assert.deepEqual(restoring().touched, [640]);
});

test("a video takes its time once it's ready, without playing, and a later page's video doesn't", () => {
  const { listeners, page, HTMLMediaElement } = restoring();
  const video = Object.assign(new HTMLMediaElement(), { duration: 600, currentTime: 0, readyState: 1 });
  const advert = Object.assign(new HTMLMediaElement(), { duration: 20, currentTime: 0 });
  listeners.get("loadedmetadata")({ target: advert });
  assert.equal(advert.currentTime, 0);
  listeners.get("loadedmetadata")({ target: video });
  assert.equal(video.currentTime, 95);
  assert.equal(listeners.size, 0);
  const moved = restoring();
  moved.page.location.pathname = "/next";
  const next = Object.assign(new moved.HTMLMediaElement(), { duration: 600, currentTime: 0 });
  moved.listeners.get("loadedmetadata")({ target: next });
  assert.deepEqual([next.currentTime, moved.listeners.size, page.location.pathname], [0, 0, "/chapter"]);
});

test("a place that comes late never moves a page someone already scrolled or used", () => {
  assert.deepEqual(restoring({ late: true }).touched, [640]);
  for (const used of [{ scrollY: 300 }, { touchedByHand: true }]) {
    const { answer, touched, listeners } = restoring({ late: true, ...used });
    assert.deepEqual([answer, touched, listeners.size], ["true", [], 0]);
    assert.deepEqual(restoring(used).touched, [640], "a page that just loaded goes to its place");
  }
});
