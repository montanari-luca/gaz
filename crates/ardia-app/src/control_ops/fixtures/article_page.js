const VOID = new Set(["br", "hr", "img", "source", "input"]);
const matching = (selector) => {
  const names = selector.split(",").map((part) => part.trim().toUpperCase());
  return (el) => names.includes("*") || names.includes(el.tagName);
};
class Text {
  constructor(value) {
    this.nodeType = 3;
    this.nodeValue = value;
    this.textContent = value;
  }
}
class Element {
  constructor(tag, attributes) {
    this.nodeType = 1;
    this.tagName = tag.toUpperCase();
    this.attributes = attributes;
    this.childNodes = [];
    this.ownerDocument = { createElement: (name) => new Element(name, {}) };
  }
  get textContent() {
    return this.childNodes.map((node) => node.textContent).join("");
  }
  getAttribute(name) {
    return this.attributes[name] ?? null;
  }
  append(...nodes) {
    this.childNodes.push(...nodes);
  }
  querySelectorAll(selector) {
    const fits = matching(selector);
    return this.childNodes.filter((node) => node.nodeType === 1).flatMap((el) => [...(fits(el) ? [el] : []), ...el.querySelectorAll(selector)]);
  }
  querySelector(selector) {
    return this.querySelectorAll(selector)[0] || null;
  }
}
const decoded = (text) => text.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&");
const parse = (html) => {
  const root = new Element("div", {});
  const open = [root];
  for (const token of html.match(/<[^>]+>|[^<]+/g) || []) {
    const top = open[open.length - 1];
    if (!token.startsWith("<")) top.append(new Text(decoded(token)));
    else if (token.startsWith("</")) open.pop();
    else {
      const tag = token.match(/^<([\w-]+)/)[1];
      const attributes = {};
      for (const [, name, value] of token.matchAll(/([\w-]+)="([^"]*)"/g)) attributes[name] = decoded(value);
      const el = new Element(tag, attributes);
      top.append(el);
      if (!VOID.has(tag)) open.push(el);
    }
  }
  return root;
};
const page = JSON.parse(process.argv[1]);
globalThis.document = {
  title: page.pageTitle || "",
  baseURI: page.url,
  location: { href: page.url },
  documentElement: { lang: page.lang || "", dir: page.dir || "" },
  body: { innerText: page.text || "" },
  images: page.images || [],
};
const reader = {
  extract: () => (page.html === undefined ? null : { title: page.title, byline: page.byline, lang: page.lang, dir: page.dir, textContent: parse(page.html).textContent, content: parse(page.html) }),
  tidy() {},
};
console.log(JSON.stringify(ARTICLE_SCRIPT(reader, null, page.limit || 200000)));
