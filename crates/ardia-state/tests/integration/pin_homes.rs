use crate::common::{World, check_invariants};
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::model::TabPin;
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{TabId, WindowId};
use std::collections::BTreeSet;
use std::sync::Arc;

#[test]
fn every_pinned_group_member_keeps_a_home_and_loses_it_on_leaving() {
    let mut w = World::new();
    let win = w.open();
    let a = w.open_tab(&win, "https://a.com/");
    let b = w.open_tab(&win, "https://b.com/");
    let g = w
        .act(Action::GroupTabs {
            tabs: vec![a.clone(), b.clone()],
            name: "G".into(),
            pinned: true,
        })
        .group
        .expect("a group");
    assert!(w.state.groups[&g].pinned);
    assert_eq!(
        w.state.tabs[&a].pinned_url.as_deref(),
        Some("https://a.com/")
    );
    w.act(Action::UpdatePage {
        tab: a.clone(),
        update: PageUpdate {
            url: Some("https://a.com/away".into()),
            ..PageUpdate::default()
        },
    });
    assert_eq!(
        w.state.tabs[&a].pinned_url.as_deref(),
        Some("https://a.com/")
    );
    w.act(Action::RemoveFromGroups {
        tabs: vec![a.clone()],
    });
    assert!(w.state.tabs[&a].pinned_url.is_none());
    assert_eq!(
        w.state.tabs[&b].pinned_url.as_deref(),
        Some("https://b.com/")
    );
    check_invariants(&w.state);
}

#[test]
fn unpinning_a_tab_clears_its_home_and_pinning_sets_it() {
    let mut w = World::new();
    let win = w.open();
    let t = w.open_tab(&win, "https://c.com/");
    assert!(w.state.tabs[&t].pinned_url.is_none());
    w.set_pin(&t, Some(TabPin::Row));
    assert_eq!(
        w.state.tabs[&t].pinned_url.as_deref(),
        Some("https://c.com/")
    );
    w.set_pin(&t, None);
    assert!(w.state.tabs[&t].pinned_url.is_none());
    check_invariants(&w.state);
}

#[test]
fn a_live_folder_tab_leaves_its_folder_once_pinned() {
    let mut w = World::new();
    let win = w.open();
    let t = w.open_tab(&win, "https://d.com/");
    w.act(Action::SetTabLiveItem {
        tab: t.clone(),
        live_item: Some(ardia_state::model::LiveItem {
            folder_id: "f".into(),
            item_id: "i".into(),
            completed: false,
        }),
        home: None,
    });
    assert!(w.state.tabs[&t].live_item.is_some());
    assert!(w.state.tabs[&t].pinned_url.is_none());
    w.set_pin(&t, Some(TabPin::Row));
    assert!(w.state.tabs[&t].live_item.is_none());
    assert_eq!(
        w.state.tabs[&t].pinned_url.as_deref(),
        Some("https://d.com/")
    );
    check_invariants(&w.state);
}

fn homes(w: &World) -> BTreeSet<Option<String>> {
    let pinned = |t: &&Arc<Tab>| w.state.in_pinned_container(t.id.as_str());
    let tabs = w.state.tabs.values().filter(pinned);
    tabs.map(|t| t.pinned_url.clone()).collect()
}

fn pinned_folder_in_little_ardia_too(url: Option<&str>) -> (World, TabId, TabId) {
    let mut w = World::new();
    let main = w.open();
    let page = w.order(&main)[0].clone();
    if let Some(url) = url {
        w.act(Action::Navigate {
            tab: page.clone(),
            input: url.into(),
        });
    }
    let folder = w
        .act(Action::GroupTabs {
            tabs: vec![page.clone()],
            name: "Mail".into(),
            pinned: true,
        })
        .group
        .expect("a folder");
    let second = w.open();
    let little = w
        .act(Action::OpenWindow {
            kind: WindowKind::LittleArdia,
            profile: None,
            url: None,
            frame: None,
        })
        .window
        .expect("a window");
    w.act(Action::MoveGroupToWindow {
        group: folder,
        window: little.clone(),
    });
    let key = w.state.tabs[&page].pin_key().to_owned();
    let pin_in = |window: &WindowId| {
        let mut tabs = w.state.windows[window].tab_ids.iter();
        tabs.find(|t| w.state.tabs[*t].pin_key() == key)
            .cloned()
            .expect("the pin")
    };
    let (there, here) = (pin_in(&little), pin_in(&second));
    check_invariants(&w.state);
    (w, there, here)
}

#[test]
fn a_new_pinned_address_reaches_the_copy_in_little_ardia_and_comes_from_it() {
    for from_little in [true, false] {
        let (mut w, there, here) = pinned_folder_in_little_ardia_too(Some("https://old.example/"));
        assert_eq!(homes(&w), [Some("https://old.example/".into())].into());
        w.open();
        w.act(Action::SetPinnedUrl {
            tab: if from_little { there } else { here },
            url: Some("https://new.example/".into()),
        });
        check_invariants(&w.state);
        assert_eq!(homes(&w), [Some("https://new.example/".into())].into());
    }
}

#[test]
fn the_first_page_of_a_blank_pin_is_its_address_in_little_ardia_too() {
    for from_little in [true, false] {
        let (mut w, there, here) = pinned_folder_in_little_ardia_too(None);
        let mut order = [there, here];
        if !from_little {
            order.reverse();
        }
        for (tab, url) in order
            .into_iter()
            .zip(["https://one.example/", "https://two.example/"])
        {
            w.act(Action::Navigate {
                tab,
                input: url.into(),
            });
            check_invariants(&w.state);
            assert_eq!(homes(&w), [Some("https://one.example/".into())].into());
        }
    }
}

#[test]
fn a_pin_put_back_in_a_main_window_takes_the_address_little_ardia_gave_it() {
    let (mut w, there, _) = pinned_folder_in_little_ardia_too(Some("https://old.example/"));
    let open = w.state.windows.values();
    let mains = open.filter(|w| w.kind == WindowKind::Main);
    let mains: Vec<WindowId> = mains.map(|w| w.id.clone()).collect();
    for window in mains {
        w.act(Action::CloseWindow { window });
    }
    w.act(Action::SetPinnedUrl {
        tab: there,
        url: Some("https://new.example/".into()),
    });
    let main = w.open();
    check_invariants(&w.state);
    let back = |t: &&TabId| w.state.in_pinned_container(t.as_str());
    assert_eq!(w.order(&main).iter().filter(back).count(), 1);
    assert_eq!(homes(&w), [Some("https://new.example/".into())].into());
}
