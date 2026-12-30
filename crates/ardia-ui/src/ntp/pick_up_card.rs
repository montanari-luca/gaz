use ardia_state::pick_up::PickUp;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};

use super::extras::{CHECK_IN_HEIGHT, CHECK_IN_ICON, CHECK_IN_WIDTH, SLOT_PAD};
use crate::look::Palette;
use crate::msg::{Emit, Msg};
use crate::pick_up::{command, from, page_title, symbol};
use crate::popovers::menu_items::device_icon;
use crate::primitives::controls::{ActionTile, CARD_LIFT, HoverCardLayout};
use crate::primitives::icons::icon;
use crate::primitives::tokens::space;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;

const SYMBOL: f32 = 22.0;

pub(super) fn pick_up_card(
    offer: &PickUp,
    is_below_check_in: bool,
    p: &Palette,
    emit: &Emit,
) -> AnyElement {
    let title = page_title(offer);
    let from = from(offer);
    let top = if is_below_check_in {
        SLOT_PAD + CHECK_IN_HEIGHT + space::M
    } else {
        SLOT_PAD
    };
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::XXS))
        .child(
            TextRole::BodyEmphasis
                .apply(div())
                .truncate()
                .text_color(p.text)
                .child(SharedString::from(title.clone())),
        )
        .child(
            div()
                .truncate()
                .text_size(px(crate::primitives::tokens::type_size::small()))
                .text_color(p.text_secondary)
                .child(SharedString::from(from.clone())),
        );
    let card = ActionTile::card(
        "ntp-pick-up",
        format!("{from}: {title}"),
        HoverCardLayout::Row,
        (CHECK_IN_WIDTH, CHECK_IN_HEIGHT),
        p,
    )
    .selector("ntp-pick-up")
    .lift(CARD_LIFT)
    .on_click(emit.click(Msg::Command(command(offer))))
    .child(
        div()
            .flex_none()
            .size(px(CHECK_IN_ICON))
            .flex()
            .items_center()
            .justify_center()
            .child(icon(device_icon(symbol(offer)), SYMBOL, p.icon)),
    )
    .child(words);
    div()
        .absolute()
        .left(px(SLOT_PAD))
        .top(px(top))
        .child(card)
        .into_any_element()
}
