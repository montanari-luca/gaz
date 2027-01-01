import { get, set } from "ardia/storage";
import { get as secret, keys as secretNames, remove as forgetSecret, set as keepSecret } from "ardia/secrets";
import { said, whole } from "./ask";
import {
  CUSTOM,
  PROVIDERS,
  checkRequest,
  checkedBase,
  cleanKey,
  customProvider,
  explain,
  firstModel,
  modelsRequest,
  parseModels,
  unreachable,
} from "./providers";
import type { Model, Provider } from "./providers";
import { changed } from "./store";

export type Choice = { provider: string; id: string; name: string; output: number };
export type Listing = { busy: boolean; models: Model[]; problem: string; at: number };
type Saved = { choice: Choice | null; custom: string; on: string[]; search: boolean };

const SETTINGS = "settings";
const FRESH_FOR = 10 * 60 * 1000;
const saved: Saved = { choice: null, custom: "", on: [], search: true };
const known = new Set<string>();
const listings = new Map<string, Listing>();
const empty: Listing = { busy: false, models: [], problem: "", at: 0 };

export function choiceFrom(raw: any): Choice | null {
  if (!raw || typeof raw.provider !== "string" || typeof raw.id !== "string" || !raw.id) return null;
  return {
    provider: raw.provider,
    id: raw.id,
    name: typeof raw.name === "string" && raw.name ? raw.name : raw.id,
    output: Number(raw.output) > 0 ? Number(raw.output) : 0,
  };
}

const nameOf = (provider: string): string => `key-${provider}`;

async function load(): Promise<void> {
  const [raw, names]: [any, string[]] = await Promise.all([get(SETTINGS), secretNames()]);
  saved.choice = choiceFrom(raw?.choice);
  saved.custom = typeof raw?.custom === "string" ? raw.custom : "";
  saved.on = Array.isArray(raw?.on) ? raw.on.filter((id: unknown) => typeof id === "string") : [];
  saved.search = raw?.search !== false;
  for (const name of names) if (name.startsWith("key-")) known.add(name.slice(4));
}

export const settingsReady: Promise<void> = load().catch((error: unknown) => {
  console.warn(`settings weren't read: ${said(error)}`);
});

async function keep(): Promise<void> {
  await set(SETTINGS, { ...saved });
  changed("settings");
}

export const providers = (): Provider[] =>
  saved.custom ? [...PROVIDERS, customProvider(saved.custom)] : PROVIDERS;
export const providerOf = (id: string): Provider | undefined => providers().find((each) => each.id === id);
export const isOn = (id: string): boolean => known.has(id) || saved.on.includes(id);
export const turnedOn = (): Provider[] => providers().filter((each) => isOn(each.id));
export const lastChoice = (): Choice | null =>
  saved.choice && isOn(saved.choice.provider) ? saved.choice : null;
export const listing = (id: string): Listing => listings.get(id) ?? empty;
export const keyOf = async (id: string): Promise<string> =>
  known.has(id) ? ((await secret(nameOf(id))) ?? "") : "";

export const searches = (): boolean => saved.search;

export async function setSearches(on: boolean): Promise<void> {
  saved.search = on;
  await keep();
}

export async function choose(choice: Choice): Promise<void> {
  saved.choice = choice;
  await keep();
}

const choiceOf = (provider: Provider, model: Model): Choice => ({
  provider: provider.id,
  id: model.id,
  name: model.name,
  output: model.output,
});

async function ask(provider: Provider, key: string): Promise<{ models: Model[]; problem: string; refused: boolean }> {
  const failed = (problem: string, refused: boolean) => ({ models: [], problem, refused });
  try {
    const check = checkRequest(provider, key);
    const checked = check ? await whole(check) : null;
    if (checked && checked.status !== 200) {
      return failed(explain(provider, checked.status, checked.body), checked.status !== 403);
    }
    const answer = await whole(modelsRequest(provider, key));
    if (answer.status !== 200) {
      return failed(explain(provider, answer.status, answer.body), answer.status !== 403);
    }
    let body: unknown = null;
    try {
      body = JSON.parse(answer.body);
    } catch {
      return failed(`${provider.name} answered with something that isn't a model list.`, true);
    }
    return { models: parseModels(provider, body), problem: "", refused: false };
  } catch (error) {
    return failed(unreachable(provider, said(error)), true);
  }
}

export async function refresh(id: string, force = false): Promise<void> {
  const provider = providerOf(id);
  const before = listing(id);
  if (!provider || before.busy) return;
  if (!force && before.at && Date.now() - before.at < FRESH_FOR) return;
  listings.set(id, { ...before, busy: true });
  changed("settings");
  const key = await keyOf(id).catch(() => "");
  const { models, problem } = await ask(provider, key);
  listings.set(id, {
    busy: false,
    models: problem ? before.models : models,
    problem,
    at: problem ? 0 : Date.now(),
  });
  changed("settings");
}

async function accept(provider: Provider, key: string): Promise<string> {
  const { models, problem, refused } = await ask(provider, key);
  if (refused) return problem;
  if (key) {
    await keepSecret(nameOf(provider.id), key);
    known.add(provider.id);
  } else if (!saved.on.includes(provider.id)) {
    saved.on = [...saved.on, provider.id];
  }
  listings.set(provider.id, { busy: false, models, problem, at: problem ? 0 : Date.now() });
  const first = firstModel(provider, models);
  if (first && !lastChoice()) saved.choice = choiceOf(provider, first);
  return "";
}

export async function connect(provider: Provider, typed: string): Promise<string> {
  const clean = provider.local && !typed.trim() ? { key: "" } : cleanKey(typed);
  if ("problem" in clean) return clean.problem;
  try {
    const problem = await accept(provider, clean.key);
    if (!problem) await keep();
    return problem;
  } catch (error) {
    return `The key couldn't be saved: ${said(error)}`;
  }
}

export async function connectCustom(address: string, typed: string): Promise<string> {
  const checked = checkedBase(address);
  if ("problem" in checked) return checked.problem;
  const clean = typed.trim() ? cleanKey(typed) : { key: "" };
  if ("problem" in clean) return clean.problem;
  try {
    const problem = await accept(customProvider(checked.base), clean.key);
    if (problem) return problem;
    saved.custom = checked.base;
    await keep();
    return "";
  } catch (error) {
    return `The server couldn't be saved: ${said(error)}`;
  }
}

export async function disconnect(id: string): Promise<string> {
  try {
    if (known.has(id)) await forgetSecret(nameOf(id));
  } catch (error) {
    return `The key couldn't be removed: ${said(error)}`;
  }
  known.delete(id);
  listings.delete(id);
  saved.on = saved.on.filter((each) => each !== id);
  if (id === CUSTOM) saved.custom = "";
  if (saved.choice?.provider === id) saved.choice = null;
  await keep();
  return "";
}
