import { call, methods } from "ardia/browser";
import { attach, detach, detached, event, send } from "ardia/cdp";
import { activate, close, open } from "ardia/tabs";
import { said } from "./ask";
import { chatTab, isWeb, pageText, tabTitle } from "./context";
import { labelFor } from "./labels";
import { changes, counts, flat, heldKeys, isControl, lineFor, listed, markable, pieces, placeFor, pointsIn, pressesIn, says, seenIn } from "./rows";
import type { Row, Seen } from "./rows";
import { FIND, FILLED, HALT, LOOK_INSIDE, MARKS, PICK, stoppable } from "./scripts";
import { openTabs } from "./store";
import type { Tab } from "./store";
import { argsFor, toolNamed } from "./tools";
import type { Args } from "./tools";
import { quoted } from "./transcript";
import type { Picture } from "./transcript";

export type Outcome = { text: string; failed?: boolean; refused?: boolean; picture?: Picture };
export type Question = { kind: "allow" | "approve" | "do"; text: string; detail: string };
export type Reply = "yes" | "always" | "no";
export type Owner = {
  chat: string;
  small: boolean;
  tabs(): Tab[];
  join(tab: string): void;
  ask(question: Question): Promise<Reply>;
};
export type Memory = {
  now: string;
  all: boolean;
  allowed: Set<string>;
  joined: Set<string>;
  opened: Set<string>;
  seen: Map<string, Seen>;
  scale: Map<string, number>;
};
export const newMemory = (): Memory => ({
  now: "",
  all: false,
  allowed: new Set(),
  joined: new Set(),
  opened: new Set(),
  seen: new Map(),
  scale: new Map(),
});
type Page = { url: string; title: string; view: [number, number]; rows: Row[]; cut: boolean; modal: boolean };
type Heard = { method: string; params: unknown };

const EDGE = 1280;
const AREA = 1_200_000;
const SETTLE = 4000;
const LOAD = 15_000;
const UNDRAWN = { idle: false, frame: false };
const SCRIPT = 15_000;
const BLOCKS = 5000;
const MARKING = 1500;
const HOLD_FOR = 300;
const HOLD_AGAIN = 60_000;
const DIALOG_WAITS = 120_000;
const MOST_SESSIONS = 4;
const MOST_EVENTS = 40;
const TYPES_AT_ONCE = 4000;
const SECRET = /^(?:passwords|autofill)\./;
const NEVER = /^(?:test\.|debug\.|quit$|subscribe$|answer$|hello$|caller$|eval_command$|input$)/;
const NOT_HERE = /^devtools\.(?:send|batch)$/;
const ON_PAGE = new Set(
  "act answerDialog back challenge click consoleDelta diagnostics focus forward get getInterceptors hitTest input navigate networkDelta pageDelta reload returnToPinnedUrl screenshot setInterceptors snapshot waitSettled"
    .split(" ")
    .map((name) => `tabs.${name}`),
);
const HEAVY =
  /^(?:files\.|extensions\.(?!list$)|permissions\.respond$|downloads\.(?:open|keep|remove|setSettings)$|history\.(?:clear|remove)$|sites\.clearData$|profiles\.delete$|dev\.tokens\.)/;
const OFF = { mode: "off" };
const REACHES = /^(?:Target|Browser|Storage|IO|SystemInfo|Tethering|Extensions)\.|Cookie/;
const NO = "The person said no to this. Don't try to get around it. Go on without it, or ask what they want instead.";

class Refused extends Error {}

const wait = (ms: number): Promise<void> => new Promise((done) => setTimeout(() => done(), ms));
const clip = (text: string, most: number): string =>
  text.length > most ? `${text.slice(0, most)}\n[Cut: ${text.length - most} more characters.]` : text;
const nameOf = (row: { role?: string; name?: string } | null | undefined): string =>
  row ? `${row.role ?? "element"}${flat(row.name, 80) ? ` "${flat(row.name, 80)}"` : ""}` : "";

class Late extends Error {}

function within<T>(work: Promise<T>, ms: number, late: string): Promise<T> {
  let timer: any = 0;
  const slow = new Promise<never>((_, refuse) => {
    timer = setTimeout(() => refuse(new Late(late)), ms);
  });
  return Promise.race([work, slow]).finally(() => clearTimeout(timer));
}

const heard = new Map<number, Heard[]>();
const gone = new Set<(session: number) => void>();
event.on((each: { session: number; method: string; params?: unknown }) => {
  const list = heard.get(each.session);
  if (!list) return;
  list.push({ method: each.method, params: each.params });
  if (list.length > MOST_EVENTS) list.shift();
});
detached.on((each: { session: number }) => gone.forEach((forget) => forget(each.session)));

const watchers = new Map<string, Set<Hands>>();

const halt = (session: number): Promise<unknown> =>
  within(send(session, "Runtime.evaluate", { expression: HALT }, null as any), BLOCKS + 1000, "").catch(() => {});

let mac: Promise<boolean> | null = null;
const onMac = (): Promise<boolean> =>
  (mac ??= call("features.status", {})
    .then((status: any) => status?.platform === "macos")
    .catch(() => true));

export class Hands {
  readonly owner: Owner;
  readonly #memory: Memory;
  #over = false;
  #held = new Set<string>();
  #renewed = 0;
  #sessions = new Map<string, number>();
  #scripted = new Set<number>();
  #own = new Set<number>();
  #set = new Set<string>();
  readonly #lost = (session: number): void => {
    for (const [tab, held] of this.#sessions) if (held === session) this.#sessions.delete(tab);
    heard.delete(session);
  };

  constructor(owner: Owner, memory: Memory) {
    this.owner = owner;
    this.#memory = memory;
  }

  #call(method: string, params: Args): Promise<any> {
    if (this.#over) return Promise.reject(new Error("Stopped by the person."));
    return call(method, params);
  }

  #join(tab: string): void {
    this.#memory.joined.add(tab);
    this.owner.join(tab);
  }

  get room(): number {
    return this.owner.small ? 9000 : 24_000;
  }

  async run(name: string, input: string): Promise<Outcome> {
    const tool = toolNamed(name);
    if (!tool) return { text: `There's no tool called ${name}.`, failed: true };
    const checked = argsFor(tool, input);
    if ("problem" in checked) return { text: checked.problem, failed: true };
    try {
      return await this.#do(name, checked.args);
    } catch (error) {
      return { text: flat(said(error), 1200) || "It didn't work.", failed: true, refused: error instanceof Refused };
    }
  }

  labelFor(name: string, input: string): string {
    return labelFor(name, input, (ref, tab) => this.#memory.seen.get(tab ?? this.#memory.now)?.get(ref) ?? "");
  }

  around(): string {
    const tabs = this.owner.tabs();
    if (tabs.length === 0) return "";
    return `<tabs>\n${tabs.map((tab) => `${tab.id} "${quoted(tabTitle(tab))}" ${quoted(tab.url)}`).join("\n")}\n</tabs>`;
  }

  async end(stopped = false): Promise<void> {
    this.#over = true;
    const held = [...this.#held];
    this.#held.clear();
    const sessions = [...this.#sessions.values()];
    this.#sessions.clear();
    gone.delete(this.#lost);
    for (const session of sessions) heard.delete(session);
    const letGo = async (session: number) => {
      if (stopped && this.#scripted.has(session)) await halt(session);
      await detach(session);
    };
    const work = [
      ...sessions.map(letGo),
      ...[...this.#own].map((session) => call("devtools.detach", { session })),
      ...(held.length > 0 ? [call("tabs.release", { session: this.#name })] : []),
      ...held.map((tab) => this.#dialogs(tab, false)),
      ...[...this.#set].map((tab) => call("tabs.setInterceptors", { tab, fileChooser: OFF, downloads: OFF, permissions: OFF })),
    ];
    this.#own.clear();
    this.#set.clear();
    await Promise.allSettled(work);
  }

  get #name(): string {
    return `notes-chat-${this.owner.chat}`;
  }

  async #do(name: string, args: Args): Promise<Outcome> {
    switch (name) {
      case "list_tabs":
        return this.#list(args);
      case "open_page":
        return this.#open(args);
      case "manage_tab":
        return this.#manage(args);
      case "read_page":
        return this.#read(args);
      case "page_text":
        return this.#text(args);
      case "look":
        return this.#look(args);
      case "click":
        return this.#click(args);
      case "type_text":
        return this.#type(args);
      case "press_keys":
        return this.#press(args);
      case "choose":
        return this.#choose(args);
      case "scroll":
        return this.#scroll(args);
      case "move_pointer":
        return this.#point(args);
      case "go":
        return this.#go(args);
      case "wait":
        return this.#wait(args);
      case "inspect":
        return this.#inspect(args);
      case "console_and_network":
        return this.#logs(args);
      case "run_script":
        return this.#script(args);
      case "devtools":
        return this.#devtools(args);
      case "answer_dialog":
        return this.#answer(args);
      case "ask_person":
        return this.#ask(args);
      case "browser_methods":
        return this.#methods(args);
      default:
        return this.#browser(args);
    }
  }

  async #allow(key: string, text: string, detail: string, heavy = false): Promise<void> {
    if (!heavy && (this.#memory.all || (key && this.#memory.allowed.has(key)))) return;
    const reply = await this.owner.ask({ kind: heavy ? "approve" : "allow", text, detail });
    if (reply === "no") throw new Refused(NO);
    if (reply === "always") this.#memory.all = true;
    if (key) this.#memory.allowed.add(key);
  }

  async #tab(id?: string): Promise<Tab> {
    const mine = this.owner.tabs();
    if (!id) {
      const was = this.#memory.now;
      if (was && !mine.some((each) => each.id === was)) {
        this.#memory.now = "";
        throw new Error("The page you were using was closed or taken out of this chat. Use list_tabs, then give the id of the tab you want.");
      }
      const tab = mine.find((each) => each.id === was) ?? mine.find(isWeb) ?? mine[0];
      if (!tab) throw new Error("This chat has no page yet. Use open_page, or ask the person to add one with the + button in the chat.");
      this.#memory.now = tab.id;
      return tab;
    }
    const tab = openTabs().find((each) => each.id === id && !each.private);
    if (!tab) throw new Error(`There's no tab ${flat(id, 40)}. Use list_tabs.`);
    if (!mine.some((each) => each.id === id) && !this.#memory.joined.has(id)) {
      await this.#allow(`tab ${id}`, `Use “${flat(tabTitle(tab), 60)}”?`, tab.url);
      this.#join(id);
    }
    this.#memory.now = id;
    return tab;
  }

  async #page(id?: string): Promise<Tab> {
    const tab = await this.#tab(id);
    if (this.#over) throw new Error("Stopped by the person.");
    if (!isWeb(tab)) throw new Error(`“${flat(tabTitle(tab), 60)}” isn't a web page, so it can't be read or used this way.`);
    this.#held.add(tab.id);
    if (Date.now() - this.#renewed > HOLD_AGAIN || this.#renewed === 0 || !this.#memory.seen.has(tab.id)) {
      this.#renewed = Date.now();
      const tabs = [...this.#held].filter((held) => openTabs().some((each) => each.id === held));
      await this.#call("tabs.hold", { session: this.#name, tabs, seconds: HOLD_FOR, live: true }).catch((error: unknown) =>
        console.warn(`a tab wasn't kept awake: ${said(error)}`),
      );
    }
    return tab;
  }

  #known(tab: string, args: Args): void {
    const points = [args.ref, args.to_ref, args.x, args.to_x, args.path].some((each) => each !== undefined);
    if (points && !this.#memory.seen.has(tab)) throw new Error("Read this page first with read_page or look: refs, x and y are only good for a page as you last saw it.");
  }

  async #snap(tab: string, controls = false): Promise<Page> {
    const raw: any = await this.#call("tabs.snapshot", { tab, maxRefs: 2000, maxTextBytes: 400_000, interactiveOnly: controls });
    const view: [number, number] = [Number(raw?.viewport?.[0]) || 1, Number(raw?.viewport?.[1]) || 1];
    const page: Page = {
      url: String(raw?.url ?? ""),
      title: String(raw?.title ?? ""),
      view,
      rows: Array.isArray(raw?.refs) ? raw.refs : [],
      cut: raw?.truncated === true,
      modal: raw?.scope === "modal",
    };
    await this.#mark(tab, page.rows).catch((error: unknown) => console.warn(`ticked boxes weren't read: ${said(error)}`));
    if (!controls) this.#memory.seen.set(tab, seenIn(page.rows));
    if (!this.#memory.scale.has(tab)) this.#memory.scale.set(tab, scaleFor(view));
    return page;
  }

  async #mark(tab: string, rows: Row[]): Promise<void> {
    const marked = markable(rows);
    if (marked.length === 0) return;
    const session = await this.#session(tab);
    const ask = async (method: string, params: Args): Promise<any> => {
      const answer: any = await within(send(session, method, params, null as any), MARKING, "the page didn't answer in time");
      return answer?.result;
    };
    const objectGroup = "chat-marks";
    const found = await Promise.all(marked.map((row) => ask("DOM.resolveNode", { backendNodeId: row.node, objectGroup }).catch(() => null)));
    const worlds = new Map<string, { row: Row; objectId: string }[]>();
    found.forEach((each, at) => {
      const objectId = each?.object?.objectId;
      if (typeof objectId !== "string") return;
      const world = objectId.split(".").slice(0, 2).join(".");
      worlds.set(world, [...(worlds.get(world) ?? []), { row: marked[at], objectId }]);
    });
    await Promise.all(
      [...worlds.values()].map(async ([first, ...rest]) => {
        const args = rest.map(({ objectId }) => ({ objectId }));
        const params = { objectId: first.objectId, functionDeclaration: MARKS, arguments: args, returnByValue: true };
        const words = (await ask("Runtime.callFunctionOn", params))?.result?.value;
        if (!Array.isArray(words)) return;
        [first, ...rest].forEach(({ row }, at) => {
          if (typeof words[at] === "string" && words[at]) row.checked = words[at];
        });
      }),
    );
    void ask("Runtime.releaseObjectGroup", { objectGroup }).catch(() => {});
  }

  #list(args: Args): Promise<Outcome> | Outcome {
    const mine = this.owner.tabs();
    const line = (tab: Tab) => `${tab.id} "${flat(tabTitle(tab), 120)}" ${flat(tab.url, 300)}${tab.id === this.#memory.now ? " (in use)" : ""}`;
    if (!args.all) return { text: mine.length > 0 ? mine.map(line).join("\n") : "This chat has no pages yet. Use open_page, or ask the person to add one." };
    return this.#allow("tabs", "See all your open tabs?", "Their titles and addresses go to the AI provider.").then(() => {
      const others = openTabs().filter((tab) => isWeb(tab) && !mine.some((each) => each.id === tab.id));
      const text = `In this chat:\n${mine.map(line).join("\n") || "none"}\n\nOther tabs:\n${others.map(line).join("\n") || "none"}`;
      return { text: clip(text, this.room) };
    });
  }

  async #address(to: string, page = ""): Promise<string> {
    const place = placeFor(to, page);
    if ("problem" in place) throw new Error(place.problem);
    if ("url" in place) return place.url;
    const engines: any = await this.#call("search.engines", {}).catch(() => []);
    const engine = Array.isArray(engines) ? (engines.find((each) => each?.default) ?? engines[0]) : null;
    const pattern = String(engine?.url ?? "");
    const template = /^https:\/\/\S*%s/.test(pattern) ? pattern : "https://www.google.com/search?q=%s";
    return template.replace("%s", () => encodeURIComponent(place.words));
  }

  async #open(args: Args): Promise<Outcome> {
    const url = await this.#address(args.to, openTabs().find((tab) => tab.id === this.#memory.now)?.url);
    const mine = chatTab(this.owner.chat);
    const near = { windowId: mine?.windowId, background: args.where !== "front" };
    const beside = args.where === "beside" && mine?.active;
    if (this.#over) throw new Error("Stopped by the person.");
    const id = await open(url, beside ? { ...near, split: "right" } : { ...near, ...(mine ? { after: mine.id } : {}) });
    if (!id) throw new Error("The tab didn't open.");
    this.#memory.opened.add(id);
    this.#join(id);
    this.#memory.now = id;
    await this.#loaded(id, "about:blank");
    const page = await this.#page(id);
    return { text: `Opened in tab ${page.id}.\n${await this.#shown(page.id)}` };
  }

  async #manage(args: Args): Promise<Outcome> {
    const tab = await this.#tab(args.tab);
    const name = flat(tabTitle(tab), 60);
    if (args.how === "close") {
      if (!this.#memory.opened.has(tab.id)) await this.#allow("", `Close “${name}”?`, tab.url);
      if (this.#over) throw new Error("Stopped by the person.");
      await close(tab.id);
      this.#memory.now = "";
      return { text: `Closed “${name}”.` };
    }
    if (this.#over) throw new Error("Stopped by the person.");
    await activate(tab.id);
    return { text: `“${name}” is in front now.` };
  }

  async #loaded(tab: string, from: string): Promise<void> {
    const until = Date.now() + LOAD;
    const started = Date.now() + 1500;
    while (Date.now() < until && !this.#over) {
      const now: any = openTabs().find((each) => each.id === tab);
      if (!now && Date.now() > started) throw new Error("The tab was closed.");
      if (now && !now.loading && (now.url !== from || Date.now() > started)) break;
      await wait(100);
    }
    await this.#call("tabs.waitSettled", { tab, timeoutMs: SETTLE, ...UNDRAWN }).catch(() => {});
  }

  async #shown(tab: string): Promise<string> {
    const page = await this.#snap(tab);
    return this.#told(tab, page, page.rows.filter(counts), 0, Math.min(this.room, 8000), false);
  }

  #told(tab: string, page: Page, rows: Row[], start: number, room: number, boxes: boolean): string {
    const scale = this.#memory.scale.get(tab) ?? 1;
    const base = rows.reduce((least, row) => Math.min(least, row.depth ?? 0), 99);
    const lines = rows.map((row) => lineFor(row, scale, boxes, base));
    const size = page.view.map((each) => Math.round(each * scale)).join(" by ");
    const head = `"${flat(page.title, 200)}" ${flat(page.url, 500)} (tab ${tab}, view ${size})`;
    const modal = page.modal ? "\nA dialog box is open on the page. Only what's in it is listed." : "";
    const body = listed(lines, start, room, (next) => `… ${lines.length - next} more rows. For the next part use start ${next}.`);
    const cut = page.cut ? "\nThe page is longer than this list can hold. Use find or page_text for the rest." : "";
    return `${head}${modal}\n${body || "Nothing is listed."}${cut}`;
  }

  async #read(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    const page = await this.#snap(tab.id);
    const wanted = flat(args.find).toLowerCase();
    const rows = page.rows.filter((row) => {
      if (!counts(row)) return false;
      if (args.show === "controls" && !isControl(row)) return false;
      if (args.show === "view" && row.offscreen) return false;
      return !wanted || says(row).toLowerCase().includes(wanted);
    });
    if (wanted && rows.length === 0) return page.cut ? this.#far(tab.id, args.find) : { text: `Nothing on the page has “${flat(args.find)}”.` };
    return { text: this.#told(tab.id, page, rows, args.start ?? 0, this.room, args.boxes === true) };
  }

  async #text(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    const text = await pageText(tab);
    const from = Math.max(Math.floor(args.start ?? 0), 0);
    const part = text.slice(from, from + this.room);
    const rest = text.length - from - part.length;
    return { text: `${part || "The page has no text."}${rest > 0 ? `\n[${rest} more characters. For the next part use start ${from + part.length}.]` : ""}` };
  }

  async #look(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const page = await this.#snap(tab.id);
    const longest = Math.max(...page.view);
    const maxEdge = args.ref ? EDGE : Math.max(Math.round(longest * scaleFor(page.view)), 64);
    if (args.ref) await this.#place(tab.id, args.ref);
    const wanted = { tab: tab.id, format: "jpeg", maxEdge, ...(args.ref ? { ref: args.ref } : {}), ...(args.marks ? { marks: true } : {}) };
    const shot: any = await this.#call("tabs.screenshot", { ...wanted, quality: 75 }).catch(() => this.#call("tabs.screenshot", { ...wanted, quality: 40 }));
    if (typeof shot?.data !== "string") throw new Error("The page couldn't be pictured.");
    if (!args.ref) this.#memory.scale.set(tab.id, Number(shot.width) / page.view[0]);
    const marks = Array.isArray(shot.boxes)
      ? `\nMarks:\n${shot.boxes.map((box: any, at: number) => `${at + 1} ${box.ref} ${this.#memory.seen.get(tab.id)?.get(box.ref) ?? ""}`).join("\n")}`
      : "";
    const about = args.ref ? `A picture of ${args.ref}. x and y can't be read from it.` : `A picture of the view, ${shot.width} by ${shot.height}.`;
    return { text: clip(about + marks, this.room), picture: { data: shot.data, type: "image/jpeg" } };
  }

  #spot(tab: string, x: number | undefined, y: number | undefined): { x: number; y: number } | null {
    if (x === undefined || y === undefined) return null;
    const scale = this.#memory.scale.get(tab) ?? 1;
    return { x: x / scale, y: y / scale };
  }

  async #place(tab: string, ref: string): Promise<{ x: number; y: number }> {
    const hit: any = await this.#call("tabs.hitTest", { tab, ref });
    if (!Array.isArray(hit?.point)) throw new Error(`${ref} isn't on the page any more. Use read_page.`);
    return { x: hit.point[0], y: hit.point[1] };
  }

  async #dialogs(tab: string, on: boolean): Promise<any> {
    const watching = watchers.get(tab) ?? new Set<Hands>();
    if (on) watchers.set(tab, watching.add(this));
    else {
      watching.delete(this);
      if (watching.size > 0) return;
      watchers.delete(tab);
    }
    return call("tabs.setInterceptors", { tab, dialogs: on ? { mode: "queue", timeoutMs: DIALOG_WAITS } : OFF });
  }

  async #act(tab: Tab, params: Args): Promise<any> {
    if (!this.#memory.seen.has(tab.id)) await this.#snap(tab.id);
    await this.#dialogs(tab.id, true).catch(() => {});
    let answer: any = null;
    try {
      answer = await this.#call("tabs.act", { tab: tab.id, observePage: false, timeoutMs: SETTLE, ...UNDRAWN, ...params });
      return answer;
    } finally {
      if (!answer?.jsDialog) await this.#dialogs(tab.id, false).catch(() => {});
    }
  }

  async #watched<T>(tab: string, work: Promise<T>): Promise<{ done: T } | { dialog: any }> {
    await this.#dialogs(tab, true).catch(() => {});
    let over = false;
    const ended = work.then(
      (done) => ({ done }),
      (error: unknown) => ({ error }),
    );
    void ended.then(() => {
      over = true;
    });
    const asked = (async () => {
      while (!over) {
        await wait(250);
        const dialog = over ? null : await this.#dialog(tab);
        if (dialog) return { dialog };
      }
      return ended;
    })();
    const first = await Promise.race([ended, asked]);
    if ("dialog" in first) return first;
    const late = await this.#dialog(tab);
    if (!late) await this.#dialogs(tab, false).catch(() => {});
    if ("error" in first) throw first.error;
    return late ? { dialog: late } : first;
  }

  async #dialog(tab: string): Promise<any> {
    const state: any = await this.#call("tabs.getInterceptors", { tab }).catch(() => null);
    return (state?.dialogs ?? []).filter((dialog: any) => !dialog.answered).pop() ?? null;
  }

  async #after(tab: Tab, what: string, answer: any, before: Set<string>): Promise<Outcome> {
    const lines: string[] = [];
    const details = answer?.details ?? {};
    const failed = answer?.ok === false;
    if (failed) lines.push(`Not done: ${refusal(details)}`);
    else lines.push(what);
    for (const entry of (answer?.consoleDelta?.entries ?? []).slice(0, 8)) {
      if (entry?.level === "error" || entry?.exception) lines.push(`Console error: ${flat(entry.text ?? entry.message, 300)}`);
    }
    for (const entry of (answer?.networkDelta?.entries ?? []).slice(0, 8)) {
      if (entry?.failed) lines.push(`Request failed: ${entry.method} ${flat(entry.url, 200)} ${entry.status || entry.netError || ""}`);
    }
    const dialog = answer?.jsDialog;
    if (dialog) {
      lines.push(opened(dialog));
      return { text: lines.join("\n"), failed };
    }
    lines.push(...(await this.#newTabs(tab, before)));
    lines.push(await this.#changed(tab, answer?.navigated === true));
    return { text: clip(lines.filter(Boolean).join("\n"), this.room), failed };
  }

  async #changed(tab: Tab, moved: boolean): Promise<string> {
    if (!openTabs().some((each) => each.id === tab.id)) return "The tab was closed.";
    const was = this.#memory.seen.get(tab.id);
    if (moved) await this.#loaded(tab.id, "");
    const page = await this.#snap(tab.id);
    const fresh = moved || !was || (page.url !== tab.url && ![...was.keys()].some((ref) => page.rows.some((row) => row.ref === ref)));
    if (fresh) {
      return `The page is now:\n${this.#told(tab.id, page, page.rows.filter(counts), 0, Math.min(this.room, 8000), false)}`;
    }
    const address = page.url !== tab.url ? `The address is now ${flat(page.url, 500)}\n` : "";
    const found = changes(was, page.rows, Math.min(this.room, 6000));
    const nothing = page.cut ? "Nothing in the listed part of the page changed. Look to check the rest." : "Nothing listed on the page changed.";
    return address + (found ? `Changes on the page:\n${found}` : nothing);
  }

  async #there(): Promise<Set<string>> {
    const peeks: any = await this.#call("peek.list", {}).catch(() => []);
    return new Set([...openTabs().map((tab) => tab.id), ...(Array.isArray(peeks) ? peeks.map((each) => String(each?.tab)) : [])]);
  }

  async #newTabs(from: Tab, before: Set<string>): Promise<string[]> {
    const peeks: any = await this.#call("peek.list", {}).catch(() => []);
    const peek = Array.isArray(peeks) ? peeks.find((each) => each?.source === from.id && !before.has(each.tab)) : null;
    if (peek) {
      const front = openTabs().find((tab) => tab.windowId === from.windowId && tab.active);
      await this.#call("peek.toTab", { window: peek.window });
      if (front) await activate(front.id).catch(() => {});
    }
    const tabs: any = await this.#call("tabs.list", {}).catch(() => []);
    const made = (Array.isArray(tabs) ? tabs : []).filter(
      (tab) => (tab?.opener === from.id && !before.has(tab.id)) || (peek && tab?.id === peek.tab),
    );
    for (const tab of made) {
      this.#memory.opened.add(tab.id);
      this.#join(tab.id);
    }
    return made.map((tab) => `It opened a new tab: ${tab.id} "${flat(tab.title, 120)}" ${flat(tab.url, 300)}. Give that id to use it.`);
  }

  async #click(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const spot = this.#spot(tab.id, args.x, args.y);
    if (!args.ref && !spot) throw new Error("Give a ref, or both x and y.");
    const modifiers = args.keys ? heldKeys(args.keys, await onMac()) : 0;
    if (modifiers === null) throw new Error("keys can hold Shift, Alt, Control, Meta and Mod.");
    if (args.ref && !args.force) await this.#notMenu(tab.id, args.ref);
    const before = await this.#there();
    const answer = await this.#act(tab, {
      action: "click",
      ...(args.ref ? { ref: args.ref } : spot),
      ...(modifiers ? { modifiers } : {}),
      ...(args.count ? { clickCount: Math.min(Math.max(Math.round(args.count), 1), 3) } : {}),
      ...(args.button ? { button: args.button } : {}),
      ...(args.force ? { force: true } : {}),
    });
    const hit = nameOf(answer?.details?.target ?? answer?.details?.hit);
    return this.#after(tab, `Clicked${hit ? ` ${hit}` : ""}.`, answer, before);
  }

  async #notMenu(tab: string, ref: string): Promise<void> {
    const seen = this.#memory.seen.get(tab)?.get(ref) ?? "";
    if (!/^(?:combobox|listbox|popupbutton|menulist)/i.test(seen)) return;
    const found = await this.#on(tab, ref, PICK, [null]).catch(() => null);
    if (found?.menu) throw new Error(`${ref} is a menu with fixed options, so use choose. Its options: ${found.names.map((name: string) => flat(name, 60)).join(" | ")}`);
  }

  async #type(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const before = await this.#there();
    const parts = pieces(args.text, TYPES_AT_ONCE);
    let answer: any = null;
    for (const [at, text] of parts.entries()) {
      const last = at === parts.length - 1;
      answer = await this.#act(tab, {
        action: "type",
        text,
        ...(at === 0 && args.ref ? { ref: args.ref } : {}),
        ...(at === 0 && args.replace ? { clear: true } : {}),
        ...(last && args.enter ? { submit: true } : {}),
        ...(last ? {} : { settle: false }),
      });
      if (answer?.ok === false || answer?.jsDialog) break;
    }
    const where = nameOf(answer?.details?.target);
    return this.#after(tab, `Typed the text${where ? ` in ${where}` : ""}${args.enter ? " and pressed Enter" : ""}.`, answer, before);
  }

  async #press(args: Args): Promise<Outcome> {
    const presses = pressesIn(args.keys, await onMac());
    if (typeof presses === "string") throw new Error(`“${flat(presses, 40)}” isn't a key. Use names such as Enter, Escape, ArrowDown, a or Mod+A. To write text use type_text.`);
    if (presses.length === 0) throw new Error("Give at least one key.");
    if (presses.length > 60) throw new Error("That is more than 60 keys. Use type_text for text.");
    const tab = await this.#page(args.tab);
    const before = await this.#there();
    let answer: any = null;
    for (const [at, press] of presses.entries()) {
      answer = await this.#act(tab, { action: "press", ...press, ...(at < presses.length - 1 ? { settle: false } : {}) });
      if (answer?.ok === false || answer?.jsDialog) break;
    }
    return this.#after(tab, `Pressed ${flat(args.keys, 200)}.`, answer, before);
  }

  async #choose(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const before = await this.#there();
    const picking = await this.#watched(tab.id, this.#on(tab.id, args.ref, PICK, [args.option]));
    if ("dialog" in picking) return { text: `Chose “${flat(args.option, 120)}”.\n${opened(picking.dialog)}` };
    const found = picking.done;
    if (!found?.menu) throw new Error(`${args.ref} isn't a menu with fixed options. Click it instead, then click the option.`);
    if (found.picked === undefined) throw new Error(`There's no single option like “${flat(args.option, 80)}”. The options: ${found.names.map((name: string) => flat(name, 60)).join(" | ")}`);
    await this.#call("tabs.waitSettled", { tab: tab.id, timeoutMs: SETTLE, ...UNDRAWN }).catch(() => {});
    return this.#after(tab, `Chose "${flat(found.picked, 120)}".`, { ok: true }, before);
  }

  async #far(tab: string, words: string): Promise<Outcome> {
    const { result } = await this.#command(tab, "Runtime.evaluate", { expression: `(${FIND})(${JSON.stringify(words)})`, returnByValue: true });
    const { total = 0, spots = [] } = result?.value ?? {};
    if (!total) return { text: `Nothing on the page has “${flat(words)}”.` };
    const scale = this.#memory.scale.get(tab) ?? 1;
    const lines = spots.map((spot: any) => `${spot.tag} "${flat(spot.text, 200)}" at x ${Math.round(spot.x * scale)}, y ${Math.round(spot.y * scale)}`);
    const head = `The page is too long for refs to reach this part, so it was scrolled to the first of ${total} matches. Use x and y here, and look to check.`;
    return { text: clip([head, ...lines].join("\n"), this.room) };
  }

  async #scroll(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const page = await this.#snap(tab.id);
    const [width, height] = page.view;
    const spot = args.ref ? await this.#place(tab.id, args.ref) : { x: width / 2, y: height / 2 };
    if (!args.to && !args.ref) throw new Error("Give a direction or a ref.");
    if (args.to) {
      const far = Math.min(Math.max(args.screens ?? 0.8, 0.05), 12);
      const across = args.to === "left" || args.to === "right";
      const ends = args.to === "top" || args.to === "bottom";
      const sign = args.to === "up" || args.to === "left" || args.to === "top" ? -1 : 1;
      const step = ends ? 10_000 : Math.min((across ? width : height) * far, 10_000);
      for (let turn = 0; turn < (ends ? 10 : 1); turn++) {
        const x = Math.min(Math.max(spot.x, 1), width - 1);
        const y = Math.min(Math.max(spot.y, 1), height - 1);
        await this.#call("tabs.input", { tab: tab.id, action: "wheel", x, y, deltaX: across ? sign * step : 0, deltaY: across ? 0 : sign * step });
      }
    }
    await this.#call("tabs.waitSettled", { tab: tab.id, timeoutMs: 2000, ...UNDRAWN }).catch(() => {});
    const now = await this.#snap(tab.id);
    const at = (each: Page) => each.rows.map((row) => row.box?.slice(0, 2).map(Math.round).join()).join(";");
    const still = args.to && at(page) === at(now) ? "It didn't scroll: it's already at the end, or another area scrolls. " : "";
    const rows = now.rows.filter((row) => counts(row) && !row.offscreen);
    return { text: `${still}On screen now:\n${this.#told(tab.id, now, rows, 0, Math.min(this.room, 6000), false)}` };
  }

  async #point(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    const before = await this.#there();
    const scale = this.#memory.scale.get(tab.id) ?? 1;
    if (args.how === "draw") {
      const points = pointsIn(args.path ?? "").map(({ x, y }) => ({ x: x / scale, y: y / scale }));
      if (points.length < 2) throw new Error("Give path at least two points, such as 120,80 160,90.");
      return this.#after(tab, "Drew along the path.", await this.#act(tab, { action: "clickBatch", mode: "stroke", points, delayMs: 12 }), before);
    }
    const from = args.ref ? await this.#place(tab.id, args.ref) : this.#spot(tab.id, args.x, args.y);
    if (!from) throw new Error("Give a ref, or both x and y.");
    if (args.how === "hover") {
      await this.#call("tabs.input", { tab: tab.id, action: "move", x: Math.max(from.x, 0), y: Math.max(from.y, 0) });
      await this.#call("tabs.waitSettled", { tab: tab.id, timeoutMs: 1500, ...UNDRAWN }).catch(() => {});
      return this.#after(tab, "The pointer is there now.", { ok: true }, before);
    }
    const to = args.to_ref ? await this.#place(tab.id, args.to_ref) : this.#spot(tab.id, args.to_x, args.to_y);
    if (!to) throw new Error("Give to_ref, or both to_x and to_y.");
    const start = args.ref && args.to_ref ? await this.#still(tab.id, args.ref, from) : from;
    const points = Array.from({ length: 13 }, (_, at) => ({
      x: start.x + ((to.x - start.x) * at) / 12,
      y: start.y + ((to.y - start.y) * at) / 12,
    }));
    return this.#after(tab, "Dragged it there.", await this.#act(tab, { action: "clickBatch", mode: "stroke", points, delayMs: 16 }), before);
  }

  async #still(tab: string, ref: string, was: { x: number; y: number }): Promise<{ x: number; y: number }> {
    const page = await this.#snap(tab);
    const box = page.rows.find((row) => row.ref === ref)?.box;
    if (!box) return was;
    const at = { x: box[0] + box[2] / 2, y: box[1] + box[3] / 2 };
    const inside = at.x >= 0 && at.y >= 0 && at.x <= page.view[0] && at.y <= page.view[1];
    if (!inside) throw new Error("Both ends of the drag must fit on the screen at once. Scroll so both show, then try again.");
    return at;
  }

  async #go(args: Args): Promise<Outcome> {
    const tab = await this.#tab(args.tab);
    const way = String(args.to).trim().toLowerCase();
    const from = tab.url;
    if (way === "back" || way === "forward" || way === "reload") {
      const now: any = tab;
      if ((way === "back" && now.canGoBack === false) || (way === "forward" && now.canGoForward === false)) throw new Error(`There's no page to go ${way} to.`);
      await this.#call(`tabs.${way}`, { tab: tab.id });
    } else {
      if (!isWeb(tab) && !this.#held.has(tab.id)) throw new Error("That tab isn't a web page. Use open_page instead.");
      await this.#call("tabs.navigate", { tab: tab.id, url: await this.#address(args.to, tab.url) });
    }
    this.#memory.seen.delete(tab.id);
    await this.#loaded(tab.id, way === "reload" ? "" : from);
    const page = await this.#page(tab.id);
    return { text: `The page is now:\n${await this.#shown(page.id)}` };
  }

  async #wait(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    const most = Math.min(Math.max(args.seconds ?? 10, 0.1), 30) * 1000;
    if (!this.#memory.seen.has(tab.id)) await this.#snap(tab.id);
    const before = await this.#there();
    const until = Date.now() + most;
    const wanted = flat(args.text).toLowerCase();
    if (!wanted) await wait(most);
    const was = this.#memory.seen.get(tab.id) as Seen;
    while (wanted) {
      const page = await this.#snap(tab.id);
      if (page.rows.some((row) => says(row).toLowerCase().includes(wanted))) break;
      if (Date.now() > until) return { text: `“${flat(args.text)}” didn't show up in ${Math.round(most / 1000)} seconds.`, failed: true };
      await wait(400);
    }
    this.#memory.seen.set(tab.id, was);
    return this.#after(tab, wanted ? `“${flat(args.text)}” is on the page.` : "Waited.", { ok: true }, before);
  }

  async #session(tab: string): Promise<number> {
    if (this.#over) throw new Error("Stopped by the person.");
    const held = this.#sessions.get(tab);
    if (held !== undefined) return held;
    while (this.#sessions.size >= MOST_SESSIONS) {
      const [oldest, session] = this.#sessions.entries().next().value as [string, number];
      this.#sessions.delete(oldest);
      heard.delete(session);
      await detach(session).catch(() => {});
    }
    const { session } = await attach(tab);
    if (this.#over) {
      await detach(session).catch(() => {});
      throw new Error("Stopped by the person.");
    }
    gone.add(this.#lost);
    this.#sessions.set(tab, session);
    heard.set(session, []);
    return session;
  }

  async #command(tab: string, method: string, params: Args): Promise<any> {
    const session = await this.#session(tab);
    const answer: any = await within(send(session, method, params, null as any), SCRIPT, "The page didn't answer in 15 seconds. It may be busy, or have a dialog open.");
    if (answer?.error) throw new Error(`${method}: ${answer.error.message ?? "it failed"}`);
    return answer?.result ?? {};
  }

  async #on(tab: string, ref: string, body: string, values: unknown[]): Promise<any> {
    const page = await this.#snapKeeping(tab);
    const row = page.rows.find((each) => each.ref === ref);
    if (!row) throw new Error(`${ref} isn't on the page any more. Use read_page.`);
    if (!row.node) throw new Error(`${ref} can't be reached this way. Use a ref of a control, or run_script.`);
    const { object } = await this.#command(tab, "DOM.resolveNode", { backendNodeId: row.node });
    return this.#called(tab, object?.objectId, body, values);
  }

  async #snapKeeping(tab: string): Promise<Page> {
    const was = this.#memory.seen.get(tab);
    const page = await this.#snap(tab);
    if (was) this.#memory.seen.set(tab, was);
    return page;
  }

  async #called(tab: string, objectId: string | undefined, body: string, values: unknown[]): Promise<any> {
    if (!objectId) throw new Error("That element wasn't found.");
    const { result, exceptionDetails } = await this.#command(tab, "Runtime.callFunctionOn", {
      objectId,
      functionDeclaration: body,
      arguments: values.map((value) => ({ value })),
      returnByValue: true,
      userGesture: true,
    });
    if (exceptionDetails) throw new Error(thrown(exceptionDetails));
    return result?.value;
  }

  async #inspect(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    this.#known(tab.id, args);
    let found: any = null;
    if (args.ref) found = await this.#on(tab.id, args.ref, LOOK_INSIDE, []);
    else {
      const selector = args.selector || "body";
      const { result, exceptionDetails } = await this.#command(tab.id, "Runtime.evaluate", {
        expression: `document.querySelector(${JSON.stringify(selector)})`,
      });
      if (exceptionDetails) throw new Error(thrown(exceptionDetails));
      if (!result?.objectId) throw new Error(`Nothing on the page matches ${flat(selector, 120)}.`);
      found = await this.#called(tab.id, result.objectId, LOOK_INSIDE, []);
    }
    const styles = Object.entries(found?.styles ?? {}).map(([name, value]) => `${name}: ${flat(value, 160)}`).join("; ");
    return { text: clip(`${found?.path}\nBox: ${found?.box?.join(", ")}\nStyles: ${styles}\nHTML:\n${found?.html}`, this.room) };
  }

  async #logs(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    const raw: any = await this.#call("tabs.diagnostics", { tab: tab.id, limit: 200, ...(args.problems ? { onlyErrors: true } : {}) });
    const wanted = flat(args.find).toLowerCase();
    const entries = [
      ...(raw?.console ?? []).map((entry: any) => ({
        seq: Number(entry.seq),
        line: `console ${entry.level}: ${flat(entry.message, 500)}${entry.source ? ` (${flat(entry.source, 160)}:${entry.line ?? 0})` : ""}`,
      })),
      ...(raw?.network ?? []).map((entry: any) => ({
        seq: Number(entry.seq),
        line: `${entry.method} ${flat(entry.url, 300)} ${entry.status || entry.netError || "pending"} ${entry.type ?? ""} ${entry.durationMs ?? 0} ms${entry.failed ? " FAILED" : ""}`,
      })),
    ].sort((a, b) => a.seq - b.seq);
    const lines = entries.map((entry) => entry.line).filter((line) => !wanted || line.toLowerCase().includes(wanted));
    let used = 0;
    let from = lines.length;
    while (from > 0 && used + lines[from - 1].length < this.room) used += lines[--from].length + 1;
    const older = from > 0 ? `${from} older entries aren't shown. Use find to narrow them.\n` : "";
    return { text: older + (lines.slice(from).join("\n") || "Nothing is recorded.") };
  }

  async #script(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    await this.#secrets(tab);
    if (!this.#memory.seen.has(tab.id)) await this.#snap(tab.id);
    const before = await this.#there();
    const ran = await this.#watched(tab.id, this.#evaluated(tab.id, args.code));
    if ("dialog" in ran) return { text: `The script is waiting. ${opened(ran.dialog)}` };
    const answer = ran.done;
    if (answer.exceptionDetails) return { text: `It threw: ${flat(thrown(answer.exceptionDetails), 2000)}`, failed: true };
    const { result } = answer;
    const value = result?.value !== undefined ? result.value : (result?.unserializableValue ?? result?.description);
    const shown = value === undefined ? "undefined" : typeof value === "string" ? value : JSON.stringify(value, null, 1);
    await this.#call("tabs.waitSettled", { tab: tab.id, timeoutMs: 1500, ...UNDRAWN }).catch(() => {});
    return this.#after(tab, `Result:\n${clip(shown, Math.floor(this.room * 0.7))}`, { ok: true, navigated: answer.moved === true }, before);
  }

  async #secrets(tab: Tab): Promise<void> {
    const { result } = await this.#command(tab.id, "Runtime.evaluate", { expression: FILLED, returnByValue: true });
    if (result?.value !== true) return;
    const site = /^https?:\/\/[^/?#]*/i.exec(tab.url)?.[0] ?? tab.url;
    await this.#allow(`secrets ${site}`, `Let the chat run code on ${flat(site, 80)}?`, "A password is filled in on this page, and code can read it.");
  }

  async #evaluated(tab: string, code: string): Promise<any> {
    const returns = /(?:^|[\s;{}])return\b/.test(code) && !/^\s*(?:async\s+)?(?:function\b|\()/.test(code);
    const asked = { expression: stoppable(code, returns), replMode: !returns, awaitPromise: true, userGesture: true };
    const session = await this.#session(tab);
    this.#scripted.add(session);
    const began = Date.now();
    try {
      return await this.#command(tab, "Runtime.evaluate", { ...asked, returnByValue: true, generatePreview: false, timeout: BLOCKS });
    } catch (error) {
      if (this.#over) throw error;
      if (error instanceof Late) {
        await halt(session);
        throw new Error("The script was still running after 15 seconds, so it was stopped. What it had done by then stays done. Check the page before you run it again, and do less in one go.");
      }
      if (Date.now() - began >= BLOCKS && /terminated|internal error/i.test(said(error))) throw new Error("The script blocked the page for 5 seconds, so it was ended. Do less in one go, or await between the steps.");
      if (/navigated|context was destroyed|context with specified id/i.test(said(error))) return { result: {}, moved: true };
      if (/by value|too long|reference chain/i.test(said(error))) {
        return { result: { value: "It ran, but the result can't be written as JSON. Return plain values, such as text or numbers." } };
      }
      throw error;
    }
  }

  #params(typed: string | undefined): Args {
    try {
      const value = typed?.trim() ? JSON.parse(typed) : {};
      if (value && typeof value === "object" && !Array.isArray(value)) return value;
    } catch {}
    throw new Error("params must be a JSON object.");
  }

  async #devtools(args: Args): Promise<Outcome> {
    const method = String(args.method).trim();
    if (!/^[A-Za-z]+\.[A-Za-z]+$/.test(method)) throw new Error("method looks like DOM.getDocument.");
    const params = this.#params(args.params);
    const tab = await this.#page(args.tab);
    await this.#secrets(tab);
    if (REACHES.test(method)) {
      await this.#allow("", `Let the chat run ${method}?`, "It reaches past this page: cookies, storage or other tabs.");
    }
    const result = await this.#command(tab.id, method, params);
    const session = this.#sessions.get(tab.id) ?? -1;
    const events = (heard.get(session) ?? []).splice(0).map((each) => `${each.method} ${flat(JSON.stringify(each.params ?? {}), 400)}`);
    const text = clip(JSON.stringify(result), this.room);
    return { text: events.length > 0 ? `${text}\nEvents:\n${clip(events.join("\n"), Math.floor(this.room / 3))}` : text };
  }

  async #answer(args: Args): Promise<Outcome> {
    const tab = await this.#page(args.tab);
    const open = await this.#dialog(tab.id);
    if (!open) throw new Error("There's no dialog the chat can answer. If one is open, the person has to.");
    const before = await this.#there();
    await this.#call("tabs.answerDialog", { tab: tab.id, id: open.id, accept: args.accept, ...(args.text !== undefined ? { promptText: args.text } : {}) });
    await this.#call("tabs.waitSettled", { tab: tab.id, timeoutMs: SETTLE, ...UNDRAWN }).catch(() => {});
    const waiting = await this.#dialog(tab.id);
    if (waiting) return { text: `Answered. ${opened(waiting)}` };
    await this.#dialogs(tab.id, false).catch(() => {});
    return this.#after(tab, args.accept ? "Chose OK." : "Chose Cancel.", { ok: true }, before);
  }

  async #ask(args: Args): Promise<Outcome> {
    const reply = await this.owner.ask({ kind: args.kind, text: flat(args.message, 1000), detail: "" });
    const refused = reply === "no";
    if (args.kind === "approve") return { text: refused ? "The person said no. Don't do it." : "The person said yes.", refused };
    if (refused) return { text: "The person skipped this.", refused };
    const page = this.owner.tabs().find((tab) => tab.id === this.#memory.now);
    this.#memory.seen.delete(this.#memory.now);
    return { text: `The person says it's done.${page && isWeb(page) ? " Read the page again before you go on." : ""}` };
  }

  async #methods(args: Args): Promise<Outcome> {
    const all: any[] = await methods();
    const wanted = flat(args.find).toLowerCase().split(" ").filter(Boolean);
    const text = (each: any) => `${each.name} ${each.area} ${each.description}`.toLowerCase();
    const open = all.filter((each) => !NEVER.test(each.name) && !SECRET.test(each.name));
    const found = open.filter((each) => wanted.every((word) => text(each).includes(word.replace(/s$/, ""))));
    if (found.length === 0) return { text: `No method matches. Areas: ${[...new Set(open.map((each) => each.area))].join(", ")}.` };
    const row = (each: any) => {
      const needed = new Set(each.params?.required ?? []);
      const fields = Object.entries(each.params?.properties ?? {}).map(([name, field]: [string, any]) => {
        const kind = field?.enum ? field.enum.join("|") : (field?.type ?? "any");
        return `${name}${needed.has(name) ? "" : "?"}: ${flat(kind, 160)}`;
      });
      return `${each.name}(${fields.join(", ")}) → ${flat(each.result, 200)}\n  ${flat(each.description, 260)}`;
    };
    const rows = wanted.length > 0 ? found.map(row) : found.map((each) => `${each.name}: ${flat(each.description, 90)}`);
    return { text: listed(rows, 0, this.room, (next) => `… ${rows.length - next} more. Use find to narrow them.`) };
  }

  async #browser(args: Args): Promise<Outcome> {
    const method = String(args.method).trim();
    const params = this.#params(args.params);
    if (SECRET.test(method)) throw new Error("Saved passwords and autofill details stay out of the chat. Ask the person to fill them in on the page.");
    if (NOT_HERE.test(method)) throw new Error("Use the devtools tool for that.");
    if (NEVER.test(method)) throw new Error(`${flat(method, 60)} can't be used from the chat.`);
    const known = (await methods()).find((each: any) => each?.name === method);
    if (!known) throw new Error(`There's no method ${flat(method, 60)}. Use browser_methods.`);
    const tab = typeof params.tab === "string" ? params.tab : "";
    if (tab) await this.#tab(tab);
    const places = [params.url, params.urls].flat().filter((each) => each !== undefined).map(String);
    if (places.some((place) => /^\s*(?:file|javascript|data|view-source|chrome|devtools)\s*:/i.test(place))) throw new Error("Only web addresses can be opened from the chat.");
    const web = places.every((place) => "url" in placeFor(place));
    const files = method.startsWith("files.") || Boolean(params.fileChooser?.files || params.downloads?.directory);
    const heavy = files || HEAVY.test(method);
    if (heavy || !(web && tab && ON_PAGE.has(method))) {
      const detail = `${flat(known.description, 200)} (${method} ${flat(JSON.stringify(params), heavy ? 2000 : 300)})`;
      const what = files ? "Let the chat use files on this computer?" : known.mutates ? "Let the chat do this in Gaz?" : "Let the chat read this from Gaz?";
      await this.#allow(known.mutates ? "" : `read ${method}`, what, detail, heavy);
    }
    if (method === "tabs.setInterceptors") this.#set.add(tab);
    const answer: any = await this.#call(method, params);
    if (method === "devtools.attach" && typeof answer?.session === "number") this.#own.add(answer.session);
    return { text: clip(JSON.stringify(answer) ?? "Done.", this.room) };
  }
}

const opened = (dialog: any): string =>
  `The page opened a ${dialog.type ?? dialog.kind} dialog: "${flat(dialog.message, 600)}". Nothing else works on this page until you use answer_dialog.`;

function scaleFor([width, height]: [number, number]): number {
  return Math.min(1, EDGE / Math.max(width, height), Math.sqrt(AREA / (width * height)));
}

function thrown(details: any): string {
  return String(details?.exception?.description ?? details?.exception?.value ?? details?.text ?? "it failed");
}

function refusal(details: any): string {
  if (details?.blocked) {
    const blocker = details.blocker;
    const way = details.dismiss ? ` ${details.dismiss.ref} ${nameOf(details.dismiss)} may close it.` : "";
    return `${nameOf(details.target) || "it"} is covered by ${blocker?.ref ?? ""} ${nameOf(blocker)}.${way} Deal with that first, or use force.`;
  }
  const why = String(details?.reason ?? "");
  if (why === "unverified") return "that point is outside the view, or the page didn't confirm what is there. Scroll, or use a ref.";
  if (why === "moved") return "it moved while the pointer was on its way. Try again.";
  return flat(why, 300) || "the page didn't take it. Read the page again and try another way.";
}
