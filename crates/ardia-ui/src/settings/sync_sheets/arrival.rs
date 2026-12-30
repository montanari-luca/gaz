use gpui::{AnyElement, Context, ParentElement, Styled, div, prelude::*};

use super::{SyncSheet, button, cmd, command, join, remote_profile_row, sheet_title};
use crate::platform_copy::{COMPUTER, COMPUTER_TITLE};
use crate::primitives::controls::ButtonKind;
use crate::primitives::sheets::{Dialog, dialog_actions};
use crate::primitives::tokens::{SheetSize, space};
use crate::scale::px;
use crate::settings::SettingsWindowView;
use crate::sync_api::{SyncState, joined_message};
use crate::sync_join::{POLL, arrival_list};

pub(super) fn show(view: &mut SettingsWindowView, cx: &mut Context<SettingsWindowView>) {
    join::left(view, cx);
    view.sync.sheet = Some(SyncSheet::Joined);
    let counting = cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            let is_shown = this.update(cx, |view, cx| {
                cx.notify();
                matches!(view.sync.sheet, Some(SyncSheet::Joined))
            });
            if !matches!(is_shown, Ok(true)) {
                break;
            }
        }
    });
    view.sync.join.keep_looking(counting);
    cx.notify();
}

pub(super) fn joined_sheet(view: &SettingsWindowView) -> AnyElement {
    let p = view.look.p;
    let engine = &view.sync_status.engine;
    let remote = &engine.remote_profiles;
    let error = (engine.state == SyncState::Stalled)
        .then(|| engine.error.clone())
        .flatten();
    let addable = remote.iter().filter(|r| !r.waiting).count();
    let subtitle = joined_message(
        remote.len(),
        view.sync_status.joining,
        engine.pending,
        error.as_deref(),
        COMPUTER,
        true,
    );
    let mut buttons = vec![button(
        view,
        "sync-joined-done",
        "Done",
        if addable > 1 {
            ButtonKind::Plain
        } else {
            ButtonKind::Primary
        },
        false,
        cmd("close"),
    )];
    if addable > 1 {
        buttons.push(button(
            view,
            "sync-joined-add-all",
            "Add All",
            ButtonKind::Primary,
            false,
            cmd("addAll"),
        ));
    }
    Dialog::sheet("sync-joined-sheet", SheetSize::L, &p)
        .on_dismiss(view.emit.dismiss(command("close")))
        .child(sheet_title(
            format!("This {COMPUTER_TITLE} Is Syncing"),
            Some(subtitle.into()),
            None,
            &p,
        ))
        .child(div().mt(px(space::XL)).child(arrival_list(
            view.host.as_ref(),
            &view.sync_status,
            &p,
        )))
        .when(!remote.is_empty(), |this| {
            this.child(
                div()
                    .mt(px(space::XL))
                    .child(crate::primitives::list::group(
                        &p,
                        remote
                            .iter()
                            .map(|r| remote_profile_row(view, r))
                            .collect::<Vec<_>>(),
                    )),
            )
        })
        .child(dialog_actions(None, None, buttons, &p))
        .into_any_element()
}
