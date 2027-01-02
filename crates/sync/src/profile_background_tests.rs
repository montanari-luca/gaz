use state::ProfileId;
use state::actions::{Action, ProfilePatch};

use super::rebase_tests::{create_profile, default_profile};
use super::tests::{Mac, mac, tmp};

fn choose(mac: &Mac, profile: &ProfileId, background: Option<&str>) {
    let patch = ProfilePatch {
        new_tab_background: Some(background.map(str::to_owned)),
        ..ProfilePatch::default()
    };
    mac.store
        .dispatch(Action::UpdateProfile {
            profile: profile.clone(),
            patch,
        })
        .unwrap();
}

fn shown(mac: &Mac, profile: &ProfileId) -> Option<String> {
    mac.store.snapshot().profiles[profile]
        .new_tab_background
        .clone()
}

fn settle(a: &Mac, b: &Mac) {
    for _ in 0..3 {
        a.cycles(1);
        b.cycles(1);
    }
}

#[test]
fn a_joining_computer_takes_the_animated_background_and_keeps_following_it() {
    let profile = default_profile();
    let (folder, a, b) = (tmp(), mac("background-a"), mac("background-b"));
    choose(&a, &profile, Some("ember-sky"));
    choose(&b, &profile, Some("polar-night"));
    let path = a.turn_on_dir(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    settle(&a, &b);
    assert_eq!(shown(&b, &profile).as_deref(), Some("ember-sky"));
    assert_eq!(shown(&a, &profile).as_deref(), Some("ember-sky"));

    choose(&b, &profile, Some("from-a-newer-build"));
    settle(&b, &a);
    assert_eq!(shown(&a, &profile).as_deref(), Some("from-a-newer-build"));

    choose(&a, &profile, None);
    settle(&a, &b);
    assert_eq!(shown(&b, &profile), None);
    assert_eq!(shown(&a, &profile), None);
}

#[test]
fn a_background_chosen_before_this_record_existed_reaches_computers_already_in_sync() {
    let profile = default_profile();
    let (folder, a, b) = (tmp(), mac("late-a"), mac("late-b"));
    let path = a.turn_on_dir(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    settle(&a, &b);
    choose(&a, &profile, Some("ember-sky"));
    settle(&a, &b);
    assert_eq!(shown(&b, &profile).as_deref(), Some("ember-sky"));
}

#[test]
fn a_profile_added_from_sync_arrives_with_its_background() {
    let (folder, a, b) = (tmp(), mac("added-a"), mac("added-b"));
    let work = create_profile(&a.store, "Work");
    choose(&a, &work, Some("ember-sky"));
    let path = a.turn_on_dir(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    settle(&a, &b);
    b.engine.bring_profiles();
    settle(&a, &b);
    let state = b.store.snapshot();
    let arrived = state
        .profiles
        .values()
        .find(|p| p.name == "Work")
        .expect("the profile arrived");
    assert_eq!(arrived.new_tab_background.as_deref(), Some("ember-sky"));
    assert_eq!(shown(&a, &work).as_deref(), Some("ember-sky"));
}
