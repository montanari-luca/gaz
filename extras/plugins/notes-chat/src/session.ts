import { said, stream } from "./ask";
import type { Live } from "./ask";
import { beside, chatTab, isNote, read, readable, tabTitle } from "./context";
import { chatRequest, endingNote, explain, readEvent, unreachable } from "./providers";
import type { Provider } from "./providers";
import { choiceFrom, choose, keyOf, lastChoice, providerOf } from "./settings";
import type { Choice } from "./settings";
import {
  changed,
  entryOf,
  isNew,
  isUnnamed,
  make,
  openTabs,
  pageOf,
  putText,
  readEntry,
  rename,
  showQuietly,
  textOf,
} from "./store";
import type { Entry, Tab } from "./store";
import { EventStream } from "./stream";
import { SYSTEM, alreadyShared, messagesFrom, partsOf, titleFrom, turnsOf, written } from "./transcript";
import type { Edit, Message, Source } from "./transcript";

const FLUSH = 50;
const SAVE_EVERY = 3000;

export class Session {
  messages: Message[] = [];
  choice: Choice | null = null;
  draft = "";
  busy = false;
  thinking = false;
  focus: number;
  added: string[] = [];
  left = new Set<string>();
  readonly entry: Entry;
  #run = 0;
  #live: Live | null = null;
  #flushing = false;
  #savedAt = 0;
  #note = "";

  constructor(entry: Entry) {
    this.entry = entry;
    this.focus = isNew(entry.id) ? 1 : 0;
    try {
      const saved = JSON.parse(textOf(entry.id) || "{}");
      this.messages = messagesFrom(saved.messages);
      this.choice = choiceFrom(saved.choice);
    } catch {
      this.messages = [];
    }
  }

  get model(): Choice | null {
    return this.choice && providerOf(this.choice.provider) ? this.choice : lastChoice();
  }

  shared(): Tab[] {
    const near = beside(this.entry.id).filter((tab) => !this.left.has(tab.id));
    const taken = new Set(near.map((tab) => tab.id));
    const more = openTabs().filter((tab) => this.added.includes(tab.id) && !taken.has(tab.id) && readable(tab));
    return [...near, ...more];
  }

  share(tab: string): void {
    this.left.delete(tab);
    if (!this.added.includes(tab)) this.added = [...this.added, tab];
    this.tell();
  }

  unshare(tab: string): void {
    this.left.add(tab);
    this.added = this.added.filter((each) => each !== tab);
    this.tell();
  }

  use(choice: Choice): void {
    this.choice = choice;
    this.save();
    this.tell();
    choose(choice).catch((error: unknown) => console.warn(`the model choice wasn't saved: ${said(error)}`));
  }

  tell(): void {
    changed(this.entry.id);
  }

  save(): void {
    this.#savedAt = Date.now();
    if (!entryOf(this.entry.id)) return;
    putText(this.entry, JSON.stringify({ choice: this.choice, messages: this.messages }));
  }

  async send(typed: string): Promise<void> {
    const text = typed.trim();
    if (!text || this.busy || !this.model) return;
    const run = this.#begin();
    this.draft = "";
    const message: Message = { role: "user", text };
    this.messages.push(message);
    if (isUnnamed(this.entry)) rename(this.entry, titleFrom(text, ""));
    this.tell();
    const tabs = this.shared();
    const note = tabs.find(isNote);
    this.#note = note ? pageOf(note) : "";
    const sources = await Promise.all(tabs.map((tab) => this.#read(tab)));
    if (run !== this.#run) return;
    const earlier = this.messages.filter((each) => each !== message);
    const fresh = sources.filter((source) => !alreadyShared(earlier, source));
    if (fresh.length > 0) message.sources = fresh;
    this.save();
    await this.#answer(run);
  }

  async retry(): Promise<void> {
    if (this.busy || !this.model) return;
    while (this.messages[this.messages.length - 1]?.role === "assistant") this.messages.pop();
    if (this.messages.length === 0) return;
    const run = this.#begin();
    this.tell();
    await this.#answer(run);
  }

  stop(): void {
    if (!this.busy) return;
    this.#live?.stop();
    const last = this.messages[this.messages.length - 1];
    if (last?.role === "assistant") last.note = "Stopped.";
    this.#end();
  }

  async undo(message: Message, at: number): Promise<void> {
    const edit = message.edits?.[at];
    const entry = edit ? entryOf(edit.note) : undefined;
    if (!edit || !entry || edit.undone) return;
    await readEntry(entry);
    if (textOf(entry.id) !== edit.after) {
      message.note = "The note has changed since, so it was left as it is.";
    } else {
      putText(entry, edit.before);
      edit.undone = true;
    }
    this.save();
    this.tell();
  }

  #begin(): number {
    this.busy = true;
    this.thinking = false;
    return ++this.#run;
  }

  #end(): void {
    this.#run++;
    this.#live = null;
    this.busy = false;
    this.thinking = false;
    this.save();
    this.tell();
  }

  #read(tab: Tab): Promise<Source> {
    return read(tab).catch(() => ({ kind: "page", title: tabTitle(tab), url: tab.url, text: "", cut: false }));
  }

  #flush(): void {
    if (this.#flushing) return;
    this.#flushing = true;
    setTimeout(() => {
      this.#flushing = false;
      if (this.busy && Date.now() - this.#savedAt > SAVE_EVERY) this.save();
      this.tell();
    }, FLUSH);
  }

  async #answer(run: number): Promise<void> {
    const model = this.model;
    const provider = model ? providerOf(model.provider) : undefined;
    if (!model || !provider) {
      this.#end();
      return;
    }
    let key = "";
    try {
      key = await keyOf(provider.id);
    } catch (error) {
      if (run === this.#run) this.#fail(model, `Your key couldn't be read: ${said(error)}`);
      return;
    }
    if (run !== this.#run) return;
    const turns = turnsOf(this.messages);
    const answer: Message = { role: "assistant", text: "", model: model.name };
    this.messages.push(answer);
    this.tell();
    this.#live = this.#listen(run, provider, answer, stream.bind(null, chatRequest(provider, key, model, SYSTEM, turns)));
  }

  #fail(model: Choice, problem: string): void {
    this.messages.push({ role: "assistant", text: "", model: model.name, problem });
    this.#end();
  }

  #listen(
    run: number,
    provider: Provider,
    answer: Message,
    begin: (on: Parameters<typeof stream>[1]) => Live,
  ): Live {
    const events = new EventStream();
    let status = 0;
    let refusal = "";
    let stop = "";
    let over = false;
    const take = (data: string) => {
      const piece = readEvent(provider, data);
      if (piece.text) {
        answer.text += piece.text;
        this.thinking = false;
      } else if (piece.thinking) this.thinking = true;
      if (piece.stop) stop = piece.stop;
      if (piece.problem) answer.problem = piece.problem;
      if (piece.over) over = true;
    };
    const finish = (problem: string | null) => {
      if (run !== this.#run) return;
      if (status && status !== 200) answer.problem = explain(provider, status, refusal);
      else if (!answer.problem) {
        if (status === 200) events.finish().forEach(take);
        if (problem && !over && !stop) {
          answer.problem = answer.text
            ? "The connection dropped before the answer was finished."
            : unreachable(provider, problem);
        } else if (endingNote(stop)) answer.note = endingNote(stop);
        else if (!answer.text.trim() && !answer.problem) answer.problem = "The model sent an empty answer.";
      }
      this.#end();
      if (!answer.problem) void this.#write(answer);
    };
    return begin({
      status: (code) => {
        status = code;
      },
      data: (text) => {
        if (run !== this.#run) return;
        if (status !== 200) {
          if (refusal.length < 64_000) refusal += text;
          return;
        }
        try {
          events.push(text).forEach(take);
        } catch (error) {
          this.#live?.stop();
          answer.problem = said(error);
          this.#end();
          return;
        }
        this.#flush();
      },
      end: finish,
    });
  }

  async #write(answer: Message): Promise<void> {
    const edits: Edit[] = [];
    let entry = entryOf(this.#note);
    let made: Entry | null = null;
    for (const part of partsOf(answer.text)) {
      if (part.kind !== "write" || !part.whole) continue;
      if (!entry) {
        entry = make("note", part.title, "", true);
        made = entry;
        this.#note = entry.id;
      }
      await readEntry(entry);
      const before = textOf(entry.id) ?? "";
      const after = written(before, part.how, part.text);
      putText(entry, after);
      if (isUnnamed(entry) && !before.trim() && part.title) rename(entry, part.title);
      edits.push({ note: entry.id, before, after, undone: false });
    }
    if (edits.length === 0) return;
    answer.edits = edits;
    this.save();
    this.tell();
    if (made) await showQuietly(made, chatTab(this.entry.id));
  }
}

const sessions = new Map<string, Session>();

export function sessionOf(entry: Entry): Session | null {
  const known = sessions.get(entry.id);
  if (known) return known;
  if (textOf(entry.id) === undefined) {
    readEntry(entry).catch((error: unknown) => console.warn(`a chat wasn't read: ${said(error)}`));
    return null;
  }
  const session = new Session(entry);
  sessions.set(entry.id, session);
  return session;
}

export function forget(id: string): void {
  sessions.get(id)?.stop();
  sessions.delete(id);
}
