use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*,
};
use state::Millis;
use state::drops::{Contents, Parcel, Stage};

use super::sheet::SendSheet;
use super::{is_over, one_line};
use crate::host::HostCommand;
use crate::host_data::ago;
use crate::i18n::{t, tf};
use crate::look::Palette;
use crate::primitives::controls::{ButtonKind, PushButton, progress_bar};
use crate::primitives::list::{Row, group, row_description};
use crate::primitives::text_input::copy_text;
use crate::primitives::tokens::space;
use crate::primitives::tokens::typography::TextRole;
use crate::scale::px;
use crate::sync_api::SyncAction;

const TALLEST: f32 = 200.0;

pub fn name_of(parcel: &Parcel) -> String {
    match &parcel.what {
        Contents::Text(text) => one_line(text),
        Contents::File { name, .. } => name.clone(),
    }
}

fn joined(parcel: &Parcel) -> String {
    parcel.to.join(", ")
}

fn sender(parcel: &Parcel) -> &str {
    let known = parcel.from.as_deref();
    known.unwrap_or_else(|| t("another device"))
}

pub fn detail_of(parcel: &Parcel, now: Millis) -> String {
    match parcel.stage {
        Stage::Failed(problem)
        | Stage::Moving {
            waits: Some(problem),
            ..
        } => t(problem.text()).to_owned(),
        Stage::Moving { .. } if parcel.to.is_empty() => {
            tf("Receiving from {device}", &[("device", sender(parcel))])
        }
        Stage::Moving { .. } => tf("Sending to {device}", &[("device", &joined(parcel))]),
        Stage::Here => {
            let from = tf("From {device}", &[("device", sender(parcel))]);
            format!("{from} · {}", ago(now, parcel.at))
        }
    }
}

pub fn fraction(parcel: &Parcel) -> Option<f32> {
    match parcel.stage {
        Stage::Moving {
            done: 0,
            waits: Some(_),
            ..
        } => None,
        Stage::Moving { done, parts, .. } if parts > 0 => Some(done as f32 / parts as f32),
        _ => None,
    }
}

fn button(
    parcel: &Parcel,
    copied: Option<&str>,
    p: &Palette,
    cx: &mut Context<SendSheet>,
) -> Option<PushButton> {
    let id = SharedString::from(format!("send-recent-act:{}", parcel.id));
    let forget = |title: &'static str, cx: &mut Context<SendSheet>| {
        let key = parcel.id.clone();
        PushButton::new(id.clone(), title, p)
            .on_click(cx.listener(move |view, _, _, _| view.forget(Some(key.clone()))))
    };
    match (&parcel.stage, &parcel.what) {
        (Stage::Moving { .. }, _) => Some(forget("Cancel", cx)),
        (Stage::Failed(_), _) => Some(forget("Remove", cx)),
        (Stage::Here, Contents::Text(text)) => {
            let text = text.clone();
            let key = parcel.id.clone();
            let title = if copied == Some(key.as_str()) {
                "Copied"
            } else {
                "Copy"
            };
            let copy =
                PushButton::new(id, title, p).on_click(cx.listener(move |view, _, window, cx| {
                    let key = key.clone();
                    copy_text(text.to_string(), view, window, cx, move |view, _, cx| {
                        view.copied = Some(key);
                        cx.notify();
                    });
                }));
            Some(copy)
        }
        (Stage::Here, Contents::File { path, .. }) => {
            let path = path.clone()?;
            let title = crate::platform_copy::SHOW_IN_FILE_MANAGER;
            let show = PushButton::new(id, title, p).on_click(cx.listener(move |view, _, _, _| {
                view.host.send(HostCommand::RevealPath(path.clone()));
            }));
            Some(show)
        }
    }
}

fn row(
    parcel: &Parcel,
    now: Millis,
    copied: Option<&str>,
    p: &Palette,
    cx: &mut Context<SendSheet>,
) -> AnyElement {
    let is_failed = matches!(parcel.stage, Stage::Failed(_));
    let detail = row_description(detail_of(parcel, now), p)
        .when(is_failed, |detail| detail.text_color(p.destructive));
    let bar = fraction(parcel).map(|done| {
        div().mt(px(space::S)).mb(px(space::XS)).child(progress_bar(
            done,
            p.progress_track,
            p.accent,
        ))
    });
    let name = SharedString::from(name_of(parcel));
    let title = TextRole::Body
        .apply(div())
        .text_color(p.text)
        .truncate()
        .child(name.clone());
    let selector = format!("send-recent-act:{}", parcel.id);
    let act = button(parcel, copied, p, cx)
        .map(|button| div().debug_selector(move || selector).child(button));
    Row::new(SharedString::from(format!("send-recent:{}", parcel.id)), p)
        .title_element(title)
        .label(name)
        .description_element(div().children(bar).child(detail))
        .children(act)
        .into_any_element()
}

pub(super) fn section(
    items: &[Parcel],
    now: Millis,
    copied: Option<&str>,
    p: &Palette,
    cx: &mut Context<SendSheet>,
) -> Option<AnyElement> {
    if items.is_empty() {
        return None;
    }
    let is_clearable = items
        .iter()
        .any(|parcel| is_over(parcel) && parcel.to.is_empty());
    let clear = is_clearable.then(|| {
        let clear = PushButton::new("send-recent-clear", "Clear", p)
            .kind(ButtonKind::Link)
            .on_click(cx.listener(|view, _, _, _| view.forget(None)));
        div()
            .debug_selector(|| "send-recent-clear".into())
            .child(clear)
    });
    let heading = TextRole::SupportingEmphasis
        .apply(div())
        .flex_1()
        .text_color(p.text_secondary)
        .child(t("Recent"));
    let rows: Vec<AnyElement> = items
        .iter()
        .map(|parcel| row(parcel, now, copied, p, cx))
        .collect();
    let list = div()
        .id("send-recent")
        .debug_selector(|| "send-recent".into())
        .max_h(px(TALLEST))
        .overflow_y_scroll()
        .child(group(p, rows));
    let section = div()
        .mt(px(space::L))
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(space::S))
                .flex()
                .items_center()
                .child(heading)
                .children(clear),
        )
        .child(list);
    Some(section.into_any_element())
}

impl SendSheet {
    pub fn forget(&self, id: Option<String>) {
        let profile = self.profile.clone();
        drop(
            self.host
                .sync_action(SyncAction::ForgetDrop { profile, id }),
        );
    }
}
