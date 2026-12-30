use std::sync::Arc;

use gpui::{TestAppContext, WindowHandle};

use super::support::OpenWindow;
use super::sync_sheets::{folder, on, open, run, sheet, shown};
use crate::mock::MockUiHost;
use crate::settings::SettingsWindowView;
use crate::settings::sync_sheets::SyncSheet;
use crate::settings::sync_sheets::relay::RelayStep;
use crate::sync_api::{FolderInfo, Joining, SyncAction, SyncAnswer, SyncState, relay_location};
use crate::sync_join::POLL;

const ADDRESS: &str = "gaz-relay.someone.workers.dev";

type Settings = WindowHandle<SettingsWindowView>;

fn off(cx: &mut TestAppContext) -> (Arc<MockUiHost>, Settings) {
    let host = MockUiHost::fresh();
    host.queue_sync_answer(SyncAnswer::Folder(Some(folder())));
    let handle = open(cx, &host);
    (host, handle)
}

fn by_token(cx: &mut TestAppContext, handle: Settings) {
    run(cx, handle, "relay");
    run(cx, handle, "relayByToken");
}

fn paste(cx: &mut TestAppContext, handle: Settings, token: &str) {
    let input = handle
        .read_view(cx, |view, _| view.sync.relay.token.clone())
        .unwrap();
    cx.update(|cx| {
        input.update(cx, |input, cx| {
            input.set_text("", false, cx);
            input.insert_pasted(token, cx);
        })
    });
    cx.run_until_parked();
}

fn typed(cx: &mut TestAppContext, handle: Settings) -> String {
    let input = handle
        .read_view(cx, |view, _| view.sync.relay.token.clone())
        .unwrap();
    cx.update(|cx| input.read(cx).text().to_owned())
}

fn setups(host: &MockUiHost) -> Vec<(Option<String>, bool)> {
    let setups = host.sync_actions().into_iter().filter_map(|action| {
        let SyncAction::SetUpRelay { token, start_over } = action else {
            return None;
        };
        Some((token.map(|token| token.0), start_over))
    });
    setups.collect()
}

fn step(cx: &mut TestAppContext, handle: Settings) -> Option<(RelayStep, Option<String>)> {
    handle.read_view(cx, |view, _| match view.sync.sheet.clone() {
        Some(SyncSheet::Relay { step, error }) => Some((step, error)),
        _ => None,
    })
}

#[gpui::test]
fn a_pasted_token_sets_up_the_relay_and_ends_on_the_recovery_kit(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    assert!(shown(cx, handle, "sync-turn-on"));
    assert!(shown(cx, handle, "sync-relay"));
    by_token(cx, handle);
    assert_eq!(sheet(cx, handle), Some("relay"));
    for part in ["sync-relay-steps", "sync-relay-page", "sync-relay-token"] {
        assert!(shown(cx, handle, part), "{part}");
    }
    run(cx, handle, "relayPage");
    assert!(
        host.sync_actions()
            .iter()
            .any(|action| matches!(action, SyncAction::OpenRelayTokenPage))
    );
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host), [], "nothing starts without a token");
    paste(cx, handle, "  a-token \n");
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host), [(Some("a-token".to_owned()), false)]);
    assert_eq!(sheet(cx, handle), Some("recoveryKit"));
    assert!(shown(cx, handle, "sync-kit-warning"));
    assert_eq!(typed(cx, handle), "", "the token isn't kept");
}

#[gpui::test]
fn logging_in_needs_no_token_and_a_token_stays_a_way_out(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    run(cx, handle, "relay");
    assert!(!shown(cx, handle, "sync-relay-steps"));
    host.queue_sync_answer(SyncAnswer::Failed("Cloudflare didn’t finish.".into()));
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host), [(None, false)]);
    assert!(shown(cx, handle, "sync-relay-error"));
    assert!(shown(cx, handle, "sync-relay-by-token"));
    run(cx, handle, "relayByToken");
    assert!(shown(cx, handle, "sync-relay-steps"));
    assert!(!shown(cx, handle, "sync-relay-error"));
    assert!(!shown(cx, handle, "sync-relay-by-token"));
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host).len(), 1, "nothing starts without a token");
    paste(cx, handle, "a-token");
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host)[1], (Some("a-token".to_owned()), false));
    assert_eq!(sheet(cx, handle), Some("recoveryKit"));
    run(cx, handle, "close");
    run(cx, handle, "relay");
    assert!(
        !shown(cx, handle, "sync-relay-steps"),
        "logging in is first again"
    );
}

#[gpui::test]
fn a_failed_setup_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    by_token(cx, handle);
    paste(cx, handle, "a-token");
    host.queue_sync_answer(SyncAnswer::Failed("Cloudflare can’t be reached.".into()));
    run(cx, handle, "relayGo");
    assert!(shown(cx, handle, "sync-relay-error"));
    assert_eq!(typed(cx, handle), "a-token");
    paste(cx, handle, "another-token");
    assert!(!shown(cx, handle, "sync-relay-error"));
    run(cx, handle, "relayGo");
    assert_eq!(setups(&host).len(), 2);
    assert_eq!(sheet(cx, handle), Some("recoveryKit"));
}

#[gpui::test]
fn a_relay_that_is_already_there_can_be_joined(cx: &mut TestAppContext) {
    let (host, handle) = off(cx);
    by_token(cx, handle);
    paste(cx, handle, "a-token");
    let location = relay_location(ADDRESS);
    host.queue_sync_answer(SyncAnswer::RelayFound(location.clone()));
    run(cx, handle, "relayGo");
    assert_eq!(
        step(cx, handle),
        Some((RelayStep::Found(location.clone()), None))
    );
    for part in ["sync-relay-join", "sync-relay-start-over"] {
        assert!(shown(cx, handle, part), "{part}");
    }
    run(cx, handle, "relayJoin");
    assert_eq!(sheet(cx, handle), Some("join"));
    assert!(shown(cx, handle, "sync-join-waiting"));
    assert!(!shown(cx, handle, "sync-join-name"), "the relay is known");
    for wanted in [
        |action: &SyncAction| matches!(action, SyncAction::ForgetRelayLogin),
        |action: &SyncAction| matches!(action, SyncAction::AskToJoin { .. }),
    ] {
        assert!(host.sync_actions().iter().any(wanted));
    }
    host.queue_sync_answer(SyncAnswer::Joining(Joining::Over("Too late.".into())));
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    assert!(shown(cx, handle, "sync-join-error"));
    run(cx, handle, "joinAgain");
    assert!(shown(cx, handle, "sync-join-waiting"));
    run(cx, handle, "joinPhrase");
    assert_eq!(sheet(cx, handle), Some("phrase"));
    let input = handle
        .read_view(cx, |view, _| view.sync.phrase_input.clone())
        .unwrap();
    let words = vec!["abandon"; 24].join(" ");
    cx.update(|cx| input.update(cx, |input, cx| input.set_text(&words, false, cx)));
    run(cx, handle, "phraseConnect");
    assert!(host.sync_actions().iter().any(
        |action| matches!(action, SyncAction::EnterPhrase { folder, .. } if *folder == location)
    ));
}

#[gpui::test]
fn starting_over_asks_first(cx: &mut TestAppContext) {
    for agreed in [false, true] {
        let (host, handle) = off(cx);
        by_token(cx, handle);
        paste(cx, handle, "a-token");
        host.queue_sync_answer(SyncAnswer::RelayFound(relay_location(ADDRESS)));
        run(cx, handle, "relayGo");
        host.set_confirm_answer(agreed);
        run(cx, handle, "relayStartOver");
        let expected: &[bool] = if agreed { &[false, true] } else { &[false] };
        let asked: Vec<_> = setups(&host).iter().map(|(_, over)| *over).collect();
        assert_eq!(asked, expected);
        let ends_on = if agreed { "recoveryKit" } else { "relay" };
        assert_eq!(sheet(cx, handle), Some(ends_on));
    }
}

#[gpui::test]
fn a_folder_sync_can_move_and_a_relay_sync_names_its_place(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    host.set_sync_status(on(SyncState::Updated));
    let handle = open(cx, &host);
    assert!(shown(cx, handle, "sync-relay-move"));
    assert!(!shown(cx, handle, "sync-relay"));
    by_token(cx, handle);
    paste(cx, handle, "a-token");
    host.queue_sync_answer(SyncAnswer::RelayFound(relay_location(ADDRESS)));
    run(cx, handle, "relayGo");
    assert!(shown(cx, handle, "sync-relay-start-over"));
    assert!(!shown(cx, handle, "sync-relay-join"));
    run(cx, handle, "close");
    by_token(cx, handle);
    paste(cx, handle, "a-token");
    run(cx, handle, "relayGo");
    assert_eq!(sheet(cx, handle), None, "a move shows no new recovery kit");

    let mut relayed = on(SyncState::Offline);
    relayed.folder = Some(relay_location(ADDRESS));
    relayed.engine.folder_info = Some(FolderInfo {
        path: relay_location(ADDRESS),
        exists: false,
        ..folder()
    });
    host.set_sync_status(relayed);
    cx.run_until_parked();
    assert!(!shown(cx, handle, "sync-relay-move"));
    assert!(!shown(cx, handle, "sync-recreate"));
    assert!(shown(cx, handle, "sync-connect"));
}
