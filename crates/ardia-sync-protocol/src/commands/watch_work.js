(changed, isWatched) => {
  const FIELDS = "input:not([type=hidden]):not([type=submit]):not([type=button]):not([type=image]):not([type=reset]), textarea, select";
  const EDITORS = '[contenteditable]:not([contenteditable="false" i])';
  const CONTENT = "img, picture, video, audio, canvas, svg, object, embed, iframe, table, input, textarea, select";
  const id = Math.random().toString(36).slice(2);
  const known = new WeakSet();
  const behindClosed = new WeakSet();
  const Ring = Event;
  const ring = dispatchEvent.bind(globalThis);
  let touched = [];
  let say = () => {};
  let isQuiet = false;
  let isKnown = false;
  let isHeard = false;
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
    if (isQuiet && touched.length === 1) here();
  };
  const here = () => {
    isKnown = true;
    say("here", id, touched.length > 0);
  };
  const gone = () => isKnown && say("gone", id, false);
  const isBlank = (text) => !/[^\s\u200b-\u200d\u2060\ufeff]/.test(text);
  const holdsWork = (at) => {
    if (!at || !at.isConnected) return false;
    if (isField(at)) return ["password", "checkbox", "radio"].includes(at.type) || at.value !== "";
    if (at.isContentEditable) return !isBlank(at.textContent) || !!at.querySelector(CONTENT);
    return behindClosed.has(at);
  };
  const hears = () => {
    isHeard = false;
    ring(new Ring(id));
    return isHeard;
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
      return isWatched(frame.contentWindow) ? null : frame.contentDocument;
    } catch (error) {
      return null;
    }
  };
  const ask = () => {
    const roots = rootsIn(document);
    if (touched.some((ref) => holdsWork(ref.deref())) || roots.some((root) => changed(root, document.body))) return true;
    if (!hears()) return isFilledIn(document);
    const frames = roots.flatMap((root) => Array.from(root.querySelectorAll("iframe, frame")));
    return frames.map(unwatched).some((page) => page && isFilledIn(page));
  };
  const watch = (tell, onlyIfNeeded = false) => {
    say = (...told) => {
      try {
        tell(...told);
      } catch (error) {}
    };
    isQuiet = onlyIfNeeded;
    const report = () => {
      if (!isQuiet || touched.length || !hears() || !/^https?:$/.test(location.protocol)) here();
    };
    addEventListener(id, () => (isHeard = true));
    for (const type of ["beforeinput", "input", "change", "paste", "drop"]) addEventListener(type, note, true);
    addEventListener("pagehide", gone);
    addEventListener("pageshow", (e) => e.persisted && (window === window.top ? report() : setTimeout(report)));
    report();
  };
  return { watch, ask };
}
