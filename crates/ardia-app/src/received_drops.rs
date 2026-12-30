use std::path::Path;

use ardia_state::actions::Action;
use ardia_state::downloads::{Download, DownloadState, FileIdentity};
use ardia_state::drops::DropNotice;
use ardia_state::ids::DownloadId;
use ardia_state::windows::{TOAST_ACTION_MS, Toast, ToastKind, next_toast_id};
use ardia_state::{BrowserState, ProfileId};
use ardia_ui::i18n::{t, tf};
use ardia_ui::popovers::toast::REVEAL_ACTION;
use ardia_ui::send_to_device::COPY_SENT_TEXT;
use ardia_ui::send_to_device::{ICON, one_line};

use crate::coordinator::AppCoordinator;

fn sender(from: Option<&String>) -> &str {
    from.map_or_else(|| t("another device"), String::as_str)
}

fn toast_of(notice: &DropNotice, now: i64) -> Toast {
    let (kind, title, detail, action) = match notice {
        DropNotice::Text { key, from, text } => (
            ToastKind::Info,
            tf("Text from {device}", &[("device", sender(from.as_ref()))]),
            one_line(text),
            Some(format!("{COPY_SENT_TEXT}{key}")),
        ),
        DropNotice::File { from, name, path } => (
            ToastKind::Info,
            tf("File from {device}", &[("device", sender(from.as_ref()))]),
            name.clone(),
            Some(format!("{REVEAL_ACTION}{path}")),
        ),
        DropNotice::NotReceived {
            from,
            name,
            problem,
        } => (
            ToastKind::Error,
            tf(
                "Didn’t Get “{name}” from {device}",
                &[("name", name), ("device", sender(from.as_ref()))],
            ),
            t(problem.text()).to_owned(),
            None,
        ),
        DropNotice::Sent { name, to } => (
            ToastKind::Info,
            tf("Sent “{name}”", &[("name", name)]),
            tf("To {devices}", &[("devices", &to.join(", "))]),
            None,
        ),
        DropNotice::NotSent { name, problem } => (
            ToastKind::Error,
            tf("Didn’t Send “{name}”", &[("name", name)]),
            t(problem.text()).to_owned(),
            None,
        ),
        DropNotice::TextNotSent { problem } => (
            ToastKind::Error,
            t("Didn’t Send Your Text").to_owned(),
            t(problem.text()).to_owned(),
            None,
        ),
    };
    Toast {
        id: next_toast_id(),
        kind,
        message: format!("{title}\n{detail}"),
        action,
        icon: (kind == ToastKind::Info).then(|| ICON.to_owned()),
        created_at: now,
        expires_at: Some(now + TOAST_ACTION_MS),
    }
}

fn row(state: &BrowserState, folder: Option<String>, received: &Received<'_>) -> Download {
    let path = received.file.to_string_lossy().into_owned();
    let name = received.file.file_name().unwrap_or_default();
    let size = received.size as f64;
    Download {
        id: DownloadId::new(format!("drop-{}", received.id)),
        url: String::new(),
        filename: name.to_string_lossy().into_owned(),
        file: FileIdentity::without_following(&path),
        path,
        state: DownloadState::Finished,
        failure_reason: None,
        paused: false,
        dangerous: Some(false),
        received: size,
        total: size,
        speed: 0.0,
        mime_type: String::new(),
        profile: Some(folder.unwrap_or_else(|| state.engine_profile(received.profile))),
        off_the_record: Some(false),
        staging: None,
        start_time: Some(ardia_state::store::now_ms() as f64),
        tab: None,
        extra: Default::default(),
    }
}

struct Received<'a> {
    profile: &'a ProfileId,
    id: &'a str,
    file: &'a Path,
    size: u64,
}

impl AppCoordinator {
    pub(crate) fn list_received(&self, profile: &ProfileId, id: &str, file: &Path, size: u64) {
        let received = Received {
            profile,
            id,
            file,
            size,
        };
        let folder = self.service_profile_dir(profile);
        let download = row(&self.store().snapshot(), folder, &received);
        self.dispatch_quietly(Action::UpsertDownload {
            download: Box::new(download),
        });
    }

    pub(crate) fn say_of_drop(&self, profile: &ProfileId, notice: &DropNotice) {
        let state = self.shown_state();
        let Some(window) = state.main_window_for(Some(profile)).cloned() else {
            return;
        };
        let toast = toast_of(notice, ardia_state::store::now_ms());
        self.dispatch_quietly(Action::PushToast { window, toast });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::drops::DropProblem;
    use std::sync::Arc;

    #[test]
    fn every_notice_says_what_and_who_and_what_to_do() {
        let studio = || Some("Studio".to_owned());
        let told = |notice| {
            let toast = toast_of(&notice, 5);
            (toast.kind, toast.message, toast.action)
        };
        let text = DropNotice::Text {
            key: "drop:1".into(),
            from: studio(),
            text: Arc::from("Milk,\neggs"),
        };
        assert_eq!(
            told(text),
            (
                ToastKind::Info,
                "Text from Studio\nMilk, eggs".into(),
                Some("copySentText:drop:1".into())
            )
        );
        let file = DropNotice::File {
            from: None,
            name: "plan.pdf".into(),
            path: "/d/plan.pdf".into(),
        };
        assert_eq!(
            told(file),
            (
                ToastKind::Info,
                "File from another device\nplan.pdf".into(),
                Some("reveal:/d/plan.pdf".into())
            )
        );
        let sent = DropNotice::Sent {
            name: "plan.pdf".into(),
            to: vec!["Studio".into(), "Work PC".into()],
        };
        assert_eq!(
            told(sent),
            (
                ToastKind::Info,
                "Sent “plan.pdf”\nTo Studio, Work PC".into(),
                None
            )
        );
        for problem in DropProblem::ALL {
            let name = || "plan.pdf".to_owned();
            let lost = DropNotice::NotReceived {
                from: studio(),
                name: name(),
                problem,
            };
            let unsent = DropNotice::NotSent {
                name: name(),
                problem,
            };
            for notice in [lost, unsent, DropNotice::TextNotSent { problem }] {
                let (kind, message, action) = told(notice);
                assert_eq!((kind, action), (ToastKind::Error, None));
                assert!(message.ends_with(problem.text()), "{message}");
            }
        }
    }
}
