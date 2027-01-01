import { fired } from "ardia/shortcuts";
import { activeChanged, opened, updated } from "ardia/tabs";
import { adoptReader, followPages, newReader } from "./article";
import { SUMMARIZE, sendOpenings, sessionOf } from "./session";
import { settingsReady } from "./settings";
import { adopt, changed, entries, kindOf, make, openTabs, pageOf, pick, ready, show, tabsOf, tidy } from "./store";
import type { Entry, Tab } from "./store";

const adoptQuietly = (tab: Tab | null) => {
  const reader = tab && kindOf(pageOf(tab)) === "reader" ? adoptReader(tab) : null;
  Promise.all([adopt(tab), reader]).catch((error: unknown) => console.warn(`a page wasn't set up: ${String(error)}`));
};

const NEW_TAB = /^(?:$|(?:ardia|gaz|chrome|chrome-native):\/\/newtab\/?$)/i;
const emptyPane = (id?: string): Tab | undefined =>
  id ? openTabs().find((tab) => tab.id === id && NEW_TAB.test(tab.url)) : undefined;

async function place(entry: Entry, windowId?: string, into?: string): Promise<void> {
  const pane = emptyPane(into);
  await (pane ? pick(entry, pane) : show(entry, { windowId, beside: true }));
}

async function start(kind: "note" | "chat", windowId?: string, into?: string): Promise<void> {
  await ready;
  await place(make(kind), windowId, into);
}

async function latestNote(windowId?: string, into?: string): Promise<void> {
  await ready;
  const split = emptyPane(into)?.splitId;
  const away = entries("note").find((note) => !split || !tabsOf(note).some((tab) => tab.splitId === split));
  await place(away ?? make("note"), windowId, into);
}

async function summarize(windowId?: string, into?: string): Promise<void> {
  await Promise.all([ready, settingsReady]);
  const chat = make("chat");
  await place(chat, windowId, into);
  sessionOf(chat)?.askOnceShared(SUMMARIZE);
}

const opens = (what: string, opening: Promise<void>): void => {
  opening.catch((error: unknown) => console.warn(`${what} wasn't opened: ${String(error)}`));
};

fired.on(({ command, windowId, tabId }: { command: string; windowId?: string; tabId?: string }) => {
  if (command === "notes-chat.new-note") opens("a note", start("note", windowId, tabId));
  if (command === "notes-chat.new-chat") opens("a chat", start("chat", windowId, tabId));
  if (command === "notes-chat.latest-note") opens("the latest note", latestNote(windowId, tabId));
  if (command === "notes-chat.summarize") opens("a summary", summarize(windowId, tabId));
  if (command === "notes-chat.new-reader") opens("a reader", newReader(windowId, tabId));
});

for (const event of [opened, updated, activeChanged]) {
  event.on((tab: Tab | null) => {
    adoptQuietly(tab);
    followPages();
    sendOpenings();
    changed("tabs");
    tidy();
  });
}

void ready.then(() => openTabs().forEach(adoptQuietly));
