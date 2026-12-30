use gpui::{AnyElement, Context, SharedString, Window};

use super::{button, cmd, keyed_row};
use crate::open_later::{ask, draft_of, now, page_label, place_of, still_to_come, when_label};
use crate::primitives::controls::ButtonKind;
use crate::settings::SettingsWindowView;
use crate::sync_api::{SyncAction, SyncAnswer};

const EDIT: &str = "scheduledEdit:";
const CANCEL: &str = "scheduledCancel:";
const FAILED: &str = "The scheduled page couldn’t be changed. Try again.";

fn said(view: &mut SettingsWindowView, answer: &SyncAnswer) {
    let is_changed = matches!(answer, SyncAnswer::Flag(true));
    view.sync.failure = (!is_changed).then(|| crate::i18n::t(FAILED).to_owned());
}

pub(super) fn run(
    view: &mut SettingsWindowView,
    command: &str,
    window: &mut Window,
    cx: &mut Context<SettingsWindowView>,
) -> bool {
    let (key, is_edit) = match (command.strip_prefix(EDIT), command.strip_prefix(CANCEL)) {
        (Some(key), _) => (key, true),
        (_, Some(key)) => (key, false),
        _ => return false,
    };
    let pages = still_to_come(&view.sync_status, now());
    let Some((profile, page)) = pages.into_iter().find(|(_, page)| page.key == key) else {
        return true;
    };
    if !is_edit {
        let key = page.key;
        let cancel = SyncAction::CancelOpenLater { profile, key };
        super::ask(view, cancel, cx, |view, answer, _| said(view, &answer));
        return true;
    }
    let edited = ask(
        view.host.clone(),
        &profile,
        draft_of(&page.page),
        true,
        window,
        cx,
    );
    cx.spawn(async move |this, cx| {
        let Ok(Some(edited)) = edited.await else {
            return;
        };
        let _ = this.update(cx, |view, cx| {
            let edit = SyncAction::OpenLater {
                profile,
                key: Some(page.key),
                page: edited,
            };
            super::ask(view, edit, cx, |view, answer, _| said(view, &answer));
        });
    })
    .detach();
    true
}

pub(super) fn rows(view: &SettingsWindowView) -> Vec<AnyElement> {
    let now = now();
    let status = &view.sync_status;
    let is_split = status.engine.scheduled.len() > 1;
    let state = view.host.store().snapshot();
    still_to_come(status, now)
        .into_iter()
        .map(|(profile, page)| {
            let when = when_label(page.page.opens, now);
            let place = place_of(&page.page.to, status, &profile).label;
            let mut detail = format!("{when} · {place}");
            if let Some(profile) = state.profiles.get(&profile).filter(|_| is_split) {
                detail = format!("{detail} · {}", profile.name);
            }
            let actions = [("Edit…", EDIT), ("Cancel", CANCEL)].map(|(title, command)| {
                let command = format!("{command}{}", page.key);
                button(
                    view,
                    format!("sync-{command}"),
                    title,
                    ButtonKind::Plain,
                    false,
                    cmd(&command),
                )
            });
            keyed_row(
                SharedString::from(format!("sync-scheduled:{}", page.key)),
                &view.look.p,
                None,
                Some(page_label(&page.page.url, &page.page.title)),
                Some(detail),
                actions.into(),
            )
        })
        .collect()
}
