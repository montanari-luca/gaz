import { call } from "ardia/browser";
import { get, set } from "ardia/storage";
import { activate, open } from "ardia/tabs";
import { said } from "./ask";
import { Assist } from "./assist";
import type { Task } from "./assist";
import { changed, kindOf, nameTab, openTabs, pageOf, showReader, tabShowing } from "./store";
import type { Tab } from "./store";

export type Article = {
  url: string;
  title: string;
  byline: string;
  minutes: number;
  dir: "ltr" | "rtl";
  article: boolean;
  truncated: boolean;
  markdown: string;
};
type Place = { tab: string; url: string; title: string };
export type Look = { size: Size; font: "serif" | "sans" };
type Size = (typeof SIZES)[number];

const READERS = "readers";
const MOST_PLACES = 50;
const SETTLE = 500;
const AGAIN = 900;
const SECOND_LOOK = 2000;
const THIN = 1500;
export const SIZES = ["small", "medium", "large", "larger", "largest"] as const;
export const POINTS: Record<Size, number> = { small: 16, medium: 18, large: 20, larger: 23, largest: 26 };

const places = new Map<string, Place>();
const readings = new Map<string, Reading>();
let next = 1;
export let look: Look = { size: "medium", font: "serif" };

const wait = (ms: number): Promise<void> => new Promise((done) => setTimeout(() => done(), ms));
const bare = (url: string): string => url.split("#")[0];
const escaped = (text: string): string => text.replace(/([\\`*_[\]#<>])/g, "\\$1");
export function titled(article: Pick<Article, "title" | "markdown">): string {
  if (!article.title) return article.markdown;
  const [first, ...rest] = article.markdown.split("\n");
  const repeated = first.replace(/^#+\s+/, "").replace(/\\(.)/g, "$1") === article.title;
  return `# ${escaped(article.title)}\n\n${repeated ? rest.join("\n").trimStart() : article.markdown}`;
}
export const legible = (tab: Tab): boolean => /^(?:https?|file):\/\//i.test(tab.url) && !tab.private;
export const hostOf = (url: string): string => /^https?:\/\/(?:www\.)?([^/?#:]+)/i.exec(url)?.[1] ?? "";

async function load(): Promise<void> {
  const saved: any = await get(READERS).catch((error: unknown) => console.warn(`readers weren't read: ${said(error)}`));
  for (const [id, place] of Object.entries<any>(saved?.places ?? {})) {
    const whole = kindOf(id) === "reader" && ["tab", "url", "title"].every((name) => typeof place?.[name] === "string");
    if (whole) places.set(id, { tab: place.tab, url: place.url, title: place.title });
  }
  const known = [...places.keys(), ...openTabs().map(pageOf).filter((id) => kindOf(id) === "reader")];
  next = Math.max(1, Number(saved?.next) || 1, ...known.map((id) => Number(id.split("-")[1]) + 1));
}

export const readersReady: Promise<void> = load();

function keep(id: string, place: Place): void {
  places.delete(id);
  places.set(id, place);
  while (places.size > MOST_PLACES) places.delete(places.keys().next().value as string);
  set(READERS, { next, places: Object.fromEntries(places) }).catch((error: unknown) => console.warn(`a reader's page wasn't saved: ${said(error)}`));
}

export async function readLook(): Promise<void> {
  const values: any = await call("settings.get", { keys: ["readerTextSize", "readerFont"] }).catch(() => null);
  const size = SIZES.find((each) => each === values?.readerTextSize) ?? look.size;
  const font = values?.readerFont === "sans" || values?.readerFont === "serif" ? values.readerFont : look.font;
  if (size === look.size && font === look.font) return;
  look = { size, font };
  changed("look");
}

export async function setLook(wanted: Partial<Look>): Promise<void> {
  const before = look;
  look = { ...look, ...wanted };
  changed("look");
  const values = { readerTextSize: look.size, readerFont: look.font };
  await call("settings.set", { values }).catch((error: unknown) => {
    console.warn(`the reader's look wasn't saved: ${said(error)}`);
    look = before;
    changed("look");
  });
}

function articleFrom(raw: any): Article {
  if (typeof raw?.markdown !== "string") throw new Error("the page's text didn't arrive");
  return {
    url: String(raw.url ?? ""),
    title: String(raw.title ?? ""),
    byline: String(raw.byline ?? ""),
    minutes: Math.max(1, Number(raw.minutes) || 1),
    dir: raw.dir === "rtl" ? "rtl" : "ltr",
    article: raw.article === true,
    truncated: raw.truncated === true,
    markdown: raw.markdown,
  };
}

export class Reading {
  article: Article | null = null;
  problem = "";
  assist: Assist | null = null;
  readonly id: string;
  #at = "";
  #fresh = false;
  #run = 0;
  #shown = false;

  constructor(id: string) {
    this.id = id;
  }

  get place(): Place | undefined {
    return places.get(this.id);
  }

  page(): Tab | undefined {
    const place = this.place;
    if (!place) return undefined;
    const tabs = openTabs();
    const same = tabs.find((tab) => tab.id === place.tab);
    if (same) return same;
    const mine = tabShowing(this.id);
    const moved = tabs.filter((tab) => tab.url === place.url && legible(tab) && tab.windowId === mine?.windowId);
    const found = moved.find((tab) => tab.splitId && tab.splitId === mine?.splitId) ?? moved[0];
    if (found) keep(this.id, { ...place, tab: found.id });
    return found;
  }

  follow(): void {
    const shown = Boolean(tabShowing(this.id));
    if (this.#shown && !shown) {
      this.#run++;
      this.assist?.stop();
      readings.delete(this.id);
      return;
    }
    this.#shown = shown;
    const tab = this.page();
    if (!tab) return;
    if (!legible(tab)) {
      this.#turn("");
      this.problem = "This page has nothing to read. Open a web page here and it shows up.";
      return;
    }
    const moved = bare(tab.url) !== this.#at;
    if (moved) this.#turn(bare(tab.url));
    if (this.#fresh || tab.loading) return;
    if (tab.asleep) {
      this.problem = "This page is asleep. Go to it to read it here.";
      return;
    }
    this.#fresh = true;
    void this.#read(tab, moved ? SETTLE : 0);
  }

  #turn(at: string): void {
    if (this.#at === at) return;
    this.#at = at;
    this.#run++;
    this.#fresh = false;
    this.article = null;
    this.problem = "";
    this.close();
  }

  again(): void {
    this.#at = "";
    this.follow();
    this.#tell();
  }

  async #read(tab: Tab, after: number): Promise<void> {
    const run = ++this.#run;
    this.problem = "";
    const ask = async () => articleFrom(await call("tabs.article", { tab: tab.id }));
    await wait(after);
    if (run !== this.#run) return;
    const answer = await ask().catch(async () => {
      await wait(AGAIN);
      if (run !== this.#run) return null;
      return ask().catch((error: unknown) => {
        console.warn(`a page wasn't read: ${said(error)}`);
        return null;
      });
    });
    if (run !== this.#run) return;
    if (!answer) {
      this.problem = "This page couldn't be read.";
      this.#tell();
      return;
    }
    this.#take(tab, answer);
    if (answer.article && answer.markdown.length >= THIN) return;
    await wait(SECOND_LOOK);
    if (run !== this.#run || this.assist) return;
    const later = await ask().catch(() => null);
    if (run !== this.#run || this.assist || !later || later.markdown.length <= answer.markdown.length) return;
    this.#take(tab, later);
  }

  #take(tab: Tab, article: Article): void {
    this.article = article;
    const title = article.title || tab.title || hostOf(tab.url) || "Reader";
    keep(this.id, { tab: tab.id, url: tab.url, title });
    const mine = tabShowing(this.id);
    if (mine && mine.title !== title) void nameTab(mine.id, title, "reader");
    this.#tell();
  }

  async reopen(): Promise<void> {
    const place = this.place;
    const windowId = tabShowing(this.id)?.windowId;
    if (!place) return;
    const tab = await open(place.url, { windowId, split: "right" }).catch(() => open(place.url, { windowId }));
    if (tab) keep(this.id, { ...place, tab });
    this.again();
  }

  ask(task: Task, picked = ""): void {
    if (!this.article) return;
    this.assist?.stop();
    this.assist = new Assist(task, picked, this.article, () => this.#tell());
    void this.assist.start();
    this.#tell();
  }

  close(): void {
    this.assist?.stop();
    this.assist = null;
    this.#tell();
  }

  #tell(): void {
    changed(this.id);
  }
}

export function readingOf(id: string): Reading {
  const known = readings.get(id);
  if (known) return known;
  const reading = new Reading(id);
  readings.set(id, reading);
  void readLook();
  return reading;
}

export function followPages(): void {
  for (const reading of [...readings.values()]) reading.follow();
}

export async function adoptReader(tab: Tab): Promise<void> {
  await readersReady;
  const title = places.get(pageOf(tab))?.title;
  if (title && (tab.title === "Plugin page" || tab.title === "")) await nameTab(tab.id, title, "reader");
}

export async function newReader(windowId?: string, tabId?: string): Promise<void> {
  await readersReady;
  const tabs = openTabs().filter((tab) => !windowId || tab.windowId === windowId);
  const page = tabs.find((tab) => tab.id === tabId) ?? tabs.find((tab) => tab.active);
  if (!page || !legible(page)) return;
  const beside = tabs.find((tab) => page.splitId && tab.splitId === page.splitId && places.get(pageOf(tab))?.tab === page.id);
  if (beside) {
    await activate(beside.id);
    return;
  }
  const id = `reader-${next++}`;
  keep(id, { tab: page.id, url: page.url, title: page.title });
  await showReader(id, page.title || "Reader", page.windowId);
}
