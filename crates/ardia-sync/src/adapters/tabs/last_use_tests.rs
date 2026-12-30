use std::time::Duration;

use ardia_state::actions::{Action, NewTab};
use ardia_state::{BrowserStore, IdGen, WindowId};
use serde_json::json;

use super::*;

const NOW: i64 = 1_800_000_000_000;
const PAGE: &str = "https://a.example/";

fn window_of(store: &BrowserStore, kind: WindowKind) -> InFront {
    let action = Action::OpenWindow {
        kind,
        profile: (kind == WindowKind::Main).then(ProfileId::default_profile),
        url: Some(PAGE.into()),
        frame: None,
    };
    let made = store.dispatch(action).expect("a window");
    InFront {
        window: made.window.expect("its id"),
        idle: Duration::ZERO,
    }
}

#[test]
fn only_the_page_shown_in_a_normal_window_of_this_profile_counts_as_used() {
    let store = BrowserStore::in_memory(BrowserState::default(), IdGen::with_launch("use"));
    let home = ProfileId::default_profile();
    let main = window_of(&store, WindowKind::Main);
    let private = window_of(&store, WindowKind::Incognito);
    let tab = NewTab {
        url: Some("https://b.example/".into()),
        ..NewTab::default()
    };
    let window = main.window.clone();
    let newest = store.dispatch(Action::NewTab { window, tab }).expect("tab");
    let state = store.snapshot();
    assert_eq!(page_in_front(&state, &home, &main), newest.tab);
    let hidden = state.windows[&private.window].profile_id.clone();
    for profile in [&home, &hidden] {
        assert_eq!(page_in_front(&state, profile, &private), None, "{profile}");
    }
    let work = ProfileId::new("work");
    assert_eq!(page_in_front(&state, &work, &main), None);
}

#[test]
fn the_time_told_is_never_later_than_a_real_use_of_the_first_page() {
    let page = |active: i64| {
        let (id, window) = (TabId::new("one"), WindowId::new("window"));
        let mut tab = Tab::new(id, window, ProfileId::default_profile(), PAGE, active);
        tab.last_active_at = active;
        tab
    };
    let told = |url: &str, at: i64| json!({ "tabs": [{ "u": url }], "a": at });
    let times = [NOW - 50, NOW - 20, NOW];
    for active in times {
        for seen in [None, Some(NOW - 50), Some(NOW - 20), Some(NOW)] {
            for at in [NOW - 50, NOW - 20, NOW, NOW + 90] {
                let same = last_use(&page(active), seen, Some(&told(PAGE, at)), NOW);
                let real = active.max(seen.unwrap_or(active));
                let earlier = if at <= NOW { at } else { real };
                assert_eq!(same, real.max(earlier));
                let other = told("https://b.example/", at);
                assert_eq!(last_use(&page(active), seen, Some(&other), NOW), real);
            }
            assert_eq!(
                last_use(&page(active), seen, None, NOW),
                active.max(seen.unwrap_or(active))
            );
        }
    }
}
