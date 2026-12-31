use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, TabId};
use ardia_theme::tokens::space;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, prelude::*};

use crate::content::pane_drag::PaneDragSource;
use crate::content::toolbar::{
    LOCK_WIDTH, PaneBadges, PaneControlLook, PaneOverflow, ink_for, pane_grip, pane_owns_incognito,
    toolbar_width,
};
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;
use crate::window::page_overlays::{HAIRLINE, HudShape, hud_radius};

pub const USES: &str = "split_pane_handle_uses";
pub const HEIGHT: f32 = 30.0;
pub const BUTTON: f32 = 26.0;
pub const TOP: f32 = space::M;
pub const WIDTH: f32 = 2.0 * BUTTON + 2.0 * space::XXS + 2.0 * HAIRLINE;

fn peek_covers(state: &BrowserState, window: &str) -> bool {
    state.shown_peek(window).is_some()
}

pub fn narrow_pane_handles(c: &Chrome, panes: &[(TabId, Rect)], page: Rect) -> Option<AnyElement> {
    let bare = c.layout.toolbar_row <= 0.0 || c.layout.custom_bar;
    if bare || panes.len() < 2 || peek_covers(c.state, c.window.id.as_str()) {
        return None;
    }
    let plate = crate::window::caption_buttons::page_corner_plate(c.layout)
        .map(|plate| Rect::new(plate.x - page.x, plate.y - page.y, plate.w, plate.h));
    let handles: Vec<AnyElement> = panes
        .iter()
        .filter_map(|(id, rect)| {
            let tab = c.state.tab(id.as_str())?;
            let upper = rect.y <= 0.5;
            let badges = PaneBadges::new(
                tab,
                pane_owns_incognito(c, Some(tab), upper && rect.x <= 0.5),
            );
            let fits = if upper {
                toolbar_width(c, rect.x, rect.w, true, Some(badges)) > 0.0
            } else {
                badges.bar_height(c.state, c.layout, *rect) > 0.0
            };
            (!fits).then(|| pane_handle(c, tab, *rect, plate, badges))?
        })
        .collect();
    (!handles.is_empty()).then(|| {
        div()
            .absolute()
            .inset_0()
            .children(handles)
            .into_any_element()
    })
}

fn pane_handle(
    c: &Chrome,
    tab: &Tab,
    mut rect: Rect,
    plate: Option<Rect>,
    badges: PaneBadges,
) -> Option<AnyElement> {
    let span = BUTTON + badges.width();
    let border = 2.0 * HAIRLINE;
    let mut width = rect.w.min(span + 2.0 * space::XXS + border);
    let mut edge = crate::window::caption_buttons::top_below_corner_plate(
        plate,
        rect.x + (rect.w - width) / 2.0,
        width,
        rect.y,
    );
    if let Some(plate) = plate
        && edge > rect.y
        && plate.x > rect.x
        && rect.bottom() - edge < HEIGHT.min(plate.x - rect.x)
    {
        rect.w = plate.x - rect.x;
        width = width.min(rect.w);
        edge = rect.y;
    }
    let room = rect.bottom() - edge;
    if width <= border || room <= border {
        return None;
    }
    let stacked = width < span + border && room > width;
    let height = room.min(if stacked {
        span + HEIGHT - BUTTON
    } else {
        HEIGHT
    });
    if stacked {
        width = width.min(WIDTH - BUTTON);
    }
    let (along, across) = if stacked {
        (height, width)
    } else {
        (width, height)
    };
    let inner = along - border;
    let equal = inner / (1.0 + badges.width() / LOCK_WIDTH);
    let square = BUTTON
        .min(across - border)
        .min(equal.max(inner - badges.width()));
    let diameter = HEIGHT.min(width).min(height);
    let look = PaneControlLook {
        ink: ink_for(c, None),
        square,
        radius: square / 2.0,
        ids: ["pane-handle-split", "pane-handle-close"],
        source: PaneDragSource::Handle,
        overflow: PaneOverflow {
            folded: Some(c.host.media_access(&tab.id)),
            ..Default::default()
        },
        badges,
    };
    let selector = tab.id.clone();
    let handle = div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
        .pt(px(edge - rect.y + TOP.min(room - height)))
        .overflow_hidden()
        .flex()
        .justify_center()
        .child(
            c.p.control_panel(
                SharedString::from(format!("pane-handle:{}", tab.id)),
                hud_radius(HudShape::Capsule, diameter),
            )
            .debug_selector(move || format!("pane-handle:{selector}"))
            .w(px(width))
            .h(px(height))
            .flex_none()
            .flex()
            .when(stacked, |this| this.flex_col())
            .justify_center()
            .items_center()
            .children(badges.elements(c, tab, look.ink, square.min(LOCK_WIDTH), 0.0, look.radius))
            .child(pane_grip(c, tab, &look)),
        );
    Some(handle.into_any_element())
}
