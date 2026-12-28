export type Field = {
  type: "string" | "number" | "boolean";
  about: string;
  values?: string[];
  needed?: boolean;
};
export type Args = Record<string, any>;
export type Tool = { name: string; about: string; acts: boolean; fields: Record<string, Field> };

const text = (about: string, needed = false): Field => ({ type: "string", about, needed });
const number = (about: string, needed = false): Field => ({ type: "number", about, needed });
const flag = (about: string, needed = false): Field => ({ type: "boolean", about, needed });
const one = (about: string, values: string[], needed = false): Field => ({ type: "string", about, values, needed });

const tab = text("The tab's id. Leave it out for the page you used last, or the one beside the chat.");
const ref = text("An element's ref, such as e12.");
const x = number("Pixels from the left of the page's view, in the same pixels as the last picture look gave.");
const y = number("Pixels from the top of the page's view.");

const tool = (name: string, acts: boolean, about: string, fields: Record<string, Field>): Tool => ({ name, about, acts, fields });

export const TOOLS: Tool[] = [
  tool("list_tabs", false, "List the pages in this chat with their ids. Set all to list every open tab; the person is asked first.", {
    all: flag("List every open tab, not only the ones in this chat."),
  }),
  tool("open_page", true, "Open a web address, or a web search for the words given, in a new tab. The new tab joins this chat and becomes the page you use.", {
    to: text("An address such as https://example.com, or words to search the web for.", true),
    where: one("background (default) keeps the person's view, beside puts it next to the chat, front shows it over the chat.", [
      "background",
      "beside",
      "front",
    ]),
  }),
  tool("manage_tab", true, "Bring one of the chat's tabs to the front so the person sees it, or close it.", {
    tab: text("The tab's id from list_tabs.", true),
    how: one("What to do.", ["show", "close"], true),
  }),
  tool("read_page", false, "Read a page as a list of its elements in order: a ref, a role, a name, a value and a state. It covers every frame and what is below the fold. Long pages come in parts.", {
    tab,
    show: one("all (default), controls for only what can be used, or view for only what is on screen now.", ["all", "controls", "view"]),
    find: text("Only list elements whose role, name or value has these words."),
    start: number("The row to start from, for the next part of a long page."),
    boxes: flag("Add each element's x, y, width and height."),
  }),
  tool("page_text", false, "Read a page's plain text. Best for articles and long text; read_page is best for acting.", {
    tab,
    start: number("The character to start from, for the next part of a long text."),
  }),
  tool("look", false, "Take a picture of what a page shows now. Use it for layout, images, charts, canvases and maps, or to find x and y.", {
    tab,
    ref: text("Only show this element, larger. x and y can't be read from such a picture."),
    marks: flag("Draw numbered boxes on what can be used and list their refs."),
  }),
  tool("click", true, "Click an element or a point with a real mouse click. It scrolls there first, and doesn't click if something covers the element. For a menu with fixed options use choose.", {
    tab,
    ref,
    x,
    y,
    count: number("2 for a double click, 3 for a triple click."),
    button: one("Which button. left is the default.", ["left", "middle", "right"]),
    keys: text("Keys to hold, such as Shift or Mod. Mod is Command on a Mac and Control elsewhere."),
    force: flag("Click even if something covers the element."),
  }),
  tool("type_text", true, "Type text with the keyboard into an element, or where the caret is when no ref is given.", {
    tab,
    ref,
    text: text("The text to type.", true),
    replace: flag("Replace what the field already holds. Without it the text is added."),
    enter: flag("Press Enter after the text."),
  }),
  tool("press_keys", true, "Press keys one after another where the focus is, such as Enter, Escape, Tab, ArrowDown, PageDown, Mod+A or Shift+Tab.", {
    tab,
    keys: text("Keys separated by spaces, such as Tab Tab Enter. Join keys held together with +.", true),
  }),
  tool("choose", true, "Pick an option in a menu that has fixed options (a select element).", {
    tab,
    ref: text("The menu's ref.", true),
    option: text("The option's text.", true),
  }),
  tool("scroll", true, "Scroll a page, or the scrolling area under an element, and list what is on screen after it.", {
    tab,
    to: one("Which way. Leave it out to bring ref into view.", ["down", "up", "left", "right", "top", "bottom"]),
    ref: text("Scroll the area that holds this element, or with no direction bring it into view."),
    screens: number("How far, in screens. 0.8 is the default."),
  }),
  tool("move_pointer", true, "Hover over something, drag it to another place, or draw along a path.", {
    tab,
    how: one("hover, drag from the first place to the second, or draw along path.", ["hover", "drag", "draw"], true),
    ref,
    x,
    y,
    to_ref: text("Where to drop: an element's ref."),
    to_x: number("Where to drop: pixels from the left."),
    to_y: number("Where to drop: pixels from the top."),
    path: text("For draw: points such as 120,80 160,90 200,140."),
  }),
  tool("go", true, "Take a tab somewhere: an address, words to search for, or back, forward or reload.", {
    tab,
    to: text("back, forward, reload, an address or words to search the web for.", true),
  }),
  tool("wait", false, "Wait for some text to show on a page, or for a number of seconds. Actions already wait for the page to settle.", {
    tab,
    text: text("Words to wait for."),
    seconds: number("How long to wait at most. 10 is the default, 30 the most."),
  }),
  tool("inspect", false, "Show an element's HTML, attributes, box and computed styles.", {
    tab,
    ref,
    selector: text("A CSS selector, instead of a ref."),
  }),
  tool("console_and_network", false, "List a page's console messages and network requests, newest last.", {
    tab,
    problems: flag("Only errors, warnings and failed requests."),
    find: text("Only entries with these words."),
  }),
  tool("run_script", true, "Run JavaScript in a page, as in the DevTools console, and get the result. await works. The value of the last expression, or what you return, comes back as JSON.", {
    tab,
    code: text("The JavaScript to run.", true),
  }),
  tool("devtools", true, "Send any Chrome DevTools Protocol command to a page, such as CSS.getMatchedStylesForNode, Emulation.setDeviceMetricsOverride or Network.enable. The session stays open until you finish, and events since the last command come back too.", {
    tab,
    method: text("The command, such as DOM.getDocument.", true),
    params: text('Its parameters as a JSON object, such as {"depth": 2}.'),
  }),
  tool("answer_dialog", true, "Answer the alert, confirm or prompt a page has open.", {
    tab,
    accept: flag("true for OK, false for Cancel.", true),
    text: text("What to type in a prompt."),
  }),
  tool("ask_person", false, "Ask the person and wait. Use it before something that can't be undone, and for what only they can do on the page, such as signing in, a CAPTCHA, a payment or picking a file.", {
    message: text("What you need, in one or two plain sentences with the exact details.", true),
    kind: one("approve for a yes or no, do for something they do on the page.", ["approve", "do"], true),
  }),
  tool("browser_methods", false, "Search everything else the browser can do: windows, splits, tab groups, pins, bookmarks, history, downloads, settings, sites, extensions, media and more. Gives each method's parameters for browser.", {
    find: text("Words to look for, such as bookmark or tab group."),
  }),
  tool("browser", true, "Call a browser method found with browser_methods. The person is asked first when it reaches past the pages in this chat.", {
    method: text("The method, such as bookmarks.search.", true),
    params: text('Its parameters as a JSON object, such as {"query": "tea"}.'),
  }),
];

const BY_NAME = new Map(TOOLS.map((each) => [each.name, each]));
export const toolNamed = (name: string): Tool | undefined => BY_NAME.get(name);

export function schemaOf(tool: Tool): Record<string, unknown> {
  const properties = Object.fromEntries(
    Object.entries(tool.fields).map(([name, field]) => [
      name,
      { type: field.type, description: field.about, ...(field.values ? { enum: field.values } : {}) },
    ]),
  );
  const required = Object.keys(tool.fields).filter((name) => tool.fields[name].needed);
  return { type: "object", properties, ...(required.length > 0 ? { required } : {}) };
}

function valueFor(name: string, field: Field, raw: unknown): { value: unknown } | { problem: string } {
  if (field.type === "string") {
    const value = typeof raw === "string" ? raw : JSON.stringify(raw);
    if (!field.values) return { value };
    const found = field.values.find((each) => each === value.trim().toLowerCase());
    return found ? { value: found } : { problem: `${name} must be one of: ${field.values.join(", ")}.` };
  }
  if (field.type === "number") {
    const value = typeof raw === "string" && raw.trim() ? Number(raw) : raw;
    return typeof value === "number" && Number.isFinite(value) ? { value } : { problem: `${name} must be a number.` };
  }
  if (raw === "true" || raw === "false") return { value: raw === "true" };
  return typeof raw === "boolean" ? { value: raw } : { problem: `${name} must be true or false.` };
}

export function argsFor(tool: Tool, input: string): { args: Args } | { problem: string } {
  let raw: unknown;
  try {
    raw = input.trim() ? JSON.parse(input) : {};
  } catch {
    return { problem: "The arguments weren't valid JSON. Send them again." };
  }
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return { problem: "The arguments must be a JSON object." };
  const args: Args = {};
  for (const [name, field] of Object.entries(tool.fields)) {
    const given = (raw as Args)[name];
    if (given === undefined || given === null || (given === "" && !field.needed)) {
      if (field.needed) return { problem: `${name} is missing. ${field.about}` };
      continue;
    }
    const checked = valueFor(name, field, given);
    if ("problem" in checked) return checked;
    args[name] = checked.value;
  }
  return { args };
}
