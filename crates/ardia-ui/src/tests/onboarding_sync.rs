use std::sync::Arc;
use std::time::Duration;

use ardia_state::windows::WindowKind;
use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};

use crate::host_data::{HostTopics, SyncStatus, SyncedProfile};
use crate::mock::MockUiHost;
use crate::onboarding::flow::{QuestionId, SetupMode, Source, SyncOffer};
use crate::onboarding::sync_step::{Phase, Pick};
use crate::onboarding::{OnboardingRecord, OnboardingWindowView, Step};
use crate::sidebar::motion_clock;
use crate::sync_api::{Joining, SyncAction, SyncAnswer, SyncState, relay_location};
use crate::sync_join::POLL;
use crate::{UiHost, bind_global_keybindings, open_onboarding_window};

type Setup = WindowHandle<OnboardingWindowView>;

fn location() -> String {
    relay_location("gaz-relay.someone.workers.dev")
}

fn off() -> SyncStatus {
    SyncStatus {
        loaded: true,
        ..SyncStatus::default()
    }
}

fn record(step: Step) -> OnboardingRecord {
    OnboardingRecord {
        mode: SetupMode::Quick,
        completed: false,
        step: Some(step.key().into()),
        source: Some(Source::Arc.key().into()),
        preset: Some(Source::Arc.key().into()),
    }
}

fn open_with(
    cx: &mut TestAppContext,
    status: SyncStatus,
    record: OnboardingRecord,
) -> (Arc<MockUiHost>, Setup) {
    motion_clock::step_by_hand();
    cx.update(bind_global_keybindings);
    let host = MockUiHost::fresh();
    host.open_window(WindowKind::Main, Some("https://a.dev"));
    host.save_onboarding(record);
    host.set_sync_status(status);
    let shared: Arc<dyn UiHost> = host.clone();
    let handle = cx
        .update(|cx| open_onboarding_window(shared, cx))
        .unwrap()
        .downcast()
        .unwrap();
    cx.run_until_parked();
    (host, handle)
}

fn at_sync(cx: &mut TestAppContext) -> (Arc<MockUiHost>, Setup) {
    let (host, handle) = open_with(cx, off(), record(Step::Sync));
    assert_eq!(question(cx, handle), Some(QuestionId::Sync));
    (host, handle)
}

fn read<R>(
    cx: &mut TestAppContext,
    handle: Setup,
    read: impl FnOnce(&OnboardingWindowView) -> R,
) -> R {
    handle.read_with(cx, |view, _| read(view)).unwrap()
}

fn question(cx: &mut TestAppContext, handle: Setup) -> Option<QuestionId> {
    read(cx, handle, OnboardingWindowView::current)
}

fn phase(cx: &mut TestAppContext, handle: Setup) -> Phase {
    read(cx, handle, |view| view.sync_step.phase.clone())
}

fn has(cx: &mut TestAppContext, handle: Setup, selector: &'static str) -> bool {
    settled(cx, handle).debug_bounds(selector).is_some()
}

fn settled(cx: &mut TestAppContext, handle: Setup) -> VisualTestContext {
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    for _ in 0..4 {
        motion_clock::advance(Duration::from_secs(2));
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
    visual
}

fn click(cx: &mut TestAppContext, handle: Setup, selector: &'static str) {
    let mut visual = settled(cx, handle);
    let at = visual
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector}"))
        .center();
    visual.simulate_click(at, Modifiers::none());
    visual.run_until_parked();
}

fn write(cx: &mut TestAppContext, handle: Setup, text: &str) {
    let input = read(cx, handle, |view| view.sync_step.input.clone()).unwrap();
    cx.update(|cx| input.update(cx, |input, cx| input.insert_pasted(text, cx)));
    cx.run_until_parked();
}

fn pass(cx: &mut TestAppContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

fn did(host: &MockUiHost, wanted: impl Fn(&SyncAction) -> bool) -> usize {
    host.sync_actions().iter().filter(|a| wanted(a)).count()
}

#[gpui::test]
fn the_step_shows_only_while_sync_can_be_turned_on(cx: &mut TestAppContext) {
    let mut unavailable = off();
    unavailable.engine.state = SyncState::Unavailable;
    let mut enabled = off();
    enabled.enabled = true;
    for status in [SyncStatus::default(), unavailable, enabled] {
        let (host, handle) = open_with(cx, status, record(Step::Source));
        let offer = read(cx, handle, |view| view.context().sync);
        assert_eq!(offer, SyncOffer::Hidden);
        host.set_sync_status(off());
        cx.run_until_parked();
        let offer = read(cx, handle, |view| view.context().sync);
        assert_eq!(offer, SyncOffer::Offered);
    }
    let done = OnboardingRecord {
        completed: true,
        ..record(Step::Outro)
    };
    let (_, handle) = open_with(cx, off(), done);
    let offer = read(cx, handle, |view| view.context().sync);
    assert_eq!(offer, SyncOffer::Hidden, "only the first setup offers it");
}

#[gpui::test]
fn skipping_asks_nothing_and_goes_on(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    for part in ["onboarding-sync-set-up", "onboarding-sync-connect"] {
        assert!(has(cx, handle, part), "{part}");
    }
    click(cx, handle, "onboarding-next");
    assert_eq!(phase(cx, handle), Phase::Offer, "nothing is picked yet");
    click(cx, handle, "onboarding-sync-connect");
    click(cx, handle, "onboarding-skip");
    assert_eq!(question(cx, handle), Some(QuestionId::Color));
    assert_eq!(host.sync_actions().len(), 0);
    assert_eq!(read(cx, handle, |view| view.sync_step.pick), None);
}

#[gpui::test]
fn setting_up_ends_on_the_recovery_kit(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    click(cx, handle, "onboarding-sync-set-up");
    assert_eq!(
        read(cx, handle, |view| view.sync_step.pick),
        Some(Pick::SetUp)
    );
    click(cx, handle, "onboarding-next");
    assert_eq!(phase(cx, handle), Phase::SetUp);
    click(cx, handle, "onboarding-sync-by-token");
    click(cx, handle, "onboarding-sync-page");
    assert_eq!(
        did(&host, |a| matches!(a, SyncAction::OpenRelayTokenPage)),
        1
    );
    let setups = |host: &MockUiHost| did(host, |a| matches!(a, SyncAction::SetUpRelay { .. }));
    click(cx, handle, "onboarding-next");
    assert_eq!(setups(&host), 0, "nothing starts without a token");
    write(cx, handle, "a-token");
    host.queue_sync_answer(SyncAnswer::Failed("Cloudflare can’t be reached.".into()));
    click(cx, handle, "onboarding-next");
    assert!(has(cx, handle, "onboarding-sync-problem"));
    click(cx, handle, "onboarding-next");
    assert_eq!(setups(&host), 2);
    assert_eq!(phase(cx, handle), Phase::On);
    assert!(read(cx, handle, |view| view.sync_step.input.is_none()));
    let mut on = off();
    on.enabled = true;
    host.set_sync_status(on);
    cx.run_until_parked();
    host.queue_sync_answer(SyncAnswer::Path(Some("/Users/me/Kit.pdf".into())));
    click(cx, handle, "onboarding-sync-kit");
    assert_eq!(
        read(cx, handle, |view| view.sync_step.saved.clone()),
        Some("/Users/me/Kit.pdf".into())
    );
    click(cx, handle, "onboarding-next");
    assert_eq!(question(cx, handle), Some(QuestionId::Color));
}

#[gpui::test]
fn logging_in_sets_up_without_a_token(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    click(cx, handle, "onboarding-sync-set-up");
    click(cx, handle, "onboarding-next");
    assert!(!has(cx, handle, "onboarding-sync-page"));
    host.queue_sync_answer(SyncAnswer::Failed("Cloudflare didn’t finish.".into()));
    click(cx, handle, "onboarding-next");
    assert!(has(cx, handle, "onboarding-sync-problem"));
    assert!(has(cx, handle, "onboarding-sync-by-token"));
    click(cx, handle, "onboarding-next");
    let logins = did(&host, |a| {
        matches!(a, SyncAction::SetUpRelay { token: None, .. })
    });
    assert_eq!(logins, 2);
    assert_eq!(phase(cx, handle), Phase::On);
}

#[gpui::test]
fn connecting_keeps_what_the_other_device_has(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    click(cx, handle, "onboarding-sync-connect");
    click(cx, handle, "onboarding-next");
    write(cx, handle, "someone");
    click(cx, handle, "onboarding-next");
    assert_eq!(
        did(
            &host,
            |a| matches!(a, SyncAction::AskToJoin { location: to } if *to == location())
        ),
        1
    );
    assert!(has(cx, handle, "sync-join-waiting"));
    host.queue_sync_answer(SyncAnswer::Joining(Joining::Code("482913".into())));
    pass(cx, POLL);
    assert!(has(cx, handle, "sync-join-code"));

    let profile = host.store().snapshot().last_active_profile();
    let mut joined = off();
    joined.enabled = true;
    joined.engine.first_sync = true;
    joined.profiles = vec![SyncedProfile {
        profile_id: profile,
        enabled: true,
    }];
    host.set_sync_status(joined);
    host.queue_sync_answer(SyncAnswer::Joining(Joining::Joined));
    pass(cx, POLL);
    assert_eq!(phase(cx, handle), Phase::Here);
    assert!(has(cx, handle, "sync-arrivals"));
    let (left, prefills) = read(cx, handle, |view| {
        let sections = view.flow.sections(&view.context());
        let left: Vec<QuestionId> = sections.into_iter().map(|(_, _, id)| id).collect();
        (left, view.flow.prefill_preset)
    });
    assert_eq!(
        left,
        [
            QuestionId::Source,
            QuestionId::Sync,
            QuestionId::Default,
            QuestionId::Outro
        ]
    );
    assert!(!prefills, "a preset would replace the synced settings");
    click(cx, handle, "onboarding-back");
    assert_eq!(question(cx, handle), Some(QuestionId::Sync));
    click(cx, handle, "onboarding-next");
    assert_eq!(question(cx, handle), Some(QuestionId::Default));
    assert_eq!(did(&host, |a| matches!(a, SyncAction::StopJoining)), 0);
}

#[gpui::test]
fn going_back_or_leaving_withdraws_the_request(cx: &mut TestAppContext) {
    for leave in ["onboarding-back", "onboarding-skip", ""] {
        let (host, handle) = at_sync(cx);
        click(cx, handle, "onboarding-sync-connect");
        click(cx, handle, "onboarding-next");
        write(cx, handle, "someone");
        click(cx, handle, "onboarding-next");
        if leave.is_empty() {
            handle
                .update(cx, |_, window, _| window.remove_window())
                .unwrap();
        } else {
            click(cx, handle, leave);
            assert_eq!(phase(cx, handle), Phase::Offer);
        }
        cx.run_until_parked();
        assert_eq!(
            did(&host, |a| matches!(a, SyncAction::StopJoining)),
            1,
            "{leave}"
        );
        let asked = host.sync_actions().len();
        pass(cx, POLL * 4);
        assert_eq!(host.sync_actions().len(), asked);
    }
}

#[gpui::test]
fn the_recovery_phrase_is_the_fallback(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    click(cx, handle, "onboarding-sync-connect");
    click(cx, handle, "onboarding-next");
    assert!(!has(cx, handle, "onboarding-sync-phrase"));
    write(cx, handle, "someone");
    click(cx, handle, "onboarding-sync-phrase");
    click(cx, handle, "onboarding-next");
    let phrases = |host: &MockUiHost| did(host, |a| matches!(a, SyncAction::EnterPhrase { .. }));
    assert_eq!(phrases(&host), 0);
    write(cx, handle, &vec!["abandon"; 24].join(" "));
    host.queue_sync_answer(SyncAnswer::Phrase(Err(
        crate::sync_api::PhraseProblem::Checksum,
    )));
    click(cx, handle, "onboarding-next");
    assert!(has(cx, handle, "onboarding-sync-problem"));
    click(cx, handle, "onboarding-next");
    assert_eq!(phrases(&host), 2);
    assert_eq!(phase(cx, handle), Phase::Here);
}

#[gpui::test]
fn a_relay_that_is_already_there_is_joined(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    click(cx, handle, "onboarding-sync-set-up");
    click(cx, handle, "onboarding-next");
    host.queue_sync_answer(SyncAnswer::RelayFound(location()));
    click(cx, handle, "onboarding-next");
    assert_eq!(phase(cx, handle), Phase::Found(location()));
    click(cx, handle, "onboarding-next");
    assert_eq!(phase(cx, handle), Phase::Connect { typed: false });
    for wanted in [
        |a: &SyncAction| matches!(a, SyncAction::ForgetRelayLogin),
        |a: &SyncAction| matches!(a, SyncAction::AskToJoin { .. }),
    ] {
        assert_eq!(did(&host, wanted), 1);
    }
}

#[gpui::test]
fn nothing_leaves_the_step_while_it_is_connecting(cx: &mut TestAppContext) {
    let (host, handle) = at_sync(cx);
    let waits = Phase::Phrase {
        location: location(),
        busy: true,
    };
    for busy in [Phase::SettingUp, waits] {
        handle
            .update(cx, |view, _, cx| {
                view.sync_step.phase = busy.clone();
                cx.notify();
            })
            .unwrap();
        assert!(!has(cx, handle, "onboarding-skip"));
        handle
            .update(cx, |view, window, cx| {
                view.back(window, cx);
                view.key_forward(window, cx);
                view.forward(window, cx);
            })
            .unwrap();
        assert_eq!(question(cx, handle), Some(QuestionId::Sync));
        assert_eq!(phase(cx, handle), busy);
    }
    assert_eq!(host.sync_actions().len(), 0);
}

#[gpui::test]
fn a_setup_resumed_while_joining_asks_nothing_that_syncs(cx: &mut TestAppContext) {
    let mut joining = off();
    joining.enabled = true;
    joining.joining = true;
    let custom = |step| OnboardingRecord {
        mode: SetupMode::Custom,
        ..record(step)
    };
    for (step, wanted) in [
        (Step::Sync, QuestionId::Sync),
        (Step::Look, QuestionId::Default),
    ] {
        let (host, handle) = open_with(cx, joining.clone(), custom(step));
        assert_eq!(question(cx, handle), Some(wanted));
        let asked = read(cx, handle, |view| view.flow.sections(&view.context()));
        assert!(asked.iter().all(|(_, _, id)| *id != QuestionId::Links));
        assert_eq!(phase(cx, handle), Phase::Here);
        host.set_sync_status(SyncStatus {
            joining: false,
            ..joining.clone()
        });
        cx.run_until_parked();
        assert_eq!(question(cx, handle), Some(wanted));
    }
    let (host, handle) = open_with(cx, off(), custom(Step::Look));
    assert_eq!(question(cx, handle), Some(QuestionId::Appearance));
    host.set_sync_status(joining);
    cx.run_until_parked();
    assert_eq!(question(cx, handle), Some(QuestionId::Default));
}

#[gpui::test]
fn a_setup_resumed_with_sync_on_keeps_the_synced_settings(cx: &mut TestAppContext) {
    let mut on = off();
    on.enabled = true;
    let (host, handle) = open_with(cx, on, record(Step::Sync));
    assert_eq!(question(cx, handle), Some(QuestionId::Color));
    assert!(!read(cx, handle, |view| view.flow.prefill_preset));
    host.host_signal().unwrap().emit(HostTopics::SYNC);
    cx.run_until_parked();
    assert_eq!(question(cx, handle), Some(QuestionId::Color));
}
