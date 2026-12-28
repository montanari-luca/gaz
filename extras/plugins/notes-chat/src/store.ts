import type { ViewContext } from "ardia/ui";
import { registerSlot, unregister } from "ardia/chrome";
import { get, listFiles, readFile, removeFile, set, writeFile } from "ardia/storage";
import { activate, label, list, navigate, open } from "ardia/tabs";
import { titleFrom } from "./transcript";

export type Kind = "note" | "chat";
export type Entry = { id: string; kind: Kind; title: string; updated: number };
export type Tab = {
  id: string;
  windowId: string;
  url: string;
  title: string;
  favicon: string | null;
  splitId: string | null;
  order: number | null;
  active: boolean;
  private: boolean;
  asleep: boolean;
};
type Index = { next: number; entries: Entry[] };

export const PAGES = "ardia://plugin/notes-chat/";
const INDEX = "index";
const FALLBACK: Record<Kind, string> = { note: "Untitled Note", chat: "New Chat" };
const ICON: Record<Kind, string> = { note: "symbol:note.text", chat: "symbol:bubble.left" };
const SAVE_AFTER = 250;
const MAX_VIEWERS = 32;

const index: Index = { next: 1, entries: [] };
const texts = new Map<string, string>();
const problems = new Map<string, string>();
const reading = new Map<string, Promise<void>>();
const mounted = new Map<string, Promise<number>>();
const named = new Map<string, string>();
const born = new Set<string>();
const listing = new Set<string>();
const leaving = new Set<string>();
const viewers = new Map<string, Map<number, ViewContext<any>>>();

export function watch(cx: ViewContext<any>, topic: string): void {
  const seen = viewers.get(topic) ?? new Map<number, ViewContext<any>>();
  seen.delete(cx.viewId);
  seen.set(cx.viewId, cx);
  while (seen.size > MAX_VIEWERS) seen.delete(seen.keys().next().value as number);
  viewers.set(topic, seen);
}

export function changed(topic: string): void {
  viewers.get(topic)?.forEach((cx) => cx.notify());
}

const wait = (ms: number): Promise<void> => new Promise((done) => setTimeout(() => done(), ms));
const fileOf = (entry: { id: string; kind: Kind }): string =>
  `${entry.id}.${entry.kind === "note" ? "md" : "json"}`;

class Saver {
  #next = new Map<string, () => Promise<void>>();
  #busy = false;
  #writing: { name: string; done: Promise<void> } | null = null;

  put(name: string, write: () => Promise<void>): void {
    this.#next.set(name, write);
    if (!this.#busy) void this.#run();
  }

  async drop(name: string): Promise<void> {
    this.#next.delete(name);
    if (this.#writing?.name === name) await this.#writing.done.catch(() => {});
    this.#next.delete(name);
    if (problems.delete(name)) changed("problems");
  }

  async #run(): Promise<void> {
    this.#busy = true;
    while (this.#next.size > 0) {
      const [name, write] = this.#next.entries().next().value as [string, () => Promise<void>];
      this.#next.delete(name);
      try {
        this.#writing = { name, done: write() };
        await this.#writing.done;
        if (problems.delete(name)) changed("problems");
      } catch (error) {
        const problem = error instanceof Error ? error.message : String(error);
        if (problems.get(name) !== problem) {
          problems.set(name, problem);
          changed("problems");
        }
        if (!this.#next.has(name)) this.#next.set(name, write);
        await wait(2000);
      }
      await wait(SAVE_AFTER);
    }
    this.#busy = false;
  }
}

const saver = new Saver();

export const saveProblem = (): string => problems.values().next().value ?? "";

function saveIndex(): void {
  saver.put(INDEX, () => set(INDEX, { next: index.next, entries: index.entries }));
}

export function saveText(entry: Entry, text: string): void {
  saver.put(fileOf(entry), () => writeFile(fileOf(entry), text));
}

function entriesFrom(saved: any): Entry[] {
  if (!saved || !Array.isArray(saved.entries)) return [];
  return saved.entries.filter(
    (entry: any) =>
      entry && /^(note|chat)-\d{1,9}$/.test(entry.id) && entry.id.startsWith(entry.kind) && typeof entry.title === "string",
  );
}

async function load(): Promise<void> {
  const saved: any = await get(INDEX);
  const files: string[] = await listFiles();
  index.entries = entriesFrom(saved).map((entry) => ({ ...entry, updated: Number(entry.updated) || 0 }));
  const known = new Set(index.entries.map((entry) => entry.id));
  for (const file of files) {
    const found = /^((note|chat)-\d{1,9})\.(md|json)$/.exec(file);
    if (!found || known.has(found[1])) continue;
    known.add(found[1]);
    index.entries.push({ id: found[1], kind: found[2] as Kind, title: "", updated: 0 });
  }
  const highest = index.entries.map((entry) => Number(entry.id.split("-")[1]));
  index.next = Math.max(Number(saved?.next) || 1, ...highest.map((n) => n + 1));
}

let unread = "";
export const loadProblem = (): string => unread;

async function loadUntilRead(): Promise<void> {
  for (;;) {
    try {
      await load();
      unread = "";
      return;
    } catch (error) {
      unread = error instanceof Error ? error.message : String(error);
      changed("problems");
      await wait(3000);
    }
  }
}

export const ready: Promise<void> = loadUntilRead();

export const entries = (kind: Kind): Entry[] =>
  index.entries.filter((entry) => entry.kind === kind && !leaving.has(entry.id)).sort((a, b) => b.updated - a.updated);
export const entryOf = (id: string): Entry | undefined => index.entries.find((entry) => entry.id === id);
export const isUnnamed = (entry: Entry): boolean => !entry.title;
export const isNew = (id: string): boolean => born.has(id);
export const textOf = (id: string): string | undefined => texts.get(id);

export function shownTitle(entry: Entry): string {
  if (entry.title) return entry.title;
  if (entry.kind === "note") return titleFrom(texts.get(entry.id) ?? "", FALLBACK.note);
  return FALLBACK.chat;
}

export function readEntry(entry: Entry): Promise<void> {
  if (texts.has(entry.id)) return Promise.resolve();
  const running = reading.get(entry.id);
  if (running) return running;
  const started = readFile(fileOf(entry))
    .then((text: string | null) => {
      if (!texts.has(entry.id)) texts.set(entry.id, text ?? "");
      changed(entry.id);
    })
    .finally(() => reading.delete(entry.id));
  reading.set(entry.id, started);
  return started;
}

function touch(entry: Entry): void {
  entry.updated = Date.now();
  saveIndex();
  changed(entry.id);
  changed("entries");
}

export function rename(entry: Entry, title: string): void {
  if (entry.title === title) return;
  entry.title = title;
  touch(entry);
  nameSoon(entry);
}

export function putText(entry: Entry, text: string): void {
  if (texts.get(entry.id) === text) return;
  texts.set(entry.id, text);
  saveText(entry, text);
  touch(entry);
  if (entry.kind === "note" && !entry.title) nameSoon(entry);
}

export function make(kind: Kind, title = "", text = "", quietly = false): Entry {
  const entry: Entry = { id: `${kind}-${index.next++}`, kind, title, updated: Date.now() };
  index.entries.push(entry);
  if (!quietly) born.add(entry.id);
  texts.set(entry.id, text);
  if (text) saveText(entry, text);
  saveIndex();
  changed("entries");
  return entry;
}

export async function remove(entry: Entry): Promise<void> {
  if (!index.entries.includes(entry) || leaving.has(entry.id)) return;
  leaving.add(entry.id);
  changed("entries");
  for (const tab of tabsOf(entry)) {
    const other = entries(entry.kind).find((known) => tabsOf(known).length === 0);
    await turn(tab, other ?? make(entry.kind), Boolean(other)).catch((error: unknown) => console.warn(`a panel stayed on a deleted page: ${String(error)}`));
  }
  index.entries = index.entries.filter((known) => known !== entry);
  leaving.delete(entry.id);
  texts.delete(entry.id);
  saveIndex();
  changed("entries");
  tidy();
  await saver.drop(fileOf(entry));
  await removeFile(fileOf(entry));
}

export async function turn(tab: Tab, entry: Entry, listed = false): Promise<void> {
  await mount(entry);
  if (listed) listing.add(entry.id);
  await navigate(tab.id, `${PAGES}${entry.id}`);
  await dress(entry, tab.id);
}

export const opensListed = (id: string): boolean => listing.delete(id);

export function tidy(): void {
  const shown = new Set(openTabs().map(pageOf));
  for (const [id, handle] of mounted) {
    if (entryOf(id) || shown.has(id)) continue;
    mounted.delete(id);
    handle.then((known) => unregister(known)).catch(() => {});
  }
}

export const openTabs = (): Tab[] => list() as Tab[];
export const pageOf = (tab: { url: string }): string =>
  tab.url.startsWith(PAGES) ? tab.url.slice(PAGES.length) : "";
export function tabShowing(id: string): Tab | undefined {
  const mine = openTabs().filter((tab) => pageOf(tab) === id);
  return mine.find((tab) => tab.active) ?? mine.find((tab) => tab.splitId) ?? mine[0];
}

export const tabsOf = (entry: Entry): Tab[] => openTabs().filter((tab) => pageOf(tab) === entry.id);

export function mount(entry: Pick<Entry, "id" | "kind">): Promise<number> {
  const known = mounted.get(entry.id);
  if (known) return known;
  const started = registerSlot({
    slot: "page.root",
    key: `notes-chat/${entry.id}`,
    mode: "replace",
    view: entry.kind === "note" ? "src/note.tsx" : "src/chat.tsx",
    props: { id: entry.id },
  });
  mounted.set(entry.id, started);
  started.catch(() => mounted.delete(entry.id));
  return started;
}

export async function pick(entry: Entry, from: Tab | undefined): Promise<boolean> {
  const { windowId, splitId } = from ?? {};
  const beside = tabsOf(entry).find((tab) => tab.windowId === windowId && tab.splitId && tab.splitId === splitId);
  if (from && !beside) {
    await turn(from, entry);
    return true;
  }
  await (beside ? activate(beside.id) : show(entry, { windowId }));
  return false;
}

export async function show(
  entry: Entry,
  where: { windowId?: string; beside?: boolean } = {},
): Promise<void> {
  await mount(entry);
  const already = tabsOf(entry).find((tab) => !where.windowId || tab.windowId === where.windowId);
  if (already) {
    await activate(already.id);
    return;
  }
  const url = `${PAGES}${entry.id}`;
  const windowId = where.windowId;
  const tab = await open(url, where.beside ? { windowId, split: "right" } : { windowId }).catch((error: unknown) => {
    if (!where.beside) throw error;
    return open(url, { windowId });
  });
  if (tab) await dress(entry, tab);
}

export async function showQuietly(entry: Entry, near: Tab | undefined): Promise<void> {
  await mount(entry);
  if (!near || tabsOf(entry).length > 0) return;
  const { windowId } = near;
  const front = openTabs().find((tab) => tab.windowId === windowId && tab.active);
  const onScreen = front?.id === near.id || Boolean(front?.splitId && front.splitId === near.splitId);
  const url = `${PAGES}${entry.id}`;
  const behind = { windowId, background: true, after: near.id };
  const tab = await (onScreen
    ? open(url, { windowId, background: true, split: "right" }).catch(() => open(url, behind))
    : open(url, behind));
  if (tab) await dress(entry, tab);
}

async function dress(entry: Entry, tab: string): Promise<void> {
  const title = shownTitle(entry);
  named.set(tab, title);
  await label(tab, { title, icon: ICON[entry.kind] }).catch((error: unknown) => console.warn(`a tab wasn't named: ${String(error)}`));
}

const naming = new Set<string>();

function nameSoon(entry: Entry): void {
  if (naming.has(entry.id)) return;
  naming.add(entry.id);
  setTimeout(() => {
    naming.delete(entry.id);
    const title = shownTitle(entry);
    for (const tab of tabsOf(entry)) {
      const ours = named.get(tab.id);
      if (ours !== title && (ours === undefined || ours === tab.title)) void dress(entry, tab.id);
    }
  }, 500);
}

export async function adopt(tab: Tab | null | undefined): Promise<void> {
  const id = tab ? pageOf(tab) : "";
  if (!tab || !id) return;
  await ready;
  const entry = entryOf(id);
  if (!entry) {
    const kind = /^(note|chat)-\d{1,9}$/.exec(id)?.[1];
    if (kind) await mount({ id, kind: kind as Kind });
    return;
  }
  await mount(entry);
  if (named.has(tab.id)) return;
  await readEntry(entry);
  const title = shownTitle(entry);
  if (tab.title === title) named.set(tab.id, title);
  else if (tab.title === "Plugin page" || tab.title === "") await dress(entry, tab.id);
}
