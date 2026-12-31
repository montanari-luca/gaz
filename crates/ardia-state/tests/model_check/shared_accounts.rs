use super::*;
use ardia_state::NewTab;
use ardia_state::actions::ProfilePatch;
use common::accounts::pages_with_another_account;

pub(super) fn check(before: &BrowserState, step: &Step, after: &BrowserState) {
    if let Step::Apply(action) = step {
        let changed = pages_with_another_account(before, action, after);
        assert!(changed.is_empty(), "{action:?} gave {changed:?} an account");
    }
}

fn share(profile: &ProfileId, share: bool) -> Action {
    Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            share_top_apps: Some(share),
            ..ProfilePatch::default()
        },
    }
}

fn is_tile(tab: &ardia_state::tabs::Tab) -> bool {
    tab.pin.as_ref().is_some_and(TabPin::is_tile)
}

fn moves(s: &BrowserState, a: &mut Vec<Action>) {
    if s.tabs.len() > 12 || s.closed.tabs.len() > 1 {
        return;
    }
    let others = s.profile_order.iter().skip(1);
    for profile in others.clone() {
        let shares = s.profiles[profile].share_top_apps;
        a.push(share(profile, !shares));
        a.push(Action::DeleteProfile {
            profile: profile.clone(),
        });
        if s.profiles[profile].data_id.is_none() {
            a.push(Action::ShareProfileData {
                profile: profile.clone(),
                with: s.profile_order[0].clone(),
            });
        }
    }
    for w in s.windows.values() {
        let front = s.focus_order.first() == Some(&w.id);
        let shown = |p: &&ProfileId| !front || **p == w.profile_id;
        for profile in s.profile_order.iter().filter(|p| !shown(p)) {
            a.push(Action::SwitchProfile {
                window: w.id.clone(),
                profile: profile.clone(),
            });
        }
        let here = w.tab_ids.iter().map(|id| &s.tabs[id]);
        let tiles = here.filter(|t| t.profile_id == w.profile_id && is_tile(t));
        let linked = s.tabs.values().any(|t| t.url == "https://link.test/");
        for (n, tile) in tiles.enumerate() {
            if w.active_tab() != Some(&tile.id) {
                a.push(Action::ActivateTab {
                    tab: tile.id.clone(),
                });
            }
            if !front || n > 0 {
                continue;
            }
            a.push(pin(&tile.id, None));
            if linked {
                continue;
            }
            a.push(Action::NewTab {
                window: w.id.clone(),
                tab: NewTab {
                    url: Some("https://link.test/".into()),
                    opener: Some(tile.id.clone()),
                    ..NewTab::default()
                },
            });
        }
    }
}

#[test]
fn shared_accounts() {
    let mut w = seed(2);
    let window = w.state.window_order[0].clone();
    let home = w.default_profile();
    w.act(create_profile());
    let work = w.state.profile_order[1].clone();
    w.act(share(&home, true));
    w.act(share(&work, true));
    let mail = w.order(&window)[0].clone();
    w.act(pin(&mail, Some(TabPin::TILE)));
    w.act(Action::SwitchProfile {
        window: window.clone(),
        profile: work,
    });
    let news = w.open_tab(&window, "https://news.test/");
    w.act(pin(&news, Some(TabPin::TILE)));
    w.act(open(WindowKind::Main));
    explore_with_relaunches(
        "shared accounts",
        w,
        moves,
        &[
            ("another profile's live page", |_, n| {
                let borrowed = |t: &Arc<ardia_state::tabs::Tab>| {
                    is_tile(t) && n.s.borrows_data(t) && t.page.has_page()
                };
                n.s.tabs.values().any(borrowed)
            }),
            ("a link with the tile's account", |_, n| {
                let link = |t: &Arc<ardia_state::tabs::Tab>| {
                    t.url == "https://link.test/" && n.s.borrows_data(t)
                };
                n.s.tabs.values().any(link)
            }),
            ("a profile left the others", |_, n| {
                n.s.profiles.values().any(|p| !p.share_top_apps)
            }),
            ("a tile whose profile is gone", |_, n| {
                n.s.profiles.len() == 1 && n.s.tabs.values().filter(|t| is_tile(t)).count() > 2
            }),
            ("one account for both", |_, n| {
                n.s.profiles.values().any(|p| p.data_id.is_some())
            }),
        ],
        Some(5),
    );
}
