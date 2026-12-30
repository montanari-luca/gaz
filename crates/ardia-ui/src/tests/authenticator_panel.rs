use std::sync::Arc;

use ardia_state::windows::Popover;
use gpui::TestAppContext;

use super::support::{Browser, id_selector, popover, send_and_park as send};
use crate::authenticator::{
    AUTHENTICATOR_POPOVER, AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem,
    AuthenticatorView, DeviceUnlock, DeviceUnlockState, Entry, Found, Phase, Preview, Secret,
};
use crate::msg::Msg;

pub fn entry(id: &str, title: &str, site: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        title: title.to_owned(),
        issuer: title.to_owned(),
        name: "ada".to_owned(),
        sites: vec![site.to_owned()],
    }
}

pub fn shown(phase: Phase, count: usize) -> AuthenticatorView {
    let entries = (0..count)
        .map(|at| {
            entry(
                &format!("e{at}"),
                &format!("Service {at}"),
                &format!("s{at}.example"),
            )
        })
        .collect();
    AuthenticatorView {
        phase,
        entries: Arc::new(if phase == Phase::Open {
            entries
        } else {
            Vec::new()
        }),
        ..AuthenticatorView::default()
    }
}

fn with_touch_id(state: DeviceUnlockState) -> AuthenticatorView {
    AuthenticatorView {
        device: Some(DeviceUnlock {
            name: "Touch ID",
            state,
        }),
        ..shown(Phase::Locked, 0)
    }
}

fn panel() -> Popover {
    Popover::Custom(AUTHENTICATOR_POPOVER.to_owned())
}

fn open(cx: &mut TestAppContext, view: AuthenticatorView) -> Browser {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    browser.host.set_authenticator(view);
    send(&browser, cx, Msg::TogglePopover(panel()));
    browser.redraw(cx);
    browser
}

fn unlocks(browser: &Browser) -> Vec<AuthenticatorCall> {
    browser.host.authenticator_calls()
}

#[gpui::test]
fn the_site_panel_has_a_row_that_opens_the_authenticator(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    browser.host.set_authenticator(shown(Phase::Open, 2));
    send(&browser, cx, Msg::TogglePopover(Popover::SiteControls));
    browser.redraw(cx);
    browser.click(cx, "site-authenticator");
    browser.redraw(cx);
    assert_eq!(popover(&browser), Some(panel()));
    assert!(browser.bounds(cx, "authenticator-codes").is_some());
}

#[gpui::test]
fn without_an_authenticator_the_site_panel_has_no_row(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    send(&browser, cx, Msg::TogglePopover(Popover::SiteControls));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "site-copy").is_some());
    assert!(browser.bounds(cx, "site-authenticator").is_none());
}

#[gpui::test]
fn a_password_opens_a_locked_panel_and_a_wrong_one_says_so(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Locked, 0));
    assert!(browser.bounds(cx, "authenticator-codes").is_none());
    browser
        .host
        .queue_authenticator(Err(AuthenticatorProblem::WrongPassword));
    browser.typed(cx, "not this one");
    browser.keys(cx, "enter");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-problem").is_some());
    assert_eq!(
        unlocks(&browser),
        [AuthenticatorCall::Unlock {
            password: Secret::new("not this one")
        }]
    );
    browser.click(cx, "authenticator-unlock");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-codes").is_some());
}

#[gpui::test]
fn touch_id_is_asked_once_and_the_panel_stays_while_it_asks(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    browser
        .host
        .set_authenticator(with_touch_id(DeviceUnlockState::On));
    browser.host.hold_authenticator_answers();
    send(&browser, cx, Msg::TogglePopover(panel()));
    browser.redraw(cx);
    assert_eq!(unlocks(&browser), [AuthenticatorCall::UnlockWithDevice]);

    browser.visual(cx).deactivate_window();
    cx.run_until_parked();
    browser.redraw(cx);
    assert_eq!(popover(&browser), Some(panel()));

    browser
        .host
        .release_authenticator_answers(Err(AuthenticatorProblem::Cancelled));
    cx.run_until_parked();
    browser.redraw(cx);
    assert_eq!(unlocks(&browser).len(), 1);
    assert!(browser.bounds(cx, "authenticator-problem").is_none());
    assert!(browser.bounds(cx, "authenticator-device").is_some());
}

#[gpui::test]
fn touch_id_that_is_off_is_never_asked(cx: &mut TestAppContext) {
    for state in [
        DeviceUnlockState::Off,
        DeviceUnlockState::NotNow,
        DeviceUnlockState::Changed,
    ] {
        let browser = open(cx, with_touch_id(state));
        assert!(unlocks(&browser).is_empty(), "{state:?}");
        assert!(browser.bounds(cx, "authenticator-device").is_none());
    }
}

#[gpui::test]
fn a_click_copies_the_code_and_this_sites_code_comes_first(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    browser.host.set_authenticator(shown(Phase::Open, 3));
    browser.host.set_authenticator_here(&["e2"]);
    send(&browser, cx, Msg::TogglePopover(panel()));
    browser.redraw(cx);
    let top = |cx: &mut TestAppContext, id: &str| {
        browser
            .drawn(cx, id_selector("authenticator-code", id))
            .top()
    };
    assert!(top(cx, "e2") < top(cx, "e0"));
    assert!(top(cx, "e0") < top(cx, "e1"));
    browser.click(cx, "authenticator-code:e0");
    assert_eq!(browser.host.authenticator_copies(), ["e0"]);
}

#[gpui::test]
fn typing_searches_and_enter_copies_the_first_match(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Open, 8));
    browser.typed(cx, "service 6");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-code:e6").is_some());
    assert!(browser.bounds(cx, "authenticator-code:e1").is_none());
    browser.keys(cx, "enter");
    assert_eq!(browser.host.authenticator_copies(), ["e6"]);
}

#[gpui::test]
fn locking_takes_the_codes_off_the_screen(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Open, 2));
    assert!(browser.bounds(cx, "authenticator-code:e0").is_some());
    browser.click(cx, "authenticator-lock");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-code:e0").is_none());
    assert!(browser.bounds(cx, "authenticator-unlock").is_some());
}

#[gpui::test]
fn a_code_found_on_the_page_is_shown_before_it_is_added(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Open, 1));
    browser.click(cx, "authenticator-add");
    browser.redraw(cx);
    let found = |title: &str, already| Found {
        title: title.to_owned(),
        name: "ada".to_owned(),
        already,
    };
    browser
        .host
        .queue_authenticator(Ok(AuthenticatorAnswer::Preview(Preview {
            found: vec![found("GitHub", true), found("Vercel", false)],
            ..Preview::default()
        })));
    browser.click(cx, "authenticator-read-page");
    browser.redraw(cx);
    assert_eq!(unlocks(&browser).len(), 1);
    browser.click(cx, "authenticator-add-found");
    browser.redraw(cx);
    assert_eq!(
        unlocks(&browser).last(),
        Some(&AuthenticatorCall::Import {
            chosen: vec![1],
            trash_file: false
        })
    );
    assert!(browser.bounds(cx, "authenticator-codes").is_some());
}

#[gpui::test]
fn closing_the_panel_forgets_what_was_typed_and_drops_late_answers(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Locked, 0));
    browser.host.hold_authenticator_answers();
    browser.typed(cx, "half a password");
    browser.keys(cx, "enter");
    send(&browser, cx, Msg::TogglePopover(panel()));
    browser.redraw(cx);
    assert_eq!(popover(&browser), None);
    browser
        .host
        .release_authenticator_answers(Err(AuthenticatorProblem::WrongPassword));
    cx.run_until_parked();
    send(&browser, cx, Msg::TogglePopover(panel()));
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-problem").is_none());
    browser.keys(cx, "enter");
    assert_eq!(unlocks(&browser).len(), 1);
}

#[gpui::test]
fn escape_leaves_adding_first_and_then_closes_the_panel(cx: &mut TestAppContext) {
    let browser = open(cx, shown(Phase::Open, 1));
    browser.click(cx, "authenticator-add");
    browser.redraw(cx);
    browser.keys(cx, "escape");
    browser.redraw(cx);
    assert_eq!(popover(&browser), Some(panel()));
    assert!(browser.bounds(cx, "authenticator-codes").is_some());
    browser.keys(cx, "escape");
    browser.redraw(cx);
    assert_eq!(popover(&browser), None);
}

#[gpui::test]
fn the_commands_open_and_lock_it(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    browser.new_tab(cx, "https://github.example/login");
    browser.host.set_authenticator(shown(Phase::Open, 1));
    browser.run(cx, "openAuthenticator");
    browser.redraw(cx);
    assert_eq!(popover(&browser), Some(panel()));
    browser.run(cx, "lockAuthenticator");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-unlock").is_some());
}
