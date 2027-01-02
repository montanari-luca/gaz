use std::time::Duration;

use gpui::{TestAppContext, px};
use state::model::Orientation;
use state::settings::SettingsPatch;
use state::splits::MAX_SPLIT_PANES;
use state::windows::WindowKind;
use state::{Action, TabId};

use super::support::{Browser, SteppedClock};
use crate::host::CompanionPage;
use crate::mock::HostCall;

const BUTTON: &str = "add-pane";
const ROWS: [&str; 4] = [
    "add-pane-webpage",
    "add-pane-reader",
    "add-pane-chat",
    "add-pane-note",
];
const ADDRESS_BARS: [&str; 2] = ["toolbar", "sidebar"];

fn address(browser: &Browser, cx: &mut TestAppContext, place: &str) {
    browser.patch(cx, SettingsPatch::new().set("addressBar", place));
    browser.redraw(cx);
}

fn panes(browser: &Browser, tab: &TabId) -> usize {
    browser
        .state()
        .split_of(tab.as_str())
        .map_or(1, |split| split.pane_count())
}

fn companions(browser: &Browser) -> Vec<CompanionPage> {
    browser
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::OpenCompanion(window, page) => {
                assert_eq!(window, browser.window);
                Some(page)
            }
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn it_sits_top_right_beside_the_address_bar_and_bottom_right_in_the_sidebar(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    address(&browser, cx, "toolbar");
    let button = browser.drawn(cx, BUTTON);
    let bar = browser.drawn(cx, "toolbar");
    let field = browser.drawn(cx, "url-field");
    assert!(field.right() <= button.left(), "{field:?} {button:?}");
    let end = browser
        .bounds(cx, "caption-corner")
        .map_or(bar.right(), |corner| corner.left());
    assert!(button.right() <= end && end - button.right() < px(12.0));

    address(&browser, cx, "sidebar");
    let button = browser.drawn(cx, BUTTON);
    let sidebar = browser.drawn(cx, "sidebar");
    assert!(sidebar.contains(&button.center()));
    assert!(sidebar.right() - button.right() < px(12.0));
    assert!(button.center().y > sidebar.center().y);
}

#[gpui::test]
fn each_choice_opens_what_it_says_beside_the_page(cx: &mut TestAppContext) {
    for place in ADDRESS_BARS {
        let browser = Browser::open(cx);
        let page = browser.active();
        address(&browser, cx, place);
        for (row, companion) in [
            ("add-pane-chat", CompanionPage::Chat),
            ("add-pane-note", CompanionPage::Note),
            ("add-pane-reader", CompanionPage::Reader(page.clone())),
        ] {
            browser.click(cx, BUTTON);
            browser.click(cx, row);
            browser.redraw(cx);
            assert_eq!(companions(&browser).pop(), Some(companion), "{place}");
            let state = browser.state();
            let shown = state.window(browser.window.as_str()).expect("a window");
            assert_eq!(shown.chrome.popover, None, "{place}: {row}");
        }
        assert_eq!(panes(&browser, &page), 1, "{place}");
        browser.click(cx, BUTTON);
        browser.click(cx, "add-pane-webpage");
        browser.redraw(cx);
        assert_eq!(panes(&browser, &page), 2, "{place}");
    }
}

#[gpui::test]
fn reader_reads_the_web_page_in_view_even_from_the_pane_beside_it(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let page = browser.active();
    let panel = browser.new_tab(cx, "ardia://plugin/notes-chat/chat-1");
    let reads = |cx: &mut TestAppContext| {
        let before = companions(&browser).len();
        browser.click(cx, BUTTON);
        browser.click(cx, "add-pane-reader");
        browser.redraw(cx);
        let state = browser.state();
        let shown = state.window(browser.window.as_str()).expect("a window");
        if shown.chrome.popover.is_some() {
            browser.keys(cx, "escape");
            browser.redraw(cx);
        }
        companions(&browser).split_off(before)
    };
    browser.activate_tab(cx, &panel);
    address(&browser, cx, "sidebar");
    assert_eq!(reads(cx), [], "nothing to read");
    browser.split_tabs(
        cx,
        vec![page.clone(), panel.clone()],
        Orientation::Horizontal,
    );
    browser.settle_split_motion(cx);
    for active in [&panel, &page] {
        browser.activate_tab(cx, active);
        browser.redraw(cx);
        assert_eq!(reads(cx), [CompanionPage::Reader(page.clone())]);
    }
}

#[gpui::test]
fn an_open_tab_joins_the_split(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let first = browser.active();
    let other = browser.new_tab(cx, "https://other.example");
    browser.activate_tab(cx, &first);
    browser.click(cx, BUTTON);
    let row = Box::leak(format!("add-pane-tab:{other}").into_boxed_str());
    browser.click(cx, row);
    browser.redraw(cx);
    let state = browser.state();
    let split = state.split_of(first.as_str()).expect("a split");
    assert!(split.tab_ids().contains(&other));
}

#[gpui::test]
fn a_full_split_offers_no_more_panes(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let mut tabs = vec![browser.active()];
    while tabs.len() < MAX_SPLIT_PANES {
        tabs.push(browser.new_tab(cx, &format!("https://{}.example", tabs.len())));
    }
    browser.split_tabs(cx, tabs.clone(), Orientation::Horizontal);
    browser.settle_split_motion(cx);
    address(&browser, cx, "toolbar");
    assert!(browser.bounds(cx, BUTTON).is_none());
    address(&browser, cx, "sidebar");
    browser.click(cx, BUTTON);
    browser.click(cx, "add-pane-webpage");
    browser.redraw(cx);
    assert_eq!(panes(&browser, &tabs[0]), MAX_SPLIT_PANES);
}

#[gpui::test]
fn private_windows_offer_only_webpages(cx: &mut TestAppContext) {
    let browser = Browser::open_kind(cx, WindowKind::Incognito, |_| {});
    for place in ADDRESS_BARS {
        address(&browser, cx, place);
        browser.click(cx, BUTTON);
        let shown = ROWS.map(|row| browser.bounds(cx, row).is_some());
        assert_eq!(shown, [true, false, false, false], "{place}");
        browser.keys(cx, "escape");
        browser.redraw(cx);
    }
}

#[gpui::test]
fn the_plus_turns_as_the_menu_opens_and_back_as_it_closes(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    let window = browser.window.as_str().to_owned();
    let turned = || crate::popovers::add_pane::turn_now(&window);
    let frames = |cx: &mut TestAppContext| -> Vec<f32> {
        (0..60)
            .map(|_| {
                crate::sidebar::motion_clock::advance(Duration::from_millis(8));
                browser.redraw(cx);
                turned()
            })
            .collect()
    };
    browser.redraw(cx);
    assert_eq!(turned(), 0.0);
    browser.click(cx, BUTTON);
    let opening = frames(cx);
    assert!(
        opening.windows(2).all(|pair| pair[0] <= pair[1]),
        "{opening:?}"
    );
    assert!(
        opening
            .iter()
            .filter(|turn| **turn > 0.0 && **turn < 1.0)
            .count()
            > 3
    );
    assert_eq!(opening.last(), Some(&1.0));
    browser.act(
        cx,
        Action::SetPopover {
            window: browser.window.clone(),
            popover: None,
        },
    );
    let closing = frames(cx);
    assert!(
        closing.windows(2).all(|pair| pair[0] >= pair[1]),
        "{closing:?}"
    );
    assert_eq!(closing.last(), Some(&0.0));
}
