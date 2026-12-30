use std::time::{Duration, Instant};

use ardia_state::ProfileId;
use ardia_state::actions::{Action, ProfilePatch};
use ardia_state::sync_api::{SyncState, relay_location};

use super::tests::{Host, relay_of};
use crate::rebase_tests::{create_profile, default_profile, del_profile};
use crate::tests::{Mac, mac, open_win};

const WORK: &str = "https://work.example/";

fn offered(device: &Mac) -> Vec<String> {
    let mut names: Vec<_> = device
        .engine
        .published()
        .view
        .remote_profiles
        .into_iter()
        .map(|profile| profile.name)
        .collect();
    names.sort();
    names
}

fn names(device: &Mac) -> Vec<String> {
    let state = device.store.snapshot();
    let mut names: Vec<_> = state
        .profiles
        .values()
        .filter(|profile| !profile.id.is_incognito())
        .map(|profile| profile.name.clone())
        .collect();
    names.sort();
    names
}

fn named(device: &Mac, name: &str) -> Option<ProfileId> {
    let state = device.store.snapshot();
    let found = state.profiles.values().find(|p| p.name == name);
    found.map(|profile| profile.id.clone())
}

fn share(device: &Mac, profile: &ProfileId, with: &ProfileId) {
    let act = Action::ShareProfileData {
        profile: profile.clone(),
        with: with.clone(),
    };
    device.store.dispatch(act).unwrap();
}

fn rename(device: &Mac, profile: &ProfileId, name: &str) {
    let act = Action::UpdateProfile {
        profile: profile.clone(),
        patch: ProfilePatch {
            name: Some(name.to_owned()),
            ..ProfilePatch::default()
        },
    };
    device.store.dispatch(act).unwrap();
}

fn joined(host: &Host, first: &Mac, name: &str) -> Mac {
    let phrase = first.engine.recovery_words().unwrap().join(" ");
    let device = mac(name);
    device
        .engine
        .enter_phrase(&relay_location(&host.address), &phrase)
        .unwrap();
    device
}

fn turn(device: &Mac) -> usize {
    device.cycles(1);
    device.engine.bring_profiles()
}

fn settle(devices: &[&Mac]) {
    for _ in 0..4 {
        for device in devices {
            turn(device);
        }
    }
}

#[test]
fn every_profile_of_the_first_computer_arrives_on_the_second_with_its_data() {
    for sharing in [false, true] {
        for before in [false, true] {
            let one = mac("One");
            let make = || {
                let made = ["Work", "Side"].map(|name| create_profile(&one.store, name));
                if sharing {
                    made.iter().for_each(|p| share(&one, p, &default_profile()));
                }
                let act = Action::UpdateProfile {
                    profile: made[0].clone(),
                    patch: ProfilePatch {
                        sync_tabs: Some(true),
                        ..ProfilePatch::default()
                    },
                };
                one.store.dispatch(act).unwrap();
                open_win(&one.store, &made[0], Some(WORK));
            };
            if before {
                make();
            }
            let host = relay_of(&one);
            settle(&[&one]);
            if !before {
                make();
                settle(&[&one]);
            }
            let two = joined(&host, &one, "Two");
            settle(&[&two, &one]);
            let case = format!("sharing {sharing}, made before sync {before}");
            assert_eq!(names(&two), names(&one), "{case}");
            assert!(
                offered(&two).is_empty() && offered(&one).is_empty(),
                "{case}"
            );
            let state = two.store.snapshot();
            for name in ["Work", "Side"] {
                let here = &state.profiles[&named(&two, name).unwrap()];
                let shared = here.data_id.as_deref() == Some("default");
                assert_eq!(shared, sharing, "{case}: {name}");
            }
            let tabs = two.engine.published().view.remote_tabs;
            let mut urls = tabs[&named(&two, "Work").unwrap()]
                .iter()
                .flat_map(|device| &device.tabs)
                .map(|tab| tab.url.as_str());
            assert!(urls.any(|url| url == WORK), "{case}");
        }
    }
}

#[test]
fn a_profile_made_later_arrives_and_one_deleted_here_stays_away_until_added_by_hand() {
    let one = mac("One");
    let host = relay_of(&one);
    let two = joined(&host, &one, "Two");
    settle(&[&one, &two]);
    create_profile(&one.store, "Later");
    settle(&[&one, &two]);
    assert_eq!(names(&two), names(&one));

    del_profile(&two.store, &named(&two, "Later").unwrap());
    settle(&[&two, &one]);
    assert_eq!(named(&two, "Later"), None);
    assert!(named(&one, "Later").is_some());
    assert_eq!(offered(&two), ["Later"]);

    let sync_id = two.engine.published().view.remote_profiles[0]
        .sync_id
        .clone();
    assert!(two.engine.add_remote_profile(&sync_id).is_some());
    settle(&[&two, &one]);
    assert_eq!(names(&two), names(&one));
    assert!(offered(&two).is_empty());

    del_profile(&one.store, &named(&one, "Later").unwrap());
    settle(&[&one, &two]);
    assert_eq!(named(&one, "Later"), None);
    assert!(named(&two, "Later").is_some());
}

#[test]
fn a_profile_nobody_has_any_more_never_comes_back() {
    let one = mac("One");
    create_profile(&one.store, "Gone");
    let host = relay_of(&one);
    settle(&[&one]);
    del_profile(&one.store, &named(&one, "Gone").unwrap());
    settle(&[&one]);
    let two = joined(&host, &one, "Two");
    settle(&[&two, &one]);
    assert_eq!(named(&two, "Gone"), None);
    assert_eq!(named(&one, "Gone"), None);
}

#[test]
fn a_profile_with_a_name_already_used_here_is_offered_and_not_doubled() {
    let one = mac("One");
    let host = relay_of(&one);
    let two = joined(&host, &one, "Two");
    settle(&[&one, &two]);
    create_profile(&one.store, "Work");
    let here = create_profile(&two.store, "work");
    settle(&[&one, &two]);
    assert_eq!(offered(&two), ["Work"]);
    assert_eq!(offered(&one), ["work"]);
    rename(&two, &here, "Mine");
    settle(&[&two, &one]);
    assert_eq!(names(&two), names(&one));
    assert!(offered(&two).is_empty() && offered(&one).is_empty());
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    One,
    Two,
    Delete,
    TurnOff,
}

const STEPS: [Step; 4] = [Step::One, Step::Two, Step::Delete, Step::TurnOff];

fn stays_away_after(order: &[Step]) {
    let folder = crate::tests::tmp();
    let one = mac("One");
    create_profile(&one.store, "Work");
    let path = one.turn_on_dir(folder.path());
    let two = mac("Two");
    two.engine.enter_phrase(&path, &one.words()).unwrap();
    settle(&[&two, &one]);
    assert!(named(&two, "Work").is_some());
    for step in order {
        let here = named(&two, "Work");
        match (step, here) {
            (Step::One, _) => drop(turn(&one)),
            (Step::Two, _) => drop(turn(&two)),
            (Step::Delete, Some(here)) => del_profile(&two.store, &here),
            (Step::TurnOff, Some(here)) => drop(two.engine.set_profile_synced(&here, false)),
            (_, None) => {}
        }
    }
    settle(&[&two, &one]);
    assert_eq!(named(&two, "Work"), None, "{order:?}");
    assert!(named(&one, "Work").is_some(), "{order:?}");
}

#[test]
fn a_profile_turned_off_or_deleted_in_any_order_never_returns_uninvited() {
    let orders: Vec<Vec<Step>> = (0..STEPS.len().pow(4))
        .map(|code| {
            (0..4)
                .map(|at| STEPS[code / STEPS.len().pow(at) % STEPS.len()])
                .collect::<Vec<_>>()
        })
        .filter(|order| {
            let deleted = order.iter().position(|step| *step == Step::Delete);
            deleted.is_some_and(|at| {
                order[at + 1..]
                    .iter()
                    .all(|step| matches!(step, Step::One | Step::Two))
            })
        })
        .collect();
    assert_eq!(orders.len(), 65);
    std::thread::scope(|scope| {
        for part in orders.chunks(orders.len().div_ceil(6)) {
            scope.spawn(|| part.iter().for_each(|order| stays_away_after(order)));
        }
    });
}

#[test]
fn the_sync_loop_brings_profiles_by_itself() {
    let one = mac("One");
    for name in ["Work", "Side"] {
        create_profile(&one.store, name);
    }
    let host = relay_of(&one);
    settle(&[&one]);
    let two = joined(&host, &one, "Two");
    two.engine.start_loop();
    let deadline = Instant::now() + Duration::from_secs(30);
    while names(&two) != names(&one) || two.engine.status().state != SyncState::Updated {
        assert!(Instant::now() < deadline, "{:?}", names(&two));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(two.engine.shutdown_within(Duration::from_secs(30)));
}
