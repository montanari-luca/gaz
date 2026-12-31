import type { ViewContext } from "ardia/ui";
import { writeText } from "ardia/clipboard";
import { hostOf, readersReady, readingOf } from "./article";
import type { Reading } from "./article";
import { Bar, Tap } from "./parts";
import { entryOf, kindOf, make, panelOf, ready, show, showPanel, shownTitle, tabShowing, textOf, turnPanel, watch } from "./store";
import type { Entry } from "./store";

type State = { asked: boolean; loaded: boolean; copied: boolean };
type Shown = { id: string; panel: string; state: State; cx: ViewContext<{}> };

function about(reading: Reading): string {
  const { article, place } = reading;
  if (!article) return place ? hostOf(place.url) : "";
  return [article.byline, hostOf(article.url), article.article ? `${article.minutes} min` : ""].filter(Boolean).join(" · ");
}

function ReaderBar(props: Shown) {
  const { id, panel } = props;
  const reading = readingOf(id);
  return (
    <Bar title={about(reading)}>
      <Tap icon="TextFormat" on={panel === "look"} onClick={() => turnPanel(id, "look")} />
      {panel === "keys" ? (
        <Tap icon="XMark" onClick={() => showPanel(id, "")} />
      ) : (
        <Tap icon="Reload" size={13} onClick={() => reading.again()} />
      )}
    </Bar>
  );
}

function ChatBar(props: Shown & { entry: Entry }) {
  const { id, panel, entry } = props;
  const another = () => {
    show(make("chat"), { windowId: tabShowing(id)?.windowId, beside: true }).catch((error: unknown) =>
      console.warn(`a chat wasn't opened: ${String(error)}`),
    );
  };
  return (
    <Bar lead="Chat" title={shownTitle(entry)}>
      <Tap icon="Plus" onClick={another} />
      <Tap icon="History" on={panel === "list"} onClick={() => turnPanel(id, "list")} />
      {panel === "keys" ? <Tap icon="XMark" onClick={() => showPanel(id, "")} /> : null}
    </Bar>
  );
}

function NoteBar(props: Shown & { entry: Entry }) {
  const { id, panel, entry, state, cx } = props;
  const copy = () => {
    const whole = [entry.title && `# ${entry.title}`, textOf(id)].filter(Boolean).join("\n\n");
    writeText(whole)
      .then(() => {
        state.copied = true;
        cx.notify();
        setTimeout(() => {
          state.copied = false;
          cx.notify();
        }, 1200);
      })
      .catch((error: unknown) => console.warn(`the note wasn't copied: ${String(error)}`));
  };
  return (
    <Bar>
      <Tap icon={state.copied ? "Check" : "Copy"} onClick={copy} />
      <Tap icon={panel === "read" ? "Pencil" : "Reader"} on={panel === "read"} onClick={() => turnPanel(id, "read")} />
      <Tap icon="ListBullet" on={panel === "list"} onClick={() => turnPanel(id, "list")} />
    </Bar>
  );
}

export default function Header(props: { id: string }, cx: ViewContext<{}>) {
  const { id } = props;
  const kept = cx.useRef<State | null>(null);
  const state = (kept.current ??= { asked: false, loaded: false, copied: false });
  for (const topic of [id, "entries", "tabs"]) watch(cx, topic);
  const kind = kindOf(id);
  if (!state.loaded) {
    if (!state.asked) {
      void (kind === "reader" ? readersReady : ready).then(() => {
        state.loaded = true;
        cx.notify();
      });
    }
    state.asked = true;
    return <Bar />;
  }
  const shown = { id, panel: panelOf(id), state, cx };
  if (kind === "reader") return <ReaderBar {...shown} />;
  const entry = entryOf(id);
  if (!entry) return <Bar />;
  return kind === "chat" ? <ChatBar {...shown} entry={entry} /> : <NoteBar {...shown} entry={entry} />;
}
