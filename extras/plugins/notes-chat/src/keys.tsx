import type { ViewContext } from "ardia/ui";
import { open } from "ardia/tabs";
import { Icon, TextInput } from "ardia/widgets";
import { Press } from "./parts";
import { CUSTOM, PROVIDERS, customProvider } from "./providers";
import type { Provider } from "./providers";
import { connect, connectCustom, disconnect, isOn, listing, providerOf } from "./settings";

type Cx = ViewContext<any>;
export type KeysState = {
  open: string;
  typed: string;
  address: string;
  busy: boolean;
  problem: string;
  focus: number;
  onKey: boolean;
};

export const keysState = (): KeysState => ({
  open: "",
  typed: "",
  address: "",
  busy: false,
  problem: "",
  focus: 0,
  onKey: false,
});

function Row(props: { provider: Provider; state: KeysState; cx: Cx; windowId?: string; onReady: () => void }) {
  const { provider, state, cx } = props;
  const custom = provider.id === CUSTOM;
  const on = isOn(provider.id);
  const opened = state.open === provider.id;
  const count = listing(provider.id).models.length;
  const run = (work: Promise<string>, then?: () => void) => {
    state.busy = true;
    state.problem = "";
    cx.notify();
    void work.then((problem) => {
      state.busy = false;
      state.problem = problem;
      if (!problem) {
        state.open = "";
        state.typed = "";
        state.address = "";
        then?.();
      }
      cx.notify();
    });
  };
  const submit = () => {
    if (state.busy) return;
    run(custom ? connectCustom(state.address, state.typed) : connect(provider, state.typed), props.onReady);
  };
  const press = () => {
    if (state.busy) return;
    if (provider.local && !custom && !on) {
      state.open = provider.id;
      run(connect(provider, ""), props.onReady);
      return;
    }
    state.open = opened ? "" : provider.id;
    state.typed = "";
    state.address = "";
    state.problem = "";
    state.onKey = !custom;
    state.focus++;
    cx.notify();
  };
  const move = (event: { key: string; modifiers: Record<string, boolean> }) => {
    const { control, alt, platform } = event.modifiers;
    if (event.key !== "tab" || control || alt || platform) return;
    state.onKey = !state.onKey;
    state.focus++;
    cx.notify();
  };
  const status = on
    ? count > 0
      ? `${count} models`
      : "Added"
    : custom
      ? "Any OpenAI-compatible address"
      : provider.local
        ? "Runs on this computer"
        : "";
  return (
    <div key={provider.id} class={`flex flex-col rounded-lg w-full ${opened ? "bg-surface" : ""}`}>
      <div
        class={`flex flex-row items-center gap-2 h-10 px-3 rounded-lg cursor-pointer ${opened ? "" : "hover:bg-surface-hover"}`}
        onClick={press}
      >
        <div class="text-sm shrink-0">{provider.name}</div>
        <div class="flex-1 min-w-0 text-xs text-muted truncate">{status}</div>
        {on ? <Icon name="CheckCircleFill" size={14} color="success" /> : <Icon name={provider.local && !custom ? "Plug" : "Plus"} size={13} color="muted" />}
      </div>
      {opened ? (
        <div class="flex flex-col gap-2 px-3 pb-3 w-full" onKeyDown={custom && !on ? move : undefined}>
          {custom && !on ? (
            <TextInput
              key="address"
              label="Server address"
              placeholder="https://example.com/v1"
              value={state.address}
              focusToken={state.onKey ? "" : `keys:address:${cx.viewId}:${state.focus}`}
              class="w-full"
              onChange={(value: string) => {
                state.address = value;
              }}
              onSubmit={submit}
            />
          ) : null}
          {on || (provider.local && !custom) ? null : (
            <TextInput
              key="key"
              secure={true}
              label={`${provider.name} API key`}
              placeholder={custom ? "API key, if the server needs one" : "Paste your API key"}
              value={state.typed}
              focusToken={state.onKey ? `keys:key:${cx.viewId}:${state.focus}` : ""}
              class="w-full"
              onChange={(value: string) => {
                state.typed = value;
              }}
              onSubmit={submit}
            />
          )}
          {state.problem ? <div class="text-sm text-danger">{state.problem}</div> : null}
          <div class="flex flex-row items-center gap-2 w-full">
            {on ? (
              <Press label={state.busy ? "Removing…" : "Remove"} off={state.busy} onClick={() => run(disconnect(provider.id))} />
            ) : (
              <Press label={state.busy ? "Checking…" : provider.local && !custom ? "Try again" : "Save"} strong={true} off={state.busy} onClick={submit} />
            )}
            {provider.keys ? (
              <Press
                label="Get a key"
                onClick={() => void open(provider.keys, { windowId: props.windowId }).catch(() => {})}
              />
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

export function Keys(props: { state: KeysState; cx: Cx; windowId?: string; onReady: () => void }) {
  const row = (provider: Provider) => (
    <Row provider={provider} state={props.state} cx={props.cx} windowId={props.windowId} onReady={props.onReady} />
  );
  return (
    <div class="flex flex-col gap-1 px-3 pb-6 w-full">
      <div class="flex flex-col gap-1 px-3 pb-3">
        <div class="text-lg font-semibold">Your models</div>
        <div class="text-sm text-muted">
          Chat talks straight to the provider you pick, with your own key. Keys stay on this computer, in its password store. The provider bills you.
        </div>
      </div>
      {PROVIDERS.filter((provider) => !provider.local).map(row)}
      <div class="px-3 pt-3 pb-1 text-xs text-muted">On this computer or your own server</div>
      {PROVIDERS.filter((provider) => provider.local).map(row)}
      {row(providerOf(CUSTOM) ?? customProvider(""))}
    </div>
  );
}
