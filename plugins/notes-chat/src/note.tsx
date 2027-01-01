import type { ViewContext } from "ardia/ui";
import { open } from "ardia/tabs";
import { Markdown, ScrollView, TextInput } from "ardia/widgets";
import { Arrivals, Enter, EntryList, Gone, Loading, SaveProblem, SyncNote, listed } from "./parts";
import {
  entryOf,
  isNew,
  panelOf,
  putText,
  readEntry,
  ready,
  rename,
  showPanel,
  shownTitle,
  tabShowing,
  textOf,
  watch,
} from "./store";

const newState = (id: string, panel: string) => ({
  panel,
  quietly: panel === "list",
  arrivals: new Arrivals(),
  list: listed(),
  title: isNew(id) ? 1 : 0,
  body: 0,
  problem: "",
  asked: false,
  loaded: false,
});

export default function Note(props: { id: string }, cx: ViewContext<{}>) {
  const kept = cx.useRef<ReturnType<typeof newState> | null>(null);
  const state = (kept.current ??= newState(props.id, panelOf(props.id)));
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
  const panel = panelOf(entry.id);
  if (state.panel !== panel) {
    state.arrivals.leave(state.panel || "write");
    state.panel = panel;
  }
  const body = () => {
    if (text === undefined) {
      return <div class="px-[30px] py-6 text-sm text-danger">{state.problem ? `This note couldn't be read: ${state.problem}` : ""}</div>;
    }
    if (panel === "list") {
      return (
        <ScrollView class="flex-1 min-h-0">
          <EntryList kind="note" open={entry.id} state={state.list} cx={cx} from={tab} onPick={() => showPanel(entry.id, "")} />
        </ScrollView>
      );
    }
    if (panel === "read") {
      return (
        <ScrollView class="flex-1 min-h-0">
          <div class="flex flex-col gap-[10px] px-[30px] pt-6 pb-8 w-full">
            <div class="text-[20px] font-bold">{shownTitle(entry)}</div>
            <Markdown source={text} size={14} onLink={(url: string) => void open(url, { windowId }).catch(() => {})} />
          </div>
        </ScrollView>
      );
    }
    return (
      <div class="flex flex-col flex-1 min-h-0 gap-[10px] px-[30px] pt-6 pb-4 w-full">
        <TextInput
          key="title"
          plain={true}
          size={20}
          weight="bold"
          label="Title"
          placeholder="Untitled Note"
          value={entry.title}
          focusToken={state.title ? `${entry.id}:title:${state.title}` : ""}
          class="w-full h-7 shrink-0"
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
          size={14}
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
    <div class="flex flex-col size-full text-foreground">
      <SaveProblem />
      <SyncNote entry={entry} />
      <Enter id={panel || "write"} arrivals={state.arrivals} cx={cx} quietly={quietly} class="flex flex-col flex-1 min-h-0 w-full">
        {body()}
      </Enter>
    </div>
  );
}
