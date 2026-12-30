use ardia_state::TabId;
use gpui::TestAppContext;

use super::authenticator_panel::{entry, shown};
use super::support::{Browser, popover};
use crate::authenticator::offer::{CodeOffer, OfferedAccount, OfferedCodes};
use crate::authenticator::{
    AuthenticatorAnswer, AuthenticatorCall, AuthenticatorProblem, AuthenticatorView, DeviceUnlock,
    DeviceUnlockState, Phase, problem_text,
};
use crate::site::model::SelectionRect;

const BOX: SelectionRect = SelectionRect {
    x: 120.0,
    y: 160.0,
    width: 240.0,
    height: 40.0,
};

fn offer(codes: OfferedCodes) -> CodeOffer {
    CodeOffer {
        rect: BOX,
        site: "github.example".to_owned(),
        remembers: true,
        codes,
    }
}

fn accounts(count: usize, sure: bool) -> OfferedCodes {
    let account = |at: usize| OfferedAccount {
        entry: entry(
            &format!("e{at}"),
            &format!("Service {at}"),
            "github.example",
        ),
        sure,
    };
    OfferedCodes::Accounts((0..count).map(account).collect())
}

fn asked(cx: &mut TestAppContext, view: AuthenticatorView, offer: CodeOffer) -> (Browser, TabId) {
    let browser = Browser::open(cx);
    let tab = browser.new_tab(cx, "https://github.example/two-factor");
    browser.host.set_authenticator(view);
    browser.host.set_code_offer(Some((tab.clone(), offer)));
    cx.run_until_parked();
    browser.redraw(cx);
    (browser, tab)
}

fn fill(tab: &TabId, id: &str) -> AuthenticatorCall {
    AuthenticatorCall::Fill {
        tab: tab.clone(),
        id: id.to_owned(),
    }
}

fn locked(state: DeviceUnlockState) -> AuthenticatorView {
    AuthenticatorView {
        device: Some(DeviceUnlock {
            name: "Touch ID",
            state,
        }),
        ..shown(Phase::Locked, 0)
    }
}

#[gpui::test]
fn one_click_on_the_account_under_the_box_fills_its_code(cx: &mut TestAppContext) {
    let (browser, tab) = asked(cx, shown(Phase::Open, 1), offer(accounts(1, true)));
    assert!(browser.bounds(cx, "code-offer-note").is_none());
    assert!(browser.bounds(cx, "code-offer-more").is_none());
    browser.click(cx, "code-offer:e0");
    assert_eq!(browser.host.authenticator_calls(), [fill(&tab, "e0")]);
}

#[gpui::test]
fn a_guessed_account_names_the_site_and_more_accounts_open_the_panel(cx: &mut TestAppContext) {
    let (browser, _) = asked(cx, shown(Phase::Open, 5), offer(accounts(5, false)));
    assert!(browser.bounds(cx, "code-offer-note").is_some());
    assert!(browser.bounds(cx, "code-offer:e2").is_some());
    assert!(browser.bounds(cx, "code-offer:e3").is_none());
    browser.click(cx, "code-offer-more");
    browser.redraw(cx);
    assert!(browser.bounds(cx, "authenticator-codes").is_some());
    assert!(browser.host.authenticator_calls().is_empty());
}

#[gpui::test]
fn touch_id_unlocks_and_fills_in_one_click_when_the_account_is_certain(cx: &mut TestAppContext) {
    for (codes, fills) in [
        (accounts(1, true), true),
        (accounts(1, false), false),
        (accounts(2, true), false),
    ] {
        let view = locked(DeviceUnlockState::On);
        let (browser, tab) = asked(cx, view, offer(OfferedCodes::Locked));
        browser.host.hold_authenticator_answers();
        browser.click(cx, "code-offer-unlock");
        browser.redraw(cx);
        assert!(browser.bounds(cx, "code-offer").is_none());
        browser.host.set_authenticator(shown(Phase::Open, 2));
        browser
            .host
            .set_code_offer(Some((tab.clone(), offer(codes))));
        browser
            .host
            .release_authenticator_answers(Ok(AuthenticatorAnswer::Done));
        cx.run_until_parked();
        browser.redraw(cx);
        let mut wanted = vec![AuthenticatorCall::UnlockWithDevice];
        wanted.extend(fills.then(|| fill(&tab, "e0")));
        assert_eq!(browser.host.authenticator_calls(), wanted);
        assert!(browser.bounds(cx, "code-offer:e0").is_some());
    }
}

#[gpui::test]
fn without_touch_id_a_locked_offer_opens_the_panel_for_the_password(cx: &mut TestAppContext) {
    let view = locked(DeviceUnlockState::Off);
    let (browser, _) = asked(cx, view, offer(OfferedCodes::Locked));
    browser.click(cx, "code-offer-unlock");
    browser.redraw(cx);
    assert!(popover(&browser).is_some());
    assert!(browser.bounds(cx, "authenticator-unlock").is_some());
    assert!(browser.host.authenticator_calls().is_empty());
}

#[gpui::test]
fn closing_the_offer_puts_it_aside_for_that_page(cx: &mut TestAppContext) {
    let (browser, tab) = asked(cx, shown(Phase::Open, 1), offer(accounts(1, true)));
    browser.click(cx, "code-offer-close");
    browser.redraw(cx);
    assert_eq!(browser.host.code_offers_put_aside(), [tab]);
    assert!(browser.bounds(cx, "code-offer").is_none());
}

#[gpui::test]
fn a_code_that_could_not_be_filled_says_what_to_do(cx: &mut TestAppContext) {
    let (browser, _) = asked(cx, shown(Phase::Open, 1), offer(accounts(1, true)));
    browser
        .host
        .queue_authenticator(Err(AuthenticatorProblem::CouldNotFill));
    browser.click(cx, "code-offer:e0");
    cx.run_until_parked();
    let state = browser.state();
    let window = state
        .window(browser.window.as_str())
        .expect("a window is open");
    let said = window
        .chrome
        .toasts
        .iter()
        .map(|toast| toast.message.clone());
    assert_eq!(
        said.collect::<Vec<_>>(),
        [problem_text(&AuthenticatorProblem::CouldNotFill)]
    );
}
