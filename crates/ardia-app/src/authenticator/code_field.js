(() => {
  if (globalThis.__ardiaCodes) return true;
  const TYPES = new Set(["text", "tel", "number", "password", "search", ""]);
  const TOKEN = /(^|\s)one-time-code(\s|$)/i;
  const NAMES = /(^|[^a-z])(t?otp|2fa|mfa|tfa|twofa)([^a-z]|$)|one[-_\s]?time[-_\s]?(pass)?(code|word)|two[-_\s]?(factor|step)|(auth|authentication|authenticator|verification|verify|verifying|security|login|sign[-_\s]?in|(6|six)[-_\s]?digit)[-_\s]?(app[-_\s]?)?(code|token|pin)|pass[-_\s]?code/i;
  const OTHERS = /cvv|cvc|csc|card|coupon|promo|voucher|gift|discount|zip|postal|post[-_\s]?code|country|area[-_\s]?code|recovery|backup|invite|referral|captcha|search/i;
  const ELSEWHERE = /cc-|postal|tel|country|address|new-password|current-password|username|email/i;
  const MIN_BOXES = 6;
  const MAX_BOXES = 8;
  const LONGEST_WAIT = 240_000;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const getter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").get;

  const visible = (el) => {
    const box = el.getBoundingClientRect();
    return el.isConnected && box.width > 8 && box.height > 8 && el.checkVisibility({ visibilityProperty: true, opacityProperty: false });
  };
  const editable = (el) => TYPES.has((el.getAttribute("type") || "").toLowerCase()) && !el.disabled && !el.readOnly;
  const words = (el) => {
    const labels = [...(el.labels || [])].map((label) => label.textContent);
    for (const id of (el.getAttribute("aria-labelledby") || "").split(/\s+/)) if (id) labels.push(document.getElementById(id)?.textContent);
    return [el.name, el.id, el.getAttribute("placeholder"), el.getAttribute("aria-label"), ...labels].filter(Boolean).join(" \n ").slice(0, 600);
  };
  const single = (el) => {
    const auto = el.getAttribute("autocomplete") || "";
    if (TOKEN.test(auto)) return 3;
    if (ELSEWHERE.test(auto)) return 0;
    const most = el.maxLength;
    if (most > 0 && (most < 6 || most > 12)) return 0;
    const text = words(el);
    if (OTHERS.test(text) || !NAMES.test(text)) return 0;
    return (el.getAttribute("type") || "").toLowerCase() === "password" ? 1 : 2;
  };
  const boxesOf = (inputs) => {
    const narrow = inputs.filter((el) => el.maxLength === 1 || el.getBoundingClientRect().width < 80 && (el.inputMode === "numeric" || TOKEN.test(el.getAttribute("autocomplete") || "")));
    for (let from = 0; from < narrow.length; ) {
      const top = narrow[from].getBoundingClientRect().top;
      let to = from + 1;
      while (to < narrow.length && Math.abs(narrow[to].getBoundingClientRect().top - top) < 6 && narrow[to].form === narrow[from].form) to++;
      const run = narrow.slice(from, to);
      if (run.length >= MIN_BOXES && run.length <= MAX_BOXES) return run;
      from = to;
    }
    return null;
  };
  const find = () => {
    const inputs = [...document.querySelectorAll("input")].filter((el) => editable(el) && visible(el));
    const boxes = boxesOf(inputs);
    if (boxes) return boxes;
    let best = null, score = 0;
    for (const el of inputs) {
      const own = single(el);
      if (own > score || own && own === score && el === document.activeElement) [best, score] = [el, own];
    }
    return best && [best];
  };
  const rectOf = (fields) => {
    const all = fields.map((el) => el.getBoundingClientRect());
    const x = Math.min(...all.map((r) => r.left)), y = Math.min(...all.map((r) => r.top));
    return { x, y, w: Math.max(...all.map((r) => r.right)) - x, h: Math.max(...all.map((r) => r.bottom)) - y };
  };
  const read = () => {
    const fields = find();
    held = fields || [];
    if (!fields) return null;
    return { ...rectOf(fields), boxes: fields.length, filled: fields.every((el) => getter.call(el) !== ""), origin: location.origin };
  };

  let held = [];
  let told = "null";
  let waiter = null;
  let queued = false;
  let wake = 0;
  const answer = (value) => {
    const done = waiter;
    waiter = null;
    clearTimeout(wake);
    done?.(value);
  };
  const look = () => {
    queued = false;
    if (!waiter) return;
    const now = read();
    const text = JSON.stringify(now);
    if (text === told) return;
    told = text;
    answer({ field: now });
  };
  const soon = () => {
    if (queued) return;
    queued = true;
    setTimeout(look, 60);
  };
  new MutationObserver(soon).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style", "hidden", "type", "disabled", "autocomplete"] });
  for (const kind of ["focusin", "input", "scroll", "transitionend"]) document.addEventListener(kind, soon, { capture: true, passive: true });
  addEventListener("resize", soon);

  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const put = (el, text) => {
    el.focus();
    setter.call(el, text);
    el.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: text, inputType: "insertText" }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const holds = (fields, code) => fields.map((el) => getter.call(el)).join("") === code;

  globalThis.__ardiaCodes = {
    wait: () => new Promise((done) => {
      answer({ replaced: true });
      waiter = done;
      wake = setTimeout(() => answer({ idle: true }), LONGEST_WAIT);
      soon();
    }),
    forget: () => {
      told = "";
      return true;
    },
    fill: async (code, origin) => {
      if (location.origin !== origin) return "moved";
      const fields = held.length && held.every((el) => editable(el) && visible(el)) ? held : find();
      if (!fields) return "gone";
      if (fields.length === 1) {
        put(fields[0], code);
        await pause(0);
        return holds(fields, code) || !fields[0].isConnected ? "filled" : "refused";
      }
      if (fields.length !== code.length) return "length";
      for (let i = 0; i < fields.length; i++) {
        if (!fields[i].isConnected) return i === fields.length - 1 ? "filled" : "gone";
        if (getter.call(fields[i]) !== code[i]) put(fields[i], code[i]);
        await pause(0);
      }
      return holds(fields, code) || !fields[0].isConnected ? "filled" : "refused";
    },
  };
  return true;
})()
