import { Animated, Icon } from "ardia/widgets";
import { Press, inner } from "./parts";
import type { Card } from "./session";
import type { Call, Step } from "./transcript";

const LAST = 3;
const DETAIL = 1600;

export type Block = { kind: "text"; text: string; key: string } | { kind: "calls"; calls: Call[]; key: string };
export type Shown = { open: Set<string>; bright: boolean };

export function blocksOf(steps: Step[], text: string): Block[] {
  const blocks: Block[] = [];
  steps.forEach((step, at) => {
    if (step.text.trim()) blocks.push({ kind: "text", text: step.text, key: `text-${at}` });
    if (step.calls.length === 0) return;
    const last = blocks[blocks.length - 1];
    if (last?.kind === "calls") last.calls.push(...step.calls);
    else blocks.push({ kind: "calls", calls: [...step.calls], key: `calls-${at}` });
  });
  if (text) blocks.push({ kind: "text", text, key: "text-last" });
  return blocks;
}

const ICONS: Record<string, string> = {
  running: "Ellipsis",
  done: "Check",
  failed: "Warning",
  stopped: "XMark",
};

function Row(props: { id: string; call: Call; shown: Shown; tell: () => void }) {
  const { id, call, shown } = props;
  const open = shown.open.has(id);
  const failed = call.state === "failed";
  const text = call.result.length > DETAIL ? `${call.result.slice(0, DETAIL)}…` : call.result;
  return (
    <div class="flex flex-col w-full min-w-0">
      <div
        class={`flex flex-row items-center gap-2 h-6 px-1 rounded-md w-full min-w-0 ${call.result ? "cursor-pointer hover:bg-surface-hover" : ""}`}
        onClick={inner(() => {
          if (!call.result) return;
          if (open) shown.open.delete(id);
          else shown.open.add(id);
          props.tell();
        })}
      >
        {call.state === "running" ? (
          <Animated
            key={`${id}-dot`}
            class="relative flex items-center justify-center size-3 shrink-0"
            opacity={shown.bright ? 1 : 0.35}
            durationMs={650}
            easing="ease-in-out"
            onSettle={() => {
              shown.bright = !shown.bright;
              props.tell();
            }}
          >
            <div class="size-2 rounded-full bg-accent" />
          </Animated>
        ) : (
          <Icon name={ICONS[call.state]} size={11} color={failed ? "danger" : "muted"} />
        )}
        <div class={`flex-1 min-w-0 text-xs truncate ${call.state === "running" ? "text-foreground" : "text-muted"}`}>{call.label || "Next action"}</div>
      </div>
      {open ? <div class="ml-5 mr-1 my-1 px-2 py-1 rounded-md bg-surface text-xs text-muted font-mono whitespace-pre-wrap break-words">{text}</div> : null}
    </div>
  );
}

export function Actions(props: { id: string; calls: Call[]; shown: Shown; tell: () => void }) {
  const { id, shown } = props;
  const calls = props.calls.filter((call) => call.label || call.state !== "running");
  const all = shown.open.has(id);
  const hidden = all || calls.length <= LAST + 1 ? 0 : calls.length - LAST;
  return (
    <div class="flex flex-col w-full min-w-0">
      {calls.length > LAST + 1 ? (
        <div
          class="flex flex-row items-center gap-2 h-6 px-1 rounded-md w-full cursor-pointer hover:bg-surface-hover"
          onClick={inner(() => {
            if (all) shown.open.delete(id);
            else shown.open.add(id);
            props.tell();
          })}
        >
          <Icon name={all ? "ChevronDown" : "ChevronRight"} size={11} color="muted" />
          <div class="text-xs text-muted">{all ? "Show less" : `${hidden} earlier actions`}</div>
        </div>
      ) : null}
      {calls.slice(hidden).map((call, at) => (
        <Row key={`${id}-${hidden + at}`} id={`${id}-${hidden + at}`} call={call} shown={shown} tell={props.tell} />
      ))}
    </div>
  );
}

export function Asking(props: { card: Card }) {
  const { card } = props;
  const answer = (reply: "yes" | "always" | "no") => () => card.answer(reply);
  return (
    <div class="flex flex-col gap-2 w-full px-3 py-3 rounded-lg bg-surface border border-border">
      <div class="text-sm font-medium leading-normal">{card.text}</div>
      {card.detail ? <div class="text-xs text-muted leading-normal break-words">{card.detail}</div> : null}
      <div class="flex flex-row flex-wrap items-center gap-2 pt-1">
        {card.kind === "do" ? <Press label="I've done it" strong={true} onClick={answer("yes")} /> : null}
        {card.kind === "do" ? <Press label="Skip" onClick={answer("no")} /> : null}
        {card.kind === "approve" ? <Press label="Yes" strong={true} onClick={answer("yes")} /> : null}
        {card.kind === "approve" ? <Press label="No" onClick={answer("no")} /> : null}
        {card.kind === "allow" ? <Press label="Allow" strong={true} onClick={answer("yes")} /> : null}
        {card.kind === "allow" ? <Press label="Allow all in this chat" onClick={answer("always")} /> : null}
        {card.kind === "allow" ? <Press label="Don't allow" onClick={answer("no")} /> : null}
      </div>
    </div>
  );
}
