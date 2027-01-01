import { words } from "./providers";
import type { Listed, Provider } from "./providers";

export type Link = { url: string; title: string };

const MOST_SEARCHES = 5;
const MOST_LINKS = 40;
const RAISED = "⁰¹²³⁴⁵⁶⁷⁸⁹";

export const isLink = (url: string): boolean => /^https?:\/\/[^\s/?#]+\S*$/i.test(url) && url.length <= 2048;
export const hostOf = (url: string): string => /^https?:\/\/(?:www\.)?([^/?#:]+)/i.exec(url)?.[1] ?? "";
const raised = (at: number): string => [...String(at)].map((digit) => RAISED[Number(digit)]).join("");
const inLink = (url: string): string => url.replace(/[()\\]/g, (each) => (each === "(" ? "%28" : each === ")" ? "%29" : "%5C"));

export function searcher(provider: Provider): Provider | null {
  if (provider.id === "xai") return { ...provider, kind: "responses" };
  return ["anthropic", "openai", "openrouter"].includes(provider.id) ? provider : null;
}

export function searchTool(provider: Provider): Listed & { tools: Listed[] } {
  if (provider.kind === "anthropic") return { tools: [{ type: "web_search_20250305", name: "web_search", max_uses: MOST_SEARCHES }] };
  if (provider.id === "openrouter") {
    return { tools: [{ type: "openrouter:web_search", parameters: { max_results: 5, max_uses: MOST_SEARCHES } }] };
  }
  return { tools: [{ type: "web_search" }], ...(provider.id === "openai" ? { max_tool_calls: MOST_SEARCHES } : {}) };
}

export class Found {
  searched = false;
  links: Link[];

  constructor(links: Link[] = []) {
    this.links = [...links];
  }

  add(link: Link): number {
    if (!isLink(link.url)) return 0;
    const known = this.links.findIndex((each) => each.url === link.url);
    if (known >= 0) return known + 1;
    if (this.links.length >= MOST_LINKS) return 0;
    this.links.push({ url: link.url, title: link.title.replace(/\s+/g, " ").trim().slice(0, 200) });
    this.searched = true;
    return this.links.length;
  }

  mark(text: string, cited: Link[]): string {
    const marks = [...new Set(cited.map((link) => this.add(link)))]
      .filter((at) => at > 0)
      .map((at) => `[${raised(at)}](${inLink(this.links[at - 1].url)})`);
    if (marks.length === 0) return text;
    const end = text.trimEnd();
    return `${end} ${marks.join(" ")}${text.slice(end.length)}`;
  }

  hear(annotations: unknown): void {
    if (!Array.isArray(annotations)) return;
    for (const each of annotations as Listed[]) {
      if (each?.type !== "url_citation") continue;
      const held = (each.url_citation ?? each) as Listed;
      this.add({ url: words(held.url), title: words(held.title) });
    }
  }
}

export function marked(text: string, parts: Listed[], found: Found): string {
  const cited = parts.flatMap((part) => (Array.isArray(part?.annotations) ? (part.annotations as Listed[]) : []));
  const links = cited.filter((each) => each?.type === "url_citation");
  if (links.length === 0) return text;
  const alone = parts.filter((part) => words(part?.text)).length === 1 && text === words(parts.find((part) => words(part?.text))?.text);
  const letters = [...text];
  found.hear(links);
  if (!alone) return text;
  let out = text;
  const ends = links.map((each) => ({ url: words(each.url), title: words(each.title), end: Number(each.end_index) }));
  for (const { url, title, end } of ends.sort((a, b) => b.end - a.end)) {
    if (text.includes(url) || !Number.isInteger(end) || end <= 0 || end > letters.length) continue;
    const before = letters.slice(0, end).join("");
    out = found.mark(before, [{ url, title }]) + out.slice(before.length);
  }
  return out;
}
