import { headersFor, messageIn, parsed, short, words } from "./providers";
import type { Listed, Provider, Request } from "./providers";
import { TOOLS, schemaOf } from "./tools";
import { quoted, withoutThinking } from "./transcript";
import type { Attached, Call, Picture, Turn } from "./transcript";
import { Found, marked, searchTool } from "./web";

export type Shape = { tools: boolean; pictures: boolean; thinking: boolean; past: boolean; web?: boolean; documents?: boolean };
export type Asked = { id: string; name: string; input: string };
export type Phase = "waiting" | "thinking" | "writing" | "acting" | "searching";
type Sent = { id: string; name: string; input: string; result: string; failed: boolean; picture?: Picture };
type Said = { role: "user"; text: string; files?: Attached[] } | { role: "assistant"; text: string; calls: Sent[]; kept: unknown };

export const WHOLE: Shape = { tools: true, pictures: true, thinking: true, past: true };
const DEFAULT_OUTPUT = 32_000;
const MOST_OUTPUT = 64_000;
const FEW_PICTURES = 2;
const FEW_FILES = 5;
const PDF = "application/pdf";
const READS_PDF = new Set(["anthropic", "openai", "openrouter"]);
const PICTURES_IN_RESULTS = new Set(["mistral", "deepseek"]);
const KEEPS_ACROSS_MODELS = new Set(["anthropic", "google", "deepseek", "moonshot"]);
const WANTS_REASONING = new Set(["deepseek", "moonshot"]);
const CLEARED = "[This older result was removed to save room. Look again if you need it.]";
const NO_PICTURE = "[The picture isn't included. Use read_page to see what the page holds.]";
const BETA = "context-management-2025-06-27";

const object = (text: string): Listed => {
  try {
    const value = JSON.parse(text);
    return value && typeof value === "object" && !Array.isArray(value) ? value : { INVALID_JSON: text };
  } catch {
    return text.trim() ? { INVALID_JSON: text } : {};
  }
};

const whole = (input: string): string => {
  const value = object(input);
  return "INVALID_JSON" in value ? JSON.stringify(value) : input.trim() ? input : "{}";
};

function keptFor(provider: Provider, model: string, turn: Turn, shape: Shape): unknown {
  if (!shape.past) return null;
  if (turn.role !== "assistant" || !turn.raw || turn.raw.provider !== provider.id) return null;
  if (turn.raw.model !== model && !KEEPS_ACROSS_MODELS.has(provider.id)) return null;
  if ((provider.kind === "chat") === Array.isArray(turn.raw.content)) return null;
  if (provider.kind !== "anthropic" || (shape.thinking && shape.web)) return turn.raw.content;
  const thought = shape.thinking ? (turn.raw.content as Listed[]) : withoutThinking(turn.raw.content);
  const blocks = shape.web ? thought : withoutSearches(thought);
  return blocks.length > 0 ? blocks : null;
}

const withoutSearches = (blocks: Listed[]): Listed[] =>
  blocks
    .filter((each) => each?.type !== "server_tool_use" && each?.type !== "web_search_tool_result")
    .map((each) => {
      if (each?.type !== "text" || !each.citations) return each;
      const { citations: _, ...plain } = each;
      return plain;
    });

export const sendable = (provider: Provider, shape: Shape, file: Attached): boolean => {
  if (file.type === PDF) return READS_PDF.has(provider.id) && shape.documents !== false;
  return shape.pictures;
};

function unsent(provider: Provider, shape: Shape, file: Attached): string {
  if (file.left) return "isn't included any more";
  if (!sendable(provider, shape, file)) return "was attached, but you can't open this kind of file here. Say so if it matters";
  return file.data ? "was attached earlier and isn't included any more" : "was attached, but has since been moved or changed";
}

function withFiles(provider: Provider, shape: Shape, turn: { text: string; files?: Attached[] }, shown: Set<Attached>): Said {
  const all = turn.files ?? [];
  const files = all.filter((file) => shown.has(file));
  const lines = all.map((file) => `[${quoted(file.name)} ${shown.has(file) ? "is attached" : unsent(provider, shape, file)}.]`);
  return { role: "user", text: [...lines, turn.text].filter(Boolean).join("\n"), ...(files.length > 0 ? { files } : {}) };
}

function told(turn: { calls: Sent[] }): string {
  const lines = turn.calls.map((call) => `${call.name} ${call.input || "{}"}\n${call.result}`);
  return `[What your browser actions returned]\n${lines.join("\n\n")}`;
}

function put(out: Said[], said: Said): void {
  const plain = said.role === "user" || (said.calls.length === 0 && !said.kept);
  if (plain && !said.text.trim()) return;
  const last = out[out.length - 1];
  const joins = last?.role === said.role && plain && (last.role === "user" || (last.calls.length === 0 && !last.kept));
  if (!joins) {
    out.push(said);
    return;
  }
  last.text += `\n\n${said.text}`;
  if (last.role === "user" && said.role === "user" && said.files) last.files = [...(last.files ?? []), ...said.files];
}

export function prepared(provider: Provider, model: string, turns: Turn[], shape: Shape): Said[] {
  const out: Said[] = [];
  let made = 0;
  const seen = turns.flatMap((turn) => (turn.role === "assistant" ? (turn.calls ?? []) : [])).filter((call) => call.picture);
  const shown = new Set(!shape.pictures ? [] : provider.kind === "chat" ? seen.slice(-FEW_PICTURES) : seen);
  const given = turns.flatMap((turn) => (turn.role === "user" ? (turn.files ?? []) : []));
  const ready = given.filter((file) => file.data && !file.left && sendable(provider, shape, file));
  const files = new Set(provider.kind === "chat" ? ready.slice(-FEW_FILES) : ready);
  for (const turn of turns) {
    if (turn.role === "user") {
      put(out, withFiles(provider, shape, turn, files));
      continue;
    }
    const kept = shape.tools || !turn.calls?.length ? keptFor(provider, model, turn, shape) : null;
    const calls = (turn.calls ?? []).map((call: Call): Sent => {
      made++;
      const picture = shown.has(call) ? call.picture : undefined;
      const hidden = (call.picture && !picture) || call.pictured ? `\n${NO_PICTURE}` : "";
      return {
        id: kept ? call.id : `c${String(made).padStart(8, "0")}`,
        name: call.name,
        input: call.input,
        result: call.cleared ? CLEARED : (call.result || "Stopped by the person.") + (picture ? "" : hidden),
        failed: call.state === "failed",
        picture: call.cleared ? undefined : picture,
      };
    });
    if (calls.length > 0 && !kept && (!shape.tools || !shape.past)) {
      put(out, { role: "assistant", text: turn.text || "I used the browser.", calls: [], kept: null });
      put(out, { role: "user", text: told({ calls }) });
    } else put(out, { role: "assistant", text: turn.text, calls, kept });
  }
  while (out.length > 0 && out[0].role === "assistant") out.shift();
  return out;
}

const block = (picture: Picture) => ({ type: "image", source: { type: "base64", media_type: picture.type, data: picture.data } });
const dataUrl = (picture: { type: string; data?: string }): string => `data:${picture.type};base64,${picture.data}`;
const fileBlock = (file: Attached): Listed => {
  const source = { type: "base64", media_type: file.type, data: file.data };
  return file.type === PDF ? { type: "document", source, title: file.name.slice(0, 200) } : { type: "image", source };
};

function anthropicMessages(said: Said[]): Listed[] {
  const messages: { role: string; content: any }[] = [];
  const last = () => messages[messages.length - 1];
  for (const turn of said) {
    if (turn.role === "user") {
      const blocks = [...(turn.files ?? []).map(fileBlock), { type: "text", text: turn.text }];
      if (last()?.role === "user") last().content.push(...blocks);
      else messages.push({ role: "user", content: turn.files ? blocks : turn.text });
      continue;
    }
    const plain = [
      ...(turn.text.trim() ? [{ type: "text", text: turn.text }] : []),
      ...turn.calls.map((call) => ({ type: "tool_use", id: call.id, name: call.name, input: object(call.input) })),
    ];
    messages.push({ role: "assistant", content: turn.kept ?? plain });
    if (turn.calls.length === 0) continue;
    messages.push({
      role: "user",
      content: turn.calls.map((call) => ({
        type: "tool_result",
        tool_use_id: call.id,
        content: call.picture ? [{ type: "text", text: call.result }, block(call.picture)] : call.result,
        ...(call.failed ? { is_error: true } : {}),
      })),
    });
  }
  return messages;
}

function responsesInput(said: Said[]): Listed[] {
  const input: Listed[] = [];
  for (const turn of said) {
    if (turn.role === "user") {
      const files = (turn.files ?? []).map((file) =>
        file.type === PDF
          ? { type: "input_file", filename: file.name, file_data: dataUrl(file) }
          : { type: "input_image", image_url: dataUrl(file) },
      );
      input.push({ role: "user", content: [...files, { type: "input_text", text: turn.text }] });
      continue;
    }
    if (turn.kept) input.push(...(turn.kept as Listed[]));
    else {
      if (turn.text.trim()) input.push({ role: "assistant", content: [{ type: "output_text", text: turn.text }] });
      for (const call of turn.calls) {
        input.push({ type: "function_call", call_id: call.id, name: call.name, arguments: whole(call.input) });
      }
    }
    for (const call of turn.calls) {
      const output = call.picture
        ? [{ type: "input_text", text: call.result }, { type: "input_image", image_url: dataUrl(call.picture) }]
        : call.result;
      input.push({ type: "function_call_output", call_id: call.id, output });
    }
  }
  return input;
}

function chatMessages(provider: Provider, said: Said[]): Listed[] {
  const messages: Listed[] = [];
  const inResults = PICTURES_IN_RESULTS.has(provider.id);
  const picture = (each: { type: string; data?: string }) => ({
    type: "image_url",
    image_url: provider.id === "mistral" ? dataUrl(each) : { url: dataUrl(each) },
  });
  said.forEach((turn, at) => {
    if (turn.role === "user") {
      if (messages[messages.length - 1]?.role === "tool") messages.push({ role: "assistant", content: "Stopped." });
      const files = (turn.files ?? []).map((file) =>
        file.type === PDF ? { type: "file", file: { filename: file.name, file_data: dataUrl(file) } } : picture(file),
      );
      messages.push({ role: "user", content: turn.files ? [{ type: "text", text: turn.text }, ...files] : turn.text });
      return;
    }
    const calls = turn.calls.map((call) => ({
      id: call.id,
      type: "function",
      function: { name: call.name, arguments: whole(call.input) },
    }));
    const plain = {
      role: "assistant",
      content: turn.text || (calls.length > 0 ? null : ""),
      ...(WANTS_REASONING.has(provider.id) ? { reasoning_content: " " } : {}),
      ...(calls.length > 0 ? { tool_calls: calls } : {}),
    };
    messages.push((turn.kept as Listed | null) ?? plain);
    for (const call of turn.calls) {
      const content = call.picture && inResults ? [{ type: "text", text: call.result }, picture(call.picture)] : call.result;
      messages.push({ role: "tool", tool_call_id: call.id, content });
    }
    const pictures = inResults ? [] : turn.calls.flatMap((call) => (call.picture ? [picture(call.picture)] : []));
    if (pictures.length === 0) return;
    messages.push({ role: "user", content: [{ type: "text", text: "Here is what look showed." }, ...pictures] });
    if (said[at + 1]?.role === "user") messages.push({ role: "assistant", content: "Stopped." });
  });
  return messages;
}

export function chatRequest(
  provider: Provider,
  key: string,
  model: { id: string; output: number },
  system: string,
  turns: Turn[],
  shape: Shape,
): Request {
  const said = prepared(provider, model.id, turns, shape);
  const search = shape.web ? searchTool(provider) : { tools: [] };
  const withSearch = (tools: Listed[]): Listed => {
    const all = [...(shape.tools ? tools : []), ...search.tools];
    return all.length > 0 ? { ...search, tools: all } : {};
  };
  const headers: Record<string, string> = { ...headersFor(provider, key), "content-type": "application/json" };
  const request = (path: string, body: Listed): Request => ({
    url: `${provider.base}/${path}`,
    method: "POST",
    headers,
    body: JSON.stringify(body),
  });
  if (provider.kind === "anthropic") {
    const tools = TOOLS.map((tool) => ({
      name: tool.name,
      description: tool.about,
      input_schema: schemaOf(tool),
      eager_input_streaming: true,
    }));
    const tokens = (value: number) => ({ type: "input_tokens", value });
    const clearing = {
      type: "clear_tool_uses_20250919",
      trigger: tokens(120_000),
      keep: { type: "tool_uses", value: 10 },
      clear_at_least: tokens(30_000),
    };
    if (shape.tools) headers["anthropic-beta"] = BETA;
    return request("messages", {
      model: model.id,
      max_tokens: Math.min(model.output || DEFAULT_OUTPUT, MOST_OUTPUT),
      stream: true,
      cache_control: { type: "ephemeral" },
      system,
      ...withSearch(tools),
      ...(shape.tools ? { context_management: { edits: [clearing] } } : {}),
      messages: anthropicMessages(said),
    });
  }
  const functions = TOOLS.map((tool) => ({ name: tool.name, description: tool.about, parameters: schemaOf(tool) }));
  if (provider.kind === "responses") {
    return request("responses", {
      model: model.id,
      instructions: system,
      input: responsesInput(said),
      ...withSearch(functions.map((each) => ({ type: "function", ...each, strict: false }))),
      stream: true,
      store: false,
    });
  }
  return request("chat/completions", {
    model: model.id,
    stream: true,
    messages: [{ role: "system", content: system }, ...chatMessages(provider, said)],
    ...withSearch(functions.map((each) => ({ type: "function", function: each }))),
  });
}

const NO_FILES =
  /(?:not|n't|un) ?(?:\w+ ){0,2}support\w*.{0,60}(?:pdf|file|document)|(?:pdf|file|document)\w*.{0,60}(?:not|n't|un)[ -]?(?:\w+ ){0,2}support|(?:unknown|invalid|unexpected).{0,40}(?:input_file|'file'|"file"|document)/;
const NO_TOOLS = [
  /(?:not|n't|cannot|unable to|no) (?:\w+ ){0,3}(?:support|allow|enable|accept|use)\w* .{0,60}(?:tool|function)/,
  /(?:tool|function)[\w\s"'`-]{0,60}(?:not|n't|un)[ -]?(?:\w+ ){0,2}(?:support|allow|enable|available|permitted)/,
  /(?:unsupported|unrecognized|unknown|unexpected|extra|invalid) (?:request )?(?:parameter|argument|field|input|key|property)s?.{0,60}\btools?\b/,
  /\btools?\b.{0,20}(?:extra inputs|extra fields|unsupported|unrecognized)/,
  /tools? param requires/,
];

export function adjusted(provider: Provider, model: string, status: number, body: string, turns: Turn[], shape: Shape): Shape | null {
  const online = shape.web === true;
  if (![400, 404, 405, 415, 422, 500, 501].includes(status) && !(online && status === 403)) return null;
  const said = `${messageIn(parsed(body))} ${body}`.toLowerCase().slice(0, 4000);
  if (/context.{0,20}(?:length|window)|too long|too large|token limit|maximum.{0,30}tokens/.test(said)) return null;
  const calls = turns.flatMap((turn) => (turn.role === "assistant" ? (turn.calls ?? []) : []));
  const files = turns.flatMap((turn) => (turn.role === "user" ? (turn.files ?? []) : [])).filter((file) => file.data && !file.left);
  if (online && (/(?:^|[^a-z])search/.test(said) || (provider.id === "xai" && [404, 405, 422].includes(status)))) return { ...shape, web: false };
  if (status === 403) return null;
  if (shape.documents !== false && files.some((file) => file.type === PDF) && NO_FILES.test(said)) return { ...shape, documents: false };
  const pictures = calls.some((call) => call.picture && !call.cleared) || files.some((file) => file.type !== PDF);
  if (shape.pictures && pictures && /image|picture|vision|visual|multi-?modal|must be a string|content.{0,40}(?:string|str\b)/.test(said)) {
    return { ...shape, pictures: false };
  }
  if (shape.thinking && provider.kind === "anthropic" && /thinking|signature/.test(said)) {
    return { ...shape, thinking: false };
  }
  if (shape.past && calls.length > 0 && /reasoning|encrypted|signature|tool_call|tool call|function call|call_id|role/.test(said)) {
    return { ...shape, past: false };
  }
  const worked = turns.some((turn) => turn.role === "assistant" && turn.calls?.length && turn.raw?.provider === provider.id && turn.raw.model === model);
  if (shape.tools && !worked && NO_TOOLS.some((words) => words.test(said))) {
    return { ...shape, tools: false };
  }
  if (online && NO_TOOLS.some((words) => words.test(said))) return { ...shape, web: false };
  return null;
}

const CUT = new Set([
  "max_tokens",
  "length",
  "max_output_tokens",
  "refusal",
  "content_filter",
  "model_context_window_exceeded",
  "schema_enforcement_failed",
  "insufficient_system_resource",
  "error",
]);
const FAILED = "The provider ended the answer with an error.";

export abstract class Reader {
  text = "";
  phase: Phase = "waiting";
  stop = "";
  problem = "";
  over = false;
  found = new Found();

  take(data: string): void {
    if (data.trim() === "[DONE]") {
      this.over = true;
      return;
    }
    const event = parsed(data);
    if (event) this.read(event);
  }

  get finished(): boolean {
    return this.over || this.stop !== "";
  }

  get runs(): boolean {
    return this.finished && !CUT.has(this.stop) && this.calls().length > 0;
  }

  protected say(text: string): void {
    if (!text) return;
    this.text += text;
    this.phase = "writing";
  }

  protected fail(event: Listed): void {
    this.problem = short(messageIn(event)) || FAILED;
  }

  protected abstract read(event: Listed): void;
  abstract calls(): Asked[];
  abstract raw(): unknown;
}

class AnthropicReader extends Reader {
  #blocks: Listed[] = [];
  #inputs = new Map<number, string>();

  protected read(event: Listed): void {
    const at = Number(event.index);
    const delta = (event.delta ?? {}) as Listed;
    switch (event.type) {
      case "content_block_start": {
        const started = { ...(event.content_block as Listed) };
        this.#blocks[at] = started;
        if (started.type === "text") {
          if (this.#blocks[at - 1]?.type === "web_search_tool_result" && this.text && !/\s$/.test(this.text)) this.text += "\n\n";
          this.say(words(started.text));
        } else if (started.type === "server_tool_use") this.phase = "searching";
        else this.phase = started.type === "tool_use" ? "acting" : "thinking";
        if (started.type === "web_search_tool_result" && Array.isArray(started.content)) this.found.searched = true;
        return;
      }
      case "content_block_stop":
        this.#cite(this.#blocks[at]);
        return;
      case "content_block_delta":
        this.#grow(at, delta);
        return;
      case "message_delta":
        this.stop = words(delta.stop_reason) || this.stop;
        return;
      case "message_stop":
        this.over = true;
        return;
      case "error":
        this.fail(event);
    }
  }

  #cite(ended: Listed | undefined): void {
    if (ended?.type !== "text" || !Array.isArray(ended.citations)) return;
    const cited = (ended.citations as Listed[]).map((each) => ({ url: words(each?.url), title: words(each?.title) }));
    this.text = this.found.mark(this.text, cited);
  }

  #grow(at: number, delta: Listed): void {
    const grown = this.#blocks[at];
    if (!grown) return;
    if (delta.type === "text_delta") {
      grown.text = words(grown.text) + words(delta.text);
      this.say(words(delta.text));
    } else if (delta.type === "citations_delta") {
      grown.citations = [...(Array.isArray(grown.citations) ? grown.citations : []), delta.citation];
    } else if (delta.type === "input_json_delta") {
      this.#inputs.set(at, (this.#inputs.get(at) ?? "") + words(delta.partial_json));
    } else if (delta.type === "thinking_delta") grown.thinking = words(grown.thinking) + words(delta.thinking);
    else if (delta.type === "signature_delta") grown.signature = words(grown.signature) + words(delta.signature);
  }

  #input(at: number): string {
    return this.#inputs.get(at) || JSON.stringify(this.#blocks[at].input ?? {});
  }

  get runs(): boolean {
    return this.stop === "tool_use" && this.over && this.calls().length > 0;
  }

  calls(): Asked[] {
    return this.#blocks.flatMap((made, at) =>
      made?.type === "tool_use" ? [{ id: words(made.id), name: words(made.name), input: this.#input(at) }] : [],
    );
  }

  raw(): unknown {
    const blocks = this.#blocks.flatMap((made, at) => {
      if (!made || (made.type === "text" && !words(made.text))) return [];
      return [words(made.type).endsWith("tool_use") ? { ...made, input: object(this.#input(at)) } : made];
    });
    return blocks.length > 0 ? blocks : null;
  }
}

class ResponsesReader extends Reader {
  #items: Listed[] = [];

  protected read(event: Listed): void {
    const type = words(event.type);
    const response = (event.response ?? {}) as Listed;
    if (type === "response.output_text.delta" || type === "response.refusal.delta") this.say(words(event.delta));
    else if (type === "response.output_item.added") {
      const item = event.item as Listed | undefined;
      if (item?.type === "reasoning") this.phase = "thinking";
      if (item?.type === "function_call") this.phase = "acting";
      if (item?.type === "web_search_call") this.phase = "searching";
    } else if (type === "response.output_item.done") {
      const at = Number(event.output_index);
      if (event.item) this.#items[Number.isInteger(at) && at >= 0 ? at : this.#items.length] = event.item as Listed;
    } else if (type === "response.completed") this.#end(response, "completed");
    else if (type === "response.incomplete") {
      this.#end(response, words((response.incomplete_details as Listed | null)?.reason) || "length");
    } else if (type === "response.failed") this.fail(response);
    else if (type === "error") this.fail(event);
  }

  #end(response: Listed, stop: string): void {
    this.stop = stop;
    this.over = true;
    if (this.#items.length === 0 && Array.isArray(response.output)) this.#items = response.output as Listed[];
    this.found.searched ||= this.#items.some((item) => item?.type === "web_search_call" && item.status !== "failed");
    this.#say();
    const parts = this.#items.flatMap((item) => (item?.type === "message" && Array.isArray(item.content) ? (item.content as Listed[]) : []));
    this.text = marked(this.text, parts, this.found);
  }

  #say(): void {
    if (this.text) return;
    for (const item of this.#items) {
      if (item?.type !== "message" || !Array.isArray(item.content)) continue;
      for (const part of item.content as Listed[]) this.say(words(part?.text) || words(part?.refusal));
    }
  }

  calls(): Asked[] {
    return this.#items.flatMap((item) =>
      item?.type === "function_call"
        ? [{ id: words(item.call_id), name: words(item.name), input: words(item.arguments) }]
        : [],
    );
  }

  raw(): unknown {
    const items = this.#items
      .filter((item) => ["reasoning", "message", "function_call", "web_search_call"].includes(words(item?.type)))
      .map((item) => (item.type === "function_call" ? { ...item, arguments: whole(words(item.arguments)) } : item));
    if (items.length === 0) return null;
    if (items.every((item) => item.type !== "reasoning" || item.encrypted_content)) return items;
    return items.filter((item) => item.type !== "reasoning" && item.type !== "web_search_call").map(({ id: _, ...rest }) => rest);
  }
}

type Made = { index: number | null; id: string; name: string; input: string; more: Listed };

class ChatReader extends Reader {
  #calls: Made[] = [];
  #parts: Listed[] | null = null;
  #content: string | null = null;
  #more: Listed = {};

  protected read(event: Listed): void {
    if (event.error) {
      this.fail(event);
      return;
    }
    const used = ((event.usage ?? {}) as Listed).server_tool_use_details as Listed | undefined;
    if (Number(used?.web_search_requests) > 0) this.found.searched = true;
    const choice = (Array.isArray(event.choices) ? event.choices[0] : null) as Listed | null;
    if (!choice) return;
    const delta = (choice.delta ?? choice.message ?? {}) as Listed;
    this.#think(delta);
    this.#write(delta.content);
    this.say(words(delta.refusal));
    this.found.hear(delta.annotations);
    if (Array.isArray(delta.tool_calls)) for (const call of delta.tool_calls as Listed[]) this.#ask(call);
    this.stop = words(choice.finish_reason) || this.stop;
  }

  #think(delta: Listed): void {
    for (const name of ["reasoning_content", "reasoning"]) {
      const text = words(delta[name]);
      if (!text) continue;
      this.#more[name] = words(this.#more[name]) + text;
      this.phase = "thinking";
    }
    if (!Array.isArray(delta.reasoning_details)) return;
    const details = (this.#more.reasoning_details ??= []) as Listed[];
    for (const piece of delta.reasoning_details as Listed[]) {
      if (!piece || typeof piece !== "object") continue;
      this.phase = "thinking";
      const last = details[details.length - 1];
      if (!last || last.type !== piece.type || last.index !== piece.index) {
        details.push({ ...piece });
        continue;
      }
      for (const [name, value] of Object.entries(piece)) {
        const grows = ["text", "summary", "data"].includes(name) && typeof last[name] === "string";
        if (grows) last[name] = words(last[name]) + words(value);
        else if (value !== null && value !== undefined) last[name] = value;
      }
    }
  }

  #write(content: unknown): void {
    if (typeof content === "string") {
      this.#content = (this.#content ?? "") + content;
      if (this.#parts && content) this.#part({ type: "text", text: content });
      this.say(content);
      return;
    }
    if (!Array.isArray(content)) return;
    this.#parts ??= this.#content ? [{ type: "text", text: this.#content }] : [];
    for (const part of content as Listed[]) {
      if (!part || typeof part !== "object") continue;
      this.#part(part);
      if (part.type === "text") this.say(words(part.text));
      else this.phase = "thinking";
    }
  }

  #part(part: Listed): void {
    const parts = this.#parts as Listed[];
    const last = parts[parts.length - 1];
    const more = part.thinking as Listed[] | undefined;
    const held = last?.thinking as Listed[] | undefined;
    if (part.type === "text" && last?.type === "text") last.text = words(last.text) + words(part.text);
    else if (part.type === "thinking" && last?.type === "thinking" && Array.isArray(more) && Array.isArray(held)) {
      for (const piece of more) {
        const end = held[held.length - 1];
        if (end?.type === "text" && piece?.type === "text") end.text = words(end.text) + words(piece.text);
        else held.push({ ...piece });
      }
    } else parts.push(JSON.parse(JSON.stringify(part)));
  }

  #ask(raw: Listed): void {
    if (!raw || typeof raw !== "object") return;
    const { index, id, type: _, function: made, ...more } = raw;
    const asked = (made ?? {}) as Listed;
    const at = typeof index === "number" ? index : null;
    const named = words(id);
    let call = at === null ? undefined : this.#calls.find((each) => each.index === at);
    if (call && named && call.id && call.id !== named) call = this.#calls.find((each) => each.id === named);
    if (at === null) {
      call = named ? this.#calls.find((each) => each.id === named) : undefined;
      if (!named && !words(asked.name)) call = this.#calls[this.#calls.length - 1];
    }
    if (!call) {
      call = { index: at, id: "", name: "", input: "", more: {} };
      this.#calls.push(call);
    }
    call.id ||= named;
    call.name ||= words(asked.name);
    call.input += typeof asked.arguments === "object" && asked.arguments ? JSON.stringify(asked.arguments) : words(asked.arguments);
    Object.assign(call.more, more);
    this.phase = "acting";
  }

  #ids(): Made[] {
    for (const call of this.#calls) call.id ||= `g${Math.random().toString(36).slice(2, 10).padEnd(8, "0")}`;
    return this.#calls.filter((call) => call.name);
  }

  calls(): Asked[] {
    return this.#ids().map(({ id, name, input }) => ({ id, name, input }));
  }

  raw(): unknown {
    const calls = this.#ids().map((call) => ({
      id: call.id,
      type: "function",
      function: { name: call.name, arguments: whole(call.input) },
      ...call.more,
    }));
    if (calls.length === 0 && Object.keys(this.#more).length === 0 && !this.#parts) return null;
    return {
      role: "assistant",
      content: this.#parts ?? this.#content,
      ...this.#more,
      ...(calls.length > 0 ? { tool_calls: calls } : {}),
    };
  }
}

export function readerFor(provider: Provider): Reader {
  if (provider.kind === "anthropic") return new AnthropicReader();
  return provider.kind === "responses" ? new ResponsesReader() : new ChatReader();
}
