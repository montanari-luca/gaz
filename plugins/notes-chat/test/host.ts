import { registerHooks } from "node:module";

type Handler = (event: any) => void;
class Bell {
  #heard: Handler[] = [];
  on(handler: Handler): () => void {
    this.#heard.push(handler);
    return () => {};
  }
  ring(event: unknown): void {
    for (const handler of [...this.#heard]) handler(event);
  }
}

export type Ask = { url: string; method: string; headers: Record<string, string>; body?: string; stream?: boolean };
export type Reply = { status: number; body?: string; chunks?: string[]; problem?: string | null; early?: number; hold?: boolean };

export const host = {
  storage: new Map<string, unknown>(),
  files: new Map<string, string>(),
  secrets: new Map<string, string>(),
  tabs: [] as any[],
  pages: new Map<string, string>(),
  asks: [] as Ask[],
  closed: [] as number[],
  slots: [] as any[],
  removed: [] as number[],
  activated: [] as string[],
  opened: [] as any[],
  labels: [] as any[],
  failWrites: 0,
  failReads: 0,
  failOpens: 0,
  items: new Map<string, any>(),
  failItems: 0,
  slowGets: null as null | Promise<void>,
  synced: new Bell(),
  answer: (_ask: Ask): Reply => ({ status: 200, body: "{}" }),
  chunk: new Bell(),
  end: new Bell(),
  fired: new Bell(),
  tabBell: new Bell(),
  calls: [] as { method: string; params: any }[],
  browser: (_method: string, _params: any): unknown => ({}),
  cdp: null as null | ((tab: string, method: string, params: any) => unknown),
  attached: [] as number[],
  detached: [] as number[],
  cdpEvent: new Bell(),
  cdpGone: new Bell(),
  next: 1,
  disk: new Map<string, { bytes: Buffer; modified: number; kind?: string }>(),
  picks: [] as string[],
};
(globalThis as any).fakeHost = host;

export function edit(key: string, value: unknown, from: string, edited = Date.now()): any {
  const item = { key, value: structuredClone(value), version: `v${host.next++}`, edited, copyOf: null, from, stays: null };
  host.items.set(key, item);
  return item;
}

export function editElsewhere(key: string, value: unknown): void {
  edit(key, value, "Desk");
  host.synced.ring({ keys: [key] });
}

const onDisk = (path: string) => {
  const file = host.disk.get(path);
  if (!file) throw new Error(`${path}: No such file`);
  return file;
};
const soon = () => new Promise<void>((done) => setImmediate(done));

const modules: Record<string, Record<string, unknown>> = {
  "ardia/net": {
    chunk: host.chunk,
    end: host.end,
    close: (id: number) => {
      host.closed.push(id);
    },
    fetch: async (url: string, options: any) => {
      const ask = { url, ...options };
      host.asks.push(ask);
      await soon();
      const reply = host.answer(ask);
      if (reply.status === 0) throw new Error(reply.problem ?? "the server couldn't be reached");
      if (!ask.stream) return { status: reply.status, headers: {}, body: reply.body ?? "" };
      const id = host.next++;
      const chunks = reply.chunks ?? [reply.body ?? ""];
      const early = reply.early ?? 0;
      for (const data of chunks.slice(0, early)) host.chunk.ring({ id, data });
      void (async () => {
        await soon();
        for (const data of chunks.slice(early)) {
          host.chunk.ring({ id, data });
          await soon();
        }
        if (!reply.hold) host.end.ring({ id, error: reply.problem ?? null });
      })();
      return { id, status: reply.status, headers: {} };
    },
  },
  "ardia/storage": {
    get: async (key: string) => {
      if (host.failReads-- > 0) throw new Error("the disk is busy");
      return structuredClone(host.storage.get(key) ?? null);
    },
    set: async (key: string, value: unknown) => {
      if (host.failWrites-- > 0) throw new Error("the disk is full");
      host.storage.set(key, structuredClone(value));
    },
    readFile: async (name: string) => host.files.get(name) ?? null,
    writeFile: async (name: string, text: string) => {
      if (host.failWrites-- > 0) throw new Error("the disk is full");
      host.files.set(name, text);
    },
    listFiles: async () => [...host.files.keys()],
    removeFile: async (name: string) => host.files.delete(name),
  },
  "ardia/fs": {
    pickFile: async () => host.picks,
    stat: async (path: string) => {
      const file = onDisk(path);
      return { kind: file.kind ?? "file", size: file.bytes.length, modified: file.modified, created: null, readonly: false };
    },
    readBase64: async (path: string) => onDisk(path).bytes.toString("base64"),
    readText: async (path: string) => onDisk(path).bytes.toString("utf8"),
  },
  "ardia/sync": {
    changed: host.synced,
    list: async () => structuredClone([...host.items.values()].filter((item) => item.value !== null)),
    get: async (key: string) => {
      const found = structuredClone(host.items.get(key));
      await host.slowGets;
      return found && found.value !== null ? found : null;
    },
    put: async (key: string, value: unknown, options: any = {}) => {
      await soon();
      if (host.failItems-- > 0) throw new Error("the disk is full");
      const known = host.items.get(key);
      if (known && known.value !== null && known.version !== options.version && JSON.stringify(known.value) !== JSON.stringify(value)) {
        const copy = `copy-${known.version}`;
        host.items.set(copy, { ...known, key: copy, copyOf: key });
        host.synced.ring({ keys: [copy] });
      }
      return structuredClone(edit(key, value, "Laptop", known ? undefined : options.edited));
    },
    remove: async (key: string) => {
      await soon();
      if (!host.items.has(key)) return false;
      host.items.set(key, { ...host.items.get(key), value: null });
      return true;
    },
  },
  "ardia/secrets": {
    get: async (key: string) => host.secrets.get(key) ?? null,
    set: async (key: string, value: string) => {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(key)) throw new Error("a bad secret name");
      host.secrets.set(key, value);
    },
    remove: async (key: string) => host.secrets.delete(key),
    keys: async () => [...host.secrets.keys()],
  },
  "ardia/chrome": {
    registerSlot: async (slot: unknown) => host.slots.push(slot),
    unregister: async (id: number) => {
      host.removed.push(id);
      return true;
    },
  },
  "ardia/browser": {
    methods: async () => host.browser("methods", {}),
    call: async (method: string, params: any = {}) => {
      host.calls.push({ method, params });
      await soon();
      return host.browser(method, params);
    },
  },
  "ardia/cdp": {
    attach: async (tab: string) => {
      host.attached.push(Number(tab.slice(1)));
      return { session: Number(tab.slice(1)), targetId: "t" };
    },
    detach: async (session: number) => {
      host.detached.push(session);
      return true;
    },
    event: host.cdpEvent,
    detached: host.cdpGone,
    send: async (session: number, method: string, params: any) => {
      if (host.cdp) return host.cdp(`t${session}`, method, params);
      const text = host.pages.get(`t${session}`);
      if (text === undefined) throw new Error("the page is gone");
      return { result: { result: { type: "string", value: text } } };
    },
  },
  "ardia/tabs": {
    list: () => host.tabs,
    activate: async (tab: string) => {
      host.activated.push(tab);
    },
    close: async (tab: string) => {
      host.tabs = host.tabs.filter((open) => open.id !== tab);
    },
    label: async (tab: string, look: object) => {
      host.labels.push({ tab, ...look });
    },
    navigate: async (tab: string, url: string) => {
      const found = host.tabs.find((open) => open.id === tab);
      if (!found) throw new Error("there's no tab");
      found.url = url;
    },
    open: async (url: string, options: unknown) => {
      if (host.failOpens-- > 0) throw new Error("the window is closing");
      host.opened.push({ url, options });
      return "t99";
    },
    opened: host.tabBell,
    updated: host.tabBell,
    activeChanged: host.tabBell,
  },
  "ardia/shortcuts": { fired: host.fired },
};
(globalThis as any).fakeModules = modules;

registerHooks({
  resolve(specifier, context, next) {
    if (modules[specifier]) return { url: `fake:${specifier}`, shortCircuit: true };
    if (/^\.\/[a-z]+$/.test(specifier)) return next(`${specifier}.ts`, context);
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.startsWith("fake:")) return next(url, context);
    const name = url.slice(5);
    const lines = Object.keys(modules[name]).map(
      (key) => `export const ${key} = globalThis.fakeModules[${JSON.stringify(name)}][${JSON.stringify(key)}];`,
    );
    return { format: "module", source: lines.join("\n"), shortCircuit: true };
  },
});

export async function until(what: string, done: () => boolean): Promise<void> {
  const end = Date.now() + 10_000;
  while (!done()) {
    if (Date.now() > end) throw new Error(`never happened: ${what}`);
    await new Promise((next) => setTimeout(next, 5));
  }
}

export const web = (id: string, url: string, more: object = {}) => ({
  id,
  windowId: "w1",
  url,
  title: `Title ${id}`,
  favicon: null,
  splitId: "s1",
  order: 0,
  active: false,
  private: false,
  asleep: false,
  ...more,
});

export const events = (...values: unknown[]): string[] => values.map((value) => `data: ${typeof value === "string" ? value : JSON.stringify(value)}\n\n`);
export const words = (...texts: string[]): string[] =>
  events(
    ...texts.map((content) => ({ choices: [{ delta: { content }, finish_reason: null }] })),
    { choices: [{ delta: {}, finish_reason: "stop" }] },
    "[DONE]",
  );
