use std::collections::BTreeSet;

use ardia_state::actions::Action;
use ardia_state::tab_commands::{CommandNotice, PageAnswer, Stay, Verb};
use ardia_state::windows::{TOAST_ACTION_MS, Toast, ToastKind, next_toast_id};
use ardia_state::{ProfileId, WindowId};
use ardia_ui::i18n::{t, tf};

use crate::coordinator::AppCoordinator;

const ICON: &str = "macbook.and.iphone";

fn toast(title: String, detail: String) -> Toast {
    let now = ardia_state::store::now_ms();
    Toast {
        id: next_toast_id(),
        kind: ToastKind::Info,
        message: format!("{title}\n{detail}"),
        action: None,
        icon: Some(ICON.to_owned()),
        created_at: now,
        expires_at: Some(now + TOAST_ACTION_MS),
    }
}

fn reason(why: Stay) -> &'static str {
    match why {
        Stay::Gone => "Already closed, or showing another page",
        Stay::Pinned => "Pinned there",
        Stay::Unsaved => "May have unsaved changes",
        Stay::Call => "Using the camera, microphone or screen",
        Stay::Download => "Downloading a file",
        Stay::Program => "Controlled by a program",
        Stay::Shared => "All open tabs are synced there",
    }
}

fn reasons(answers: &[PageAnswer]) -> String {
    let kept = answers.iter().filter(|answer| answer.is_still_open());
    let kept: BTreeSet<Stay> = kept.filter_map(|answer| answer.stay).collect();
    let kept: Vec<&str> = kept.into_iter().map(|why| t(reason(why))).collect();
    kept.join(" · ")
}

pub(super) fn told(notice: &CommandNotice) -> Option<(String, String)> {
    let device = notice.device.as_deref();
    let device = device.unwrap_or_else(|| t("Another Device"));
    let named = [("device", device)];
    let verb = notice.command.verb;
    let Some(answers) = &notice.command.answer else {
        let detail = match verb {
            Verb::Close => t("The tab may still be open there"),
            Verb::Bring => t("Its tabs may still be open there too"),
            Verb::Place => return None,
        };
        return Some((tf("{device} Didn’t Answer", &named), detail.to_owned()));
    };
    let kept = answers.iter().filter(|answer| answer.is_still_open());
    match (verb, kept.count()) {
        (Verb::Place, _) | (Verb::Bring, 0) => None,
        (Verb::Close, 0) if answers.iter().any(|answer| answer.stay.is_some()) => Some((
            tf("Nothing to Close on {device}", &named),
            t(reason(Stay::Gone)).to_owned(),
        )),
        (Verb::Close, 0) => Some((
            tf("Closed a Tab on {device}", &named),
            t("It’s in Recently Closed there").to_owned(),
        )),
        (_, 1) => Some((tf("{device} Kept a Tab Open", &named), reasons(answers))),
        (_, count) => Some((
            tf(
                "{device} Kept {count} Tabs Open",
                &[("device", device), ("count", &count.to_string())],
            ),
            reasons(answers),
        )),
    }
}

impl AppCoordinator {
    fn name_of_device(&self, device: &str) -> String {
        let engine = crate::sync_engine::ui_bridge::running(self);
        let devices = engine.map(|engine| engine.published().view.devices);
        devices
            .into_iter()
            .flatten()
            .find(|known| known.id == device && !known.name.is_empty())
            .map_or_else(|| t("Another Device").to_owned(), |known| known.name)
    }

    fn say_to(&self, profile: &ProfileId, title: String, detail: String) {
        let state = self.shown_state();
        if let Some(window) = state.main_window_for(Some(profile)).cloned() {
            let toast = toast(title, detail);
            self.dispatch_quietly(Action::PushToast { window, toast });
        }
    }

    pub(super) fn say_of_command(&self, profile: &ProfileId, notice: &CommandNotice) {
        if let Some((title, detail)) = told(notice) {
            self.say_to(profile, title, detail);
        }
    }

    pub(super) fn say_closing(&self, profile: &ProfileId, device: &str, url: &str) {
        let device = self.name_of_device(device);
        let host = ardia_state::omnibox::url::host_of(url);
        self.say_to(
            profile,
            tf("Closing a Tab on {device}", &[("device", &device)]),
            ardia_state::omnibox::url::display_host(&host),
        );
    }

    pub(super) fn say_brought(
        &self,
        profile: &ProfileId,
        device: &str,
        count: usize,
        is_asked: bool,
    ) {
        let device = self.name_of_device(device);
        let title = match count {
            1 => tf("Brought a Tab from {device}", &[("device", &device)]),
            count => tf(
                "Brought {count} Tabs from {device}",
                &[("device", &device), ("count", &count.to_string())],
            ),
        };
        let detail = if is_asked {
            t("They close there once they’re safe here")
        } else {
            t("They stay open there too")
        };
        self.say_to(profile, title, detail.to_owned());
    }

    pub(super) fn say_closed_from_afar(&self, window: WindowId, from: &str, count: usize) {
        let device = self.name_of_device(from);
        let title = match count {
            1 => tf("{device} Closed a Tab Here", &[("device", &device)]),
            count => tf(
                "{device} Closed {count} Tabs Here",
                &[("device", &device), ("count", &count.to_string())],
            ),
        };
        let toast = toast(title, t("Find them in Recently Closed").to_owned());
        self.dispatch_quietly(Action::PushToast { window, toast });
    }
}
