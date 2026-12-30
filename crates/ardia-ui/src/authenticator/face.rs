use ardia_state::ProfileId;
use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};

use crate::authenticator::Entry;
use crate::host::UiHost;
use crate::look::Palette;
use crate::primitives::favicon::{Favicon, favicon_of, render_favicon};
use crate::primitives::icons::{Icon, icon};
use crate::primitives::tokens::icon_size;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use ardia_theme::layout::panel;

pub fn account_face(
    host: &dyn UiHost,
    profile: Option<&ProfileId>,
    entry: &Entry,
    p: &Palette,
) -> AnyElement {
    let face = match entry.sites.first() {
        Some(site) => {
            let url = format!("https://{site}/");
            let saved = profile.and_then(|profile| host.page_favicon(profile, &url));
            let shown = match saved {
                Some(image) => Favicon::Image(image),
                None => favicon_of(&url, None, None, ""),
            };
            render_favicon(&shown, icon_size::L, p).into_any_element()
        }
        None => icon(Icon::Key, panel::ICON_SIZE, p.icon).into_any_element(),
    };
    icon_slot(face).into_any_element()
}

pub fn icon_slot(child: impl IntoElement) -> gpui::Div {
    div()
        .flex_none()
        .size(px(panel::ICON_SLOT))
        .flex()
        .items_center()
        .justify_center()
        .child(child)
}

pub fn two_lines(title: SharedString, detail: Option<SharedString>, p: &Palette) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            TextRole::Body
                .apply(div())
                .truncate()
                .text_color(p.text)
                .child(title),
        )
        .children(detail.map(|detail| {
            TextRole::Caption
                .apply(div())
                .truncate()
                .text_color(p.text_secondary)
                .child(detail)
        }))
}

pub fn account_lines(entry: &Entry, p: &Palette) -> gpui::Div {
    let detail = entry.detail().map(|name| name.to_owned().into());
    two_lines(entry.title.clone().into(), detail, p)
}
