import type { ViewContext } from "ardia/ui";
import { registerSlot, unregister } from "ardia/chrome";
import { get, listFiles, readFile, removeFile, set, writeFile } from "ardia/storage";
import { activate, label, list, navigate, open } from "ardia/tabs";
import { Synced, isKey, keyOf, newKey } from "./synced";
import type { Item } from "./synced";
import { titleFrom } from "./transcript";

export type Kind = "note" | "chat";
export type PageKind = Kind | "reader";
export type Entry = {
  id: string;
  kind: Kind;
  title: string;
  updated: number;
  key?: string;
  copyOf?: string | null;
  from?: string | null;
  stays?: Item["stays"];
};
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
  loading?: boolean;
};
type Index = { next: number; entries: Entry[] };

export const PAGES = "ardia://plugin/notes-chat/";
const INDEX = "index";
const FALLBACK: Record<Kind, string> = { note: "Untitled Note", chat: "New Chat" };
const ICON: Record<PageKind, string> = { note: "symbol:note.text", chat: "symbol:bubble.left", reader: "symbol:text.justify" };
const VIEW: Record<PageKind, string> = { note: "src/note.tsx", chat: "src/chat.tsx", reader: "src/reader.tsx" };
const SAVE_AFTER = 250;
const MAX_VIEWERS = 32;

const index: Index = { next: 1, entries: [] };
const texts = new Map<string, string>();
const problems = new Map<string, string>();
const reading = new Map<string, Promise<void>>();
const mounted = new Map<string, Promise<number[]>>();
const named = new Map<string, string>();
const born = new Set<string>();
const listing = new Set<string>();
const panels = new Map<string, string>();
const leaving = new Set<string>();
const opening = new Set<string>();
const pages = new Map<string, string>();
const replaced = new Map<string, { text: string; version: string }>();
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

  has(name: string): boolean {
    return this.#next.has(name) || this.#writing?.name === name;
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
      } finally {
        this.#writing = null;
      }
      await wait(SAVE_AFTER);
    }
    this.#busy = false;
  }
}

const saver = new Saver();

export const saveProblem = (): string => problems.values().next().value ?? "";

const noteWith = (key: string): Entry | undefined => index.entries.find((entry) => entry.key === key);
const synced = new Synced((key) => {
  const entry = noteWith(key);
  return Boolean(entry && (leaving.has(entry.id) || saver.has(fileOf(entry))));
}, hear);

function take(entry: Entry, item: Item): void {
  Object.assign(entry, { copyOf: item.copyOf, from: item.from, stays: item.stays });
}

function add(item: Item, id: string): void {
  const entry: Entry = { id, kind: "note", title: item.value.title, updated: item.edited, key: item.key };
  take(entry, item);
  index.entries.push(entry);
  texts.set(id, item.value.text);
}

function hear(key: string, item: Item | null, seen?: string): void {
  const entry = noteWith(key);
  if (!item && entry) {
    index.entries = index.entries.filter((known) => known !== entry);
    texts.delete(entry.id);
    replaced.delete(entry.id);
    tidy();
  } else if (item && entry) {
    entry.title = item.value.title;
    entry.updated = item.edited;
    const text = texts.get(entry.id) ?? "";
    if (seen && text !== item.value.text) replaced.set(entry.id, { text, version: seen });
    texts.set(entry.id, item.value.text);
    take(entry, item);
    nameSoon(entry);
  } else if (item) {
    add(item, key);
  }
  changed(entry?.id ?? key);
  changed("entries");
}

const indexWith = (moving: Entry[]) => ({
  next: index.next,
  entries: [...index.entries, ...moving].filter((entry) => !entry.key),
  keys: Object.fromEntries([...index.entries, ...moving].filter((entry) => pages.has(entry.id)).map((entry) => [entry.id, pages.get(entry.id)])),
});

function saveIndex(): void {
  saver.put(INDEX, () => set(INDEX, indexWith([])));
}

function save(entry: Entry): void {
  const file = fileOf(entry);
  const text = () => texts.get(entry.id) ?? "";
  const { key } = entry;
  saver.put(file, async () => {
    if (!key) return writeFile(file, text());
    const item = await synced.save(key, { title: entry.title, text: text() });
    const wasCopy = entry.copyOf;
    take(entry, item);
    changed(entry.id);
    if (wasCopy === item.copyOf) return;
    changed("entries");
    nameSoon(entry);
  });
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
  const items = await synced.all();
  const kept = entriesFrom(saved).map(({ id, kind, title, updated }) => ({ id, kind, title, updated: Number(updated) || 0 }));
  const known = new Set(kept.map((entry) => entry.id));
  for (const file of files) {
    const found = /^((note|chat)-\d{1,9})\.(md|json)$/.exec(file);
    if (!found || known.has(found[1])) continue;
    known.add(found[1]);
    kept.push({ id: found[1], kind: found[2] as Kind, title: "", updated: 0 });
  }
  pages.clear();
  for (const [id, key] of Object.entries(saved?.keys ?? {})) if (isKey(String(key))) pages.set(id, String(key));
  const ids = new Map([...pages].map(([id, key]) => [key, id]));
  index.entries = kept.filter((entry) => entry.kind === "chat");
  for (const item of items) add(item, ids.get(item.key) ?? item.key);
  const highest = kept.map((entry) => Number(entry.id.split("-")[1]));
  index.next = Math.max(Number(saved?.next) || 1, ...highest.map((n) => n + 1));
  await moveIn(kept.filter((entry) => entry.kind === "note"));
  synced.start();
}

async function moveIn(files: Entry[]): Promise<void> {
  if (files.length === 0) return;
  for (const file of files) {
    if (!pages.has(file.id)) pages.set(file.id, keyOf(file.id, file.title, (await readFile(fileOf(file)).catch(newKey)) ?? ""));
  }
  try {
    await set(INDEX, indexWith(files));
  } catch (error) {
    console.warn(`notes stay in their files: ${String(error)}`);
    index.entries.push(...files.filter((file) => !entryOf(file.id)));
    return;
  }
  for (const file of files) {
    await moveOne(file, pages.get(file.id) as string).catch((error: unknown) => {
      console.warn(`${file.id} stays in its file: ${String(error)}`);
      if (!entryOf(file.id)) index.entries.push(file);
    });
  }
  saveIndex();
}

async function moveOne(file: Entry, key: string): Promise<void> {
  const text = (await readFile(fileOf(file))) ?? "";
  const moved = noteWith(key);
  const differs = Boolean(text.trim()) && moved && texts.get(moved.id) !== text;
  if (!moved || differs) {
    const to = moved ? newKey() : key;
    add(await synced.save(to, { title: file.title, text }, file.updated || undefined), moved ? to : file.id);
  }
  await removeFile(fileOf(file));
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
export function kindOf(id: string): PageKind | null {
  if (/^reader-\d{1,9}$/.test(id)) return "reader";
  if (/^chat-\d{1,9}$/.test(id)) return "chat";
  return isKey(id) ? "note" : null;
}
export const isUnnamed = (entry: Entry): boolean => !entry.title;
export const isNew = (id: string): boolean => born.has(id);
export const textOf = (id: string): string | undefined => texts.get(id);

export function shownTitle(entry: Entry): string {
  const title = ownTitle(entry);
  return entry.copyOf ? `${title} (from ${entry.from || "another computer"})` : title;
}

function ownTitle(entry: Entry): string {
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
  if (!entry.key) saveIndex();
  changed(entry.id);
  changed("entries");
}

export function rename(entry: Entry, title: string): void {
  if (entry.title === title) return;
  entry.title = title;
  if (entry.key) save(entry);
  touch(entry);
  nameSoon(entry);
}

function shared(a: string, b: string): number {
  const most = Math.min(a.length, b.length);
  let start = 0;
  while (start < most && a[start] === b[start]) start++;
  let end = 0;
  while (end < most - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  return start + end - Math.max(a.length, b.length);
}

function typedOverOlder(entry: Entry, text: string): void {
  const older = replaced.get(entry.id);
  replaced.delete(entry.id);
  if (!older || !entry.key || shared(text, older.text) <= shared(text, texts.get(entry.id) ?? "")) return;
  synced.sawOnly(entry.key, older.version);
}

export function putText(entry: Entry, text: string): void {
  if (texts.get(entry.id) === text) return;
  typedOverOlder(entry, text);
  texts.set(entry.id, text);
  save(entry);
  touch(entry);
  if (entry.kind === "note" && !entry.title) nameSoon(entry);
}

export function make(kind: Kind, title = "", text = "", quietly = false): Entry {
  const key = kind === "note" ? newKey() : undefined;
  const entry: Entry = { id: key ?? `${kind}-${index.next++}`, kind, title, updated: Date.now(), key };
  index.entries.push(entry);
  if (!quietly) born.add(entry.id);
  texts.set(entry.id, text);
  if (text || key) save(entry);
  if (!key) saveIndex();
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
  await (entry.key ? synced.remove(entry.key) : removeFile(fileOf(entry)));
}

export async function turn(tab: Tab, entry: Entry, listed = false): Promise<void> {
  await mount(entry);
  if (listed) listing.add(entry.id);
  await navigate(tab.id, `${PAGES}${entry.id}`);
  await dress(entry, tab.id);
}

export const opensListed = (id: string): boolean => listing.delete(id);

export function panelOf(id: string): string {
  if (opensListed(id)) panels.set(id, "list");
  return panels.get(id) ?? "";
}

export function showPanel(id: string, panel: string): void {
  if (panelOf(id) === panel) return;
  panels.set(id, panel);
  changed(id);
}

export const turnPanel = (id: string, panel: string): void => showPanel(id, panelOf(id) === panel ? "" : panel);

export function tidy(): void {
  const shown = new Set(openTabs().map(pageOf));
  for (const [id, handle] of mounted) {
    if (entryOf(id) || shown.has(id) || opening.has(id)) continue;
    mounted.delete(id);
    handle.then((known) => Promise.all(known.map((slot) => unregister(slot)))).catch(() => {});
  }
  for (const id of panels.keys()) if (!shown.has(id) && !opening.has(id)) panels.delete(id);
}

export const openTabs = (): Tab[] => list() as Tab[];
export const pageOf = (tab: { url: string }): string =>
  tab.url.startsWith(PAGES) ? tab.url.slice(PAGES.length) : "";
export function tabShowing(id: string): Tab | undefined {
  const mine = openTabs().filter((tab) => pageOf(tab) === id);
  return mine.find((tab) => tab.active) ?? mine.find((tab) => tab.splitId) ?? mine[0];
}

export const tabsOf = (entry: Entry): Tab[] => openTabs().filter((tab) => pageOf(tab) === entry.id);

export function mount(entry: { id: string; kind: PageKind }): Promise<number[]> {
  const known = mounted.get(entry.id);
  if (known) return known;
  const place = (slot: string, view: string) =>
    registerSlot({ slot, key: `notes-chat/${entry.id}`, mode: "replace", view, props: { id: entry.id } });
  const started = Promise.all([
    place("page.root", VIEW[entry.kind]),
    place("page.header", "src/header.tsx"),
    ...(entry.kind === "note" ? [place("page.backdrop", "src/backdrop.tsx")] : []),
  ]);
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
  const tab = await openPage(entry.id, where);
  if (tab) await dress(entry, tab);
}

function openPage(id: string, { windowId, beside }: { windowId?: string; beside?: boolean }): Promise<string | null> {
  const url = `${PAGES}${id}`;
  return open(url, beside ? { windowId, split: "right" } : { windowId }).catch((error: unknown) => {
    if (!beside) throw error;
    return open(url, { windowId });
  });
}

export async function showReader(id: string, title: string, windowId?: string): Promise<void> {
  opening.add(id);
  try {
    await mount({ id, kind: "reader" });
    const tab = await openPage(id, { windowId, beside: true });
    if (tab) await nameTab(tab, title, "reader");
  } finally {
    opening.delete(id);
  }
}

export async function nameTab(tab: string, title: string, kind: PageKind): Promise<void> {
  named.set(tab, title);
  await label(tab, { title, icon: ICON[kind] }).catch((error: unknown) => console.warn(`a tab wasn't named: ${String(error)}`));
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

const dress = (entry: Entry, tab: string): Promise<void> => nameTab(tab, shownTitle(entry), entry.kind);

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
    const kind = kindOf(id);
    if (kind) await mount({ id, kind });
    return;
  }
  await mount(entry);
  if (named.has(tab.id)) return;
  await readEntry(entry);
  const title = shownTitle(entry);
  if (tab.title === title) named.set(tab.id, title);
  else if (tab.title === "Plugin page" || tab.title === "") await dress(entry, tab.id);
}
