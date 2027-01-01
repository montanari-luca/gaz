((place) => {
  if (location.origin !== place.o || document.readyState === "loading") return post("result", "false");
  if (place.l && (scrollY > 4 || navigator.userActivation?.hasBeenActive)) return post("result", "true");
  const root = document.scrollingElement || document.documentElement;
  const page = location.pathname + location.search;
  const samePage = () => location.pathname + location.search === page;
  const packed = (text) => text.replace(/\s+/g, "");
  const started = performance.now();
  const hands = ["wheel", "touchstart", "pointerdown", "keydown"];
  let taken = false;
  const take = () => {
    taken = true;
    for (const type of hands) removeEventListener(type, take, true);
  };
  const room = () => Math.max(0, root.scrollHeight - innerHeight);
  const share = () => (place.h > 0 ? Math.min(1, place.y / place.h) * room() : 0);
  const offsetOf = (data, count) => {
    let at = 0;
    for (let left = count; at < data.length; at += 1) {
      if (/\s/.test(data[at])) continue;
      if (left === 0) break;
      left -= 1;
    }
    return at;
  };
  const lineIn = (nodes, text, wanted) => {
    let best = null;
    let node = 0;
    let tries = 0;
    for (let at = text.indexOf(wanted); at >= 0 && tries < 50; at = text.indexOf(wanted, at + 1)) {
      tries += 1;
      while (node + 1 < nodes.length && nodes[node + 1].start <= at) node += 1;
      const start = offsetOf(nodes[node].node.data, at - nodes[node].start);
      const range = document.createRange();
      range.setStart(nodes[node].node, start);
      range.setEnd(nodes[node].node, Math.min(start + 1, nodes[node].node.data.length));
      const box = range.getBoundingClientRect();
      if (box.height === 0) continue;
      const away = Math.abs(box.top + scrollY - share());
      if (!best || away < best.away) best = { range, away };
    }
    return best?.range;
  };
  const find = () => {
    const wanted = packed(place.s || "");
    if (wanted.length < 12 || !document.body) return null;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, (node) =>
      /^(script|style|noscript|template|textarea|select)$/i.test(node.parentElement?.tagName || "")
        ? NodeFilter.FILTER_REJECT
        : NodeFilter.FILTER_ACCEPT,
    );
    const nodes = [];
    let text = "";
    while (walker.nextNode() && text.length < 2000000) {
      const piece = packed(walker.currentNode.data);
      if (!piece) continue;
      nodes.push({ node: walker.currentNode, start: text.length });
      text += piece;
    }
    return lineIn(nodes, text, wanted) || lineIn(nodes, text, wanted.slice(0, 40)) || null;
  };
  let line = null;
  const goTo = (to) => {
    const top = Math.round(Math.min(Math.max(0, to), room()));
    if (Math.abs(scrollY - top) > 4) scrollTo({ left: scrollX, top, behavior: "instant" });
  };
  const known = () => {
    if (place.h > 0 && Math.abs(room() - place.h) <= 2) return place.y;
    if (!line?.startContainer.isConnected) line = find();
    return line ? line.getBoundingClientRect().top + scrollY - innerHeight * 0.12 : null;
  };
  const settle = () => {
    if (taken || !samePage()) return;
    const passed = performance.now() - started;
    const to = known();
    if (to !== null) goTo(to);
    else if (passed >= 2500) goTo(share());
    if (passed >= (to === null ? 2500 : 10000)) return take();
    setTimeout(settle, 250);
  };
  if (place.y > 0) {
    for (const type of hands) addEventListener(type, take, { capture: true, passive: true });
    settle();
  }
  const seek = (media) => {
    if (!(media.duration > place.m + 5) || media.currentTime > 3) return false;
    media.currentTime = place.m;
    return true;
  };
  const wait = (event) => {
    if (samePage() && !(event.target instanceof HTMLMediaElement && seek(event.target))) return;
    document.removeEventListener("loadedmetadata", wait, true);
  };
  if (place.m > 0 && ![...document.querySelectorAll("video, audio")].some((m) => m.readyState > 0 && seek(m))) {
    document.addEventListener("loadedmetadata", wait, true);
  }
  post("result", "true");
})
