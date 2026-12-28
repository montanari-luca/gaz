use gpui::TestAppContext;

use crate::host::{OnboardingSystem, OnboardingSystemChoice};
use crate::mock::{HostCall, MockUiHost};
use crate::onboarding::OnboardingWindowView;

fn asked(host: &MockUiHost) -> Vec<(bool, Option<bool>)> {
    host.take_calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::OnboardingSystem(OnboardingSystemChoice {
                set_default, pdfs, ..
            }) => Some((set_default, pdfs)),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn pdfs_follow_the_browser_choice_until_picked_on_their_own(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let opened = host.clone();
    let handle = cx.add_window(|window, cx| OnboardingWindowView::open(opened, true, window, cx));
    cx.run_until_parked();
    let yes = Some(true);
    for (browser, picked, trial, expected) in [
        (None, None, None, (true, yes)),
        (Some(false), None, None, (false, None)),
        (Some(false), None, yes, (false, None)),
        (Some(false), yes, None, (false, yes)),
        (yes, Some(false), None, (true, None)),
        (None, Some(false), None, (true, None)),
    ] {
        handle
            .update(cx, |view, _, _| {
                view.probed_system = Some(OnboardingSystem {
                    pdfs: Some(false),
                    ..OnboardingSystem::default()
                });
                view.flow.redo = true;
                view.flow.extras.set_default = browser;
                view.flow.extras.pdfs = picked;
                view.flow.extras.trial = trial;
                view.apply_system();
            })
            .unwrap();
        assert_eq!(asked(&host), [expected], "{browser:?} {picked:?} {trial:?}");
    }
}

#[gpui::test]
fn a_trial_leaves_pdfs_with_the_app_that_has_them(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let opened = host.clone();
    let handle = cx.add_window(|window, cx| OnboardingWindowView::open(opened, false, window, cx));
    cx.run_until_parked();
    handle
        .update(cx, |view, _, _| {
            view.probed_system = Some(OnboardingSystem {
                pdfs: Some(false),
                ..OnboardingSystem::default()
            });
            view.flow.redo = false;
            view.flow.extras.set_default = Some(false);
            view.flow.extras.trial = Some(true);
            view.apply_system();
        })
        .unwrap();
    assert_eq!(asked(&host), [(true, None)]);
}

#[gpui::test]
fn pdfs_are_never_taken_when_the_checkbox_was_not_offered(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let opened = host.clone();
    let handle = cx.add_window(|window, cx| OnboardingWindowView::open(opened, true, window, cx));
    cx.run_until_parked();
    for probed in [
        None,
        Some(OnboardingSystem::default()),
        Some(OnboardingSystem {
            pdfs: Some(true),
            ..OnboardingSystem::default()
        }),
    ] {
        handle
            .update(cx, |view, _, _| {
                view.probed_system = probed;
                view.flow.extras.pdfs = Some(true);
                view.apply_system();
            })
            .unwrap();
        assert_eq!(asked(&host), [(true, None)], "{probed:?}");
    }
}
