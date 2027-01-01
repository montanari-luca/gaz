import type { ViewContext } from "ardia/ui";
import { writeText } from "ardia/clipboard";
import { open } from "ardia/tabs";
import { Favicon, Icon, Markdown, ScrollView, TextInput } from "ardia/widgets";
import { Actions, Asking, blocksOf } from "./actions";
import type { Shown } from "./actions";
import { nameOf } from "./attach";
import type { Given } from "./attach";
import { chatTab, choices, isNote, tabTitle } from "./context";
import { Keys, keysState } from "./keys";
import { Arrivals, Enter, EntryList, Gone, Links, Loading, Press, Pulse, SaveProblem, Tap, Unfold, inner, listed, outer } from "./parts";
import type { Model, Provider } from "./providers";
import { SUMMARIZE, sessionOf } from "./session";
import type { Session } from "./session";
import { listing, providerOf, refresh, searches, setSearches, settingsReady, turnedOn } from "./settings";
import type { Choice } from "./settings";
import { entryOf, panelOf, ready, show, showPanel, shownTitle, watch } from "./store";
import type { Tab } from "./store";
import { partsOf } from "./transcript";
import type { Message, Source } from "./transcript";
import { isLink, searcher } from "./web";

type Cx = ViewContext<any>;
type Viewport = { scrollTop: number; viewportHeight: number; contentHeight: number };

const PICKER = 280;
const MOST_ROWS = 120;
const MOST_TILES = 6;

const newState = (id: string) => ({
  panel: panelOf(id),
  picker: "" as "" | "models" | "tabs",
  shown: "models" as "models" | "tabs",
  filter: "",
  filterFocus: 0,
  arrivals: new Arrivals(),
  list: listed(),
  keys: keysState(),
  loaded: false,
  asked: false,
  opened: false,
  stick: true,
  nonce: 1,
  top: 0,
  copied: -1,
  bright: true,
  actions: { open: new Set<string>(), bright: true } as Shown,
});
type State = ReturnType<typeof newState>;

const warn = (what: string) => (error: unknown) => console.warn(`${what}: ${String(error)}`);

const ICONS: Record<Source["kind"], string> = { page: "Globe", note: "Pencil", file: "DocText" };
const iconOf = (type: string): string => (type === "application/pdf" ? "DocText" : "Photo");

function Mark(props: { tab: Tab }) {
  if (isNote(props.tab)) return <Icon name="Pencil" size={12} color="muted" />;
  const { url, title, favicon } = props.tab;
  return favicon ? <Favicon url={url} title={title} favicon={favicon} size={13} /> : <Icon name="Globe" size={12} color="muted" />;
}

function Written(props: { session: Session; message: Message; at: number; title: string; whole: boolean; how: string }) {
  const { session, message, at } = props;
  const edit = message.edits?.[at];
  const entry = edit ? entryOf(edit.note) : undefined;
  const name = entry ? shownTitle(entry) : props.title || "a note";
  const line = !edit
    ? props.whole
      ? `Text for “${name}”`
      : "Writing the note…"
    : edit.undone
      ? `Undone in “${name}”`
      : entry
        ? `${props.how === "replace" ? "Rewrote" : "Added to"} “${name}”`
        : "Written to a note that was deleted";
  return (
    <div class="flex flex-row items-center gap-2 w-full px-3 h-10 rounded-lg bg-surface border border-border">
      <Icon name="Pencil" size={13} color="muted" />
      <div class="flex-1 min-w-0 text-sm truncate">{line}</div>
      {edit && entry && !edit.undone ? (
        <Press label="Undo" onClick={() => void session.undo(message, at).catch(warn("the note wasn't put back"))} />
      ) : null}
      {entry ? (
        <Press
          label="Open"
          onClick={() => void show(entry, { windowId: chatTab(session.entry.id)?.windowId, beside: true }).catch(warn("the note wasn't opened"))}
        />
      ) : null}
    </div>
  );
}

function Asked(props: { message: Message }) {
  const sources = props.message.sources ?? [];
  return (
    <div class="flex flex-col items-end gap-1 w-full">
      {props.message.text ? (
        <div class="max-w-[88%] px-3 py-2 rounded-2xl bg-surface-hover text-sm leading-normal">{props.message.text}</div>
      ) : null}
      {(props.message.files ?? []).map((file, index) => (
        <div key={`file-${index}`} class="flex flex-row items-center gap-1 max-w-[88%] min-w-0 text-xs text-muted">
          <Icon name={iconOf(file.type)} size={11} color="muted" />
          <div class="truncate min-w-0">{file.left ? `${file.name} (left out)` : file.name}</div>
        </div>
      ))}
      {sources.map((source, index) => (
        <div key={`source-${index}`} class="flex flex-row items-center gap-1 max-w-[88%] min-w-0 text-xs text-muted">
          <Icon name={ICONS[source.kind]} size={11} color="muted" />
          <div class="truncate min-w-0">
            {source.text ? `${source.title}${source.cut ? " (first part only)" : ""}` : `${source.title} (couldn't be read)`}
          </div>
        </div>
      ))}
    </div>
  );
}

function Answered(props: { session: Session; state: State; message: Message; at: number; last: boolean; cx: Cx }) {
  const { session, state, message, at, last, cx } = props;
  const running = last && session.busy;
  let writes = -1;
  const windowId = chatTab(session.entry.id)?.windowId;
  const blocks = blocksOf(message.steps ?? [], message.text);
  const words = blocks.flatMap((block) => (block.kind === "text" ? [block.text] : [])).join("\n\n");
  const acting = message.steps?.[message.steps.length - 1]?.calls.some((call) => call.state === "running" && call.label);
  const looking = session.phase === "searching";
  const waiting = looking ? "Searching the web…" : session.phase === "thinking" ? "Thinking…" : message.steps?.length ? "Working…" : "Waiting for the answer…";
  const copy = () => {
    const text = partsOf(words)
      .map((part) => part.text)
      .join("\n\n");
    writeText(text)
      .then(() => {
        state.copied = at;
        cx.notify();
        setTimeout(() => {
          state.copied = -1;
          cx.notify();
        }, 1200);
      })
      .catch(warn("the answer wasn't copied"));
  };
  return (
    <div class="flex flex-col gap-2 w-full min-w-0">
      {blocks.map((block) => {
        if (block.kind === "calls") {
          return <Actions key={block.key} id={`${at}-${block.key}`} calls={block.calls} shown={state.actions} tell={() => cx.notify()} />;
        }
        const growing = running && block.key === "text-last";
        return partsOf(block.text).map((part, index) => {
          const key = `${block.key}-${index}`;
          if (part.kind === "text") {
            return <Markdown key={key} source={part.text} onLink={(url: string) => void open(url, { windowId }).catch(warn("a link wasn't opened"))} />;
          }
          if (part.whole) writes++;
          return <Written key={key} session={session} message={message} at={part.whole ? writes : -1} title={part.title} whole={part.whole && !growing} how={part.how} />;
        });
      })}
      {last && session.card ? <Asking card={session.card} /> : null}
      {running && (!message.text || looking) && !session.card && !acting ? (
        <Pulse text={waiting} state={state} cx={cx} />
      ) : null}
      {running ? null : (
        <Links links={message.links ?? []} onOpen={(url) => isLink(url) && void open(url, { windowId }).catch(warn("a link wasn't opened"))} />
      )}
      {message.problem ? <div class="px-3 py-2 rounded-lg bg-surface text-sm text-danger">{message.problem}</div> : null}
      {message.note ? <div class="text-xs text-muted">{message.note}</div> : null}
      {running ? null : (
        <div class="flex flex-row items-center gap-1 w-full min-w-0">
          {words ? <Tap icon={state.copied === at ? "Check" : "Copy"} size={13} onClick={copy} /> : null}
          {last ? <Tap icon="Reload" size={13} onClick={() => void session.retry()} /> : null}
          <div class="flex-1 min-w-0 text-xs text-muted truncate">{message.model ?? ""}</div>
        </div>
      )}
    </div>
  );
}

function Tile(props: { tab: Tab; first: boolean }) {
  const { url, title, favicon } = props.tab;
  return (
    <div class={`flex items-center justify-center size-10 rounded-[11px] shrink-0 bg-bar border border-bar-border shadow-sm ${props.first ? "" : "-ml-1"}`}>
      {isNote(props.tab) || !favicon ? (
        <Icon name={isNote(props.tab) ? "Pencil" : "Globe"} size={20} color="muted" />
      ) : (
        <Favicon url={url} title={title} favicon={favicon} size={24} />
      )}
    </div>
  );
}

function Welcome(props: { session: Session; tabs: Tab[]; onKeys: () => void }) {
  const { session, tabs } = props;
  const page = tabs.some((tab) => !isNote(tab));
  const about = tabs.length > 1 ? "these pages" : tabs.length === 1 ? tabTitle(tabs[0]) : "";
  const ideas = tabs.length > 0
    ? [page ? SUMMARIZE : "Summarize this note", page ? "Summarize this in a note" : "Tidy up this note", "What are the key points?"]
    : [];
  const line = !session.model
    ? "Add an API key from OpenAI, Anthropic, Google and others, or use a model that runs on this computer."
    : about
      ? "What’s on it goes along with your question. Add more pages with +."
      : "Ask anything, or add a page with + to ask about it.";
  return (
    <div class="flex flex-col items-center justify-center flex-1 px-6 py-8 w-full">
      {tabs.length > 0 ? (
        <div class="flex flex-row items-center justify-center pb-9">
          {tabs.slice(0, MOST_TILES).map((tab, index) => (
            <Tile key={tab.id} tab={tab} first={index === 0} />
          ))}
        </div>
      ) : null}
      <div class="flex flex-row flex-wrap justify-center gap-x-[5px] w-full font-serif text-base font-semibold">
        <div class="shrink-0">{!session.model ? "Bring your own AI" : about ? "Ask a question about" : "Ask a question"}</div>
        {session.model && about ? <div class="min-w-0 max-w-full truncate text-muted">{about}</div> : null}
      </div>
      <div class="pt-2 max-w-[260px] text-sm leading-normal text-muted text-center">{line}</div>
      {session.model ? (
        <div class="flex flex-col items-center gap-px pt-5">
          {ideas.map((idea) => (
            <div
              key={idea}
              class="flex items-center h-8 px-3 rounded-lg text-sm text-muted whitespace-nowrap cursor-pointer hover:bg-surface-hover hover:text-foreground"
              onClick={inner(() => void session.send(idea))}
            >
              {idea}
            </div>
          ))}
        </div>
      ) : (
        <div class="pt-5">
          <Press label="Add a key" strong={true} onClick={props.onKeys} />
        </div>
      )}
    </div>
  );
}

function ModelRows(props: { session: Session; state: State; onPick: (choice: Choice) => void; onKeys: () => void }) {
  const { session, state } = props;
  const wanted = state.filter.trim().toLowerCase();
  const on = turnedOn();
  const now = session.model;
  let room = MOST_ROWS;
  const row = (provider: Provider, model: Model, label: string) => {
    const picked = now?.provider === provider.id && now.id === model.id;
    return (
      <div
        key={`${provider.id}/${model.id}/${label}`}
        class={`flex flex-row items-center gap-2 h-8 px-2 rounded-md cursor-pointer shrink-0 ${picked ? "bg-surface-hover" : "hover:bg-surface-hover"}`}
        onClick={() => props.onPick({ provider: provider.id, id: model.id, name: model.name, output: model.output })}
      >
        <div class="flex-1 min-w-0 text-sm truncate">{label}</div>
        {picked ? <Icon name="Check" size={12} color="foreground" /> : null}
      </div>
    );
  };
  return (
    <div class="flex flex-col gap-1 px-2 pb-2 w-full">
      {on.map((provider) => {
        const { models, busy, problem } = listing(provider.id);
        const found = models.filter((model) => `${provider.name} ${model.name} ${model.id}`.toLowerCase().includes(wanted));
        const rows = found.slice(0, Math.max(room, 0));
        room -= rows.length;
        const typed = state.filter.trim();
        const exact = models.some((model) => model.id === typed);
        return (
          <div key={provider.id} class="flex flex-col w-full shrink-0">
            <div class="px-2 pt-2 pb-1 text-xs text-muted">{busy && models.length === 0 ? `${provider.name}: loading…` : provider.name}</div>
            {problem ? <div class="px-2 pb-1 text-xs text-danger">{problem}</div> : null}
            {rows.map((model) => row(provider, model, model.name))}
            {found.length > rows.length ? <div class="px-2 text-xs text-muted">{`${found.length - rows.length} more. Type to narrow the list.`}</div> : null}
            {typed && !exact && found.length === 0 ? row(provider, { id: typed, name: typed, created: 0, output: 0 }, `Use “${typed}”`) : null}
          </div>
        );
      })}
      <div class="flex flex-row pt-2 px-2 shrink-0">
        <Press label="Add or remove keys" onClick={props.onKeys} />
      </div>
    </div>
  );
}

function Chip(props: { mark: any; name: string; onRemove: () => void }) {
  return (
    <div class="flex flex-row items-center gap-1 h-6 pl-2 pr-1 max-w-[180px] min-w-0 rounded-md bg-surface-hover">
      {props.mark}
      <div class="text-xs truncate min-w-0">{props.name}</div>
      <div class="flex items-center justify-center size-4 rounded shrink-0 cursor-pointer hover:bg-border" onClick={props.onRemove}>
        <Icon name="XMark" size={9} color="muted" />
      </div>
    </div>
  );
}

const markOf = (given: Given) => <Icon name={"file" in given ? iconOf(given.file.type) : "DocText"} size={12} color="muted" />;

function TabRows(props: { tabs: Tab[]; filter: string; onPick: (tab: Tab) => void; onFiles: () => void }) {
  const wanted = props.filter.trim().toLowerCase();
  const found = props.tabs.filter((tab) => `${tabTitle(tab)} ${tab.url}`.toLowerCase().includes(wanted));
  return (
    <div class="flex flex-col gap-1 px-2 py-1 w-full">
      {wanted ? null : (
        <div class="flex flex-row items-center gap-2 h-8 px-2 rounded-md cursor-pointer shrink-0 hover:bg-surface-hover" onClick={props.onFiles}>
          <Icon name="Paperclip" size={12} color="muted" />
          <div class="flex-1 min-w-0 text-sm truncate">Attach files…</div>
        </div>
      )}
      {found.map((tab) => (
        <div
          key={tab.id}
          class="flex flex-row items-center gap-2 h-8 px-2 rounded-md cursor-pointer shrink-0 hover:bg-surface-hover"
          onClick={() => props.onPick(tab)}
        >
          <Mark tab={tab} />
          <div class="flex-1 min-w-0 text-sm truncate">{tabTitle(tab)}</div>
        </div>
      ))}
      {found.length === 0 ? <div class="px-2 py-2 text-sm text-muted">No other tabs to add.</div> : null}
    </div>
  );
}

function Composer(props: { session: Session; state: State; tabs: Tab[]; cx: Cx; onKeys: () => void }) {
  const { session, state, tabs, cx } = props;
  const pick = (picker: State["picker"]) => {
    state.picker = state.picker === picker ? "" : picker;
    if (state.picker) {
      state.shown = state.picker;
      state.filter = "";
      state.filterFocus++;
    } else session.focus++;
    if (state.picker === "models") for (const provider of turnedOn()) void refresh(provider.id);
    cx.notify();
  };
  const close = () => {
    state.picker = "";
    session.focus++;
    cx.notify();
  };
  const send = (text: string) => {
    if (!session.model) {
      props.onKeys();
      return;
    }
    state.stick = true;
    state.nonce++;
    void session.send(text);
  };
  const open = state.picker !== "";
  const given = session.given;
  const chips = tabs.length + given.length > 0;
  const can = (Boolean(session.draft.trim()) || given.length > 0) && !session.busy && !session.attaching;
  const provider = session.model ? providerOf(session.model.provider) : undefined;
  const online = provider ? searcher(provider) !== null : false;
  return (
    <div class="flex flex-col mx-[14px] mb-6 rounded-[18px] bg-bar border border-bar-border shrink-0 overflow-hidden">
      <Unfold id="picker" open={open} height={PICKER}>
        <div class="flex flex-col size-full">
          <div class="px-3 pt-3 pb-1 shrink-0">
            <TextInput
              key={`filter-${state.shown}`}
              label={state.shown === "models" ? "Find a model" : "Find a tab"}
              placeholder={state.shown === "models" ? "Find a model" : "Find a tab"}
              value={state.filter}
              focusToken={open ? `filter:${session.entry.id}:${cx.viewId}:${state.filterFocus}` : ""}
              class="w-full"
              onChange={(value: string) => {
                state.filter = value;
                cx.notify();
              }}
            />
          </div>
          <ScrollView key={`rows-${state.shown}`} class="flex-1 min-h-0">
            {state.shown === "models" ? (
              <ModelRows
                session={session}
                state={state}
                onKeys={props.onKeys}
                onPick={(choice) => {
                  session.use(choice);
                  close();
                }}
              />
            ) : (
              <TabRows
                tabs={choices(session.entry.id, tabs)}
                filter={state.filter}
                onPick={(tab) => {
                  session.share(tab.id);
                  close();
                }}
                onFiles={() => {
                  close();
                  session.pickFiles().catch(warn("files weren't attached"));
                }}
              />
            )}
          </ScrollView>
        </div>
      </Unfold>
      {chips ? (
        <div class="flex flex-row flex-wrap items-center gap-1 px-[13px] pt-3 w-full">
          {tabs.map((tab) => (
            <Chip key={tab.id} mark={<Mark tab={tab} />} name={tabTitle(tab)} onRemove={() => session.unshare(tab.id)} />
          ))}
          {given.map((each, at) => (
            <Chip key={`given-${at}`} mark={markOf(each)} name={nameOf(each)} onRemove={() => session.detach(each)} />
          ))}
        </div>
      ) : null}
      {session.attaching ? <div class="px-[17px] pt-2 text-xs text-muted">Reading the files…</div> : null}
      {session.refused ? <div class="px-[17px] pt-2 text-xs text-danger whitespace-pre-wrap">{session.refused}</div> : null}
      <div key="entry" class={`px-[17px] w-full ${chips ? "pt-[10px]" : "pt-[14px]"}`}>
        <TextInput
          key="message"
          plain={true}
          multiline={true}
          maxHeight={168}
          returnSubmits={true}
          size={14}
          label="Message"
          placeholder={tabs.length > 0 ? "Ask about this or anything else" : "Ask anything"}
          value={session.draft}
          focusToken={session.focus ? `${session.entry.id}:message:${session.focus}` : ""}
          class="w-full"
          onChange={(value: string) => {
            const could = Boolean(session.draft.trim());
            session.draft = value;
            if (could !== Boolean(value.trim())) cx.notify();
          }}
          onSubmit={send}
        />
      </div>
      <div class="flex flex-row items-center gap-1 pl-[9px] pr-[7px] pb-[7px] pt-2 w-full">
        <Tap icon="Plus" size={14} on={state.picker === "tabs"} onClick={() => pick("tabs")} />
        {online ? (
          <Tap icon="Globe" size={14} on={searches()} onClick={() => void setSearches(!searches()).catch(warn("the search choice wasn't saved"))} />
        ) : null}
        <div
          class={`flex flex-row items-center gap-1 h-7 px-2 rounded-md min-w-0 cursor-pointer ${state.picker === "models" ? "bg-surface-hover" : "hover:bg-surface-hover"}`}
          onClick={() => (turnedOn().length > 0 ? pick("models") : props.onKeys())}
        >
          <div class="text-xs text-muted truncate min-w-0">{session.model?.name ?? "Add a key"}</div>
          <Icon name="ChevronUpDown" size={10} color="muted" />
        </div>
        <div class="flex-1" />
        {session.busy ? (
          <div class="flex items-center justify-center size-8 rounded-full shrink-0 cursor-pointer bg-foreground active:opacity-80" onClick={() => session.stop()}>
            <div class="size-2 rounded-xs bg-background" />
          </div>
        ) : (
          <div
            class={`flex items-center justify-center size-8 rounded-full shrink-0 ${can ? "cursor-pointer bg-accent active:opacity-80" : "bg-surface-hover"}`}
            onClick={() => {
              if (can) send(session.draft);
            }}
          >
            <Icon name="ArrowUp" size={15} color={can ? "accent-foreground" : "muted"} />
          </div>
        )}
      </div>
    </div>
  );
}

export default function Chat(props: { id: string }, cx: ViewContext<{}>) {
  const kept = cx.useRef<State | null>(null);
  const state = (kept.current ??= newState(props.id));
  for (const topic of [props.id, "entries", "problems", "settings", "tabs"]) watch(cx, topic);
  if (!state.loaded) {
    if (!state.asked) void Promise.all([ready, settingsReady]).then(() => {
      state.loaded = true;
      cx.notify();
    });
    state.asked = true;
    return <Loading />;
  }
  const entry = entryOf(props.id);
  if (!entry) return <Gone kind="chat" from={chatTab(props.id)} />;
  const session = sessionOf(entry);
  if (!session) return <div class="size-full" />;
  const quietly = !state.opened;
  state.opened = true;
  const tabs = session.shared();
  const windowId = chatTab(entry.id)?.windowId;
  const panel = panelOf(entry.id);
  if (state.panel !== panel) {
    state.arrivals.leave(`panel-${state.panel || "chat"}`);
    state.panel = panel;
    state.picker = "";
    if (!panel) session.focus++;
  }
  const go = (next: string) => showPanel(entry.id, next);
  const seen = (view: Viewport) => {
    const below = view.contentHeight - view.viewportHeight - view.scrollTop;
    const up = view.scrollTop < state.top - 1;
    state.top = view.scrollTop;
    if (below < 24) state.stick = true;
    else if (up) state.stick = false;
    else if (state.stick) {
      state.nonce++;
      cx.notify();
    }
  };
  const last = session.messages.length - 1;
  return (
    <div class="flex flex-col size-full text-foreground">
      <SaveProblem />
      <Enter id={`panel-${panel || "chat"}`} arrivals={state.arrivals} cx={cx} quietly={quietly} class="flex flex-col flex-1 min-h-0 w-full">
        {panel === "keys" ? (
          <ScrollView key="keys" class="flex-1 min-h-0">
            <Keys state={state.keys} cx={cx} windowId={windowId} onReady={() => go("")} />
          </ScrollView>
        ) : panel === "list" ? (
          <ScrollView key="list" class="flex-1 min-h-0">
            <EntryList kind="chat" open={entry.id} state={state.list} cx={cx} from={chatTab(entry.id)} onPick={() => go("")} />
          </ScrollView>
        ) : (
          <ScrollView key="messages" class="flex-1 min-h-0" scrollTop={10_000_000} scrollNonce={state.nonce} onViewport={seen}>
            <div
              class="flex flex-col gap-5 px-4 pt-1 pb-6 min-h-full w-full"
              onClick={outer(() => {
                state.picker = "";
                session.focus++;
                cx.notify();
              })}
            >
              {session.messages.length === 0 ? (
                <Welcome session={session} tabs={tabs} onKeys={() => go("keys")} />
              ) : (
                session.messages.map((message, at) => (
                  <Enter key={`message-${at}`} id={`message-${at}-${message.role}`} arrivals={state.arrivals} cx={cx} quietly={quietly} class="w-full">
                    {message.role === "user" ? (
                      <Asked message={message} />
                    ) : (
                      <Answered session={session} state={state} message={message} at={at} last={at === last} cx={cx} />
                    )}
                  </Enter>
                ))
              )}
            </div>
          </ScrollView>
        )}
      </Enter>
      {panel === "" ? <Composer session={session} state={state} tabs={tabs} cx={cx} onKeys={() => go("keys")} /> : null}
    </div>
  );
}
