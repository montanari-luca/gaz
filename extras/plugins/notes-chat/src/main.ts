import { fired } from "ardia/shortcuts";
import { activeChanged, opened, updated } from "ardia/tabs";
import { adoptReader, followPages, newReader } from "./article";
import { adopt, changed, kindOf, make, openTabs, pageOf, ready, show, tidy } from "./store";
import type { Tab } from "./store";
import "./session";

const adoptQuietly = (tab: Tab | null) => {
  const reader = tab && kindOf(pageOf(tab)) === "reader" ? adoptReader(tab) : null;
  Promise.all([adopt(tab), reader]).catch((error: unknown) => console.warn(`a page wasn't set up: ${String(error)}`));
};

async function start(kind: "note" | "chat", windowId?: string): Promise<void> {
  await ready;
  await show(make(kind), { windowId, beside: true });
}

fired.on((event: { command: string; windowId?: string; tabId?: string }) => {
  if (event.command === "notes-chat.new-note") void start("note", event.windowId);
  if (event.command === "notes-chat.new-chat") void start("chat", event.windowId);
  if (event.command === "notes-chat.new-reader") {
    newReader(event.windowId, event.tabId).catch((error: unknown) => console.warn(`a reader wasn't opened: ${String(error)}`));
  }
});

for (const event of [opened, updated, activeChanged]) {
  event.on((tab: Tab | null) => {
    adoptQuietly(tab);
    followPages();
    changed("tabs");
    tidy();
  });
}

void ready.then(() => openTabs().forEach(adoptQuietly));
