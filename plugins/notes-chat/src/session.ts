import { said, stream } from "./ask";
import type { Live } from "./ask";
import { beside, chatTab, isNote, isWeb, read, readable, tabTitle } from "./context";
import { Hands, newMemory } from "./hands";
import type { Question, Reply } from "./hands";
import { endingNote, explain, unreachable } from "./providers";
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
import { toolNamed } from "./tools";
import {
  GUIDE,
  SYSTEM,
  alreadyShared,
  dropPictures,
  makeRoom,
  messagesFrom,
  partsOf,
  saved,
  titleFrom,
  turnsOf,
  unsign,
  written,
} from "./transcript";
import type { Call, Edit, Message, Source, Step } from "./transcript";
import { WHOLE, adjusted, chatRequest, readerFor } from "./wire";
import type { Phase, Reader, Shape } from "./wire";

export type Card = Question & { answer(reply: Reply): void };
type Round = { reader: Reader; status: number; refusal: string; problem: string | null };

const FLUSH = 50;
const SAVE_EVERY = 3000;
const MOST_ROUNDS = 100;
const MOST_PICTURES = 40;
const PICTURE_ROOM = 16_000_000;
const ROOM = 400_000;
const SMALL_ROOM = 48_000;
const AWAY = "Paused, because this chat was closed or turned to another one.";
const AFTER_FAILURE = "Not done, because an earlier action in this turn failed.";
const AFTER_NO = "Not done, because the person said no earlier in this turn.";
const PLAIN = "This model can't use the browser, so it only answers in the chat.";
const shapes = new Map<string, Shape>();

export const SUMMARIZE = "Summarize this page";

export class Session {
  messages: Message[] = [];
  choice: Choice | null = null;
  draft = "";
  busy = false;
  phase: Phase = "waiting";
  card: Card | null = null;
  focus: number;
  added: string[] = [];
  left = new Set<string>();
  readonly entry: Entry;
  #run = 0;
  #live: Live | null = null;
  #flushing = false;
  #savedAt = 0;
  #note = "";
  #opening = "";
  #plain = false;
  #past = new Set<string>();
  #hands: Hands;
  readonly #memory = newMemory();

  constructor(entry: Entry) {
    this.entry = entry;
    this.#hands = this.#newHands();
    this.focus = isNew(entry.id) ? 1 : 0;
    try {
      const kept = JSON.parse(textOf(entry.id) || "{}");
      this.messages = messagesFrom(kept.messages);
      this.choice = choiceFrom(kept.choice);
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
    this.#memory.joined.delete(tab);
    this.#memory.allowed.delete(`tab ${tab}`);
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
    putText(this.entry, JSON.stringify({ choice: this.choice, messages: saved(this.messages, this.busy) }));
  }

  async send(typed: string): Promise<void> {
    const text = typed.trim();
    if (!text || this.busy || !this.model) return;
    const run = this.#begin();
    if (this.draft.trim() === text) this.draft = "";
    const message: Message = { role: "user", text };
    this.messages.push(message);
    if (isUnnamed(this.entry)) rename(this.entry, titleFrom(text, ""));
    this.tell();
    const tabs = this.shared();
    const note = tabs.find(isNote);
    this.#note = note ? pageOf(note) : "";
    const given = tabs.filter((tab) => !this.#memory.joined.has(tab.id));
    const sources = await Promise.all(given.map((tab) => this.#read(tab)));
    if (run !== this.#run) return;
    const earlier = this.messages.filter((each) => each !== message);
    const fresh = sources.filter((source) => !alreadyShared(earlier, source));
    if (fresh.length > 0) message.sources = fresh;
    const around = this.#hands.around();
    if (around) message.around = around;
    this.save();
    await this.#answer(run);
  }

  askOnceShared(question: string): void {
    this.draft = question;
    this.#opening = question;
    this.sendOpening();
  }

  sendOpening(): void {
    const question = this.#opening;
    if (!question || this.shared().length === 0) return;
    this.#opening = "";
    if (this.draft === question) void this.send(question);
  }

  async retry(): Promise<void> {
    if (this.busy || !this.model) return;
    const last = this.messages[this.messages.length - 1];
    const goesOn = last?.role === "assistant" && last.steps?.length && (last.problem || last.note) ? last : null;
    if (!goesOn) while (this.messages[this.messages.length - 1]?.role === "assistant") this.messages.pop();
    if (this.messages.length === 0) return;
    const run = this.#begin();
    if (goesOn) {
      goesOn.text = "";
      delete goesOn.problem;
      delete goesOn.note;
      delete goesOn.raw;
    }
    this.tell();
    await this.#answer(run, goesOn);
  }

  stop(note = "Stopped.", why = "Stopped by the person."): void {
    if (!this.busy) return;
    this.#live?.stop();
    const last = this.messages[this.messages.length - 1];
    if (last?.role === "assistant") {
      last.note = note;
      delete last.raw;
      this.#leave(last, why);
    }
    this.#end(true);
  }

  #leave(answer: Message, why: string): void {
    for (const call of answer.steps?.[answer.steps.length - 1]?.calls ?? []) {
      if (call.state === "running") Object.assign(call, { state: "stopped", result: call.result || why });
    }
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
    this.phase = "waiting";
    this.#hands = this.#newHands();
    return ++this.#run;
  }

  #end(stopped = false): void {
    this.#run++;
    this.#live = null;
    this.busy = false;
    this.phase = "waiting";
    const card = this.card;
    this.card = null;
    card?.answer("no");
    void this.#hands.end(stopped);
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

  #newHands(): Hands {
    const owner = {
      chat: this.entry.id,
      small: providerOf(this.model?.provider ?? "")?.local === true,
      tabs: () => this.shared().filter(isWeb),
      join: (tab: string) => this.share(tab),
      ask: (question: Question) => this.#ask(question),
    };
    return new Hands(owner, this.#memory);
  }

  #ask(question: Question): Promise<Reply> {
    if (!this.busy) return Promise.resolve("no");
    return new Promise((done) => {
      this.card = {
        ...question,
        answer: (reply) => {
          this.card = null;
          this.tell();
          done(reply);
        },
      };
      this.tell();
    });
  }

  async #answer(run: number, goesOn: Message | null = null): Promise<void> {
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
      if (run !== this.#run) return;
      if (goesOn) goesOn.problem = `Your key couldn't be read: ${said(error)}`;
      else this.messages.push({ role: "assistant", text: "", model: model.name, problem: `Your key couldn't be read: ${said(error)}` });
      this.#end();
      return;
    }
    if (run !== this.#run) return;
    const answer: Message = goesOn ?? { role: "assistant", text: "", model: model.name };
    answer.model = model.name;
    if (!goesOn) this.messages.push(answer);
    this.tell();
    try {
      await this.#work(run, provider, key, model, answer);
    } catch (error) {
      if (run !== this.#run) return;
      answer.problem = `Something went wrong: ${said(error)}`;
      this.#leave(answer, "Not done, because Gaz ran into a problem.");
      this.#end(true);
    }
  }

  async #work(run: number, provider: Provider, key: string, model: Choice, answer: Message): Promise<void> {
    for (let rounds = 0; rounds < MOST_ROUNDS; rounds++) {
      const round = await this.#round(run, provider, key, model, answer);
      if (run !== this.#run || !round) return;
      this.#judge(provider, round, answer);
      const { reader } = round;
      if (answer.problem || !reader.runs) {
        if (!answer.problem && !answer.note && !answer.text.trim()) answer.problem = "The model sent an empty answer.";
        const raw = answer.problem || answer.note ? null : reader.raw();
        if (raw) answer.raw = { provider: provider.id, model: model.id, content: raw };
        const text = answer.text;
        const whole = !answer.problem;
        if (!this.#plain && !answer.note && shapes.get(`${provider.id}/${model.id}`)?.tools === false) {
          this.#plain = true;
          answer.note = PLAIN;
        }
        this.#end();
        if (whole) await this.#write(answer, text);
        return;
      }
      const calls: Call[] = reader.calls().map((asked) => ({ ...asked, label: "", result: "", state: "running" }));
      const step: Step = { text: answer.text, calls, raw: { provider: provider.id, model: model.id, content: reader.raw() } };
      answer.steps = [...(answer.steps ?? []), step];
      answer.text = "";
      this.phase = "acting";
      this.tell();
      await this.#write(answer, step.text);
      if (run !== this.#run) return;
      if (!(await this.#carryOut(run, calls))) return;
      this.save();
    }
    answer.note = `Paused after ${MOST_ROUNDS} steps. Say “continue” to go on.`;
    this.#end();
  }

  async #carryOut(run: number, calls: Call[]): Promise<boolean> {
    let skip = "";
    for (const call of calls) {
      call.label = this.#hands.labelFor(call.name, call.input);
      this.tell();
      if (skip && (toolNamed(call.name)?.acts || call.name === "ask_person")) {
        Object.assign(call, { state: "stopped", result: skip });
        continue;
      }
      if (!chatTab(this.entry.id)) {
        this.stop(AWAY, AWAY);
        return false;
      }
      const outcome = await this.#hands.run(call.name, call.input);
      if (run !== this.#run) return false;
      call.result = outcome.text;
      call.state = outcome.failed ? "failed" : "done";
      if (outcome.picture) call.picture = outcome.picture;
      if (outcome.refused) skip = AFTER_NO;
      else if (outcome.failed) skip ||= AFTER_FAILURE;
      this.tell();
    }
    return true;
  }

  async #round(run: number, provider: Provider, key: string, model: Choice, answer: Message): Promise<Round | null> {
    const which = `${provider.id}/${model.id}`;
    if (provider.kind !== "anthropic") makeRoom(this.messages, provider.local ? SMALL_ROOM : ROOM);
    if (dropPictures(this.messages, MOST_PICTURES * 2, PICTURE_ROOM)) {
      dropPictures(this.messages, MOST_PICTURES, PICTURE_ROOM / 2);
      unsign(this.messages);
    }
    let again = true;
    let shape = { ...(shapes.get(which) ?? WHOLE), past: !this.#past.has(which) };
    for (;;) {
      const turns = turnsOf(this.messages);
      const system = shape.tools ? `${SYSTEM}\n${GUIDE}` : SYSTEM;
      this.phase = "waiting";
      const round = await this.#listen(run, chatRequest(provider, key, model, system, turns, shape), readerFor(provider), answer);
      if (run !== this.#run) return null;
      if (again && round.status === 400 && /tool_use_failed|failed_generation/.test(round.refusal)) {
        again = false;
        continue;
      }
      const next = round.status && round.status !== 200 ? adjusted(provider, model.id, round.status, round.refusal, turns, shape) : null;
      if (!next) return round;
      if (!next.thinking) unsign(this.messages);
      shape = next;
      if (!next.past) this.#past.add(which);
      shapes.set(which, { ...next, thinking: true, past: true });
    }
  }

  #listen(run: number, request: Parameters<typeof stream>[0], reader: Reader, answer: Message): Promise<Round> {
    const events = new EventStream();
    const round: Round = { reader, status: 0, refusal: "", problem: null };
    return new Promise((done) => {
      const take = (data: string) => {
        reader.take(data);
        answer.text = reader.text;
        this.phase = reader.phase;
      };
      const live = stream(request, {
        status: (code) => {
          round.status = code;
        },
        data: (text) => {
          if (run !== this.#run) return;
          if (round.status !== 200) {
            if (round.refusal.length < 64_000) round.refusal += text;
            return;
          }
          try {
            events.push(text).forEach(take);
          } catch (error) {
            live.stop();
            reader.problem = said(error);
            done(round);
            return;
          }
          this.#flush();
        },
        end: (problem) => {
          if (round.status === 200 && run === this.#run) events.finish().forEach(take);
          round.problem = problem;
          if (!problem) reader.over = true;
          done(round);
        },
      });
      this.#live = {
        stop() {
          live.stop();
          done(round);
        },
      };
    });
  }

  #judge(provider: Provider, round: Round, answer: Message): void {
    const { reader, status, refusal, problem } = round;
    if (status && status !== 200) answer.problem = explain(provider, status, refusal);
    else if (reader.problem) answer.problem = reader.problem;
    else if (problem && !reader.finished) {
      answer.problem = answer.text || answer.steps?.length ? "The connection dropped before the answer was finished." : unreachable(provider, problem);
    } else if (endingNote(reader.stop)) answer.note = endingNote(reader.stop);
  }

  async #write(answer: Message, text: string): Promise<void> {
    const edits: Edit[] = [];
    let entry = entryOf(this.#note);
    let made: Entry | null = null;
    for (const part of partsOf(text)) {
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
    answer.edits = [...(answer.edits ?? []), ...edits];
    this.save();
    this.tell();
    if (made) await showQuietly(made, chatTab(this.entry.id));
  }
}

const sessions = new Map<string, Session>();

export function sendOpenings(): void {
  for (const session of [...sessions.values()]) session.sendOpening();
}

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
