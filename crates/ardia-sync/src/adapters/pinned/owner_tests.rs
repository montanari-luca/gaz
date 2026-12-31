use std::collections::BTreeMap;

use ardia_state::actions::{Action, NewTab, ProfilePatch};
use ardia_state::model::TabPin;
use ardia_state::{BrowserState, ProfileId, TabId};
use tempfile::TempDir;

use crate::rebase_tests::{create_profile, default_profile};
use crate::tests::{Mac, cycle, mac, open_win, pstr, tmp};

const MAIL: &str = "https://mail.example/";
const CHAT: &str = "https://chat.example/";

type Accounts = BTreeMap<String, Vec<String>>;

fn name_of(s: &BrowserState, profile: &ProfileId) -> String {
    s.profiles[profile].name.clone()
}

fn named(m: &Mac, name: &str) -> ProfileId {
    let s = m.store.snapshot();
    let found = s.profiles.values().find(|p| p.name == name);
    found
        .unwrap_or_else(|| panic!("{} has {name}", m.name))
        .id
        .clone()
}

fn accounts(m: &Mac, profile: &ProfileId) -> Accounts {
    let s = m.store.snapshot();
    let mut found: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut note = |home: &str, key: &str, owner: &ProfileId| {
        let keys = found.entry(home.to_owned()).or_default();
        keys.insert(key.to_owned(), name_of(&s, owner));
    };
    for t in s.tabs.values() {
        if t.profile_id == *profile && t.pin.as_ref().is_some_and(TabPin::is_tile) {
            note(t.pin_home(), t.pin_key(), t.page_profile());
        }
    }
    for pin in s
        .persisted
        .parked_pins
        .get(profile)
        .iter()
        .flat_map(|park| &park.tabs)
    {
        note(&pin.snapshot.url, &pin.id, pin.snapshot.page_profile());
    }
    let sorted = |keys: BTreeMap<String, String>| {
        let mut owners: Vec<String> = keys.into_values().collect();
        owners.sort();
        owners
    };
    found
        .into_iter()
        .map(|(url, keys)| (url, sorted(keys)))
        .collect()
}

fn owned(tiles: &[(&str, &[&str])]) -> Accounts {
    let owners = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    tiles
        .iter()
        .map(|(url, names)| ((*url).to_owned(), owners(names)))
        .collect()
}

fn share(m: &Mac, profile: &ProfileId, on: bool) {
    let patch = ProfilePatch {
        share_top_apps: Some(on),
        ..ProfilePatch::default()
    };
    let profile = profile.clone();
    m.store
        .dispatch(Action::UpdateProfile { profile, patch })
        .unwrap();
}

fn pin(m: &Mac, profile: &ProfileId, url: &str) -> TabId {
    let shown = m.store.snapshot().main_window_for(Some(profile)).cloned();
    let window = shown.unwrap_or_else(|| open_win(&m.store, profile, None));
    let tab = NewTab {
        url: Some(url.into()),
        profile: Some(profile.clone()),
        pin: Some(TabPin::TILE),
        ..NewTab::default()
    };
    let made = m.store.dispatch(Action::NewTab { window, tab }).unwrap();
    let tab = made.tab.unwrap();
    let s = m.store.snapshot();
    assert_eq!(
        s.tabs[&tab].page_profile(),
        profile,
        "pinned in its profile"
    );
    tab
}

fn with_profiles(name: &str, others: &[&str]) -> Mac {
    let m = mac(name);
    open_win(&m.store, &default_profile(), None);
    share(&m, &default_profile(), true);
    for other in others {
        let made = create_profile(&m.store, other);
        share(&m, &made, true);
    }
    m
}

fn join(a: &Mac, b: &Mac) -> TempDir {
    let folder = tmp();
    let path = pstr(folder.path());
    a.engine.turn_on(&path).unwrap();
    a.cycles(2);
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    settle(a, b);
    folder
}

fn settle(a: &Mac, b: &Mac) {
    for _ in 0..5 {
        cycle(&[b, a]);
    }
}

fn everywhere(m: &Mac, expected: &Accounts, when: &str) {
    let s = m.store.snapshot();
    for profile in s.profile_order.iter() {
        let place = format!("{when}: {} in {}", m.name, name_of(&s, profile));
        assert_eq!(accounts(m, profile), *expected, "{place}");
    }
}

fn first_name(m: &Mac) -> String {
    name_of(&m.store.snapshot(), &default_profile())
}

#[test]
fn a_tile_keeps_its_account_on_every_computer() {
    let (a, b) = (with_profiles("a", &["Work"]), with_profiles("b", &["Work"]));
    pin(&a, &named(&a, "Work"), MAIL);
    pin(&a, &default_profile(), CHAT);
    let home = first_name(&a);
    let _folder = join(&a, &b);
    let expected = owned(&[(MAIL, &["Work"]), (CHAT, &[&home])]);
    everywhere(&a, &expected, "joined");
    everywhere(&b, &expected, "joined");

    pin(&b, &named(&b, "Work"), CHAT);
    settle(&a, &b);
    let expected = owned(&[(MAIL, &["Work"]), (CHAT, &[&home, "Work"])]);
    everywhere(&a, &expected, "pinned on the other computer");
    everywhere(&b, &expected, "pinned on the other computer");
}

#[test]
fn computers_that_already_had_the_same_tiles_join_with_one_of_each_account() {
    let (a, b) = (with_profiles("a", &["Work"]), with_profiles("b", &["Work"]));
    for m in [&a, &b] {
        pin(m, &default_profile(), MAIL);
        pin(m, &named(m, "Work"), MAIL);
        pin(m, &named(m, "Work"), CHAT);
    }
    let home = first_name(&a);
    let _folder = join(&a, &b);
    let expected = owned(&[(MAIL, &[&home, "Work"]), (CHAT, &["Work"])]);
    everywhere(&a, &expected, "joined");
    everywhere(&b, &expected, "joined");
}

#[test]
fn a_tile_waits_for_its_profile_and_never_gives_its_account_away_meanwhile() {
    let a = with_profiles("a", &["Other", "Work"]);
    let b = with_profiles("b", &["Other"]);
    pin(&a, &named(&a, "Work"), MAIL);
    let expected = owned(&[(MAIL, &["Work"])]);
    let _folder = join(&a, &b);
    everywhere(&a, &expected, "before the profile arrives");
    let s = b.store.snapshot();
    for profile in s.profile_order.iter() {
        let own = name_of(&s, profile);
        let waiting = owned(&[(MAIL, &[&own])]);
        assert_eq!(accounts(&b, profile), waiting, "waiting in {own}");
    }

    let work = {
        let doc = a.engine.doc.lock();
        doc.profiles[named(&a, "Work").as_str()].sync_id.clone()
    };
    b.engine.add_remote_profile(&work).unwrap();
    settle(&a, &b);
    everywhere(&a, &expected, "after the profile arrives");
    everywhere(&b, &expected, "after the profile arrives");
}

#[test]
fn profiles_that_stop_sharing_and_start_again_agree_on_every_computer() {
    let (a, b) = (with_profiles("a", &["Work"]), with_profiles("b", &["Work"]));
    pin(&a, &named(&a, "Work"), MAIL);
    let home = first_name(&a);
    let _folder = join(&a, &b);
    let profiles = |m: &Mac| [default_profile(), named(m, "Work")];
    for profile in profiles(&b) {
        share(&b, &profile, false);
    }
    settle(&a, &b);
    for m in [&a, &b] {
        for (profile, own) in profiles(m).iter().zip([home.as_str(), "Work"]) {
            let place = format!("{} in {own}", m.name);
            assert_eq!(accounts(m, profile), owned(&[(MAIL, &[own])]), "{place}");
        }
    }

    for profile in profiles(&b) {
        share(&b, &profile, true);
    }
    settle(&a, &b);
    let expected = owned(&[(MAIL, &[&home])]);
    everywhere(&a, &expected, "sharing again");
    everywhere(&b, &expected, "sharing again");
}

#[test]
fn a_computer_with_an_older_gaz_never_takes_a_tiles_account_away() {
    let (a, b) = (with_profiles("a", &["Work"]), with_profiles("b", &["Work"]));
    let tile = pin(&a, &named(&a, "Work"), MAIL);
    let key = a.store.snapshot().tabs[&tile].pin_key().to_owned();
    b.engine.hooks.lock().no_tile_owners = true;
    let _folder = join(&a, &b);
    let expected = owned(&[(MAIL, &["Work"])]);
    everywhere(&a, &expected, "joined");

    let s = b.store.snapshot();
    let renamed = s.tabs.values().find(|tab| tab.pin_key() == key).unwrap();
    let title = Some("Post".to_owned());
    let tab = renamed.id.clone();
    b.store.dispatch(Action::RenameTab { tab, title }).unwrap();
    settle(&a, &b);
    everywhere(&a, &expected, "renamed by the older one");
    let s = a.store.snapshot();
    assert_eq!(s.tabs[&tile].custom_title.as_deref(), Some("Post"));

    b.engine.hooks.lock().no_tile_owners = false;
    settle(&a, &b);
    everywhere(&a, &expected, "updated");
    everywhere(&b, &expected, "updated");
}
