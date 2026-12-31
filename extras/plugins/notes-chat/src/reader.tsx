import type { ViewContext } from "ardia/ui";
import { call } from "ardia/browser";
import { writeText } from "ardia/clipboard";
import { open } from "ardia/tabs";
import { Animated, Icon, Markdown, ScrollView } from "ardia/widgets";
import { POINTS, SIZES, hostOf, look, readersReady, readingOf, setLook, titled } from "./article";
import type { Article, Reading } from "./article";
import { TASKS, continueInChat, written } from "./assist";
import type { Assist, Task } from "./assist";
import { Keys, keysState } from "./keys";
import { Arrivals, Bar, Enter, Loading, Press, Pulse, Tap, Unfold, inner } from "./parts";
import { searchFor } from "./rows";
import { lastChoice, settingsReady } from "./settings";
import { tabShowing, watch } from "./store";
import { isLink } from "./web";

type Cx = ViewContext<any>;
type Panel = "read" | "keys";

const TALLEST = 320;
const MOST_WORDS = 400;

const newState = () => ({
  panel: "read" as Panel,
  look: false,
  arrivals: new Arrivals(),
  keys: keysState(),
  asked: false,
  loaded: false,
  picked: "",
  used: false,
  tall: 0,
  bright: true,
  copied: false,
  after: null as { task: Task; picked: string } | null,
});
type State = ReturnType<typeof newState>;

const warn = (what: string) => (error: unknown) => console.warn(`${what}: ${String(error)}`);

function follow(url: string, windowId: string | undefined): void {
  if (isLink(url)) void open(url, { windowId }).catch(warn("a link wasn't opened"));
}

function Choice(props: { label: string; onClick: () => void }) {
  return (
    <div
      class="flex items-center h-7 px-2 rounded-md text-sm shrink-0 whitespace-nowrap cursor-pointer hover:bg-surface-hover active:bg-border"
      onClick={inner(props.onClick)}
    >
      {props.label}
    </div>
  );
}

function Picked(props: { onSearch: () => void; onTask: (task: Task) => void }) {
  return (
    <div class="rounded-lg bg-background shadow-lg">
      <div class="flex flex-row items-center p-1 rounded-lg bg-surface border border-border text-foreground">
        <Choice label="Search" onClick={props.onSearch} />
        <div class="w-px h-4 mx-1 bg-border shrink-0" />
        {TASKS.map(({ task, label }) => (
          <Choice key={task} label={label} onClick={() => props.onTask(task)} />
        ))}
      </div>
    </div>
  );
}

function Look(props: { open: boolean }) {
  const at = SIZES.indexOf(look.size);
  const step = (by: number) => void setLook({ size: SIZES[at + by] });
  return (
    <Unfold id="look" open={props.open} height={40}>
      <div class="flex flex-row items-center gap-1 h-10 px-3">
        <Press label="Smaller" off={at === 0} onClick={() => step(-1)} />
        <Press label="Larger" off={at === SIZES.length - 1} onClick={() => step(1)} />
        <Press label={look.font === "serif" ? "Use Sans Serif" : "Use Serif"} onClick={() => void setLook({ font: look.font === "serif" ? "sans" : "serif" })} />
      </div>
    </Unfold>
  );
}

function Sources(props: { assist: Assist; windowId: string | undefined }) {
  const { links } = props.assist;
  if (links.length === 0) return null;
  return (
    <div class="flex flex-col w-full pt-1">
      <div class="text-xs text-muted pb-1">Sources</div>
      {links.map((link, at) => (
        <div
          key={link.url}
          class="flex flex-row items-center gap-2 h-7 -mx-2 px-2 rounded-md min-w-0 cursor-pointer hover:bg-surface-hover"
          onClick={() => follow(link.url, props.windowId)}
        >
          <div class="text-xs text-muted shrink-0">{String(at + 1)}</div>
          <div class="flex-1 min-w-0 text-sm truncate">{link.title || link.url}</div>
          <div class="text-xs text-muted truncate max-w-[40%]">{hostOf(link.url)}</div>
        </div>
      ))}
    </div>
  );
}

function Card(props: { reading: Reading; assist: Assist; state: State; cx: Cx; windowId: string | undefined }) {
  const { reading, assist, state, cx, windowId } = props;
  const name = TASKS.find((each) => each.task === assist.task)?.answer ?? "";
  const waiting = assist.phase === "acting" ? "Searching the web…" : assist.phase === "thinking" ? "Thinking…" : "Waiting for the answer…";
  const copy = () => {
    writeText(written(assist))
      .then(() => {
        state.copied = true;
        cx.notify();
        setTimeout(() => {
          state.copied = false;
          cx.notify();
        }, 1200);
      })
      .catch(warn("the answer wasn't copied"));
  };
  return (
    <div class="flex flex-col mx-3 mb-2 rounded-xl bg-surface border border-border shrink-0 overflow-hidden">
      <div class="flex flex-row items-center gap-1 h-9 pl-4 pr-1 shrink-0 min-w-0">
        <div class="text-sm font-semibold shrink-0">{name}</div>
        <div class="flex-1 min-w-0 px-1 text-xs text-muted truncate">{assist.picked ? `“${assist.picked.replace(/\s+/g, " ").slice(0, 200)}”` : ""}</div>
        {assist.busy ? <Press label="Stop" onClick={() => assist.stop()} /> : <Tap icon="Reload" size={13} onClick={() => void assist.start()} />}
        {assist.text ? <Tap icon={state.copied ? "Check" : "Copy"} size={13} onClick={copy} /> : null}
        <Tap icon="XMark" size={12} onClick={() => reading.close()} />
      </div>
      <Animated key="answer" class="relative w-full shrink-0 overflow-hidden" height={Math.min(Math.max(state.tall, 28), TALLEST)} durationMs={120} easing="ease-out">
        <ScrollView
          key="answer-text"
          class="size-full"
          onViewport={(view: { contentHeight: number }) => {
            if (Math.abs(view.contentHeight - state.tall) < 1) return;
            state.tall = view.contentHeight;
            cx.notify();
          }}
        >
          <div class="flex flex-col gap-2 px-4 pb-3 w-full min-w-0">
            {assist.text ? <Markdown key="text" source={assist.text} selectable={true} size={14} onLink={(url: string) => follow(url, windowId)} /> : null}
            {assist.busy && (!assist.text || assist.phase === "acting") ? <Pulse text={waiting} state={state} cx={cx} /> : null}
            {assist.problem ? <div class="text-sm text-danger">{assist.problem}</div> : null}
            {assist.note ? <div class="text-xs text-muted">{assist.note}</div> : null}
            {assist.busy ? null : <Sources assist={assist} windowId={windowId} />}
          </div>
        </ScrollView>
      </Animated>
      {assist.busy || !assist.text ? null : (
        <div class="flex flex-row items-center gap-2 h-10 pl-4 pr-2 shrink-0 min-w-0 border-t border-border">
          <div class="flex-1 min-w-0 text-xs text-muted truncate">{assist.model}</div>
          <Press label="Continue in Chat" onClick={() => void continueInChat(assist, windowId).catch(warn("a chat wasn't opened"))} />
        </div>
      )}
    </div>
  );
}

function Said(props: { text: string; action?: string; onClick?: () => void }) {
  return (
    <div class="flex flex-col flex-1 items-center justify-center gap-3 px-6 pb-10 w-full">
      <div class="text-sm text-muted text-center max-w-[320px]">{props.text}</div>
      {props.action && props.onClick ? <Press label={props.action} onClick={props.onClick} /> : null}
    </div>
  );
}

function about(reading: Reading): string {
  const { article, place } = reading;
  if (!article) return place ? hostOf(place.url) : "";
  return [article.byline, hostOf(article.url), article.article ? `${article.minutes} min` : ""].filter(Boolean).join(" · ");
}

function Text(props: { article: Article; state: State; cx: Cx; windowId: string | undefined; onTask: (task: Task, picked: string) => void }) {
  const { article, state, cx, windowId } = props;
  const search = async () => {
    const words = state.picked.replace(/\s+/g, " ").trim().slice(0, MOST_WORDS);
    const engines = await call("search.engines", {}).catch(() => []);
    await open(searchFor(engines, words), { windowId });
  };
  const act = (run: () => void) => {
    state.used = true;
    cx.notify();
    run();
  };
  return (
    <ScrollView key={`article-${article.url}`} class="flex-1 min-h-0">
      <div class="flex flex-col items-center w-full px-6 pt-3 pb-12">
        <div class="flex flex-col gap-3 w-full max-w-[680px] min-w-0">
          {article.article ? null : (
            <div class="px-3 py-2 rounded-md bg-surface text-sm text-muted">There's no article on this page, so this is its plain text.</div>
          )}
          <Markdown
            key="article"
            source={titled(article)}
            selectable={true}
            images={true}
            size={POINTS[look.size]}
            font={look.font}
            class={article.dir === "rtl" ? "text-right" : ""}
            onLink={(url: string) => follow(url, windowId)}
            onSelect={(text: string) => {
              state.picked = text;
              if (!state.used) return;
              state.used = false;
              cx.notify();
            }}
          >
            {state.used ? null : (
              <Picked
                onSearch={() => act(() => void search().catch(warn("the search wasn't opened")))}
                onTask={(task) => act(() => props.onTask(task, state.picked))}
              />
            )}
          </Markdown>
          {article.truncated ? <div class="text-sm text-muted">The rest of this page is too long to show here.</div> : null}
        </div>
      </div>
    </ScrollView>
  );
}

export default function Reader(props: { id: string }, cx: ViewContext<{}>) {
  const kept = cx.useRef<State | null>(null);
  const state = (kept.current ??= newState());
  for (const topic of [props.id, "tabs", "settings", "look"]) watch(cx, topic);
  if (!state.loaded) {
    if (!state.asked) {
      void Promise.all([readersReady, settingsReady]).then(() => {
        state.loaded = true;
        readingOf(props.id).follow();
        cx.notify();
      });
    }
    state.asked = true;
    return <Loading />;
  }
  const reading = readingOf(props.id);
  const windowId = tabShowing(props.id)?.windowId;
  const { article, assist } = reading;
  const go = (panel: Panel) => {
    if (state.panel === panel) return;
    state.arrivals.leave(state.panel);
    state.panel = panel;
    cx.notify();
  };
  const ask = (task: Task, picked = "") => {
    if (!lastChoice()) {
      state.after = { task, picked };
      go("keys");
      return;
    }
    go("read");
    state.tall = 0;
    reading.ask(task, picked);
  };
  const ready = () => {
    const { after } = state;
    state.after = null;
    if (after) ask(after.task, after.picked);
    else go("read");
  };
  const body = () => {
    if (article) return <Text article={article} state={state} cx={cx} windowId={windowId} onTask={ask} />;
    if (reading.problem) return <Said text={reading.problem} action="Try again" onClick={() => reading.again()} />;
    if (reading.page()) return <Said text="Reading the page…" />;
    if (!reading.place) return <Said text="The page this was reading isn't known anymore. Open Reader again from the + menu." />;
    return <Said text="The page this was reading is closed." action="Open it again" onClick={() => void reading.reopen().catch(warn("the page wasn't opened"))} />;
  };
  return (
    <div class="flex flex-col size-full bg-background text-foreground">
      <Bar title={about(reading)} quiet={true}>
        <Tap icon="TextFormat" on={state.look} onClick={() => {
          state.look = !state.look;
          cx.notify();
        }} />
        {state.panel === "keys" ? <Tap icon="XMark" onClick={() => go("read")} /> : <Tap icon="Reload" size={13} onClick={() => reading.again()} />}
      </Bar>
      <div class="flex flex-row flex-wrap items-center gap-1 px-3 pb-2 shrink-0 w-full">
        {TASKS.map(({ task, label }) => (
          <Press key={task} label={label} off={!article} onClick={() => ask(task)} />
        ))}
      </div>
      <Look open={state.look} />
      {assist && state.panel === "read" ? <Card reading={reading} assist={assist} state={state} cx={cx} windowId={windowId} /> : null}
      <Enter id={state.panel} arrivals={state.arrivals} cx={cx} quietly={state.panel === "read"} class="flex flex-col flex-1 min-h-0 w-full">
        {state.panel === "keys" ? (
          <ScrollView key="keys" class="flex-1 min-h-0">
            <Keys state={state.keys} cx={cx} windowId={windowId} onReady={ready} />
          </ScrollView>
        ) : (
          body()
        )}
      </Enter>
    </div>
  );
}
