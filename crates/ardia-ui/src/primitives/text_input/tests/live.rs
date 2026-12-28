use super::*;
use gpui::{Modifiers, MouseButton};

const INK: LiveInk = LiveInk {
    muted: hsla_of(0.1),
    code: hsla_of(0.2),
    link: hsla_of(0.3),
};

const fn hsla_of(l: f32) -> Hsla {
    Hsla {
        h: 0.,
        s: 0.,
        l,
        a: 1.,
    }
}

struct Note {
    input: Entity<TextInput>,
}

impl Render for Note {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(400.))
            .h(px(300.))
            .flex()
            .child(self.input.clone())
    }
}

fn note<'a>(
    cx: &'a mut TestAppContext,
    text: &str,
) -> (Entity<TextInput>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        cx.clear_key_bindings();
        cx.bind_keys(bindings_for(ardia_state::platform::Platform::Mac));
    });
    let (view, cx) = cx.add_window_view(|_, cx| Note {
        input: cx.new(|cx| {
            let mut input = TextInput::new("", cx).multiline();
            input.set_live_markdown(Some(INK));
            input
        }),
    });
    let input = view.read_with(cx, |note, _| note.input.clone());
    cx.update(|window, cx| focus_input(&input, window, cx));
    type_text(&input, cx, text);
    (input, cx)
}

fn put_caret(input: &Entity<TextInput>, cx: &mut VisualTestContext, at: usize) {
    input.update(cx, |input, cx| input.move_to(at, cx));
    cx.run_until_parked();
}

fn drawn(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> Vec<String> {
    input.read_with(cx, |input, _| {
        let wrapped = input.viewport.wrapped().expect("the note is drawn");
        let lines = wrapped.paragraphs.iter();
        lines.map(|line| line.line.text.to_string()).collect()
    })
}

fn place(input: &Entity<TextInput>, cx: &mut VisualTestContext, index: usize) -> Point<Pixels> {
    input.read_with(cx, |input, _| {
        let wrapped = input.viewport.wrapped().expect("the note is drawn");
        let bounds = input.viewport.bounds.expect("the note has a place");
        let row = wrapped.row_height_at(index);
        bounds.origin
            + wrapped.position_for_index(index)
            + point(px(MULTILINE_INSET_X + 1.), row / 2. - input.viewport.y)
    })
}

fn button(cx: &mut VisualTestContext, at: Point<Pixels>, down: bool, clicks: usize) {
    if down {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: clicks,
            first_mouse: false,
        });
    } else {
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: clicks,
        });
    }
    cx.run_until_parked();
}

#[gpui::test]
fn markdown_takes_its_look_while_it_is_typed(cx: &mut TestAppContext) {
    let (input, cx) = note(cx, "x");
    type_text(&input, cx, "");
    for (typed, seen) in [
        ("#", "#"),
        (" ", ""),
        ("Tea **now", "Tea **now"),
        ("**", "Tea now"),
        (".", "Tea now."),
    ] {
        cx.simulate_input(typed);
        cx.run_until_parked();
        assert_eq!(drawn(&input, cx), [seen], "after {typed:?}");
    }
    assert_eq!(text_of(&input, cx), "# Tea **now**.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("- milk");
    cx.run_until_parked();
    assert_eq!(drawn(&input, cx), ["Tea now.", "milk"]);
    let (heading, item, indent) = input.read_with(cx, |input, _| {
        let wrapped = input.viewport.wrapped().unwrap();
        let rows = wrapped.rows();
        let indent = wrapped.position_for_index(input.text.len() - 4).x;
        (rows[0].height, rows[1].height, indent)
    });
    assert!(heading > item, "{heading:?} {item:?}");
    assert!(indent > px(10.), "the item hangs from its mark: {indent:?}");
    cx.simulate_keystrokes("cmd-z cmd-shift-z");
    assert_eq!(text_of(&input, cx), "# Tea **now**.\n- milk");
}

#[gpui::test]
fn marks_come_back_where_the_caret_goes(cx: &mut TestAppContext) {
    let (input, cx) = note(cx, "a **b** c\n# T\nend");
    assert_eq!(drawn(&input, cx), ["a b c", "T", "end"]);
    put_caret(&input, cx, 5);
    assert_eq!(drawn(&input, cx), ["a **b** c", "T", "end"]);
    put_caret(&input, cx, 11);
    assert_eq!(drawn(&input, cx), ["a b c", "# T", "end"]);
    put_caret(&input, cx, 12);
    assert_eq!(drawn(&input, cx), ["a b c", "T", "end"]);
    put_caret(&input, cx, 5);
    cx.update(|window, cx| window.blur(cx));
    cx.run_until_parked();
    assert_eq!(drawn(&input, cx), ["a b c", "T", "end"]);
}

#[gpui::test]
fn clicks_land_where_the_text_was_drawn(cx: &mut TestAppContext) {
    let (input, cx) = note(cx, "**bold** tail\nend");
    let bold = place(&input, cx, 2);
    button(cx, bold, true, 1);
    assert_eq!(
        drawn(&input, cx)[0],
        "bold tail",
        "nothing moves while pressed"
    );
    button(cx, bold, false, 1);
    assert_eq!(
        input.read_with(cx, |input, _| input.selection.clone()),
        2..2
    );
    assert_eq!(drawn(&input, cx)[0], "**bold** tail");
    button(cx, bold, true, 2);
    button(cx, bold, false, 2);
    assert_eq!(
        input.read_with(cx, |input, _| input.selection.clone()),
        2..6
    );
    put_caret(&input, cx, 17);
    input.update(cx, |input, _| input.pointer.last_click = None);
    let (from, to) = (place(&input, cx, 2), place(&input, cx, 11));
    button(cx, from, true, 1);
    cx.simulate_event(MouseMoveEvent {
        position: to,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    assert_eq!(drawn(&input, cx)[0], "bold tail", "nothing moves in a drag");
    button(cx, to, false, 1);
    assert_eq!(
        input.read_with(cx, |input, _| input.selection.clone()),
        2..11
    );
}

#[gpui::test]
fn home_and_the_line_above_stop_at_the_text_of_a_heading(cx: &mut TestAppContext) {
    let (input, cx) = note(cx, "# Tea\nmilk");
    put_caret(&input, cx, 5);
    cx.simulate_keystrokes("cmd-left");
    assert_eq!(input.read_with(cx, |input, _| input.cursor()), 2);
    cx.simulate_keystrokes("down up");
    assert_eq!(input.read_with(cx, |input, _| input.cursor()), 2);
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert_eq!(drawn(&input, cx)[0], "# Tea");
}

#[gpui::test]
fn a_change_draws_only_its_own_line_again(cx: &mut TestAppContext) {
    let (input, cx) = note(cx, "# one\n- **two**\nthree\n```\nfour\n```\nfive");
    let lines = |cx: &mut VisualTestContext| {
        input.read_with(cx, |input, _| {
            let wrapped = input.viewport.wrapped().unwrap();
            let lines = wrapped.paragraphs.iter();
            lines.map(|line| line.line.clone()).collect::<Vec<_>>()
        })
    };
    let before = lines(cx);
    cx.simulate_input("!");
    cx.run_until_parked();
    let typed = lines(cx);
    put_caret(&input, cx, 11);
    let moved = lines(cx);
    let same = |a: &[Rc<WrappedLine>], b: &[Rc<WrappedLine>]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| Rc::ptr_eq(a, b))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        same(&before, &typed),
        [true, true, true, true, true, true, false]
    );
    assert_eq!(
        same(&typed, &moved),
        [true, false, true, true, true, true, false]
    );
    input.update(cx, |input, cx| input.move_to(0, cx));
    cx.simulate_input("\n");
    cx.run_until_parked();
    let pushed = lines(cx);
    assert!(Rc::ptr_eq(&pushed[3], &moved[2]), "lines below keep theirs");
}

#[gpui::test]
fn every_place_in_a_note_is_drawn_and_found_again(cx: &mut TestAppContext) {
    let text = "# Tea **and** milk\n\n- one `two` [three](https://x.y) and more words that wrap onto rows\n  1. é\n> said **so** by someone who had a great deal to say about it\n\n```rs\nlet a = 1;\n```\n---\n**end**";
    let (input, cx) = note(cx, text);
    for caret in (0..=text.len()).filter(|at| text.is_char_boundary(*at)) {
        put_caret(&input, cx, caret);
        input.read_with(cx, |input, _| {
            let wrapped = input.viewport.wrapped().unwrap();
            let mut top = px(0.);
            for row in wrapped.rows() {
                assert!(row.top >= top, "rows don't overlap: {row:?}");
                top = row.top + row.height;
            }
            assert_eq!(wrapped.height(), top);
            let mut last = (px(-1.), px(-1.));
            for at in (0..=text.len()).filter(|at| text.is_char_boundary(*at)) {
                let place = wrapped.position_for_index(at);
                assert!(
                    (place.y, place.x) >= last,
                    "{caret} {at}: {place:?} after {last:?}"
                );
                last = (place.y, place.x);
                let inside = place + point(px(0.01), px(1.));
                let found = wrapped.index_for_position(inside);
                let again = wrapped.position_for_index(found);
                assert_eq!(again.y, place.y, "{caret} {at} {found}");
                assert!(text.is_char_boundary(found));
            }
            let here = wrapped.position_for_index(caret);
            let row = wrapped.row_for_index(caret);
            let found = wrapped.index_in_row(row, here.x);
            assert_eq!(
                wrapped.position_for_index(found).x.max(here.x),
                wrapped.position_for_index(found).x,
                "{caret}: the caret is drawn where it types"
            );
        });
    }
}
