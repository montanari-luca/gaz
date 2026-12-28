import { fired } from "ardia/shortcuts";
import { activeChanged, opened, updated } from "ardia/tabs";
import { adopt, changed, make, openTabs, ready, show, tidy } from "./store";
import type { Tab } from "./store";
import "./session";

const adoptQuietly = (tab: Tab | null) => {
  adopt(tab).catch((error: unknown) => console.warn(`a page wasn't set up: ${String(error)}`));
};

async function start(kind: "note" | "chat", windowId?: string): Promise<void> {
  await ready;
  await show(make(kind), { windowId, beside: true });
}

fired.on((event: { command: string; windowId?: string }) => {
  if (event.command === "notes-chat.new-note") void start("note", event.windowId);
  if (event.command === "notes-chat.new-chat") void start("chat", event.windowId);
});

for (const event of [opened, updated, activeChanged]) {
  event.on((tab: Tab | null) => {
    adoptQuietly(tab);
    changed("tabs");
    tidy();
  });
}

void ready.then(() => openTabs().forEach(adoptQuietly));
