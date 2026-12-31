use ardia_shell::{MemorySource, MountSpec, RuntimeConfig, ShellRuntime};
use ardia_ui::chrome_slots::{self, Composition, SlotId, SlotPolicy};
use gpui::{
    Context, FocusHandle, InteractiveElement, IntoElement, Modifiers, MouseButton, ParentElement,
    Render, Styled, TestAppContext, Window, div, point,
};

use super::ui::{SlotMount, UiOp, UiState, ViewMount};

const OWNER: &str = "plugin:paper";
const KEY: &str = "paper/note";
const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

struct Note {
    text: FocusHandle,
}

impl Render for Note {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paper = chrome_slots::compose(SlotId::PageBackdrop, "window", Some(KEY), || {
            div().into_any_element()
        });
        let text = self.text.clone();
        div()
            .size_full()
            .relative()
            .child(div().absolute().inset_0().child(paper))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .track_focus(&self.text)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, window, cx| window.focus(&text, cx)),
                    ),
            )
    }
}

#[gpui::test]
fn a_click_in_a_note_keeps_the_keyboard_out_of_the_paper_behind_it(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::spawn(RuntimeConfig::memory(
        MemorySource::new().with("paper.js", "export default () => null;"),
    ))
    .unwrap();
    let mut state = UiState::new(true);
    let paper = UiOp::Slot(
        Box::new(SlotMount {
            key: Some(KEY.into()),
            view: ViewMount {
                owner: OWNER.into(),
                runtime: runtime.clone(),
                spec: MountSpec::new("paper.js"),
                live: None,
            },
            slot: SlotId::PageBackdrop,
            mode: Composition::Replace,
            priority: 0,
            policy: SlotPolicy {
                window_root: false,
                ui_overrides: true,
            },
        }),
        None,
    );
    cx.update(|cx| state.apply(paper, cx));
    let shown = state.shown(OWNER).remove(0);
    assert!(shown.update(cx, |view, cx| view.flush(WAIT, cx)));

    let (note, cx) = cx.add_window_view(|_, cx| Note {
        text: cx.focus_handle(),
    });
    cx.run_until_parked();
    let middle = cx.update(|window, _| window.viewport_size());
    cx.simulate_click(
        point(middle.width / 2., middle.height / 2.),
        Modifiers::none(),
    );
    assert!(shown.read_with(cx, |view, _| view.snapshot().is_some()));
    let writing = note.update_in(cx, |note, window, _| note.text.is_focused(window));
    assert!(writing, "the paper behind the note took the keyboard");
    cx.update(|_, cx| state.release(OWNER, cx));
    assert!(runtime.shutdown(WAIT));
}
