import type { ViewContext } from "ardia/ui";
import { writeText } from "ardia/clipboard";
import { open } from "ardia/tabs";
import { Markdown, ScrollView, TextInput } from "ardia/widgets";
import { Arrivals, Bar, Enter, EntryList, Gone, Loading, SaveProblem, SyncNote, Tap, listed } from "./parts";
import {
  entryOf,
  isNew,
  opensListed,
  putText,
  readEntry,
  ready,
  rename,
  shownTitle,
  tabShowing,
  textOf,
  watch,
} from "./store";

type Panel = "write" | "read" | "list";

const newState = (id: string, onList: boolean) => ({
  panel: (onList ? "list" : "write") as Panel,
  quietly: onList,
  arrivals: new Arrivals(),
  list: listed(),
  title: isNew(id) ? 1 : 0,
  body: 0,
  copied: false,
  problem: "",
  asked: false,
  loaded: false,
});

export default function Note(props: { id: string }, cx: ViewContext<{}>) {
  const kept = cx.useRef<ReturnType<typeof newState> | null>(null);
  const state = (kept.current ??= newState(props.id, opensListed(props.id)));
  for (const topic of [props.id, "entries", "problems"]) watch(cx, topic);
  const entry = entryOf(props.id);
  const tab = tabShowing(props.id);
  if (!entry) {
    if (!state.asked) {
      state.asked = true;
      void ready.then(() => {
        state.loaded = true;
        cx.notify();
      });
    }
    return state.loaded ? <Gone kind="note" from={tab} /> : <Loading />;
  }
  const text = textOf(entry.id);
  if (text === undefined && !state.problem) {
    readEntry(entry).catch((error: unknown) => {
      state.problem = String(error instanceof Error ? error.message : error);
      cx.notify();
    });
  }
  const windowId = tab?.windowId;
  const go = (panel: Panel) => {
    if (state.panel === panel) return;
    state.arrivals.leave(state.panel);
    state.panel = panel;
    cx.notify();
  };
  const turn = (panel: Panel) => go(state.panel === panel ? "write" : panel);
  const copy = () => {
    const whole = [entry.title && `# ${entry.title}`, text].filter(Boolean).join("\n\n");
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
  const body = () => {
    if (text === undefined) {
      return <div class="px-6 py-2 text-sm text-danger">{state.problem ? `This note couldn't be read: ${state.problem}` : ""}</div>;
    }
    if (state.panel === "list") {
      return (
        <ScrollView class="flex-1 min-h-0">
          <EntryList kind="note" open={entry.id} state={state.list} cx={cx} from={tab} onPick={() => go("write")} />
        </ScrollView>
      );
    }
    if (state.panel === "read") {
      return (
        <ScrollView class="flex-1 min-h-0">
          <div class="flex flex-col gap-3 px-6 pb-8 w-full">
            <div class="text-2xl font-semibold">{shownTitle(entry)}</div>
            <Markdown source={text} onLink={(url: string) => void open(url, { windowId }).catch(() => {})} />
          </div>
        </ScrollView>
      );
    }
    return (
      <div class="flex flex-col flex-1 min-h-0 gap-2 px-6 pb-4 w-full">
        <TextInput
          key="title"
          plain={true}
          size={24}
          weight="semibold"
          label="Title"
          placeholder="Untitled Note"
          value={entry.title}
          focusToken={state.title ? `${entry.id}:title:${state.title}` : ""}
          class="w-full h-9 shrink-0"
          onChange={(value: string) => rename(entry, value.slice(0, 200))}
          onSubmit={() => {
            state.body++;
            cx.notify();
          }}
        />
        <TextInput
          key="body"
          plain={true}
          multiline={true}
          markdown={true}
          size={15}
          label="Note"
          placeholder="Write something. Try # for a heading or - for a list."
          value={text}
          focusToken={state.body ? `${entry.id}:body:${cx.viewId}:${state.body}` : ""}
          class="w-full flex-1 min-h-0"
          onChange={(value: string) => putText(entry, value)}
        />
      </div>
    );
  };
  const quietly = state.quietly;
  state.quietly = false;
  return (
    <div class="flex flex-col size-full bg-background text-foreground">
      <Bar title="">
        <Tap icon={state.copied ? "Check" : "Copy"} onClick={copy} />
        <Tap icon={state.panel === "read" ? "Pencil" : "Reader"} on={state.panel === "read"} onClick={() => turn("read")} />
        <Tap icon="ListBullet" on={state.panel === "list"} onClick={() => turn("list")} />
      </Bar>
      <SaveProblem />
      <SyncNote entry={entry} />
      <Enter id={state.panel} arrivals={state.arrivals} cx={cx} quietly={quietly} class="flex flex-col flex-1 min-h-0 w-full">
        {body()}
      </Enter>
    </div>
  );
}
