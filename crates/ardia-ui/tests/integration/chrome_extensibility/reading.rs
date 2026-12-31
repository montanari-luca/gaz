use std::sync::Arc;
use std::time::Instant;

use ardia_shell::{MemorySource, MountSpec, RuntimeConfig, ShellRuntime, ShellView};
use ardia_ui::chrome_slots::{self, Composition, SlotId, view_contribution};
use ardia_ui::shell_widgets::ardia_widgets;
use gpui::{
    AppContext, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    TestAppContext, point, px,
};

use super::SHELL_TIMEOUT;
use crate::common::Opened;

const ARTICLE: &str = r##"
import { Markdown } from "ardia/widgets";
const TEXT = "# Tea\n\nFirst words of the page\n\nSecond part with [a linked line of text](https://linked.example/tea)";
export default function Page(_props: any, cx: any) {
  const [picked, setPicked] = cx.useState("");
  const [did, setDid] = cx.useState("");
  const [link, setLink] = cx.useState("");
  return (
    <div class="flex flex-col size-full">
      <div class="h-20" />
      <Markdown source={TEXT} selectable size={16} font="serif" onLink={setLink} onSelect={setPicked}>
        <div class="w-20 h-6" onClick={() => setDid(picked)}>Act</div>
      </Markdown>
      <div class="h-6">{`picked=${picked}; did=${did}; link=${link};`}</div>
    </div>
  );
}
"##;

#[gpui::test]
fn text_is_picked_copied_acted_on_and_let_go(cx: &mut TestAppContext) {
    let opened = Opened::open(cx, |_| {});
    let source = MemorySource::new();
    source.insert("page.tsx", ARTICLE);
    let runtime =
        ShellRuntime::spawn(RuntimeConfig::memory(source).widgets(Arc::new(ardia_widgets())))
            .expect("the shell runtime starts");
    let spec = MountSpec::new("page.tsx");
    let shell = cx.update(|cx| cx.new(|cx| ShellView::manual(runtime.clone(), spec, cx)));
    let root = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "page",
                SlotId::WindowRoot,
                Composition::Replace,
                shell.clone().into(),
            ),
            cx,
        )
    });
    let shown = |cx: &mut TestAppContext| {
        let deadline = Instant::now() + SHELL_TIMEOUT;
        loop {
            let tree = cx.update(|cx| {
                shell.update(cx, |view, cx| {
                    view.flush(SHELL_TIMEOUT, cx);
                    assert!(view.failure().is_none(), "the view failed");
                    view.snapshot().map(|snap| format!("{snap:?}"))
                })
            });
            opened.settle(cx);
            if let Some(tree) = tree {
                return tree;
            }
            assert!(Instant::now() < deadline, "the view never rendered");
        }
    };
    let now = |cx: &mut TestAppContext, name: &str| {
        let tree = shown(cx);
        let rest = tree
            .split(&format!("{name}="))
            .nth(1)
            .expect("the last line");
        rest.split(';').next().expect("a value").to_owned()
    };
    let none = Modifiers::none();
    let press = |cx: &mut TestAppContext, at: Point<Pixels>, held: Modifiers| {
        opened
            .visual(cx)
            .simulate_mouse_down(at, MouseButton::Left, held);
        opened
            .visual(cx)
            .simulate_mouse_up(at, MouseButton::Left, held);
    };

    shown(cx);
    let text = opened.drawn(cx, "shell-markdown");
    let first = point(text.left() + px(1.0), text.top() + px(12.0));
    let last = point(text.left() + px(1.0), text.bottom() - px(8.0));
    let linked = point(text.left() + px(180.0), text.bottom() - px(8.0));
    assert!(opened.bounds(cx, "shell-markdown-bar").is_none());

    opened
        .visual(cx)
        .simulate_mouse_down(first, MouseButton::Left, none);
    opened
        .visual(cx)
        .simulate_mouse_move(last + point(px(60.0), px(0.0)), MouseButton::Left, none);
    assert_eq!(now(cx, "picked"), "", "nothing is said while it is dragged");
    opened
        .visual(cx)
        .simulate_mouse_up(last + point(px(60.0), px(0.0)), MouseButton::Left, none);
    let picked = now(cx, "picked");
    assert!(
        picked.starts_with("Tea") && picked.contains("First words of the page"),
        "{picked}"
    );
    assert!(
        picked.contains("Sec") && !picked.contains("linked"),
        "{picked}"
    );

    let bar = opened.drawn(cx, "shell-markdown-bar");
    press(cx, bar.center(), none);
    assert_eq!(now(cx, "did"), picked, "the bar acts on what is picked");
    assert_eq!(
        now(cx, "picked"),
        picked,
        "pressing it keeps the text picked"
    );

    press(cx, linked, Modifiers::shift());
    let longer = now(cx, "picked");
    assert!(
        longer.len() > picked.len(),
        "shift-click reaches on: {longer}"
    );
    assert_eq!(now(cx, "link"), "", "and opens nothing");

    opened.visual(cx).simulate_keystrokes("secondary-a");
    let all = now(cx, "picked");
    assert!(
        all.starts_with("Tea") && all.ends_with("a linked line of text"),
        "{all}"
    );
    opened.visual(cx).simulate_keystrokes("secondary-c");
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("copied text");
    assert!(copied.contains("First words of the page\n"), "{copied}");

    let outside = point(text.left() + px(5.0), text.top() - px(40.0));
    press(cx, outside, none);
    assert_eq!(now(cx, "picked"), "", "a press elsewhere lets go");
    assert!(opened.bounds(cx, "shell-markdown-bar").is_none());

    opened.visual(cx).update(|window, cx| {
        let down = MouseDownEvent {
            position: linked,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        let up = MouseUpEvent {
            position: linked,
            click_count: 1,
            ..MouseUpEvent::default()
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
    });
    assert_eq!(
        now(cx, "link"),
        "https://linked.example/tea",
        "a press as short as one frame opens it"
    );

    cx.update(|cx| assert!(root.dispose(cx)));
    assert!(runtime.shutdown(SHELL_TIMEOUT));
}
