use std::collections::BTreeMap;

use ardia_state::actions::{Action, NewTab};
use ardia_state::omnibox::Suggestion;
use ardia_state::settings::{NewTabCommandBar, SettingsPatch};
use ardia_state::store::now_ms;
use ardia_state::windows::WindowKind;
use gpui::TestAppContext;

use super::support::{Browser, SteppedClock};
use super::sync_sheets::on;
use crate::UiHost as _;
use crate::pick_up::is_row;
use crate::sync_api::{DeviceKind, RemoteTab, RemoteTabs, SyncAction, SyncState};

const STORY: &str = "https://story.example/a:b|c?d=1";

fn used_ago(browser: &Browser, minutes: i64) {
    let studio = RemoteTabs {
        device_id: "STUDIO".into(),
        name: "Studio".into(),
        kind: DeviceKind::Mac,
        tabs: vec![RemoteTab {
            url: STORY.into(),
            title: "A story".into(),
        }],
        used_at: Some(now_ms() - minutes * 60_000),
        ..RemoteTabs::default()
    };
    let mut status = on(SyncState::Updated);
    let state = browser.state();
    let profiles = state.windows.values().map(|w| w.profile_id.clone());
    let lists = profiles.map(|profile| (profile, vec![studio.clone()]));
    status.engine.remote_tabs = lists.collect::<BTreeMap<_, _>>();
    browser.host.set_sync_status(status);
}

fn set(browser: &Browser, patch: SettingsPatch) {
    let action = Action::UpdateSettings {
        patch,
        from_sync: false,
    };
    browser.host.store().dispatch(action).expect("the setting");
}

fn with_the_bar(cx: &mut TestAppContext, kind: WindowKind) -> Browser {
    let browser = Browser::open_kind(cx, kind, |_| {});
    set(
        &browser,
        SettingsPatch::new().set("newTabOpens", "commandBar"),
    );
    browser
}

fn with_tabs(browser: &Browser, count: usize) {
    for at in 0..count {
        let tab = NewTab {
            url: Some(format!("https://site{at}.example/")),
            ..NewTab::default()
        };
        let window = browser.window.clone();
        let action = Action::NewTab { window, tab };
        browser.host.store().dispatch(action).expect("a tab");
    }
}

fn rows(browser: &Browser, cx: &mut TestAppContext) -> Vec<Suggestion> {
    browser.view(cx, |view| view.panel().result.items.clone())
}

fn reopened(browser: &Browser, cx: &mut TestAppContext) -> Vec<Suggestion> {
    browser.keys(cx, "escape");
    browser.keys(cx, "cmd-t");
    rows(browser, cx)
}

fn entered(browser: &Browser, cx: &mut TestAppContext) -> Option<usize> {
    browser.view(cx, |view| view.panel().row_for_enter())
}

#[gpui::test]
fn the_row_comes_last_and_changes_neither_the_others_nor_what_enter_picks(cx: &mut TestAppContext) {
    let browser = with_the_bar(cx, WindowKind::Main);
    for tabs in [0, 1, 12] {
        with_tabs(&browser, tabs);
        used_ago(&browser, 60);
        let before = reopened(&browser, cx);
        let enter = entered(&browser, cx);
        assert!(!before.iter().any(is_row));
        used_ago(&browser, 3);
        let mut offered = reopened(&browser, cx);
        assert_eq!(entered(&browser, cx), enter, "{tabs}");
        let last = offered.pop().expect("the row");
        assert!(is_row(&last), "{last:?}");
        assert_eq!(offered, before, "{tabs}");
    }
}

fn arrow_path(browser: &Browser, cx: &mut TestAppContext, key: &str) -> Vec<Option<usize>> {
    reopened(browser, cx);
    let steps = rows(browser, cx).len() + 2;
    let mut path = Vec::new();
    for _ in 0..steps {
        browser.keys(cx, key);
        path.push(entered(browser, cx));
    }
    path
}

#[gpui::test]
fn the_keys_go_where_they_went_before_the_row_came(cx: &mut TestAppContext) {
    let browser = with_the_bar(cx, WindowKind::Main);
    for tabs in [0, 1, 12] {
        with_tabs(&browser, tabs);
        for key in ["up", "down", "pageup", "pagedown"] {
            used_ago(&browser, 60);
            let before = arrow_path(&browser, cx, key);
            assert!(!rows(&browser, cx).iter().any(is_row));
            used_ago(&browser, 3);
            let offered = arrow_path(&browser, cx, key);
            let offering = rows(&browser, cx);
            assert!(offering.iter().any(is_row));
            if offering.len() > 1 {
                assert_eq!(offered[..before.len()], before[..], "{key} {tabs}");
            }
        }
    }
}

#[gpui::test]
fn enter_with_only_this_row_does_not_open_it_and_the_down_arrow_can(cx: &mut TestAppContext) {
    let browser = with_the_bar(cx, WindowKind::Main);
    let state = browser.state();
    for tab in state.tabs.keys() {
        let action = Action::CloseTabs {
            tabs: vec![tab.clone()],
            last_closes_window: false,
        };
        browser.host.store().dispatch(action).expect("closed");
    }
    used_ago(&browser, 3);
    let offered = reopened(&browser, cx);
    assert_eq!(offered.len(), 1, "{offered:?}");
    assert_eq!(entered(&browser, cx), None);
    browser.keys(cx, "enter");
    assert!(browser.host.sync_actions().is_empty());
    reopened(&browser, cx);
    browser.keys(cx, "down");
    browser.keys(cx, "enter");
    assert_eq!(browser.host.sync_actions().len(), 1);
}

#[gpui::test]
fn typed_text_a_private_window_the_switch_and_the_small_bar_show_no_row(cx: &mut TestAppContext) {
    let browser = with_the_bar(cx, WindowKind::Main);
    used_ago(&browser, 3);
    assert!(reopened(&browser, cx).iter().any(is_row));
    browser.typed(cx, "story");
    assert!(!rows(&browser, cx).iter().any(is_row));
    let compact = SettingsPatch::new().set("newTabCommandBar", NewTabCommandBar::Compact);
    set(&browser, compact);
    assert!(!reopened(&browser, cx).iter().any(is_row));
    let expanded = SettingsPatch::new().set("newTabCommandBar", NewTabCommandBar::Expanded);
    set(&browser, expanded);
    assert!(reopened(&browser, cx).iter().any(is_row));
    set(
        &browser,
        SettingsPatch::new().set("continueFromDevices", false),
    );
    assert!(!reopened(&browser, cx).iter().any(is_row));

    let private = with_the_bar(cx, WindowKind::Incognito);
    used_ago(&private, 3);
    assert!(!reopened(&private, cx).iter().any(is_row));
}

#[gpui::test]
fn picking_the_row_opens_the_page_once_and_asks_for_its_place(cx: &mut TestAppContext) {
    let browser = with_the_bar(cx, WindowKind::Main);
    used_ago(&browser, 3);
    let row = reopened(&browser, cx).pop().expect("the row");
    let Suggestion::Action { id, .. } = row else {
        panic!("{row:?}");
    };
    let count = |browser: &Browser| {
        let state = browser.state();
        state.tabs.values().filter(|tab| tab.url == STORY).count()
    };
    browser.keys(cx, "up");
    browser.keys(cx, "enter");
    assert_eq!(count(&browser), 1);
    let asked = SyncAction::AskPlace {
        profile: browser.profile(),
        device: "STUDIO".into(),
        url: STORY.into(),
    };
    let sent = format!("{:?}", browser.host.sync_actions());
    assert_eq!(sent, format!("{:?}", [asked]));
    browser.run(cx, id);
    assert_eq!(count(&browser), 1, "the open copy is shown");
}

#[gpui::test]
fn the_new_tab_page_shows_the_card_only_while_it_is_offered(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    browser.keys(cx, "cmd-t");
    assert!(browser.bounds(cx, "ntp-pick-up").is_none());
    used_ago(&browser, 3);
    cx.run_until_parked();
    assert!(browser.bounds(cx, "ntp-pick-up").is_some());
    set(
        &browser,
        SettingsPatch::new().set("continueFromDevices", false),
    );
    browser.redraw(cx);
    assert!(browser.bounds(cx, "ntp-pick-up").is_none());
}

#[gpui::test]
fn picking_the_card_goes_on_in_the_new_tab_and_asks_for_the_place(cx: &mut TestAppContext) {
    let _clock = SteppedClock::start();
    let browser = Browser::open(cx);
    used_ago(&browser, 3);
    browser.keys(cx, "cmd-t");
    let (tab, tabs) = (browser.active(), browser.state().tabs.len());
    browser.click(cx, "ntp-pick-up");
    let state = browser.state();
    assert_eq!((browser.active(), state.tabs.len()), (tab.clone(), tabs));
    assert_eq!(state.tabs[&tab].url, STORY);
    let asked = browser.host.sync_actions();
    assert!(
        matches!(asked.as_slice(), [SyncAction::AskPlace { url, .. }] if url == STORY),
        "{asked:?}"
    );
}
