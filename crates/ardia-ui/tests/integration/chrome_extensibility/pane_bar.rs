use std::sync::Arc;
use std::time::Instant;

use ardia_shell::{MemorySource, MountSpec, RuntimeConfig, ShellRuntime, ShellView};
use ardia_ui::chrome_slots::{self, Composition, SlotId, view_contribution};
use ardia_ui::content::pane_handle::{HEIGHT, TOP, WIDTH};
use ardia_ui::shell_widgets::ardia_widgets;
use gpui::{AppContext, Bounds, Pixels, TestAppContext, px};

use super::SHELL_TIMEOUT;
use crate::common::Opened;

const PARTS: &str = include_str!("../../../../../extras/plugins/notes-chat/src/parts.tsx");
const SESSION: &str = "export const forget = () => {};";
const STORE: &str = "export const entries = () => [], loadProblem = () => '', make = () => null, pick = () => {}, \
     remove = () => {}, saveProblem = () => '', shownTitle = () => '';";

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
const Mark = () => <div class="w-full"><Markdown source={{"A long title ".repeat(40)}} /></div>;
export default function Page() {{
  return <div class="flex flex-col w-[{width}px]">{body}</div>;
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
fn a_plugin_panes_bar_leaves_the_middle_to_the_floating_split_controls(cx: &mut TestAppContext) {
    for width in [240.0, 562.0, 900.0] {
        let middle = width / 2.0;
        let title = drawn(cx, width, "<Bar title={<Mark />} />");
        assert!(
            title.right() <= px(middle - WIDTH / 2.0),
            "the title runs under the controls of a {width} wide pane: {title:?}"
        );
        let buttons = drawn(cx, width, r#"<Bar title=""><Mark /></Bar>"#);
        assert!(
            buttons.left() >= px(middle + WIDTH / 2.0),
            "the buttons start under the controls of a {width} wide pane: {buttons:?}"
        );
        let below = drawn(cx, width, r#"<Bar title="" /><Mark />"#);
        assert!(
            below.top() >= px(TOP + HEIGHT),
            "what follows the bar starts under the controls: {below:?}"
        );
    }
}
