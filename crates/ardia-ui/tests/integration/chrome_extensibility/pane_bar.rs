use std::sync::Arc;
use std::time::Instant;

use ardia_shell::{MemorySource, MountSpec, RuntimeConfig, ShellRuntime, ShellView};
use ardia_ui::chrome_slots::{self, Composition, SlotId, view_contribution};
use ardia_ui::shell_widgets::ardia_widgets;
use gpui::{AppContext, Bounds, Pixels, TestAppContext, px};

use super::SHELL_TIMEOUT;
use crate::common::Opened;

const PARTS: &str = include_str!("../../../../../extras/plugins/notes-chat/src/parts.tsx");
const SESSION: &str = "export const forget = () => {};";
const STORE: &str = "export const entries = () => [], loadProblem = () => '', make = () => null, pick = () => {}, \
     remove = () => {}, saveProblem = () => '', shownTitle = () => '';";

const BUTTONS: f32 = 60.0;

fn drawn(cx: &mut TestAppContext, width: f32, body: &str) -> Bounds<Pixels> {
    let opened = Opened::open(cx, |_| {});
    let source = MemorySource::new();
    source.insert("parts.tsx", PARTS);
    source.insert("session.ts", SESSION);
    source.insert("store.ts", STORE);
    source.insert(
        "page.tsx",
        format!(
            r##"import {{ Markdown }} from "ardia/widgets";
import {{ Bar }} from "./parts";
const Buttons = () => <div class="w-[{BUTTONS}px] shrink-0"><Markdown source="Buttons" /></div>;
export default function Page() {{
  return <div class="w-[{width}px] h-[41px]">{body}</div>;
}}"##
        ),
    );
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
    let deadline = Instant::now() + SHELL_TIMEOUT;
    let bounds = loop {
        cx.update(|cx| {
            shell.update(cx, |view, cx| {
                view.flush(SHELL_TIMEOUT, cx);
                assert!(view.failure().is_none(), "{:?}", view.failure());
            });
        });
        opened.settle(cx);
        if let Some(bounds) = opened.bounds(cx, "shell-markdown") {
            break bounds;
        }
        assert!(Instant::now() < deadline, "the bar never rendered");
    };
    cx.update(|cx| assert!(root.dispose(cx)));
    assert!(runtime.shutdown(SHELL_TIMEOUT));
    bounds
}

#[gpui::test]
fn a_plugin_pages_header_gives_its_title_only_what_its_buttons_leave(cx: &mut TestAppContext) {
    for width in [130.0, 240.0, 900.0] {
        for title in [
            "New Chat",
            "A long title that never ends and goes on and on and on",
        ] {
            let body = format!(r#"<Bar lead="Chat" title="{title}"><Buttons /></Bar>"#);
            let buttons = drawn(cx, width, &body);
            assert_eq!(buttons.size.width, px(BUTTONS), "{title} in {width}");
            assert_eq!(buttons.right(), px(width), "{title} in {width}");
        }
    }
}
