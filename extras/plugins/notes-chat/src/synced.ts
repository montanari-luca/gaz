import { changed, get, list, put, remove } from "ardia/sync";

export type Note = { title: string; text: string };
export type Item = {
  key: string;
  value: Note;
  version: string;
  edited: number;
  copyOf: string | null;
  from: string | null;
  stays: "tooLong" | "noRoom" | null;
};

type Hear = (key: string, item: Item | null, seen: string | undefined) => void;

const RETRY = 2000;

const chunk = (): string => Math.random().toString(36).slice(2, 10);
export const newKey = (): string => `note-${Date.now().toString(36)}${chunk()}${chunk()}`;
function hash(text: string, seed: number): string {
  let [a, b] = [0xdeadbeef ^ seed, 0x41c6ce57 ^ seed];
  for (let at = 0; at < text.length; at++) {
    const code = text.charCodeAt(at);
    a = Math.imul(a ^ code, 2654435761);
    b = Math.imul(b ^ code, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return `${(b >>> 0).toString(36)}${(a >>> 0).toString(36)}`;
}
export const keyOf = (...about: string[]): string => `note-${hash(about.join("\n"), 1)}${hash(about.join("\n"), 2)}`;
export const isKey = (id: string): boolean => /^[a-z0-9-]{1,64}$/.test(id);

function noteFrom(item: any): Item | null {
  const { title, text } = item?.value ?? {};
  return typeof title === "string" && typeof text === "string" ? { ...item, value: { title, text } } : null;
}

export class Synced {
  #versions = new Map<string, string>();
  #turns = new Map<string, number>();
  #leaving = new Set<string>();
  #asked = new Set<string>();
  #asking = false;
  #started = false;
  readonly #waits: (key: string) => boolean;
  readonly #hear: Hear;

  constructor(waits: (key: string) => boolean, hear: Hear) {
    this.#waits = waits;
    this.#hear = hear;
    changed.on(({ keys }: { keys: string[] }) => this.#ask(keys));
  }

  async all(): Promise<Item[]> {
    const items = ((await list()) as unknown[]).map(noteFrom).filter((item) => item !== null);
    for (const item of items) this.#versions.set(item.key, item.version);
    return items;
  }

  sawOnly(key: string, version: string): void {
    this.#versions.set(key, version);
  }

  start(): void {
    this.#started = true;
    this.#ask([]);
  }

  async save(key: string, note: Note, edited?: number): Promise<Item> {
    this.#turn(key);
    try {
      const item: any = await put(key, note, { version: this.#versions.get(key) ?? null, edited });
      this.#versions.set(key, item.version);
      return item;
    } finally {
      this.#turn(key);
    }
  }

  async remove(key: string): Promise<void> {
    this.#leaving.add(key);
    try {
      await remove(key);
    } finally {
      this.#leaving.delete(key);
      this.#turn(key);
      this.#ask([key]);
    }
  }

  #turn(key: string): void {
    this.#turns.set(key, (this.#turns.get(key) ?? 0) + 1);
  }

  #ask(keys: string[]): void {
    for (const key of keys) this.#asked.add(key);
    if (this.#started && !this.#asking) void this.#answer();
  }

  async #answer(): Promise<void> {
    this.#asking = true;
    while (this.#asked.size > 0) {
      const key = this.#asked.values().next().value as string;
      this.#asked.delete(key);
      const turn = this.#turns.get(key);
      try {
        const found = await get(key);
        if (this.#leaving.has(key) || this.#waits(key)) continue;
        if (turn !== this.#turns.get(key)) {
          this.#asked.add(key);
          continue;
        }
        const item = noteFrom(found);
        if (found && !item) continue;
        const seen = this.#versions.get(key);
        if (item) this.#versions.set(key, item.version);
        else this.#versions.delete(key);
        this.#hear(key, item, seen);
      } catch (error) {
        console.warn(`a note from another computer wasn't read: ${String(error)}`);
        this.#asked.add(key);
        await new Promise<void>((done) => setTimeout(() => done(), RETRY));
      }
    }
    this.#asking = false;
  }
}
