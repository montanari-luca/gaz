export const MAX_LINE = 4 * 1024 * 1024;

export class EventStream {
  #rest = "";
  #data: string[] = [];

  push(text: string): string[] {
    this.#rest += text;
    if (this.#rest.length > MAX_LINE && !this.#rest.includes("\n")) {
      throw new Error("the answer has a line that is too long");
    }
    const events: string[] = [];
    let from = 0;
    for (;;) {
      const at = this.#rest.indexOf("\n", from);
      if (at < 0) break;
      const line = this.#rest.slice(from, at).replace(/\r$/, "");
      from = at + 1;
      this.#line(line, events);
    }
    this.#rest = this.#rest.slice(from);
    return events;
  }

  finish(): string[] {
    const events: string[] = [];
    if (this.#rest) this.#line(this.#rest.replace(/\r$/, ""), events);
    this.#rest = "";
    this.#line("", events);
    return events;
  }

  #line(line: string, events: string[]): void {
    if (line === "") {
      if (this.#data.length > 0) events.push(this.#data.join("\n"));
      this.#data = [];
      return;
    }
    if (!line.startsWith("data:")) return;
    this.#data.push(line.slice(5).replace(/^ /, ""));
  }
}
