use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};

use crate::authenticator::{AuthenticatorProblem, problem_text};
use crate::look::Palette;
use crate::primitives::controls::spinner;
use crate::primitives::icons::{Icon, icon};
use crate::primitives::sheets::sheet_message;
use crate::primitives::tokens::space;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use ardia_theme::layout::panel;

const WAITING_HEIGHT: f32 = 88.;
const SPINNER: f32 = 16.;

pub fn header(
    title: &'static str,
    leading: Option<AnyElement>,
    buttons: Vec<AnyElement>,
    p: &Palette,
) -> AnyElement {
    let leading = leading
        .unwrap_or_else(|| icon(Icon::LockShield, panel::ICON_SLOT, p.icon).into_any_element());
    div()
        .flex()
        .items_center()
        .gap(px(panel::ICON_GAP))
        .px(px(panel::INSET))
        .pt(px(space::L))
        .pb(px(panel::HEADER_GAP))
        .child(leading)
        .child(
            TextRole::Label
                .apply(div())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(p.text)
                .child(crate::i18n::t(title)),
        )
        .children(buttons)
        .into_any_element()
}

pub fn text(words: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    TextRole::Supporting
        .apply(div())
        .text_color(p.text_secondary)
        .child(crate::i18n::shared(words.into()))
}

pub fn padded() -> gpui::Div {
    div()
        .px(px(panel::INSET))
        .pb(px(panel::INSET))
        .flex()
        .flex_col()
        .gap(px(space::ML))
}

pub fn waiting(p: &Palette) -> AnyElement {
    div()
        .h(px(WAITING_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .child(spinner(SPINNER, p.text_secondary))
        .into_any_element()
}

pub fn problem(problem: Option<&AuthenticatorProblem>, p: &Palette) -> Option<AnyElement> {
    let words = problem.map(problem_text)?;
    (!words.is_empty())
        .then(|| sheet_message(p.destructive, "authenticator-problem", words).into_any_element())
}
