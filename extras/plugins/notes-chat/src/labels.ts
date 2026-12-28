import { flat } from "./rows";
import { argsFor, toolNamed } from "./tools";
import type { Args } from "./tools";

export function labelFor(name: string, input: string, seen: (ref: string, tab?: string) => string): string {
  const tool = toolNamed(name);
  const checked = tool ? argsFor(tool, input) : null;
  const args: Args = checked && "args" in checked ? checked.args : {};
  const at = (otherwise: string): string => {
    const row = args.ref ? seen(args.ref, args.tab) : "";
    const called = flat(/"([^"]*)"/.exec(row)?.[1], 40);
    return called ? `“${called}”` : row ? `the ${row.split(" ")[0]}` : otherwise;
  };
  switch (name) {
    case "list_tabs":
      return "List tabs";
    case "open_page":
      return `Open ${flat(args.to, 60)}`;
    case "manage_tab":
      return args.how === "close" ? "Close a tab" : "Show a tab";
    case "read_page":
      return args.find ? `Find “${flat(args.find, 40)}”` : "Read the page";
    case "page_text":
      return "Read the text";
    case "look":
      return `Look at ${at("the page")}`;
    case "click":
      return `Click ${at("a point")}`;
    case "type_text":
      return `Type “${flat(args.text, 40)}”`;
    case "press_keys":
      return `Press ${flat(args.keys, 40)}`;
    case "choose":
      return `Choose “${flat(args.option, 40)}”`;
    case "scroll":
      return args.to ? `Scroll ${["top", "bottom"].includes(args.to) ? "to the " : ""}${args.to}` : `Scroll to ${at("a place")}`;
    case "move_pointer":
      return args.how === "hover" ? `Hover over ${at("a point")}` : args.how === "drag" ? `Drag ${at("something")}` : "Draw";
    case "go":
      return goes(String(args.to ?? ""));
    case "wait":
      return args.text ? `Wait for “${flat(args.text, 40)}”` : "Wait";
    case "inspect":
      return `Inspect ${at(flat(args.selector, 40) || "the page")}`;
    case "console_and_network":
      return "Read the console and network";
    case "run_script":
      return "Run a script";
    case "devtools":
      return `Use DevTools: ${flat(args.method, 60)}`;
    case "answer_dialog":
      return args.accept ? "Choose OK in the dialog" : "Choose Cancel in the dialog";
    case "ask_person":
      return "Ask you";
    case "browser_methods":
      return "Look up what Gaz can do";
    case "browser":
      return `Use Gaz: ${flat(args.method, 60)}`;
    default:
      return flat(name, 60) || "Unknown action";
  }
}

function goes(to: string): string {
  const way = to.trim().toLowerCase();
  if (way === "back" || way === "forward") return `Go ${way}`;
  return way === "reload" ? "Reload the page" : `Go to ${flat(to, 60)}`;
}
