use ardia_state::ntp_extras::{NtpExtras, SetupRows};
use ardia_state::splits::SplitSide;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, TabId};
use gpui::TestAppContext;

use super::support::{Browser, SteppedClock};
use crate::host::{CompanionPage, Filling, UiHost as _, UtilityWindowKind};
use crate::mock::{HostCall, MockUiHost};
use crate::ntp::suggested::Suggested;

const EVERY: [Suggested; 5] = [
    Suggested::Summary,
    Suggested::Chat,
    Suggested::LatestNote,
    Suggested::Import,
    Suggested::DefaultBrowser,
];

fn everything_to_suggest(host: &MockUiHost) {
    host.stage(|staged| {
        staged.companion_started = true;
        staged.default_browser = Some(false);
        staged.ntp_extras = Some(NtpExtras {
            setup: SetupRows {
                import: true,
                default_browser: true,
            },
            ..NtpExtras::default()
        });
    });
}

fn beside_a_page(cx: &mut TestAppContext) -> (Browser, TabId) {
    let browser = Browser::open_with(cx, everything_to_suggest);
    browser.new_tab(cx, "https://page.example/");
    open_empty(&browser, cx);
    let empty = browser.active();
    (browser, empty)
}

fn open_empty(browser: &Browser, cx: &mut TestAppContext) {
    browser.act(
        cx,
        Action::OpenSplitPane {
            window: browser.window.clone(),
            side: SplitSide::Right,
            url: None,
        },
    );
    browser.settle_split_motion(cx);
}

fn in_pane(browser: &Browser, cx: &mut TestAppContext, pane: &TabId) -> Vec<Suggested> {
    browser.view(cx, |view| {
        let fits = view.split_empty_fits(pane);
        view.split_empty.panes[pane]
            .rows(view.host.as_ref(), &view.state, pane, fits)
            .iter()
            .filter_map(Suggested::of)
            .collect()
    })
}

fn picked(browser: &Browser, cx: &mut TestAppContext, pane: &TabId) -> Option<String> {
    browser.view(cx, |view| view.split_empty.panes[pane].picked.clone())
}

fn filled(browser: &Browser) -> Vec<CompanionPage> {
    browser
        .host
        .take_calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::OpenCompanion(_, page) => Some(page),
            _ => None,
        })
        .collect()
}

fn on_the_page(browser: &Browser, cx: &mut TestAppContext) -> Vec<Suggested> {
    browser.view(cx, |view| {
        let rows = &view.panel().result.items;
        rows.iter().filter_map(Suggested::of).collect()
    })
}

fn on_a_new_tab(cx: &mut TestAppContext) -> Browser {
    let browser = Browser::open_with(cx, everything_to_suggest);
    browser.new_tab(cx, ardia_state::tabs::NEW_TAB_ADDRESS);
    browser.redraw(cx);
    browser
}

#[gpui::test]
fn a_pane_beside_a_page_offers_the_page_then_the_note_then_setup(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, empty) = beside_a_page(cx);
    assert_eq!(in_pane(&browser, cx, &empty), EVERY);
    for (index, page) in [Filling::Summary, Filling::Chat, Filling::LatestNote]
        .into_iter()
        .enumerate()
    {
        browser.host.take_calls();
        browser.click(
            cx,
            super::support::leak(format!("split-empty-item-{index}")),
        );
        assert_eq!(
            filled(&browser),
            [CompanionPage::Fill(empty.clone(), page)],
            "{page:?} fills the pane it was picked in"
        );
    }
}

#[gpui::test]
fn enter_runs_a_suggestion_only_once_an_arrow_has_reached_it(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, empty) = beside_a_page(cx);
    browser.host.take_calls();
    browser.keys(cx, "enter");
    assert!(filled(&browser).is_empty());
    browser.keys(cx, "down");
    browser.keys(cx, "enter");
    assert_eq!(
        filled(&browser),
        [CompanionPage::Fill(empty.clone(), Filling::Summary)]
    );
    let first = picked(&browser, cx, &empty);
    browser.keys(cx, "up");
    assert_eq!(picked(&browser, cx, &empty), None, "up leaves the list");
    browser.keys(cx, "up");
    assert_ne!(picked(&browser, cx, &empty), first, "then wraps to its end");
    browser.keys(cx, "down");
    browser.keys(cx, "down");
    assert_eq!(picked(&browser, cx, &empty), first);
}

#[gpui::test]
fn typing_replaces_the_suggestions_and_clearing_brings_them_back(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let (browser, empty) = beside_a_page(cx);
    browser.typed(cx, "abc");
    assert!(in_pane(&browser, cx, &empty).is_empty());
    browser.keys(cx, "escape");
    assert!(browser.state().tab(empty.as_str()).is_some());
    assert_eq!(in_pane(&browser, cx, &empty), EVERY);
}

#[gpui::test]
fn a_pane_beside_another_new_tab_offers_nothing_about_a_page(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = on_a_new_tab(cx);
    open_empty(&browser, cx);
    let empty = browser.active();
    assert_eq!(in_pane(&browser, cx, &empty), EVERY[2..]);
}

#[gpui::test]
fn the_new_tab_page_offers_setup_and_runs_what_an_arrow_reached(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    assert_eq!(on_the_page(&browser, cx), EVERY[3..]);
    let enter = |browser: &Browser, cx: &mut TestAppContext| {
        browser.view(cx, |view| view.panel().row_for_enter())
    };
    assert_eq!(enter(&browser, cx), None);
    browser.host.take_calls();
    browser.keys(cx, "enter");
    let opened = HostCall::Utility(UtilityWindowKind::Import);
    assert!(!browser.host.calls().contains(&opened));
    browser.keys(cx, "down");
    assert_eq!(enter(&browser, cx), Some(0));
    browser.keys(cx, "enter");
    assert!(browser.host.calls().contains(&opened));
}

#[gpui::test]
fn a_dismissed_or_finished_setup_row_stays_away(cx: &mut TestAppContext) {
    let browser = on_a_new_tab(cx);
    browser.update(cx, |view, window, cx| {
        let first = crate::msg::Msg::Panel(crate::omnibox::PanelMsg::Remove(0));
        view.handle(first, window, cx);
    });
    browser.redraw(cx);
    assert_eq!(on_the_page(&browser, cx), [Suggested::DefaultBrowser]);
    assert!(!browser.host.ntp_extras().setup.import);
    browser
        .host
        .stage(|staged| staged.default_browser = Some(true));
    browser.redraw(cx);
    assert!(on_the_page(&browser, cx).is_empty());
}

#[gpui::test]
fn a_private_window_suggests_nothing(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open_kind(cx, WindowKind::Incognito, everything_to_suggest);
    browser.new_tab(cx, "https://page.example/");
    open_empty(&browser, cx);
    let empty = browser.active();
    assert_eq!(in_pane(&browser, cx, &empty), []);
    browser.new_tab(cx, ardia_state::tabs::NEW_TAB_ADDRESS);
    browser.redraw(cx);
    assert_eq!(on_the_page(&browser, cx), []);
}
