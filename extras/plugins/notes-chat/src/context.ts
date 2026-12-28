import { attach, detach, send } from "ardia/cdp";
import { entryOf, openTabs, pageOf, readEntry, shownTitle, textOf } from "./store";
import type { Tab } from "./store";
import { clipped } from "./transcript";
import type { Source } from "./transcript";

const READ_WITHIN = 6000;
const PAGE_TEXT = `(() => {
  const main = document.querySelector("main, [role=main]");
  const part = main ? main.innerText : "";
  const all = document.body ? document.body.innerText : "";
  return (part.length > 1500 ? part : all).slice(0, 400000);
})()`;

export const isWeb = (tab: Tab): boolean => /^https?:\/\//i.test(tab.url) && !tab.private;
export const isNote = (tab: Tab): boolean => pageOf(tab).startsWith("note-");
export const readable = (tab: Tab): boolean => isWeb(tab) || (isNote(tab) && Boolean(entryOf(pageOf(tab))));

export function chatTab(chat: string): Tab | undefined {
  const mine = openTabs().filter((tab) => pageOf(tab) === chat);
  return mine.find((tab) => tab.active) ?? mine.find((tab) => tab.splitId) ?? mine[0];
}

export function beside(chat: string): Tab[] {
  const mine = chatTab(chat);
  if (!mine?.splitId) return [];
  return openTabs().filter(
    (tab) => tab.splitId === mine.splitId && tab.windowId === mine.windowId && tab.id !== mine.id && readable(tab),
  );
}

export function choices(chat: string, shared: Tab[]): Tab[] {
  const mine = chatTab(chat);
  const taken = new Set(shared.map((tab) => tab.id));
  return openTabs()
    .filter((tab) => readable(tab) && !taken.has(tab.id) && (!mine || tab.windowId === mine.windowId))
    .slice(0, 100);
}

export function tabTitle(tab: Tab): string {
  const entry = isNote(tab) ? entryOf(pageOf(tab)) : undefined;
  return entry ? shownTitle(entry) : tab.title || tab.url;
}

async function pageText(tab: Tab): Promise<string> {
  const { session } = await attach(tab.id);
  let timer = 0;
  try {
    const late = new Promise<never>((_, refuse) => {
      timer = setTimeout(() => refuse(new Error("the page took too long to read")), READ_WITHIN) as unknown as number;
    });
    const asked = send(session, "Runtime.evaluate", { expression: PAGE_TEXT, returnByValue: true }, null as any);
    const answer: any = await Promise.race([asked, late]);
    const refused = answer?.error?.message ?? answer?.result?.exceptionDetails?.text;
    if (refused) throw new Error(refused);
    const text = answer?.result?.result?.value;
    return typeof text === "string" ? text.replace(/\n{3,}/g, "\n\n").trim() : "";
  } finally {
    clearTimeout(timer);
    detach(session).catch(() => {});
  }
}

export async function read(tab: Tab): Promise<Source> {
  const entry = isNote(tab) ? entryOf(pageOf(tab)) : undefined;
  if (entry) {
    await readEntry(entry);
    return { kind: "note", title: shownTitle(entry), url: "", ...clipped(textOf(entry.id) ?? "") };
  }
  const text = await pageText(tab).catch((error: unknown) => {
    console.warn(`a page wasn't read: ${String(error)}`);
    return "";
  });
  return { kind: "page", title: tab.title || tab.url, url: tab.url, ...clipped(text) };
}
