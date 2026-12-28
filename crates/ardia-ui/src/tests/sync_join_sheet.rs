use std::sync::Arc;
use std::time::Duration;

use ardia_theme::ProfileColor;
use gpui::{Image, ImageFormat, TestAppContext, WindowHandle};

use super::support::OpenWindow;
use super::sync_sheets::{folder, on, open, run, sheet, shown};
use crate::UiHost;
use crate::host_data::{SyncStatus, SyncedProfile};
use crate::mock::MockUiHost;
use crate::settings::SettingsWindowView;
use crate::settings::sync_sheets::SyncSheet;
use crate::settings::sync_sheets::join::INVITE_LIFE;
use crate::sync_api::{JoinRequest, Joining, SyncAction, SyncAnswer, SyncState, relay_location};
use crate::sync_join::{Arrival, JoinStep, POLL, arrivals, is_arriving};

const NAME: &str = "someone";

type Settings = WindowHandle<SettingsWindowView>;

fn location() -> String {
    relay_location("gaz-relay.someone.workers.dev")
}

fn relayed() -> SyncStatus {
    let mut status = on(SyncState::Updated);
    status.folder = Some(location());
    let info = status.engine.folder_info.as_mut().unwrap();
    info.path = location();
    status
}

fn off(cx: &mut TestAppContext) -> (Arc<MockUiHost>, Settings) {
    let host = MockUiHost::fresh();
    host.queue_sync_answer(SyncAnswer::Folder(Some(folder())));
    let handle = open(cx, &host);
    (host, handle)
}

fn hosting(cx: &mut TestAppContext) -> (Arc<MockUiHost>, Settings) {
    let host = MockUiHost::fresh();
    host.set_sync_status(relayed());
    let handle = open(cx, &host);
    (host, handle)
}

fn name(cx: &mut TestAppContext, handle: Settings, typed: &str) {
    let input = handle
        .read_view(cx, |view, _| view.sync.join.name.clone())
        .unwrap();
    cx.update(|cx| {
        input.update(cx, |input, cx| {
            input.set_text("", false, cx);
            input.insert_pasted(typed, cx);
        })
    });
    cx.run_until_parked();
}

fn step(cx: &mut TestAppContext, handle: Settings) -> Option<JoinStep> {
    handle.read_view(cx, |view, cx| {
        let attempt = view.sync.join.attempt.as_ref()?;
        Some(attempt.read(cx).step().clone())
    })
}

fn count(host: &MockUiHost, wanted: impl Fn(&SyncAction) -> bool) -> usize {
    host.sync_actions().iter().filter(|a| wanted(a)).count()
}

fn asked(host: &MockUiHost) -> Vec<String> {
    let asked = host.sync_actions().into_iter().filter_map(|a| match a {
        SyncAction::AskToJoin { location } => Some(location),
        _ => None,
    });
    asked.collect()
}

fn polls(host: &MockUiHost) -> usize {
    count(host, |a| matches!(a, SyncAction::JoinRequests))
}

fn stops(host: &MockUiHost) -> usize {
    count(host, |a| matches!(a, SyncAction::StopJoining))
}

fn pass(cx: &mut TestAppContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn guest(code: Option<&str>) -> JoinRequest {
    JoinRequest {
        id: "a".repeat(32),
        name: "Work PC".into(),
        code: code.map(str::to_owned),
        is_approved: false,
    }
}

#[gpui::test]
fn a_named_relay_leads_to_the_number_and_then_to_what_arrives(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    assert!(shown(cx, handle, "sync-join"));
    run(cx, handle, "join");
    assert_eq!(sheet(cx, handle), Some("join"));
    assert!(shown(cx, handle, "sync-join-name"));
    run(cx, handle, "joinGo");
    name(cx, handle, "not a name");
    run(cx, handle, "joinGo");
    assert!(asked(&host).is_empty(), "only a relay's name is asked");

    name(cx, handle, NAME);
    run(cx, handle, "joinGo");
    assert_eq!(asked(&host), [location()]);
    assert_eq!(step(cx, handle), Some(JoinStep::Waiting));
    assert!(shown(cx, handle, "sync-join-waiting"));
    assert!(!shown(cx, handle, "sync-join-name"));

    host.queue_sync_answer(SyncAnswer::Joining(Joining::Code("482913".into())));
    pass(cx, POLL);
    assert_eq!(step(cx, handle), Some(JoinStep::Code("482913".into())));
    assert!(shown(cx, handle, "sync-join-code"));

    host.queue_sync_answer(SyncAnswer::Joining(Joining::Joined));
    pass(cx, POLL);
    assert_eq!(sheet(cx, handle), Some("joined"));
    assert!(shown(cx, handle, "sync-arrivals"));
    let progress = |host: &MockUiHost| count(host, |a| matches!(a, SyncAction::JoinProgress));
    let before = progress(&host);
    pass(cx, POLL * 4);
    assert_eq!(progress(&host), before, "nothing is asked after joining");
    assert_eq!(stops(&host), 0);
}

#[gpui::test]
fn closing_the_sheet_withdraws_the_request(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    run(cx, handle, "join");
    run(cx, handle, "close");
    assert_eq!(stops(&host), 0, "nothing was asked yet");
    run(cx, handle, "join");
    name(cx, handle, NAME);
    run(cx, handle, "joinGo");
    run(cx, handle, "close");
    assert_eq!(sheet(cx, handle), None);
    assert_eq!(stops(&host), 1);
    let actions = host.sync_actions().len();
    pass(cx, POLL * 4);
    assert_eq!(host.sync_actions().len(), actions);
}

#[gpui::test]
fn closing_the_window_withdraws_the_request(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    run(cx, handle, "join");
    name(cx, handle, NAME);
    run(cx, handle, "joinGo");
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.remove_window())
            .unwrap()
    });
    cx.run_until_parked();
    assert_eq!(stops(&host), 1);
}

#[gpui::test]
fn a_refused_request_says_why_and_can_be_made_again(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    run(cx, handle, "join");
    name(cx, handle, NAME);
    host.queue_sync_answer(SyncAnswer::Failed(
        "There’s no relay with this name.".into(),
    ));
    run(cx, handle, "joinGo");
    assert!(shown(cx, handle, "sync-join-error"));
    assert!(shown(cx, handle, "sync-join-name"), "the name can be fixed");
    name(cx, handle, "other");
    assert!(!shown(cx, handle, "sync-join-error"));
    run(cx, handle, "joinGo");
    assert_eq!(asked(&host).len(), 2);
    host.queue_sync_answer(SyncAnswer::Joining(Joining::Over("Too late.".into())));
    pass(cx, POLL);
    assert_eq!(step(cx, handle), Some(JoinStep::Over("Too late.".into())));
    let polled = host.sync_actions().len();
    pass(cx, POLL * 4);
    assert_eq!(host.sync_actions().len(), polled);
}

#[gpui::test]
fn the_recovery_phrase_works_from_every_point(cx: &mut TestAppContext) {
    for waits in [false, true] {
        let (host, handle) = off(cx);
        run(cx, handle, "join");
        run(cx, handle, "joinPhrase");
        assert_eq!(sheet(cx, handle), Some("join"), "it needs the name first");
        name(cx, handle, NAME);
        if waits {
            run(cx, handle, "joinGo");
        }
        run(cx, handle, "joinPhrase");
        assert_eq!(sheet(cx, handle), Some("phrase"));
        assert_eq!(stops(&host), usize::from(waits));
        let input = handle
            .read_view(cx, |view, _| view.sync.phrase_input.clone())
            .unwrap();
        let words = vec!["abandon"; 24].join(" ");
        cx.update(|cx| input.update(cx, |input, cx| input.set_text(&words, false, cx)));
        run(cx, handle, "phraseConnect");
        assert_eq!(
            count(&host, |a| matches!(
                a,
                SyncAction::EnterPhrase { folder, .. } if *folder == location()
            )),
            1
        );
        assert_eq!(sheet(cx, handle), Some("joined"));
    }
}

#[gpui::test]
fn requests_are_looked_for_only_while_the_sheet_is_open(cx: &mut TestAppContext) {
    let (host, handle) = hosting(cx);
    pass(cx, POLL * 4);
    assert_eq!(polls(&host), 0);
    run(cx, handle, "connect");
    for part in ["sync-guests", "sync-relay-name", "sync-code"] {
        assert!(shown(cx, handle, part), "{part}");
    }
    assert_eq!(polls(&host), 1);
    pass(cx, POLL);
    assert_eq!(polls(&host), 2);
    run(cx, handle, "close");
    pass(cx, POLL * 4);
    assert_eq!(polls(&host), 2);

    host.set_sync_status(on(SyncState::Updated));
    cx.run_until_parked();
    run(cx, handle, "connect");
    pass(cx, POLL * 4);
    assert_eq!(polls(&host), 2, "a folder has no requests");
    assert!(!shown(cx, handle, "sync-guests"));
}

#[gpui::test]
fn a_request_is_answered_only_once_its_number_shows(cx: &mut TestAppContext) {
    let id = guest(None).id;
    let approve = format!("approve:{id}");
    let answers = |host: &MockUiHost| {
        let given = host.sync_actions().into_iter().filter_map(|a| match a {
            SyncAction::AnswerJoin { approve, .. } => Some(approve),
            _ => None,
        });
        given.collect::<Vec<_>>()
    };
    let (host, handle) = hosting(cx);
    host.queue_sync_answer(SyncAnswer::Requests(vec![guest(None)]));
    run(cx, handle, "connect");
    assert!(!shown(cx, handle, "sync-guest-code"));
    run(cx, handle, &approve);
    assert!(answers(&host).is_empty(), "no number, nothing to approve");

    host.queue_sync_answer(SyncAnswer::Requests(vec![guest(Some("482913"))]));
    pass(cx, POLL);
    assert!(shown(cx, handle, "sync-guest-code"));
    host.queue_sync_answer(SyncAnswer::Flag(false));
    run(cx, handle, &approve);
    assert_eq!(answers(&host), [true]);
    assert!(shown(cx, handle, "sync-guest-problem"));
    assert!(
        shown(cx, handle, "sync-guest-code"),
        "it can be tried again"
    );
    run(cx, handle, &approve);
    assert_eq!(answers(&host), [true, true]);
    assert!(!shown(cx, handle, "sync-guest-problem"));
    assert!(!shown(cx, handle, "sync-guest-code"));
    run(cx, handle, &approve);
    assert_eq!(answers(&host).len(), 2, "an approved device is done");
}

#[gpui::test]
fn a_declined_request_goes_away(cx: &mut TestAppContext) {
    let (host, handle) = hosting(cx);
    host.queue_sync_answer(SyncAnswer::Requests(vec![guest(Some("482913"))]));
    run(cx, handle, "connect");
    run(cx, handle, &format!("decline:{}", guest(None).id));
    assert!(!shown(cx, handle, "sync-guest-code"));
    assert_eq!(
        count(&host, |a| matches!(
            a,
            SyncAction::AnswerJoin { approve: false, .. }
        )),
        1
    );
}

#[gpui::test]
fn an_invite_code_hides_itself(cx: &mut TestAppContext) {
    let (host, handle) = hosting(cx);
    let has_code = |cx: &mut TestAppContext| {
        handle.read_view(cx, |view, _| {
            matches!(
                view.sync.sheet,
                Some(SyncSheet::Connect { qr: Some(_), .. })
            )
        })
    };
    let code = || {
        let image = Image::from_bytes(ImageFormat::Png, vec![0]);
        SyncAnswer::Image(Some(Arc::new(image)))
    };
    run(cx, handle, "connect");
    host.queue_sync_answer(SyncAnswer::Failed("The code couldn’t be made.".into()));
    run(cx, handle, "showCode");
    let feedback = handle.read_view(cx, |view, _| match &view.sync.sheet {
        Some(SyncSheet::Connect { feedback, .. }) => format!("{feedback:?}"),
        _ => String::new(),
    });
    assert!(
        feedback.contains("The code couldn’t be made."),
        "{feedback}"
    );
    assert!(shown(cx, handle, "sync-connect-failed"));

    host.queue_sync_answer(code());
    run(cx, handle, "showCode");
    assert!(has_code(cx));
    let words = vec!["abandon".to_owned(); 24];
    host.queue_sync_answer(SyncAnswer::Words(Some(words)));
    run(cx, handle, "toggleWords");
    assert!(shown(cx, handle, "sync-words"));
    assert!(!shown(cx, handle, "sync-code"), "both don't fit the window");
    run(cx, handle, "toggleWords");
    assert!(shown(cx, handle, "sync-code"));
    pass(cx, INVITE_LIFE - Duration::from_secs(1));
    assert!(has_code(cx));
    pass(cx, Duration::from_secs(1));
    assert!(!has_code(cx));
    assert!(shown(cx, handle, "sync-show-code"));
}

#[gpui::test]
fn arrivals_count_only_what_is_known(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    host.open_window(
        ardia_state::windows::WindowKind::Main,
        Some("https://a.dev"),
    );
    let state = host.store().snapshot();
    let profile = state.last_active_profile();
    assert!(
        state
            .profile(profile.as_str())
            .is_some_and(|p| { ProfileColor::ALL.contains(&p.color.preset()) })
    );
    let mut status = relayed();
    for (key, on) in [
        ("pinned", true),
        ("bookmarks", true),
        ("extensions", false),
        ("settings", true),
    ] {
        status.data_types.insert(key.into(), on);
    }
    status.profiles = vec![
        SyncedProfile {
            profile_id: profile,
            enabled: true,
        },
        SyncedProfile {
            profile_id: ardia_state::ProfileId::new("gone"),
            enabled: true,
        },
    ];
    let found = arrivals(host.as_ref(), &status);
    let of = |key: &str| found.iter().find(|a| a.key == key).cloned();
    assert_eq!(of("profiles").unwrap().count, Some(1));
    assert_eq!(of("pinned").unwrap().count, Some(0));
    assert_eq!(
        of("extensions"),
        None,
        "a kind that doesn't sync isn't listed"
    );
    let settings = Arrival {
        key: "settings",
        label: "Settings",
        count: None,
    };
    assert_eq!(of("settings"), Some(settings));
    assert!(!is_arriving(&status));
    status.engine.first_sync = true;
    assert!(is_arriving(&status));
    cx.run_until_parked();
}
