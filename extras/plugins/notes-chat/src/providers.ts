export type Provider = {
  id: string;
  name: string;
  kind: "anthropic" | "openai";
  base: string;
  keys: string;
  local: boolean;
  first: string[];
};

export type Model = { id: string; name: string; created: number; output: number };
export type Turn = { role: "user" | "assistant"; text: string };
export type Request = {
  url: string;
  method: "GET" | "POST";
  headers: Record<string, string>;
  body?: string;
};
export type Piece = {
  text?: string;
  thinking?: boolean;
  stop?: string;
  problem?: string;
  over?: boolean;
};

const hosted = (
  id: string,
  name: string,
  base: string,
  keys: string,
  first: string[] = [],
): Provider => ({ id, name, kind: "openai", base, keys, local: false, first });

const local = (id: string, name: string, base: string): Provider => ({
  id,
  name,
  kind: "openai",
  base,
  keys: "",
  local: true,
  first: [],
});

export const CUSTOM = "custom";
export const ANTHROPIC_VERSION = "2026-10-21";
const DEFAULT_OUTPUT = 32_000;
const MOST_OUTPUT = 64_000;

export const PROVIDERS: Provider[] = [
  {
    id: "anthropic",
    name: "Anthropic",
    kind: "anthropic",
    base: "https://api.anthropic.com/v1",
    keys: "https://platform.claude.com/settings/keys",
    local: false,
    first: ["claude-opus-5-6", "claude-sonnet-5-6"],
  },
  hosted("openai", "OpenAI", "https://api.openai.com/v1", "https://platform.openai.com/api-keys", [
    "gpt-6.3-astra",
    "gpt-6.2-sol",
  ]),
  hosted(
    "google",
    "Google Gemini",
    "https://generativelanguage.googleapis.com/v1beta/openai",
    "https://aistudio.google.com/apikey",
    ["gemini-helium"],
  ),
  hosted("xai", "xAI", "https://api.x.ai/v1", "https://console.x.ai", ["grok-4.7"]),
  hosted("mistral", "Mistral", "https://api.mistral.ai/v1", "https://console.mistral.ai/api-keys"),
  hosted("deepseek", "DeepSeek", "https://api.deepseek.com", "https://platform.deepseek.com/api_keys", [
    "deepseek-v4-pro",
    "deepseek-flash",
  ]),
  hosted("cohere", "Cohere", "https://api.cohere.ai/compatibility/v1", "https://dashboard.cohere.com/api-keys"),
  hosted("moonshot", "Moonshot AI", "https://api.moonshot.ai/v1", "https://platform.kimi.ai/console/api-keys"),
  hosted("groq", "Groq", "https://api.groq.com/openai/v1", "https://console.groq.com/keys"),
  hosted("cerebras", "Cerebras", "https://api.cerebras.ai/v1", "https://cloud.cerebras.ai"),
  hosted("together", "Together AI", "https://api.together.ai/v1", "https://api.together.ai/settings/api-keys"),
  hosted(
    "fireworks",
    "Fireworks AI",
    "https://api.fireworks.ai/inference/v1",
    "https://app.fireworks.ai/account/api-keys",
  ),
  hosted("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "https://openrouter.ai/keys"),
  local("ollama", "Ollama", "http://localhost:11434/v1"),
  local("lmstudio", "LM Studio", "http://localhost:1234/v1"),
];

export function customProvider(base: string): Provider {
  return { ...local(CUSTOM, "Custom server", base), local: isThisComputer(base) };
}

function hostOf(base: string): string {
  const found = /^https?:\/\/(\[[0-9a-f:]+\]|[^/:?#@\s]+)(?::\d+)?(?:[/?#]|$)/i.exec(base);
  return found ? found[1].toLowerCase() : "";
}

export function isThisComputer(base: string): boolean {
  const host = hostOf(base);
  return host === "localhost" || host === "[::1]" || /^127(?:\.\d{1,3}){3}$/.test(host);
}

export function checkedBase(typed: string): { base: string } | { problem: string } {
  const text = typed.trim().replace(/\/+$/, "").replace(/\/chat\/completions$/, "");
  if (!text) return { problem: "Type the server's address." };
  const full = /^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`;
  if (!hostOf(full)) return { problem: "That isn't a web address, like https://example.com/v1." };
  if (/[?#@]|\/v\d+[^/]{7,}$|\/(?:v\d+)?(?:sk|gsk|xai)-/.test(full.slice(full.indexOf("//") + 2))) {
    return { problem: "That address looks like it has a key in it. Put the key in the field below." };
  }
  if (/^http:/i.test(full) && !isThisComputer(full)) {
    return { problem: "Use https. An http address would send your key and messages unprotected." };
  }
  return { base: full };
}

export function cleanKey(typed: string): { key: string } | { problem: string } {
  const key = typed.trim();
  if (!key) return { problem: "Paste a key first." };
  if (/\s/.test(key) || key.length > 4096) return { problem: "That doesn't look like a key." };
  if (/[^\x21-\x7e]/.test(key)) return { problem: "That doesn't look like a key." };
  return { key };
}

function headersFor(provider: Provider, key: string): Record<string, string> {
  if (provider.kind === "anthropic") {
    return { "x-api-key": key, "anthropic-version": ANTHROPIC_VERSION };
  }
  return key ? { authorization: `Bearer ${key}` } : {};
}

export function modelsRequest(provider: Provider, key: string): Request {
  const query = provider.kind === "anthropic" ? "?limit=1000" : "";
  return {
    url: `${provider.base}/models${query}`,
    method: "GET",
    headers: headersFor(provider, key),
  };
}

export function checkRequest(provider: Provider, key: string): Request | null {
  if (provider.id !== "openrouter") return null;
  return { url: `${provider.base}/key`, method: "GET", headers: headersFor(provider, key) };
}

const NOT_CHAT =
  /embed|tts|whisper|dall-e|image|audio|realtime|moderation|transcri|translat|rerank|guard|ocr|sora|speech|veo|imagen|lyria|davinci|babbage|flux|stable-diffusion/i;

type Listed = Record<string, unknown>;

const words = (value: unknown): string => (typeof value === "string" ? value : "");
const count = (value: unknown): number =>
  typeof value === "number" && Number.isFinite(value) && value > 0 ? value : 0;

function chats(item: Listed): boolean {
  const type = words(item.type);
  if (type && !["model", "chat", "language", "code", "base", "llm", "vlm"].includes(type)) return false;
  const can = item.capabilities as Listed | undefined;
  if (can && can.completion_chat === false) return false;
  return !NOT_CHAT.test(words(item.id));
}

export function parseModels(provider: Provider, answer: unknown): Model[] {
  const whole = answer as Listed | unknown[] | null;
  const items = Array.isArray(whole) ? whole : whole && Array.isArray(whole.data) ? whole.data : [];
  const seen = new Set<string>();
  const models: Model[] = [];
  for (const raw of items as Listed[]) {
    if (!raw || typeof raw !== "object" || !chats(raw)) continue;
    const id = words(raw.id).replace(/^models\//, "");
    if (!id || id.length > 256 || seen.has(id)) continue;
    seen.add(id);
    const created = count(raw.created) || Date.parse(words(raw.created_at)) / 1000 || 0;
    models.push({
      id,
      name: words(raw.display_name) || words(raw.name).replace(/^models\//, "") || id,
      created,
      output: provider.kind === "anthropic" ? count(raw.max_tokens) : 0,
    });
  }
  return models.sort((a, b) => b.created - a.created || a.id.localeCompare(b.id)).slice(0, 2000);
}

export function firstModel(provider: Provider, models: Model[]): Model | null {
  for (const id of provider.first) {
    const found = models.find((model) => model.id === id);
    if (found) return found;
  }
  return models[0] ?? null;
}

export function joined(turns: Turn[]): Turn[] {
  const out: Turn[] = [];
  for (const turn of turns) {
    if (!turn.text.trim()) continue;
    const last = out[out.length - 1];
    if (last && last.role === turn.role) last.text += `\n\n${turn.text}`;
    else out.push({ ...turn });
  }
  while (out.length > 0 && out[0].role === "assistant") out.shift();
  return out;
}

export function chatRequest(
  provider: Provider,
  key: string,
  model: { id: string; output: number },
  system: string,
  turns: Turn[],
): Request {
  const messages = joined(turns).map((turn) => ({ role: turn.role, content: turn.text }));
  const headers = { ...headersFor(provider, key), "content-type": "application/json" };
  if (provider.kind === "anthropic") {
    return {
      url: `${provider.base}/messages`,
      method: "POST",
      headers,
      body: JSON.stringify({
        model: model.id,
        max_tokens: Math.min(model.output || DEFAULT_OUTPUT, MOST_OUTPUT),
        stream: true,
        cache_control: { type: "ephemeral" },
        system,
        messages,
      }),
    };
  }
  return {
    url: `${provider.base}/chat/completions`,
    method: "POST",
    headers,
    body: JSON.stringify({
      model: model.id,
      stream: true,
      messages: [{ role: "system", content: system }, ...messages],
    }),
  };
}

function parsed(text: string): Listed | null {
  try {
    const value = JSON.parse(text);
    const first = Array.isArray(value) ? value[0] : value;
    return first && typeof first === "object" ? (first as Listed) : null;
  } catch {
    return null;
  }
}

function messageIn(answer: Listed | null): string {
  if (!answer) return "";
  const error = answer.error;
  if (typeof error === "string") return error;
  if (error && typeof error === "object") {
    const text = words((error as Listed).message);
    if (text) return text;
  }
  return words(answer.message) || words(answer.detail);
}

const short = (text: string): string => {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > 400 ? `${line.slice(0, 400)}…` : line;
};

function readAnthropic(event: Listed): Piece {
  switch (event.type) {
    case "content_block_start": {
      const block = event.content_block as Listed | undefined;
      return block?.type === "thinking" ? { thinking: true } : { text: words(block?.text) };
    }
    case "content_block_delta": {
      const delta = event.delta as Listed | undefined;
      return delta?.type === "text_delta" ? { text: words(delta.text) } : { thinking: true };
    }
    case "message_delta": {
      const delta = event.delta as Listed | undefined;
      return { stop: words(delta?.stop_reason) };
    }
    case "message_stop":
      return { over: true };
    case "error":
      return { problem: short(messageIn(event)) || "The provider ended the answer with an error." };
    default:
      return {};
  }
}

function contentText(content: unknown): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  return content.map((part) => (part?.type === "text" ? words(part.text) : "")).join("");
}

function readOpenAi(event: Listed): Piece {
  const failure = messageIn(event);
  if (event.error) return { problem: short(failure) || "The provider ended the answer with an error." };
  const choice = (Array.isArray(event.choices) ? event.choices[0] : null) as Listed | null;
  if (!choice) return {};
  const delta = (choice.delta ?? choice.message ?? {}) as Listed;
  const text = contentText(delta.content) || words(delta.refusal);
  const piece: Piece = { stop: words(choice.finish_reason) };
  if (text) piece.text = text;
  else if (delta.reasoning_content || delta.reasoning || Array.isArray(delta.content)) piece.thinking = true;
  return piece;
}

export function readEvent(provider: Provider, data: string): Piece {
  if (data.trim() === "[DONE]") return { over: true };
  const event = parsed(data);
  if (!event) return {};
  return provider.kind === "anthropic" ? readAnthropic(event) : readOpenAi(event);
}

export function endingNote(stop: string): string {
  switch (stop) {
    case "max_tokens":
    case "length":
      return "The answer reached the model's length limit. Ask it to continue.";
    case "refusal":
    case "content_filter":
      return "The provider's safety filter stopped this answer. Try another model or wording.";
    case "model_context_window_exceeded":
      return "This chat is longer than the model can read. Start a new chat.";
    default:
      return "";
  }
}

export function explain(provider: Provider, status: number, body: string): string {
  const said = short(messageIn(parsed(body)));
  const because = said ? ` ${provider.name} said: ${said}` : "";
  const keyRefused = status === 401 || (status === 400 && /api key/i.test(said));
  if (keyRefused) return `${provider.name} didn't accept your key. Check it in Keys.${because}`;
  if (status === 402) return `Your ${provider.name} account is out of credit.${because}`;
  if (status === 403) return `Your key isn't allowed to do this.${because}`;
  if (status === 404) return `${provider.name} doesn't have that model, or its address changed.${because}`;
  if (status === 413) return `This chat is too long to send. Start a new chat.${because}`;
  if (status === 429) return `${provider.name} says you've hit a limit. Wait a moment, then try again.${because}`;
  if (status >= 500) return `${provider.name} is having trouble (${status}). Try again in a moment.${because}`;
  return `${provider.name} refused the request (${status}).${because}`;
}

export function unreachable(provider: Provider, problem: string): string {
  if (provider.local) {
    return `${provider.name} isn't answering at ${provider.base}. Start it on this computer, then try again.`;
  }
  return `Couldn't reach ${provider.name}: ${short(problem)}. Check your connection, then try again.`;
}
