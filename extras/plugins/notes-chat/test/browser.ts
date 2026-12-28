import { host } from "./host.ts";

type Item = { ref: string; role: string; name?: string; value?: string; node?: number; offscreen?: boolean; expanded?: boolean };

export class FakeBrowser {
  rows: Record<string, Item[]> = {};
  dialogs: Record<string, any[]> = {};
  peeks: any[] = [];
  openers: Record<string, string> = {};
  act: (tab: string, params: any) => any = () => ({});
  extra: Record<string, (params: any) => unknown> = {};
  held: string[] = [];
  long = false;
  mode: Record<string, string> = {};

  use(): void {
    host.calls.length = 0;
    host.attached.length = 0;
    host.detached.length = 0;
    host.cdp = null;
    host.browser = (method, params) => this.answer(method, params);
  }

  answer(method: string, params: any): unknown {
    const tab = host.tabs.find((each) => each.id === params.tab);
    if (this.extra[method]) return this.extra[method](params);
    if (method.startsWith("tabs.") && params.tab && (!tab || tab.private)) throw new Error("no_window: There's no such tab.");
    switch (method) {
      case "features.status":
        return { platform: "macos" };
      case "tabs.hold":
        this.held = params.tabs;
        return { held: params.tabs };
      case "tabs.release":
        this.held = [];
        return { released: [] };
      case "tabs.setInterceptors":
        if (params.dialogs) this.mode[params.tab] = params.dialogs.mode;
        return {};
      case "tabs.getInterceptors":
        return { dialogs: this.dialogs[params.tab] ?? [] };
      case "tabs.answerDialog": {
        const dialog = this.dialogs[params.tab].find((each) => each.id === params.id);
        Object.assign(dialog, { answered: true, accepted: params.accept });
        return {};
      }
      case "tabs.snapshot":
        return {
          url: tab.url,
          title: tab.title,
          viewport: [2560, 1440],
          scope: "page",
          truncated: this.long,
          refs: (this.rows[params.tab] ?? []).map((row, at) => ({ depth: 3, box: [10, 40 * at, 100, 20], node: at + 1, ...row })),
        };
      case "tabs.hitTest":
        return { point: [100, 200] };
      case "tabs.screenshot":
        return { data: "UElD", width: 1280, height: 720 };
      case "tabs.act":
        return { ok: true, navigated: false, details: {}, consoleDelta: { entries: [] }, networkDelta: { entries: [] }, ...this.act(params.tab, params) };
      case "tabs.navigate":
        Object.assign(tab, { url: params.url, title: "Moved" });
        return { ok: true };
      case "tabs.diagnostics":
        return { console: [], network: [] };
      case "tabs.list":
        return host.tabs.filter((each) => !each.private).map((each) => ({ ...each, opener: this.openers[each.id] ?? null }));
      case "peek.list":
        return this.peeks;
      case "peek.toTab": {
        const peek = this.peeks.pop();
        host.tabs.push({ id: peek.tab, windowId: "w1", url: peek.url, title: "Peeked", private: false, active: true });
        return { tab: peek.tab };
      }
      case "methods":
        return [
          { name: "bookmarks.search", area: "bookmarks", mutates: false, description: "Find bookmarks", params: { properties: { query: { type: "string" } }, required: ["query"] }, result: "[]" },
          { name: "bookmarks.remove", area: "bookmarks", mutates: true, description: "Remove bookmarks", params: {}, result: "{}" },
          { name: "tabs.reload", area: "tabs", mutates: true, description: "Reload a tab", params: {}, result: "{}" },
          { name: "passwords.list", area: "passwords", mutates: false, description: "Saved passwords", params: {}, result: "[]" },
          { name: "quit", area: "quit", mutates: true, description: "Quit", params: {}, result: "{}" },
        ];
      default:
        return { ok: true };
    }
  }
}

export const used = (method: string) => host.calls.filter((each) => each.method === method);
