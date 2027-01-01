use gpui::{Div, ParentElement, Styled, div};

use super::{Variant, layout, surface_shadows};
use crate::ntp::background;
use crate::scale::px;
use crate::window::chrome::Chrome;

pub(super) fn frosted(c: &Chrome, variant: Variant, radius: f32) -> Div {
    div()
        .relative()
        .rounded(px(radius))
        .shadow_outside_only()
        .shadow(surface_shadows(c.p, variant))
        .p(px(layout::panel_inset(c, variant.hero())))
        .child(background::frost(
            background::Surface::Panel,
            c.look,
            radius,
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .border(px(crate::primitives::tokens::HAIRLINE))
                .border_color(c.p.ntp_bar_border),
        )
}

pub(super) fn over_background(c: &Chrome, variant: Variant) -> bool {
    c.look.picture().is_some() || (variant.hero() && background::frosts(c))
}
