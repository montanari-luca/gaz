import { chunk, close, end, fetch } from "ardia/net";
import type { Request } from "./providers";

type Heard = { data: string } | { ended: string | null };
type Listener = (heard: Heard) => void;
export type Answer = { status: number; body: string };
export type Live = { stop(): void };

const TIMEOUT = 600_000;
const MAX_ANSWER = 8 * 1024 * 1024;
const listeners = new Map<number, Listener>();
const early = new Map<number, Heard[]>();
let opening = 0;

function hear(id: number, heard: Heard): void {
  const listener = listeners.get(id);
  if (listener) listener(heard);
  else if (opening > 0) early.set(id, [...(early.get(id) ?? []), heard]);
}

chunk.on((event: { id: number; data: string }) => hear(event.id, { data: event.data }));
end.on((event: { id: number; error?: string | null }) => hear(event.id, { ended: event.error ?? null }));

export const said = (error: unknown): string => (error instanceof Error ? error.message : String(error));

export function stream(
  request: Request,
  on: { status(status: number): void; data(text: string): void; end(problem: string | null): void },
): Live {
  let open: number | null = null;
  let over = false;
  const finish = (problem: string | null) => {
    if (over) return;
    over = true;
    if (open !== null) listeners.delete(open);
    on.end(problem);
  };
  opening++;
  const { url, method, headers, body } = request;
  fetch(url, { method, headers, body, stream: true, timeoutMs: TIMEOUT })
    .then((started: { id: number; status: number }) => {
      const waiting = early.get(started.id) ?? [];
      early.delete(started.id);
      if (over) {
        close(started.id);
        return;
      }
      open = started.id;
      on.status(started.status);
      const listener: Listener = (heard) => {
        if (over) return;
        if ("data" in heard) on.data(heard.data);
        else finish(heard.ended);
      };
      listeners.set(started.id, listener);
      waiting.forEach(listener);
    })
    .catch((error: unknown) => finish(said(error)))
    .finally(() => {
      opening--;
      if (opening === 0) early.clear();
    });
  return {
    stop() {
      if (over) return;
      over = true;
      if (open === null) return;
      listeners.delete(open);
      close(open);
    },
  };
}

export async function whole(request: Request): Promise<Answer> {
  const { url, method, headers, body } = request;
  const answer = await fetch(url, { method, headers, body, timeoutMs: 20_000 });
  const text = String(answer.body ?? "");
  return { status: answer.status, body: text.slice(0, MAX_ANSWER) };
}
