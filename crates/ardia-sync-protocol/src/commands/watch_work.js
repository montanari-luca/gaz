(changed) => {
  if (globalThis.__ardiaWork) return globalThis.__ardiaWork;
  const FIELDS = "input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=image]):not([type=reset]), textarea, select";
  const EDITORS = '[contenteditable]:not([contenteditable="false" i])';
  const CONTENT = "img, picture, video, audio, canvas, svg, object, embed, iframe, table, input, textarea, select";
  const id = Math.random().toString(36).slice(2);
  const known = new WeakSet();
  const behindClosed = new WeakSet();
  let touched = [];
  let isWatching = false;
  const isField = (at) => at.matches("input, textarea, select");
  const editorOf = (at) => {
    if (!at.isContentEditable) return null;
    let top = at;
    while (top.parentElement && top.parentElement.isContentEditable) top = top.parentElement;
    return top === top.ownerDocument.documentElement ? top.ownerDocument.body || top : top;
  };
  const note = (e) => {
    const at = e.isTrusted && (e.composedPath()[0] || e.target);
    if (!at || at.nodeType !== Node.ELEMENT_NODE) return;
    let one = isField(at) ? at : editorOf(at);
    if (!one) {
      if (e.type === "paste" || e.type === "drop") return;
      behindClosed.add(at);
      one = at;
    }
    if (known.has(one)) return;
    known.add(one);
    touched = touched.filter((ref) => ref.deref());
    touched.push(new WeakRef(one));
  };
  const post = (kind) => {
    try {
      window.webkit.messageHandlers.ardiaWork.postMessage({ [kind]: id });
    } catch (error) {}
  };
  const here = () => post("here");
  const gone = () => post("gone");
  const isBlank = (text) => !/[^\s\u200b-\u200d\u2060\ufeff]/.test(text);
  const holdsWork = (at) => {
    if (!at || !at.isConnected) return false;
    if (isField(at)) return ["password", "checkbox", "radio"].includes(at.type) || at.value !== "";
    if (at.isContentEditable) return !isBlank(at.textContent) || !!at.querySelector(CONTENT);
    return behindClosed.has(at);
  };
  const hears = () => {
    let heard = false;
    const ear = new EventTarget();
    ear.addEventListener("ask", () => (heard = true));
    ear.dispatchEvent(new Event("ask"));
    return heard;
  };
  const rootsIn = (page) => {
    const roots = [page];
    for (const root of roots) {
      for (const at of root.querySelectorAll("*")) if (at.shadowRoot) roots.push(at.shadowRoot);
    }
    return roots;
  };
  const isFilledIn = (page) => {
    const editors = page.designMode === "on" && page.body ? [page.body] : [];
    return editors.concat(...rootsIn(page).map((root) => Array.from(root.querySelectorAll(`${FIELDS}, ${EDITORS}`)))).some(holdsWork);
  };
  const unwatched = (frame) => {
    try {
      return frame.contentWindow.__ardiaWork ? null : frame.contentDocument;
    } catch (error) {
      return null;
    }
  };
  const ask = () => {
    const roots = rootsIn(document);
    if (touched.some((ref) => holdsWork(ref.deref())) || roots.some((root) => changed(root, document.body))) return true;
    if (!isWatching || !hears()) return isFilledIn(document);
    const frames = roots.flatMap((root) => Array.from(root.querySelectorAll("iframe, frame")));
    return frames.map(unwatched).some((page) => page && isFilledIn(page));
  };
  const watch = () => {
    isWatching = true;
    for (const type of ["beforeinput", "input", "change", "paste", "drop"]) addEventListener(type, note, true);
    addEventListener("pagehide", gone);
    addEventListener("pageshow", (e) => e.persisted && (window === window.top ? here() : setTimeout(here)));
    here();
  };
  return (globalThis.__ardiaWork = { watch, ask });
}
