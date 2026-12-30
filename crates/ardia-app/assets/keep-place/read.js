(() => {
  const root = document.scrollingElement || document.documentElement;
  const place = { x: scrollX, y: scrollY, h: Math.max(0, root.scrollHeight - innerHeight) };
  const forms =
    'form, input, textarea, select, option, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="searchbox"], [role="combobox"]';
  const floats = (element) => {
    for (let at = element; at && at !== root; at = at.parentElement) {
      if (/^(fixed|sticky)$/.test(getComputedStyle(at).position)) return true;
    }
    return false;
  };
  const blockOf = (node) => {
    let at = node.parentElement;
    while (at && getComputedStyle(at).display.startsWith("inline")) at = at.parentElement;
    return at;
  };
  const lineAt = (x, y) => {
    const hit = document.elementFromPoint(x, y);
    if (!hit || hit.closest(forms) || hit.isContentEditable || floats(hit)) return "";
    const caret = document.caretRangeFromPoint?.(x, y);
    const node = caret?.startContainer;
    if (node?.nodeType !== 3 || !hit.contains(node)) return "";
    const block = blockOf(node);
    if (!block || block.closest(forms) || block.isContentEditable || block.querySelector(forms)) return "";
    let start = Math.min(caret.startOffset, node.data.length);
    while (start > 0 && !/\s/.test(node.data[start - 1])) start -= 1;
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(block, block.childNodes.length);
    return range.toString().replace(/\s+/g, " ").trim().slice(0, 120);
  };
  const line = () => {
    for (let y = 8; y < innerHeight * 0.6; y += 16) {
      for (const part of [0.5, 0.3, 0.15]) {
        const text = lineAt(innerWidth * part, y);
        if (text.length >= 24) return text;
      }
    }
    return "";
  };
  if (scrollY > 0 && document.designMode !== "on") place.s = line();
  const media = [...document.querySelectorAll("video, audio")]
    .filter((m) => Number.isFinite(m.duration) && m.duration > 60 && m.currentTime > 5 && m.currentTime < m.duration - 5)
    .sort((a, b) => Number(a.paused) - Number(b.paused) || b.duration - a.duration)[0];
  if (media) place.m = Math.floor(media.currentTime);
  post("result", JSON.stringify(place));
})();
