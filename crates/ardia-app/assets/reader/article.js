(reader, Readability, limit) => {
  const BLOCKS = new Set("ADDRESS ARTICLE ASIDE BLOCKQUOTE BODY CENTER DD DETAILS DIV DL DT FIELDSET FIGCAPTION FIGURE FOOTER FORM H1 H2 H3 H4 H5 H6 HEADER HR LI MAIN MENU NAV OL P PRE SECTION SUMMARY TABLE UL".split(" "));
  const SKIPPED = new Set("SCRIPT STYLE NOSCRIPT TEMPLATE SVG CANVAS OBJECT EMBED AUDIO BUTTON INPUT SELECT TEXTAREA LINK META".split(" "));
  const MAX_DEPTH = 300;
  const MAX_LIST_DEPTH = 4;
  const MAX_QUOTE_DEPTH = 4;
  const SMALL_PICTURE = 48;
  const NOTE = /^\[\s*[\w*†‡]{1,4}\s*\]$/;
  const flat = (text) => (text || "").replace(/\s+/g, " ");
  const bytes = (text) => new TextEncoder().encode(text).length;
  const escaped = (text) => text.replace(/[\\`*_[\]#]/g, "\\$&");
  const opened = (text) => text.replace(/^(\d{1,9})([.)])/, "$1\\$2").replace(/^[>+\-!]/, "\\$&").replace(/^~/, "\u200b~");
  const web = (raw) => {
    try {
      const url = new URL(raw, document.baseURI);
      if (url.protocol !== "http:" && url.protocol !== "https:") return "";
      if (url.username || url.password) return "";
      const text = url.href.replace(/[()<>"\\\s]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0"));
      return text.length <= 2048 ? text : "";
    } catch (e) {
      return "";
    }
  };
  const here = web(document.location.href).split("#")[0];
  const target = (el) => {
    const url = web(el.getAttribute("href") || "");
    return url && !(url.includes("#") && url.split("#")[0] === here) ? url : "";
  };
  const live = new Map();
  for (const img of Array.from(document.images || [])) {
    if (img.currentSrc && img.naturalWidth > 0) live.set(img.currentSrc, img);
  }
  const picture = (el) => {
    const raw = el.getAttribute("src") || "";
    const shown = live.get(raw);
    const plain = shown && /\.avif($|\?)/i.test(raw) && !/\.avif($|\?)/i.test(shown.src) ? shown.src : raw;
    const src = web(plain);
    if (!src) return null;
    const width = Math.round((shown && shown.naturalWidth) || Number(el.getAttribute("width")) || 0);
    const height = Math.round((shown && shown.naturalHeight) || Number(el.getAttribute("height")) || 0);
    const sized = width > 0 && height > 0 && width < 100000 && height < 100000;
    const alt = flat(el.getAttribute("alt")).trim().slice(0, 300);
    return { alt, small: sized && width <= SMALL_PICTURE && height <= SMALL_PICTURE, line: "![" + escaped(alt) + "](" + src + (sized ? " =" + width + "x" + height : "") + ")" };
  };
  const styled = (run, last) => {
    const lead = run.text.match(/^ */)[0];
    const tail = run.text.length > lead.length ? run.text.match(/ *$/)[0] : "";
    const core = run.text.slice(lead.length, run.text.length - tail.length);
    if (!core) return lead;
    const before = lead ? " " : last;
    const code = run.code && !core.includes("`") && !(run.url && /[[\]]/.test(core));
    const dress = (text) => {
      if (code) return "`" + text + "`";
      let out = escaped(text);
      if (run.italic && !text.includes("*") && before !== "*") out = "*" + out + "*";
      if (run.bold && (before !== "_" || !out.startsWith("*"))) out = before === "_" ? "**" + out + "**" : "__" + out + "__";
      return out;
    };
    if (!run.url) return lead + dress(core) + tail;
    const parts = core.split(/([[\]])/).filter(Boolean);
    return lead + parts.map((part) => (/^[[\]]$/.test(part) ? "\\" + part : part.trim() ? "[" + dress(part) + "](" + run.url + ")" : part)).join("") + tail;
  };
  const line = (runs) => {
    const joined = [];
    for (const run of runs) {
      const last = joined[joined.length - 1];
      let text = run.text;
      if (text.startsWith(" ") && (!last || last.text.endsWith(" "))) text = text.slice(1);
      if (!text) continue;
      if (last && last.bold === run.bold && last.italic === run.italic && last.code === run.code && last.url === run.url) last.text += text;
      else joined.push(Object.assign({}, run, { text }));
    }
    let out = "";
    for (const run of joined) {
      const plain = !run.bold && !run.italic && !run.code && !run.url;
      const last = /\\.$/.test(out) ? "" : out.slice(-1);
      out += plain ? escaped(run.text) : styled(run, last);
    }
    return out.trim();
  };
  const inline = (node, look, runs, later, depth) => {
    if (node.nodeType === 3) {
      runs.push(Object.assign({}, look, { text: flat(node.nodeValue) }));
      return;
    }
    if (node.nodeType !== 1 || depth > MAX_DEPTH) return;
    const tag = node.tagName.toUpperCase();
    if (SKIPPED.has(tag)) return;
    if (tag === "BR" || tag === "WBR") {
      if (tag === "BR") runs.push(Object.assign({}, look, { text: " " }));
      return;
    }
    if (tag === "IMG") {
      const found = picture(node);
      if (found && found.small) runs.push(Object.assign({}, look, { text: found.alt }));
      else if (found) later.push(found.line);
      return;
    }
    if (tag === "VIDEO" || tag === "IFRAME") {
      const frame = framed(node);
      if (frame) later.push(frame);
      return;
    }
    if (tag === "SUP" && NOTE.test(node.textContent.trim())) return;
    const next = Object.assign({}, look);
    if (tag === "B" || tag === "STRONG" || tag === "TH" || tag === "DT" || tag === "SUMMARY") next.bold = true;
    if (tag === "I" || tag === "EM" || tag === "CITE" || tag === "DFN" || tag === "VAR") next.italic = true;
    if (tag === "CODE" || tag === "KBD" || tag === "SAMP" || tag === "TT") next.code = true;
    if (tag === "A") next.url = target(node) || look.url;
    const spaced = BLOCKS.has(tag);
    if (spaced) runs.push(Object.assign({}, look, { text: " " }));
    for (const child of Array.from(node.childNodes)) inline(child, next, runs, later, depth + 1);
    if (spaced) runs.push(Object.assign({}, look, { text: " " }));
  };
  const framed = (el) => {
    const inner = el.tagName.toUpperCase() === "VIDEO" ? el.querySelector("source") : null;
    let src = web(el.getAttribute("src") || (inner && inner.getAttribute("src")) || "");
    if (!src) return "";
    const tube = src.match(/^https:\/\/www\.youtube(?:-nocookie)?\.com\/embed\/([\w-]{6,20})/);
    if (tube) src = "https://www.youtube.com/watch?v=" + tube[1];
    return "[▶ " + escaped(new URL(src).host) + "](" + src + ")";
  };
  const plainLook = { bold: false, italic: false, code: false, url: "" };
  const listLines = (el, depth, lines, later) => {
    const ordered = el.tagName.toUpperCase() === "OL";
    let number = Number.parseInt(el.getAttribute("start") || "1", 10);
    if (!(number >= 0 && number < 1e8)) number = 1;
    for (const item of Array.from(el.childNodes)) {
      if (item.nodeType !== 1) continue;
      const tag = item.tagName.toUpperCase();
      if (tag === "UL" || tag === "OL") {
        listLines(item, Math.min(depth + 1, MAX_LIST_DEPTH), lines, later);
        continue;
      }
      const runs = [];
      const nested = [];
      const gather = (node, look, level) => {
        for (const child of Array.from(node.childNodes)) {
          const name = child.nodeType === 1 ? child.tagName.toUpperCase() : "";
          if (name === "UL" || name === "OL") nested.push(child);
          else if (name && level < MAX_DEPTH && BLOCKS.has(name) && child.querySelector("ul, ol")) gather(child, look, level + 1);
          else inline(child, look, runs, later, level + 1);
        }
      };
      gather(item, plainLook, 0);
      const text = line(runs);
      if (text) {
        lines.push("  ".repeat(depth) + (ordered ? number + ". " : "- ") + opened(text));
        number += 1;
      }
      for (const list of nested) listLines(list, Math.min(depth + 1, MAX_LIST_DEPTH), lines, later);
    }
  };
  const blocksOf = (root, quotes, level, out) => {
    let runs = [];
    let later = [];
    const flush = () => {
      const text = line(runs);
      if (text) out.push(opened(text));
      out.push(...later);
      runs = [];
      later = [];
    };
    for (const node of Array.from(root.childNodes)) {
      const tag = node.nodeType === 1 ? node.tagName.toUpperCase() : "";
      if (tag === "BR") {
        flush();
        continue;
      }
      const holds = tag && !BLOCKS.has(tag) && !SKIPPED.has(tag) && Array.from(node.querySelectorAll("*")).some((el) => BLOCKS.has(el.tagName.toUpperCase()));
      if (!tag || (!BLOCKS.has(tag) && !holds)) {
        inline(node, plainLook, runs, later, level);
        continue;
      }
      flush();
      if (level > MAX_DEPTH) {
        runs.push(Object.assign({}, plainLook, { text: flat(node.textContent) }));
        flush();
      } else if (/^H[1-6]$/.test(tag)) {
        for (const child of Array.from(node.childNodes)) inline(child, plainLook, runs, later, level);
        const text = line(runs);
        if (text) out.push((tag <= "H2" ? "## " : "### ") + text);
        runs = [];
        flush();
      } else if (tag === "HR") {
        out.push("---");
      } else if (tag === "PRE") {
        const text = node.textContent.replace(/\r\n?/g, "\n").replace(/^\n+|\s+$/g, "");
        const longest = Math.max(2, ...(text.match(/`+/g) || []).map((run) => run.length));
        if (text) out.push("`".repeat(longest + 1) + "\n" + text + "\n" + "`".repeat(longest + 1));
      } else if (tag === "UL" || tag === "OL" || tag === "MENU") {
        const lines = [];
        listLines(node, 0, lines, later);
        if (lines.length) out.push(lines.join("\n"));
        flush();
      } else if (tag === "BLOCKQUOTE" && quotes < MAX_QUOTE_DEPTH) {
        const inner = [];
        blocksOf(node, quotes + 1, level + 1, inner);
        if (inner.length) out.push(inner.join("\n\n").replace(/^/gm, "> "));
      } else if (tag === "TABLE") {
        for (const row of Array.from(node.querySelectorAll("tr"))) {
          const cells = Array.from(row.childNodes)
            .filter((cell) => cell.nodeType === 1)
            .map((cell) => {
              const own = [];
              inline(cell, plainLook, own, later, level);
              return line(own);
            })
            .filter(Boolean);
          if (cells.length) out.push(opened(cells.join(" · ")));
        }
        flush();
      } else if (tag === "FIGCAPTION") {
        for (const child of Array.from(node.childNodes)) inline(child, Object.assign({}, plainLook, { italic: true }), runs, later, level);
        flush();
      } else if (tag === "DT" || tag === "SUMMARY") {
        inline(node, plainLook, runs, later, level);
        flush();
      } else {
        blocksOf(node, quotes, level + 1, out);
      }
    }
    flush();
  };
  const within = (blocks) => {
    let used = 0;
    let truncated = false;
    const kept = [];
    for (const block of blocks) {
      const size = bytes(block) + 2;
      if (used + size > limit) {
        truncated = true;
        if (size > limit) continue;
        break;
      }
      used += size;
      kept.push(block);
    }
    return { markdown: kept.join("\n\n"), truncated };
  };
  const minutes = (text) => Math.max(1, Math.round((text || "").trim().split(/\s+/).length / 230));
  const article = reader.extract(Readability);
  if (article) {
    const title = flat(article.title || document.title).trim();
    const byline = flat(article.byline).trim();
    const body = article.content.ownerDocument.createElement("div");
    body.append(article.content);
    reader.tidy(body, title, byline);
    const blocks = [];
    blocksOf(body, 0, 0, blocks);
    if (blocks.length) return Object.assign(within(blocks), { article: true, title: title.slice(0, 500), byline: byline.slice(0, 200), minutes: minutes(article.textContent), lang: flat(article.lang).slice(0, 35), dir: article.dir === "rtl" ? "rtl" : "ltr" });
  }
  const text = (document.body && document.body.innerText) || "";
  const lines = text.slice(0, limit).split(/\n+/).map((part) => flat(part).trim()).filter(Boolean);
  const root = document.documentElement;
  return Object.assign(within(lines.map((part) => opened(escaped(part)))), { article: false, title: flat(document.title).trim().slice(0, 500), byline: "", minutes: minutes(text), lang: flat(root && root.lang).slice(0, 35), dir: root && root.dir === "rtl" ? "rtl" : "ltr" });
}
