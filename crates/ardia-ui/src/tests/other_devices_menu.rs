use std::collections::BTreeMap;

use ardia_state::actions::{Action, ProfilePatch};
use gpui::TestAppContext;

use super::support::Browser;
use super::sync_sheets::on;
use crate::host::UiHost as _;
use crate::popovers::context_menu::{MenuEntry, find, titles};
use crate::sidebar::overflow_menu::overflow_menu_with;
use crate::sync_api::{DeviceKind, RemoteTab, RemoteTabs, SyncAction, SyncState};

const STORY: &str = "https://story.example/a:b?c=1";

fn studio(takes_commands: bool) -> RemoteTabs {
    RemoteTabs {
        device_id: "STUDIO".into(),
        name: "Studio".into(),
        kind: DeviceKind::Mac,
        tabs: vec![RemoteTab {
            url: STORY.into(),
            title: "A story".into(),
        }],
        os: Some("Windows 11".into()),
        takes_commands,
        ..RemoteTabs::default()
    }
}

fn menu(browser: &Browser, devices: &[RemoteTabs]) -> Vec<MenuEntry> {
    let state = browser.state();
    overflow_menu_with(&state, &state.windows[&browser.window], devices)
}

fn devices_tabs(menu: &[MenuEntry]) -> Vec<String> {
    match find(menu, &["Your Studio Tabs"]) {
        Some(MenuEntry::Submenu(sub)) => titles(&sub.children),
        other => panic!("{other:?}"),
    }
}

#[gpui::test]
fn a_device_that_takes_commands_can_be_asked_to_close_a_tab_or_hand_over_all(
    cx: &mut TestAppContext,
) {
    let browser = Browser::open(cx);
    let offered = devices_tabs(&menu(&browser, &[studio(true)]));
    assert!(offered.contains(&"Bring These Tabs Here".to_owned()));
    assert!(offered.contains(&"Close a Tab There".to_owned()));
    let older = devices_tabs(&menu(&browser, &[studio(false)]));
    assert_eq!(older, ["Recent Tabs", "A story"]);
}

#[gpui::test]
fn a_profile_that_syncs_all_open_tabs_is_not_offered_to_move_them(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let patch = ProfilePatch {
        sync_tabs: Some(true),
        ..ProfilePatch::default()
    };
    let profile = browser.profile();
    browser
        .host
        .store()
        .dispatch(Action::UpdateProfile { profile, patch })
        .expect("the switch");
    let offered = devices_tabs(&menu(&browser, &[studio(true)]));
    assert_eq!(offered, ["Recent Tabs", "A story"]);
}

#[gpui::test]
fn the_entries_ask_for_exactly_the_tab_and_the_device_they_name(cx: &mut TestAppContext) {
    let browser = Browser::open(cx);
    let profile = browser.profile();
    let mut status = on(SyncState::Updated);
    status.engine.remote_tabs = BTreeMap::from([(profile.clone(), vec![studio(true)])]);
    browser.host.set_sync_status(status);
    let menu = menu(&browser, &[studio(true)]);
    for path in [
        &["Your Studio Tabs", "Close a Tab There", "A story"][..],
        &["Your Studio Tabs", "Bring These Tabs Here"][..],
    ] {
        let Some(MenuEntry::Item(item)) = find(&menu, path) else {
            panic!("{path:?}");
        };
        let [crate::msg::Msg::Command(command)] = item.msgs.as_slice() else {
            panic!("{:?}", item.msgs);
        };
        browser.run(cx, command.clone());
    }
    let device = "STUDIO".to_owned();
    let asked = browser.host.sync_actions();
    let expected = [
        SyncAction::CloseRemoteTab {
            profile: profile.clone(),
            device: device.clone(),
            url: STORY.into(),
        },
        SyncAction::BringTabs {
            window: browser.window.clone(),
            profile,
            device,
        },
    ];
    assert_eq!(format!("{asked:?}"), format!("{expected:?}"));
}
