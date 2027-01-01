import type { ViewContext } from "ardia/ui";
import { Animated, Icon } from "ardia/widgets";
import { forget } from "./session";
import { entries, loadProblem, make, pick, remove, saveProblem, shownTitle } from "./store";
import type { Entry, Kind, Tab } from "./store";
import { hostOf } from "./web";
import type { Link } from "./web";

type Cx = ViewContext<any>;
type Children = { children?: any };
type Click = { x?: number; y?: number };

const SAME_CLICK = 400;
let taken = { place: "", at: 0 };
const placeOf = (event: Click): string => `${event?.x},${event?.y}`;

export const inner = (run: () => void) => (event: Click): void => {
  taken = { place: placeOf(event), at: Date.now() };
  run();
};

export const outer = (run: () => void) => (event: Click): void => {
  const same = taken.place === placeOf(event) && Date.now() - taken.at < SAME_CLICK;
  taken = { place: "", at: 0 };
  if (!same) run();
};

export class Arrivals {
  #seen = new Set<string>();

  has(key: string, cx: Cx, quietly = false): boolean {
    if (this.#seen.has(key)) return true;
    this.#seen.add(key);
    if (quietly) return true;
    setTimeout(() => cx.notify(), 0);
    return false;
  }

  leave(key: string): void {
    this.#seen.delete(key);
  }
}

export function Enter(props: { id: string; arrivals: Arrivals; cx: Cx; quietly?: boolean; class?: string } & Children) {
  const here = props.arrivals.has(props.id, props.cx, props.quietly);
  return (
    <Animated
      key={`enter-${props.id}`}
      class={`relative ${props.class ?? ""}`}
      opacity={here ? 1 : 0}
      y={here ? 0 : 8}
      durationMs={200}
      easing="ease-out"
    >
      {props.children}
    </Animated>
  );
}

export function Unfold(props: { id: string; open: boolean; height: number } & Children) {
  return (
    <Animated
      key={`unfold-${props.id}`}
      class="relative overflow-hidden shrink-0 w-full"
      height={props.open ? props.height : 0}
      opacity={props.open ? 1 : 0}
      durationMs={180}
      easing="ease-out"
    >
      {props.children}
    </Animated>
  );
}

export function Tap(props: { icon: string; onClick: () => void; on?: boolean; off?: boolean; size?: number }) {
  const look = props.on ? "bg-surface-hover" : "hover:bg-surface-hover active:bg-border";
  return (
    <div
      class={`flex items-center justify-center size-7 rounded-md shrink-0 ${props.off ? "opacity-50" : `cursor-pointer ${look}`}`}
      onClick={inner(() => {
        if (!props.off) props.onClick();
      })}
    >
      <Icon name={props.icon} size={props.size ?? 15} color={props.on ? "foreground" : "muted"} />
    </div>
  );
}

export function Links(props: { links: Link[]; onOpen: (url: string) => void }) {
  if (props.links.length === 0) return null;
  return (
    <div class="flex flex-col w-full pt-1">
      <div class="text-xs text-muted pb-1">Sources</div>
      {props.links.map((link, at) => (
        <div
          key={link.url}
          class="flex flex-row items-center gap-2 h-7 -mx-2 px-2 rounded-md min-w-0 cursor-pointer hover:bg-surface-hover"
          onClick={inner(() => props.onOpen(link.url))}
        >
          <div class="text-xs text-muted shrink-0">{String(at + 1)}</div>
          <div class="flex-1 min-w-0 text-sm truncate">{link.title || link.url}</div>
          <div class="text-xs text-muted truncate max-w-[40%]">{hostOf(link.url)}</div>
        </div>
      ))}
    </div>
  );
}

export function Press(props: { label: string; onClick: () => void; strong?: boolean; danger?: boolean; off?: boolean }) {
  const ink = props.danger ? "text-danger" : "text-foreground";
  const look = props.strong ? "bg-accent text-accent-foreground" : `bg-surface-hover ${ink} hover:bg-border`;
  return (
    <div
      class={`flex items-center justify-center h-7 px-3 rounded-md text-sm font-medium shrink-0 whitespace-nowrap ${look} ${props.off ? "opacity-50" : "cursor-pointer active:opacity-80"}`}
      onClick={inner(() => {
        if (!props.off) props.onClick();
      })}
    >
      {props.label}
    </div>
  );
}

export function Bar(props: { lead?: string; title?: string } & Children) {
  return (
    <div class="flex flex-row items-center gap-1 size-full min-w-0 text-foreground">
      <div class="flex flex-row items-center gap-1 flex-1 min-w-0 text-sm">
        {props.lead ? <div class="shrink-0">{props.lead}</div> : null}
        {props.lead && props.title ? <div class="shrink-0 text-muted">/</div> : null}
        <div class="flex-1 min-w-0 truncate text-muted">{props.title ?? ""}</div>
      </div>
      {props.children}
    </div>
  );
}

export function Pulse(props: { text: string; state: { bright: boolean }; cx: Cx }) {
  const { state, cx } = props;
  return (
    <Animated
      key="waiting"
      class="relative text-sm text-muted"
      opacity={state.bright ? 1 : 0.45}
      durationMs={650}
      easing="ease-in-out"
      onSettle={() => {
        state.bright = !state.bright;
        cx.notify();
      }}
    >
      {props.text}
    </Animated>
  );
}

export function Loading() {
  const problem = loadProblem();
  return (
    <div class="flex flex-col items-center justify-center size-full px-6">
      {problem ? (
        <div class="text-sm text-danger text-center">{`Your notes and chats couldn't be read: ${problem}. Gaz keeps trying.`}</div>
      ) : null}
    </div>
  );
}

export function SaveProblem() {
  const problem = saveProblem();
  if (!problem) return null;
  return (
    <div class="mx-3 mb-2 px-3 py-2 rounded-md bg-surface text-sm text-danger shrink-0">
      {`Your latest changes aren't saved yet: ${problem}. Gaz keeps trying.`}
    </div>
  );
}

const KEPT_HERE = {
  tooLong: "This note is too long to sync, so its latest changes are only on this computer.",
  noRoom: "Your synced notes are full, so this note’s latest changes are only on this computer.",
};

export function SyncNote(props: { entry: Entry }) {
  const { copyOf, from, stays } = props.entry;
  const lines = [
    copyOf && `This note was edited on two computers at once, so both versions were kept. This one is from ${from || "another computer"}.`,
    stays && KEPT_HERE[stays],
  ].filter(Boolean);
  if (lines.length === 0) return null;
  return <div class="mx-3 mb-2 px-3 py-2 rounded-md bg-surface-hover text-sm text-muted shrink-0">{lines.join(" ")}</div>;
}

function ago(then: number): string {
  const minutes = Math.floor((Date.now() - then) / 60_000);
  if (!then) return "";
  if (minutes < 1) return "Just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} hr ago`;
  return new Date(then).toDateString().slice(4);
}

export type Listed = { asked: Entry | null; problem: string };
export const listed = (): Listed => ({ asked: null, problem: "" });

export function EntryList(props: { kind: Kind; open: string; state: Listed; cx: Cx; from: Tab | undefined; onPick: () => void }) {
  const { kind, state, cx } = props;
  const all = entries(kind).slice(0, 300);
  const attempt = (work: Promise<unknown>) => {
    work.catch((error: unknown) => {
      state.problem = String(error instanceof Error ? error.message : error);
      cx.notify();
    });
  };
  const ask = (entry: Entry | null) => {
    state.asked = entry;
    cx.notify();
  };
  const sure = (entry: Entry) => (
    <div key={`sure-${entry.id}`} class="flex flex-row items-center gap-1 h-9 pl-2 pr-1 rounded-md bg-surface-hover">
      <div class="flex-1 min-w-0 text-sm truncate">{`Delete this ${kind} for good?`}</div>
      <Press label="Cancel" onClick={() => ask(null)} />
      <Press
        label="Delete"
        danger={true}
        onClick={() => {
          ask(null);
          forget(entry.id);
          attempt(remove(entry));
        }}
      />
    </div>
  );
  const row = (entry: Entry) => (
    <div
      key={entry.id}
      class={`flex flex-row items-center gap-2 h-9 px-2 rounded-md cursor-pointer ${entry.id === props.open ? "bg-surface-hover" : "hover:bg-surface-hover"}`}
      onClick={outer(() => {
        if (entry.id === props.open) props.onPick();
        else attempt(pick(entry, props.from).then((turned) => turned || props.onPick()));
      })}
    >
      <Icon name={kind === "note" ? "Pencil" : "BubbleLeft"} size={14} color="muted" />
      <div class="flex-1 min-w-0 text-sm truncate">{shownTitle(entry)}</div>
      <div class="text-xs text-muted shrink-0">{ago(entry.updated)}</div>
      <div class="flex items-center justify-center size-6 rounded-md shrink-0 hover:bg-border" onClick={inner(() => ask(entry))}>
        <Icon name="Trash" size={13} color="muted" />
      </div>
    </div>
  );
  return (
    <div class="flex flex-col gap-1 px-3 pb-4 w-full">
      <div class="flex flex-row items-center justify-between px-2 py-1">
        <div class="text-sm text-muted">{kind === "note" ? "All notes" : "All chats"}</div>
        <Press
          label={kind === "note" ? "New note" : "New chat"}
          onClick={() => attempt(pick(make(kind), props.from))}
        />
      </div>
      {state.problem ? <div class="px-2 text-sm text-danger">{state.problem}</div> : null}
      {all.map((entry) => (entry === state.asked ? sure(entry) : row(entry)))}
    </div>
  );
}

export function Gone(props: { kind: Kind; from: Tab | undefined }) {
  return (
    <div class="flex flex-col items-center justify-center gap-3 size-full text-foreground">
      <div class="text-sm text-muted">{props.kind === "note" ? "This note was deleted." : "This chat was deleted."}</div>
      <Press
        label={props.kind === "note" ? "New note" : "New chat"}
        onClick={() => {
          pick(make(props.kind), props.from).catch((error: unknown) =>
            console.warn(`a page wasn't opened: ${String(error)}`),
          );
        }}
      />
    </div>
  );
}
