use gpui::{AnyElement, div, prelude::*};
use state::omnibox::suggest::Suggestion;

use super::{
    FIELD_RIGHT, LIST_X, add_menu, body, field_lift, field_row, frosted, layout, leading_icon,
    list_below, over_background, panel_radius, static_field, suggestion_row, surface,
};
use crate::msg::Msg;
use crate::omnibox::frame::Variant;
use crate::primitives::suggestion;
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub struct PaneBar<'a> {
    pub input: Option<AnyElement>,
    pub rows: &'a [Suggestion],
    pub selected: Option<usize>,
    pub enabled: bool,
    pub menu: Option<gpui::Point<gpui::Pixels>>,
}

pub fn pane_bar(
    c: &Chrome,
    width: f32,
    bar: PaneBar<'_>,
    hovered: impl Fn(String) -> Msg,
) -> gpui::Stateful<gpui::Div> {
    let variant = Variant::Hero;
    let field = match bar.input {
        Some(input) => div()
            .flex_1()
            .min_w_0()
            .mt(px(field_lift(variant)))
            .child(input)
            .into_any_element(),
        None => static_field(c, variant),
    };
    let rows = bar.rows.iter().enumerate().map(|(index, row)| {
        let over = hovered(row.key());
        let emit = c.emit.clone();
        suggestion::row_slot(
            suggestion_row(c, index, row, Some(index) == bar.selected, None, true)
                .into_any_element(),
        )
        .id(("split-empty-item", index))
        .debug_selector(move || format!("split-empty-item-{index}"))
        .on_hover(move |inside, window, cx| {
            if *inside {
                emit.send(over.clone(), window, cx);
            }
        })
    });
    resting_bar(c)
        .id("split-empty-bar")
        .cursor_text()
        .flex()
        .flex_col()
        .child(
            field_row(c, variant, LIST_X, FIELD_RIGHT)
                .child(leading_icon(c, variant, None))
                .child(
                    div()
                        .debug_selector(|| "split-empty-input".into())
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .child(field),
                ),
        )
        .when(!bar.rows.is_empty(), |this| {
            this.child(
                div()
                    .id("split-empty-rows")
                    .flex()
                    .flex_col()
                    .px(px(LIST_X))
                    .pb(px(list_below(variant)))
                    .children(rows),
            )
        })
        .child(layout::pane_footer(
            c,
            width,
            bar.selected.and_then(|at| bar.rows.get(at)),
            bar.enabled,
        ))
        .children(bar.menu.map(|at| add_menu(c, at)))
}

fn resting_bar(c: &Chrome) -> gpui::Div {
    let radius = panel_radius(Variant::Hero);
    if over_background(c, Variant::Hero) {
        frosted(c, Variant::Hero, radius)
    } else if c.p.glass {
        c.p.resting_command_bar(radius, layout::panel_inset(c, true))
    } else {
        surface(c, Variant::Hero, radius)
    }
}

pub(super) fn resting_rows(c: &Chrome) -> Option<AnyElement> {
    let rows = crate::ntp::suggested::rows(c.host.as_ref(), c.state, &c.window.id, None);
    (!rows.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .px(px(LIST_X))
            .pb(px(list_below(Variant::Hero)))
            .children(rows.iter().enumerate().map(|(index, row)| {
                suggestion::row_slot(
                    suggestion_row(c, index, row, false, None, false).into_any_element(),
                )
            }))
            .into_any_element()
    })
}

pub fn hero_bar(c: &Chrome, bar: Rect, covered: bool) -> AnyElement {
    let shell = if covered {
        div().h(px(bar.h))
    } else {
        resting_bar(c)
    };
    shell
        .id("ntp-bar")
        .debug_selector(|| "ntp-bar".into())
        .absolute()
        .left(px(bar.x))
        .top(px(bar.y))
        .w(px(bar.w))
        .cursor_text()
        .on_click(c.emit.click(Msg::OpenCommandPanel {
            new_tab: false,
            text: None,
        }))
        .child(crate::onboarding::tour::probe(
            c.window.id.clone(),
            crate::onboarding::tour::Anchor::CommandBar,
        ))
        .when(!covered, |this| {
            this.child(body(c, Variant::Hero, None, bar.w))
        })
        .into_any_element()
}
