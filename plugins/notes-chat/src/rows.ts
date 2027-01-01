export type Row = {
  ref: string;
  role: string;
  name?: string;
  value?: string;
  box?: number[];
  depth?: number;
  node?: number;
  frame?: string;
  checked?: boolean | string;
  expanded?: boolean;
  disabled?: boolean;
  focused?: boolean;
  offscreen?: boolean;
  redacted?: boolean;
  occludedBy?: string;
};
export type Seen = Map<string, string>;

const LONGEST = 240;
const CONTROLS =
  /^(?:button|link|textbox|searchbox|combobox|listbox|option|checkbox|radio|switch|slider|spinbutton|tab|menuitem.*|treeitem|textarea|textfield.*|popupbutton|disclosuretriangle)$/i;

export const flat = (text: unknown, most = LONGEST): string => {
  const line = String(text ?? "").replace(/\s+/g, " ").trim();
  return line.length > most ? `${line.slice(0, most)}…` : line;
};

export function says(row: Row): string {
  const parts = [row.role];
  const name = flat(row.name);
  if (name) parts.push(`"${name}"`);
  const value = flat(row.value);
  if (row.redacted) parts.push("(value hidden)");
  else if (value && value !== name) parts.push(`= "${value}"`);
  if (row.checked !== undefined) parts.push(row.checked === true ? "checked" : row.checked === false ? "not checked" : String(row.checked));
  if (row.expanded !== undefined) parts.push(row.expanded ? "open" : "closed");
  if (row.disabled) parts.push("disabled");
  return parts.join(" ");
}

export const counts = (row: Row): boolean => Boolean(flat(row.name) || flat(row.value) || CONTROLS.test(row.role) || row.redacted);
const TICKED = /^(?:checkbox|radio|switch|menuitemcheckbox|menuitemradio)$/i;
const MARKED = /^(?:tab|option|button|togglebutton|treeitem)$/i;
const MOST_MARKED = 150;

export function markable(rows: Row[]): Row[] {
  const rank = (row: Row) => (row.offscreen ? 2 : 0) + (TICKED.test(row.role) ? 0 : 1);
  return rows
    .filter((row) => row.node && row.checked === undefined && (TICKED.test(row.role) || MARKED.test(row.role)))
    .sort((a, b) => rank(a) - rank(b))
    .slice(0, MOST_MARKED);
}

export const isControl = (row: Row): boolean => CONTROLS.test(row.role);
export const seenIn = (rows: Row[]): Seen => new Map(rows.filter(counts).map((row) => [row.ref, says(row)]));

export function lineFor(row: Row, scale: number, boxes: boolean, base: number): string {
  const indent = " ".repeat(Math.min(Math.max((row.depth ?? 0) - base, 0), 8));
  const parts = [`${indent}${row.ref} ${says(row)}`];
  if (row.focused) parts.push("[focused]");
  if (row.offscreen) parts.push("[off screen]");
  if (row.occludedBy) parts.push(`[covered by ${row.occludedBy}]`);
  if (boxes && row.box) parts.push(`[${row.box.map((each) => Math.round(each * scale)).join(",")}]`);
  return parts.join(" ");
}

export function listed(lines: string[], start: number, room: number, more: (next: number) => string): string {
  const out: string[] = [];
  let used = 0;
  let at = Math.max(Math.floor(start), 0);
  for (; at < lines.length; at++) {
    used += lines[at].length + 1;
    if (used > room && out.length > 0) break;
    out.push(lines[at]);
  }
  if (at < lines.length) out.push(more(at));
  return out.join("\n");
}

const untold = (text: string) => text.replace(/ (?:not |partly )?(?:checked|pressed)(?= open$| closed$| disabled$| open disabled$| closed disabled$|$)/, "");

function differs(was: string, now: string): boolean {
  if (was === now) return false;
  const [before, after] = [untold(was), untold(now)];
  return before !== after || (before !== was && after !== now);
}

export function changes(before: Seen, after: Row[], room: number): string {
  const now = seenIn(after);
  const lines: string[] = [];
  for (const [ref, text] of now) {
    const was = before.get(ref);
    if (was === undefined) lines.push(`+ ${ref} ${text}`);
    else if (differs(was, text)) lines.push(`~ ${ref} ${text} (was: ${was})`);
  }
  for (const [ref, text] of before) if (!now.has(ref)) lines.push(`- ${ref} ${text}`);
  if (lines.length === 0) return "";
  return listed(lines, 0, room, (next) => `… and ${lines.length - next} more changes. Use read_page to see the page.`);
}

export function pointsIn(path: string): { x: number; y: number }[] {
  const points = path.match(/-?\d+(?:\.\d+)?\s*,\s*-?\d+(?:\.\d+)?/g) ?? [];
  return points.slice(0, 256).map((point) => {
    const [x, y] = point.split(",").map(Number);
    return { x, y };
  });
}

const NAMED: Record<string, string> = {
  esc: "Escape",
  return: "Enter",
  space: " ",
  spacebar: " ",
  del: "Delete",
  up: "ArrowUp",
  down: "ArrowDown",
  left: "ArrowLeft",
  right: "ArrowRight",
  pgup: "PageUp",
  pgdn: "PageDown",
  plus: "+",
};
const KEYS = ["Enter", "Tab", "Escape", "Backspace", "Delete", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "Insert"];
const HELD: Record<string, number> = { alt: 1, option: 1, ctrl: 2, control: 2, meta: 4, cmd: 4, command: 4, shift: 8 };
export type Press = { key: string; code?: string; modifiers: number };

export function heldKeys(text: string, mac: boolean): number | null {
  let held = 0;
  for (const name of text.toLowerCase().split(/[\s+,]+/).filter(Boolean)) {
    const bit = name === "mod" ? (mac ? 4 : 2) : HELD[name];
    if (!bit) return null;
    held |= bit;
  }
  return held;
}

function keyFor(name: string, shift: boolean): { key: string; code?: string } | null {
  const lower = name.toLowerCase();
  const special = NAMED[lower] ?? KEYS.find((each) => each.toLowerCase() === lower) ?? (/^f(?:[1-9]|1\d|2[0-4])$/.test(lower) ? name.toUpperCase() : "");
  if (special) return { key: special };
  if ([...name].length !== 1) return null;
  if (/[a-z]/i.test(name)) return { key: shift ? name.toUpperCase() : name, code: `Key${name.toUpperCase()}` };
  return /\d/.test(name) ? { key: name, code: `Digit${name}` } : { key: name };
}

export function pressesIn(keys: string, mac: boolean): Press[] | string {
  const presses: Press[] = [];
  for (const chord of keys.trim().split(/\s+/).filter(Boolean)) {
    const parts = chord === "+" ? ["+"] : chord.endsWith("++") ? [...chord.slice(0, -2).split("+"), "+"] : chord.split("+");
    const last = parts.pop() ?? "";
    const modifiers = heldKeys(parts.join("+"), mac);
    const key = modifiers === null ? null : keyFor(last, (modifiers & 8) !== 0);
    if (!key || modifiers === null) return chord;
    presses.push({ ...key, modifiers });
  }
  return presses;
}

export function pieces(text: string, most: number): string[] {
  const out: string[] = [];
  let piece = "";
  let size = 0;
  for (const letter of text) {
    const code = letter.codePointAt(0) ?? 0;
    const bytes = code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
    if (size + bytes > most) {
      out.push(piece);
      piece = "";
      size = 0;
    }
    piece += letter;
    size += bytes;
  }
  if (piece || out.length === 0) out.push(piece);
  return out;
}

export function searchFor(engines: unknown, words: string): string {
  const engine = Array.isArray(engines) ? (engines.find((each) => each?.default) ?? engines[0]) : null;
  const pattern = String(engine?.url ?? "");
  const template = /^https:\/\/\S*%s/.test(pattern) ? pattern : "https://www.google.com/search?q=%s";
  return template.replace("%s", () => encodeURIComponent(words));
}

const REFUSED = /^\s*(?:javascript|data|file|blob|view-source|chrome(?:-[a-z]+)?|devtools|ardia|gaz|about|vbscript|filesystem)\s*:/i;

function besideOf(page: string, path: string): string {
  const [, origin, folder] = /^(https?:\/\/[^/?#]+)([^?#]*)/i.exec(page) ?? [];
  if (!origin || !/^(?:\/|\?|#|\.\.?\/)/.test(path)) return "";
  if (path.startsWith("//")) return `${origin.split("//")[0]}${path}`;
  if (path.startsWith("/")) return `${origin}${path}`;
  if (path.startsWith("?")) return `${origin}${folder || "/"}${path}`;
  if (path.startsWith("#")) return `${page.split("#")[0]}${path}`;
  const parts = folder.split("/").slice(1, -1);
  let rest = path;
  for (let up = /^\.\.?\//.exec(rest); up; up = /^\.\.?\//.exec(rest)) {
    if (up[0] === "../") parts.pop();
    rest = rest.slice(up[0].length);
  }
  return `${origin}/${[...parts, rest].join("/")}`;
}

export function placeFor(typed: string, page = ""): { url: string } | { words: string } | { problem: string } {
  const text = typed.trim();
  if (!text) return { problem: "Give an address or some words." };
  const near = /\s/.test(text) ? "" : besideOf(page, text);
  if (near) return { url: near };
  if (REFUSED.test(text)) return { problem: "Only web addresses that start with http or https can be opened." };
  if (/^https?:\/\/\S+$/i.test(text)) return { url: text };
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(text)) return { problem: "Only web addresses that start with http or https can be opened." };
  if (/^localhost(?::\d+)?(?:[/?#]\S*)?$/i.test(text) || /^\d{1,3}(?:\.\d{1,3}){3}(?::\d+)?(?:[/?#]\S*)?$/.test(text)) return { url: `http://${text}` };
  if (/^[^\s/?#]+\.[a-z]{2,}(?::\d+)?(?:[/?#]\S*)?$/i.test(text)) return { url: `https://${text}` };
  return { words: text };
}
