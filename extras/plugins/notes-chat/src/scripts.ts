export const PICK = `function (wanted) {
  const menu = this.nodeType === 1 ? this.closest("select") : this.parentElement && this.parentElement.closest("select");
  if (!menu) return { menu: false };
  const clean = (text) => String(text).replace(/\\s+/g, " ").trim().toLowerCase();
  const all = [...menu.options];
  const names = all.slice(0, 80).map((option) => option.label);
  if (wanted === null) return { menu: true, names };
  const sure = all.find((option) => clean(option.label) === clean(wanted) || option.value === wanted);
  const near = all.filter((option) => clean(option.label).includes(clean(wanted)));
  const option = sure || (near.length === 1 ? near[0] : null);
  if (!option || option.disabled || menu.disabled) return { menu: true, names };
  menu.focus();
  option.selected = true;
  menu.dispatchEvent(new Event("input", { bubbles: true }));
  menu.dispatchEvent(new Event("change", { bubbles: true }));
  return { menu: true, picked: option.label };
}`;

export const LOOK_INSIDE = `function () {
  const element = this.nodeType === 1 ? this : this.parentElement;
  const box = element.getBoundingClientRect();
  const style = getComputedStyle(element);
  const names = ["display", "position", "color", "background-color", "background-image", "font-family", "font-size", "font-weight", "line-height", "text-align", "margin", "padding", "border", "border-radius", "box-shadow", "width", "height", "z-index", "opacity", "visibility", "overflow", "transform", "cursor", "flex", "grid-template-columns", "gap"];
  const path = [];
  for (let at = element; at && at.nodeType === 1 && path.length < 6; at = at.parentElement) {
    path.unshift(at.tagName.toLowerCase() + (at.id ? "#" + at.id : "") + [...at.classList].slice(0, 3).map((name) => "." + name).join(""));
  }
  return {
    path: path.join(" > "),
    box: [box.x, box.y, box.width, box.height].map(Math.round),
    styles: Object.fromEntries(names.map((name) => [name, style.getPropertyValue(name)]).filter(([, value]) => value && value !== "none" && value !== "normal" && value !== "auto")),
    html: element.outerHTML.slice(0, 20000),
  };
}`;

export const MARKS = `function (...rest) {
  const word = (value, yes, no, partly) => (value === "true" ? yes : value === "mixed" ? partly : value === "false" ? no : "");
  return [this, ...rest].map((element) => {
    if (!element || element.nodeType !== 1) return "";
    if (element.localName === "input" && /^(?:checkbox|radio)$/.test(element.type)) {
      return element.indeterminate && element.type === "checkbox" ? "partly checked" : element.checked ? "checked" : "not checked";
    }
    if (element.localName === "option") return element.selected && element.closest("select[multiple], select[size]") ? "selected" : "";
    const read = (name) => element.getAttribute(name);
    return word(read("aria-checked"), "checked", "not checked", "partly checked") || word(read("aria-pressed"), "pressed", "not pressed", "partly pressed") || word(read("aria-selected"), "selected", "", "");
  });
}`;

export const FIND = `function (wanted) {
  const clean = (text) => String(text || "").replace(/\\s+/g, " ").trim();
  const words = clean(wanted).toLowerCase();
  const found = [];
  let left = 300000;
  const search = (root) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT);
    for (let element = walker.nextNode(); element && left-- > 0 && found.length < 200; element = walker.nextNode()) {
      if (element.shadowRoot) search(element.shadowRoot);
      if (/^(?:script|style|noscript|template)$/.test(element.localName)) continue;
      const own = [...element.childNodes].filter((node) => node.nodeType === 3).map((node) => node.data).join(" ");
      const names = ["aria-label", "placeholder", "alt", "title"].map((name) => element.getAttribute(name));
      const text = [own, ...names].map(clean).find((each) => each.toLowerCase().includes(words));
      if (text && element.getClientRects().length) found.push({ element, text });
    }
  };
  search(document);
  if (found.length === 0) return { total: 0, spots: [] };
  found[0].element.scrollIntoView({ block: "center", behavior: "instant" });
  const spots = [];
  for (const { element, text } of found) {
    const box = element.getBoundingClientRect();
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    if (x > 0 && y > 0 && x < innerWidth && y < innerHeight && spots.length < 12) spots.push({ tag: element.localName, text: text.slice(0, 200), x, y });
  }
  return { total: found.length, spots };
}`;

const RUNS = `(globalThis[Symbol.for("gaz.chat")] ??= { begun: 0, stopped: 0 })`;
const GUARD = `const { setTimeout, setInterval, requestAnimationFrame, fetch } = ((world) => {
  const runs = ${RUNS};
  const mine = ++runs.begun;
  const live = () => mine > runs.stopped;
  const never = () => new Promise(() => {});
  const later = (name) => (work, ...rest) => world[name](typeof work === "function" ? (...given) => { if (live()) work(...given); } : work, ...rest);
  return {
    setTimeout: later("setTimeout"),
    setInterval: later("setInterval"),
    requestAnimationFrame: later("requestAnimationFrame"),
    fetch: (...given) => (live() ? world.fetch(...given).then((answer) => (live() ? answer : never())) : never()),
  };
})(globalThis);`;

export const HALT = `void ((runs) => { runs.stopped = runs.begun; })(${RUNS})`;
export const FILLED = `[...document.querySelectorAll("input[type=password]")].some((field) => field.value || field.matches(":autofill"))`;

export const stoppable = (code: string, returns: boolean): string =>
  returns ? `(async () => {\n${GUARD}\nreturn await (async () => {\n${code}\n})();\n})()` : `{\n${GUARD}\n{\n${code}\n}\n}`;
