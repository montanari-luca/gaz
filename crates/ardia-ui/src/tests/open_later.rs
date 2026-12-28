use std::collections::BTreeMap;
use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_state::omnibox::Suggestion;
use ardia_state::schedule::{PageToOpen, Scheduled, ScheduledPage, WallTime};
use ardia_state::windows::{ToastKind, WindowKind};
use gpui::{TestAppContext, VisualTestContext, WindowHandle};

use super::support::{Browser, OpenWindow as _};
use super::sync_sheets::{on, open, run, shown};
use crate::UiHost;
use crate::host_data::SyncStatus;
use crate::mock::MockUiHost;
use crate::open_later::{
    BAR, MENU, day_label, days_offered, draft, left_out, now, offer, page_label, place_of, places,
    still_to_come, time_label, when_label,
};
use crate::platform_copy::COMPUTER_TITLE;
use crate::popovers::context_menu::titles;
use crate::popovers::menu_items::tab_or_selection_full;
use crate::popovers::tab_menu_extras::TabExtras;
use crate::settings::SettingsWindowView;
use crate::sync_api::{DeviceKind, SendTarget, SyncAction, SyncAnswer, SyncState, SyncedDevice};

const SENTENCE: &str = "open website.com on all devices tomorrow at 6am";

fn wall(text: &str) -> WallTime {
    WallTime::parse(text).expect("a time")
}

fn target(id: &str, name: &str, opens_schedules: bool) -> SendTarget {
    SendTarget {
        id: id.into(),
        name: name.into(),
        kind: DeviceKind::Mac,
        opens_schedules,
        takes_drops: false,
        os: None,
    }
}

fn page(key: &str, opens: WallTime, to: Option<&[&str]>) -> ScheduledPage {
    ScheduledPage {
        key: format!("sched:{key}"),
        page: Scheduled {
            url: format!("https://{key}.example/"),
            title: String::new(),
            opens,
            to: to.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect()),
            from: "ME".into(),
            made_at: 0,
        },
    }
}

fn synced(profile: &ProfileId, pages: Vec<ScheduledPage>) -> SyncStatus {
    let mut status = on(SyncState::Updated);
    status.device_id = Some("ME".into());
    status.engine.scheduled = BTreeMap::from([(profile.clone(), pages)]);
    status.engine.send_targets = BTreeMap::from([(
        profile.clone(),
        vec![
            target("S", "Studio", true),
            target("P", "Bea’s iPhone", false),
        ],
    )]);
    status.engine.devices = vec![SyncedDevice {
        id: "OLD".into(),
        name: "ThinkPad".into(),
        kind: DeviceKind::Mac,
        receives_tabs: false,
        last_seen: None,
        current: false,
        version: None,
        os: None,
    }];
    status
}

fn home() -> ProfileId {
    ProfileId::default_profile()
}

#[test]
fn days_and_times_read_as_people_say_them() {
    let now = wall("2026-12-28T10:00");
    for (opens, expected) in [
        ("2026-12-28T18:05", "Today at 6:05 PM"),
        ("2026-12-29T06:00", "Tomorrow at 6:00 AM"),
        ("2027-01-02T00:00", "Saturday at 12:00 AM"),
        ("2027-01-04T12:30", "Jan 4, 2027 at 12:30 PM"),
        ("2026-12-01T09:00", "Dec 1 at 9:00 AM"),
    ] {
        assert_eq!(when_label(wall(opens), now), expected);
    }
    for minute in 0..24 * 60 {
        let read = ardia_state::omnibox::open_later::clock_time(&time_label(minute));
        assert_eq!(read, Some(minute), "{}", time_label(minute));
    }
}

#[test]
fn the_days_offered_start_today_and_keep_a_later_choice() {
    let now = wall("2026-12-28T10:00");
    let days = days_offered(wall("2026-12-29T09:00"), now);
    assert_eq!((days.len(), days[0]), (14, now.day()));
    let far = wall("2027-03-01T09:00");
    assert_eq!(days_offered(far, now).last(), Some(&far.day()));
    assert_eq!(day_label(days[1], now), "Tomorrow");
}

#[test]
fn a_page_can_open_only_on_devices_that_know_how_and_the_others_are_named() {
    let status = synced(&home(), Vec::new());
    let labels: Vec<String> = places(&status, &home())
        .into_iter()
        .map(|place| place.label)
        .collect();
    let here = format!("This {COMPUTER_TITLE}");
    assert_eq!(labels, ["All Devices", here.as_str(), "Studio"]);
    assert_eq!(left_out(&status, &home()).as_deref(), Some("Bea’s iPhone"));
    let ids = |ids: &[&str]| Some(ids.iter().map(|id| (*id).to_owned()).collect());
    let label = |to| place_of(&to, &status, &home()).label;
    assert_eq!(label(None), "All Devices");
    assert_eq!(label(ids(&["S"])), "Studio");
    assert_eq!(label(ids(&["OLD", "GONE"])), "ThinkPad, a removed device");
    assert_eq!(page_label("https://www.a.example/x", " "), "a.example");
}

#[test]
fn only_pages_still_to_come_are_listed_soonest_first() {
    let now = wall("2026-12-28T10:00");
    let pages = vec![
        page("late", wall("2026-12-30T10:00"), None),
        page("past", wall("2026-12-28T10:00"), None),
        page("soon", wall("2026-12-28T10:01"), None),
    ];
    let listed = still_to_come(&synced(&home(), pages), now);
    let keys: Vec<&str> = listed.iter().map(|(_, page)| page.key.as_str()).collect();
    assert_eq!(keys, ["sched:soon", "sched:late"]);
}

#[test]
fn a_sentence_becomes_a_row_only_when_it_can_be_carried_out() {
    let now = wall("2026-12-28T10:00");
    let status = || synced(&home(), Vec::new());
    let row = |typed: &str| offer(typed, &home(), now, status).map(|offer| offer.row);
    let Some(Suggestion::Action {
        id, title, hint, ..
    }) = row(SENTENCE)
    else {
        panic!("a row");
    };
    assert_eq!(id, format!("{BAR}2026-12-29T06:00|*|https://website.com"));
    assert_eq!(title, "Open website.com on All Devices");
    assert_eq!(hint.as_deref(), Some("Tomorrow at 6:00 AM"));
    let Some(Suggestion::Action { id, .. }) = row("open a.com on studio at 18:30") else {
        panic!("a named device");
    };
    assert_eq!(id, format!("{BAR}2026-12-28T18:30|S|https://a.com"));
    for typed in [
        "open a.com on all devices today at 9am",
        "open a.com on bea’s iphone at 6pm",
        "open a.com on nowhere at 6pm",
    ] {
        assert_eq!(row(typed), None, "{typed}");
    }
    let off = || SyncStatus {
        enabled: false,
        ..synced(&home(), Vec::new())
    };
    assert_eq!(offer(SENTENCE, &home(), now, off), None);
    assert_eq!(offer(SENTENCE, &ProfileId::new("other"), now, status), None);
    let untouched = || -> SyncStatus { panic!("sync was read for ordinary text") };
    assert_eq!(offer("open website.com", &home(), now, untouched), None);
}

fn bar(cx: &mut TestAppContext, is_synced: bool) -> Browser {
    let browser = Browser::open(cx);
    if is_synced {
        let profile = browser.state().windows[&browser.window].profile_id.clone();
        browser.host.set_sync_status(synced(&profile, Vec::new()));
    }
    browser.keys(cx, "cmd-l");
    browser
}

fn rows(cx: &mut TestAppContext, browser: &Browser) -> (Vec<Suggestion>, String, Option<usize>) {
    browser.handle.with_view(cx, |view, _, cx| {
        let shown = view.panel.input.read(cx).text().to_owned();
        (view.panel.result.items.clone(), shown, view.panel.selected)
    })
}

fn is_schedule(row: &Suggestion) -> bool {
    matches!(row, Suggestion::Action { id, .. } if id.starts_with(BAR))
}

#[gpui::test]
fn the_bar_offers_the_schedule_first_at_the_end_of_the_sentence_and_changes_nothing_before(
    cx: &mut TestAppContext,
) {
    let plain = bar(cx, false);
    let synced = bar(cx, true);
    let mut typed = String::new();
    for letter in SENTENCE.chars() {
        typed.push(letter);
        for browser in [&plain, &synced] {
            cx.simulate_input(browser.handle.into(), &letter.to_string());
        }
        cx.run_until_parked();
        let (before, now) = (rows(cx, &plain), rows(cx, &synced));
        if typed == SENTENCE {
            assert!(is_schedule(&now.0[0]), "{:?}", now.0);
            assert_eq!((now.1.as_str(), now.2), (SENTENCE, Some(0)));
            assert_eq!(now.0[1..], before.0[..], "the other rows follow");
        } else {
            assert_eq!(now, before, "{typed}");
        }
    }
    cx.simulate_input(synced.handle.into(), "x");
    cx.simulate_input(plain.handle.into(), "x");
    cx.run_until_parked();
    assert_eq!(rows(cx, &synced), rows(cx, &plain));
}

#[gpui::test]
fn enter_on_the_row_schedules_the_page_and_says_when_it_opens(cx: &mut TestAppContext) {
    let browser = bar(cx, true);
    browser.host.queue_sync_answer(SyncAnswer::Flag(true));
    let tabs = browser.tab_count();
    cx.simulate_input(browser.handle.into(), SENTENCE);
    cx.run_until_parked();
    cx.simulate_keystrokes(browser.handle.into(), "enter");
    cx.run_until_parked();
    let actions = browser.host.sync_actions();
    let Some(SyncAction::OpenLater {
        key: None, page, ..
    }) = actions.last()
    else {
        panic!("{actions:?}");
    };
    let tomorrow = WallTime::on(now().day() + 1, 360);
    assert_eq!(
        page,
        &PageToOpen {
            url: "https://website.com".into(),
            title: String::new(),
            opens: tomorrow,
            to: None,
        }
    );
    assert_eq!(browser.tab_count(), tabs, "nothing opens yet");
    let state = browser.state();
    let toast = &state.windows[&browser.window].chrome.toasts[0];
    assert_eq!(
        toast.message,
        "Opens Tomorrow at 6:00 AM\nwebsite.com on All Devices except Bea’s iPhone"
    );
}

#[gpui::test]
fn a_page_that_could_not_be_scheduled_says_so(cx: &mut TestAppContext) {
    let browser = bar(cx, true);
    browser.host.queue_sync_answer(SyncAnswer::Flag(false));
    cx.simulate_input(browser.handle.into(), SENTENCE);
    cx.run_until_parked();
    cx.simulate_keystrokes(browser.handle.into(), "enter");
    cx.run_until_parked();
    let state = browser.state();
    let toast = &state.windows[&browser.window].chrome.toasts[0];
    assert_eq!(toast.kind, ToastKind::Error);
}

fn open_sheet(cx: &mut TestAppContext) -> (Browser, VisualTestContext) {
    let browser = Browser::open(cx);
    let state = browser.state();
    let profile = state.windows[&browser.window].profile_id.clone();
    browser.host.set_sync_status(synced(&profile, Vec::new()));
    let tab = state.active_tab(browser.window.as_str()).expect("a tab");
    let command = format!("{MENU}{}", tab.id);
    browser.handle.with_view(cx, |view, window, cx| {
        view.run_command(&command, window, cx);
    });
    cx.run_until_parked();
    let visual = VisualTestContext::from_window(browser.handle.into(), cx);
    (browser, visual)
}

fn scheduled(browser: &Browser) -> Vec<PageToOpen> {
    let actions = browser.host.sync_actions().into_iter();
    actions
        .filter_map(|action| match action {
            SyncAction::OpenLater { page, .. } => Some(page),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn the_sheet_suggests_tomorrow_morning_and_takes_a_typed_time(cx: &mut TestAppContext) {
    let (browser, mut visual) = open_sheet(cx);
    browser.host.queue_sync_answer(SyncAnswer::Flag(true));
    assert!(visual.debug_bounds("open-later-day").is_some());
    assert!(visual.debug_bounds("open-later-place").is_some());
    visual.simulate_input("half past");
    visual.simulate_keystrokes("enter");
    assert!(visual.debug_bounds("open-later-problem").is_some());
    assert!(scheduled(&browser).is_empty());
    visual.simulate_keystrokes("cmd-a");
    visual.simulate_input("7:15 pm");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    let pages = scheduled(&browser);
    let state = browser.state();
    let tab = state.active_tab(browser.window.as_str()).expect("a tab");
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].opens, WallTime::on(now().day() + 1, 19 * 60 + 15));
    assert_eq!((&pages[0].url, &pages[0].to), (&tab.url, &None));
    assert!(!visual.update(|window, _| window.has_active_prompt()));
}

#[gpui::test]
fn escape_closes_the_sheet_and_schedules_nothing(cx: &mut TestAppContext) {
    let (browser, mut visual) = open_sheet(cx);
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert!(!visual.update(|window, _| window.has_active_prompt()));
    assert!(scheduled(&browser).is_empty());
}

#[gpui::test]
fn the_tab_menu_offers_open_later_for_web_pages_while_sync_is_on(cx: &mut TestAppContext) {
    let host = MockUiHost::fresh();
    let _ = cx;
    let menu = |url: &str, kind: WindowKind, open_later: bool| {
        let window = host.open_window(kind, Some(url)).expect("a window");
        let state = host.store().snapshot();
        let tab = state.windows[&window].tab_ids[0].clone();
        let extras = TabExtras {
            open_later,
            ..TabExtras::default()
        };
        titles(&tab_or_selection_full(
            &state,
            &state.windows[&window],
            &tab,
            &[],
            &extras,
        ))
    };
    let has = |titles: Vec<String>| titles.iter().any(|title| title == "Open Later…");
    let web = "https://example.com";
    assert!(has(menu(web, WindowKind::Main, true)));
    assert!(!has(menu(web, WindowKind::Main, false)));
    assert!(!has(menu("ardia://history", WindowKind::Main, true)));
    assert!(!has(menu(web, WindowKind::Incognito, true)));
}

fn settings(
    cx: &mut TestAppContext,
) -> (Arc<MockUiHost>, WindowHandle<SettingsWindowView>, WallTime) {
    let host = MockUiHost::fresh();
    let handle = open(cx, &host);
    assert!(!shown(cx, handle, "sync-scheduledEdit:sched:a"));
    let opens = WallTime::on(now().day() + 3, 540);
    let pages = vec![page("a", opens, Some(&["S"]))];
    host.set_sync_status(synced(&home(), pages));
    cx.run_until_parked();
    (host, handle, opens)
}

#[gpui::test]
fn settings_lists_a_scheduled_page_and_cancels_it(cx: &mut TestAppContext) {
    let (host, handle, _) = settings(cx);
    assert!(shown(cx, handle, "sync-scheduledEdit:sched:a"));
    assert!(shown(cx, handle, "sync-scheduledCancel:sched:a"));
    host.queue_sync_answer(SyncAnswer::Flag(true));
    run(cx, handle, "scheduledCancel:sched:a");
    let actions = host.sync_actions();
    assert!(
        matches!(actions.last(), Some(SyncAction::CancelOpenLater { profile, key })
            if *profile == home() && key == "sched:a"),
        "{actions:?}"
    );
    assert!(!shown(cx, handle, "sync-failure"));
    run(cx, handle, "scheduledCancel:sched:a");
    assert!(
        shown(cx, handle, "sync-failure"),
        "an answer other than yes is a failure"
    );
}

#[gpui::test]
fn settings_edits_a_scheduled_page_in_place(cx: &mut TestAppContext) {
    let (host, handle, opens) = settings(cx);
    run(cx, handle, "scheduledEdit:sched:a");
    host.queue_sync_answer(SyncAnswer::Flag(true));
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    assert!(visual.debug_bounds("open-later-save").is_some());
    visual.simulate_input("8:00 AM");
    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    let actions = host.sync_actions();
    let Some(SyncAction::OpenLater { key, page, .. }) = actions.last() else {
        panic!("{actions:?}");
    };
    assert_eq!(key.as_deref(), Some("sched:a"));
    assert_eq!(page.opens, WallTime::on(opens.day(), 480));
    assert_eq!(page.to, Some(vec!["S".to_owned()]), "the device is kept");
}

#[test]
fn a_new_page_opens_tomorrow_at_nine() {
    let now = wall("2026-12-31T23:59");
    let page = draft("https://a.example/".into(), "A".into(), now);
    assert_eq!(page.opens, wall("2027-01-01T09:00"));
    assert_eq!(page.to, None);
}
