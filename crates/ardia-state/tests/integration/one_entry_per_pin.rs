use crate::common::{World, check_invariants};
use ardia_state::actions::{Action, ProfileLane};
use ardia_state::ids::{ProfileId, TabId, WindowId};
use ardia_state::model::TabPin;
use ardia_state::windows::WindowKind;

const MAIL: &str = "https://mail.example/";
const NEWS: &str = "https://news.example/";

fn open_as(w: &mut World, kind: WindowKind, profile: Option<&ProfileId>) -> WindowId {
    let window = Action::OpenWindow {
        kind,
        profile: profile.cloned(),
        url: None,
        frame: None,
    };
    w.act(window).window.expect("a window")
}

fn pinned(w: &mut World, window: &WindowId, url: &str, pin: TabPin) -> String {
    let tab = w.open_tab(window, url);
    w.set_pin(&tab, Some(pin));
    w.state.tabs[&tab].pin_key().to_owned()
}

fn window_with_one_pin(w: &mut World, url: &str, pin: TabPin) -> (WindowId, TabId) {
    let window = w.open();
    let tab = w.active(&window);
    w.act(Action::Navigate {
        tab: tab.clone(),
        input: url.into(),
    });
    w.set_pin(&tab, Some(pin));
    (window, tab)
}

fn copies(w: &World, window: &WindowId, profile: &ProfileId, key: &str) -> Vec<TabId> {
    let ids = w.state.windows[window].tab_ids.iter();
    let tabs = ids.map(|id| &w.state.tabs[id]);
    let mine = tabs.filter(|t| t.profile_id == *profile && t.pin_key() == key);
    mine.map(|t| t.id.clone()).collect()
}

fn top_apps(w: &World, window: &WindowId, profile: &ProfileId) -> Vec<String> {
    let ids = w.state.windows[window].tab_ids.iter();
    let tabs = ids.map(|id| &w.state.tabs[id]);
    let tiles = tabs.filter(|t| t.profile_id == *profile && t.pin == Some(TabPin::TILE));
    tiles.map(|t| t.url.clone()).collect()
}

fn drop_as_top_app(w: &mut World, tab: &TabId, profile: &ProfileId) {
    w.act(Action::DropTabsInProfile {
        tabs: vec![tab.clone()],
        profile: profile.clone(),
        before: None,
        lane: ProfileLane::Tile,
    });
}

#[test]
fn closing_two_shared_top_apps_in_two_profiles_closes_both_in_each() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = w.create_profile("Work");
    let main = w.open();
    let mail = pinned(&mut w, &main, MAIL, TabPin::TILE);
    let news = pinned(&mut w, &main, NEWS, TabPin::TILE);
    let other = open_as(&mut w, WindowKind::Main, Some(&work));
    assert_eq!(top_apps(&w, &other, &work).len(), 2);
    let tabs = [(&main, &home, &mail), (&other, &work, &news)]
        .map(|(window, profile, key)| copies(&w, window, profile, key)[0].clone());
    w.act(Action::CloseSyncedTabs { tabs: tabs.into() });
    assert!(top_apps(&w, &main, &home).is_empty());
    assert!(top_apps(&w, &other, &work).is_empty());
    check_invariants(&w.state);
}

#[test]
fn a_second_top_app_for_a_page_reaches_every_window_and_profile() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = w.create_profile("Work");
    let main = w.open();
    let other = open_as(&mut w, WindowKind::Main, Some(&work));
    let mail = w.tab_in(&other, &work, MAIL);
    w.set_pin(&mail, Some(TabPin::TILE));
    let again = w.open_tab(&main, MAIL);
    drop_as_top_app(&mut w, &again, &work);
    for (window, profile) in [(&main, &home), (&main, &work), (&other, &work)] {
        assert_eq!(top_apps(&w, window, profile), [MAIL, MAIL], "{profile}");
    }
    check_invariants(&w.state);
}

#[test]
fn a_shared_top_app_shows_once_the_pinned_tab_in_its_place_is_closed() {
    let mut w = World::new();
    let home = w.default_profile();
    let work = w.create_profile("Work");
    let main = w.open();
    let (other, row) = window_with_one_pin(&mut w, MAIL, TabPin::Row);
    let mail = w.state.tabs[&row].pin_key().to_owned();
    drop_as_top_app(&mut w, &row, &work);
    assert_eq!(top_apps(&w, &other, &work), [MAIL]);
    assert!(top_apps(&w, &main, &home).is_empty(), "it is a pinned tab");
    let row = copies(&w, &main, &home, &mail)[0].clone();
    w.act(Action::CloseSyncedTabs { tabs: vec![row] });
    assert_eq!(top_apps(&w, &main, &home), [MAIL]);
    check_invariants(&w.state);
}
