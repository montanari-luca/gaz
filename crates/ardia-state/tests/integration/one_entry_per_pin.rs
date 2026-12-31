use crate::common::{World, check_invariants};
use ardia_state::actions::Action;
use ardia_state::ids::{ProfileId, TabId, WindowId};
use ardia_state::model::TabPin;
use ardia_state::windows::WindowKind;

const MAIL: &str = "https://mail.example/";

fn open_as(w: &mut World, kind: WindowKind, profile: Option<&ProfileId>) -> WindowId {
    let window = Action::OpenWindow {
        kind,
        profile: profile.cloned(),
        url: None,
        frame: None,
    };
    w.act(window).window.expect("a window")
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

fn move_behind(w: &mut World, tab: &TabId, window: &WindowId) {
    w.act(Action::MoveTabsBehind {
        tabs: vec![tab.clone()],
        window: window.clone(),
        before: None,
    });
}

#[test]
fn a_pin_moved_into_little_ardia_twice_is_listed_there_once() {
    for pin in [TabPin::Row, TabPin::TILE] {
        let mut w = World::new();
        let home = w.default_profile();
        let other = w.open();
        let (_, tab) = window_with_one_pin(&mut w, MAIL, pin);
        let mail = w.state.tabs[&tab].pin_key().to_owned();
        let little = open_as(&mut w, WindowKind::LittleArdia, None);
        move_behind(&mut w, &tab, &little);
        let copy = copies(&w, &other, &home, &mail)[0].clone();
        move_behind(&mut w, &copy, &little);
        check_invariants(&w.state);
        assert_eq!(copies(&w, &little, &home, &mail).len(), 1);
    }
}
