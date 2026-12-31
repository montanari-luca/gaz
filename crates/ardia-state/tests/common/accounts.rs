use ardia_state::actions::Action;
use ardia_state::ids::{ContainerId, ProfileId, TabId};
use ardia_state::model::TabPin;
use ardia_state::pin_share::same_top_app;
use ardia_state::state::BrowserState;
use ardia_state::tabs::Tab;
use std::collections::HashMap;
use std::sync::Arc;

fn check_account(
    s: &BrowserState,
    name: &str,
    listed: &ProfileId,
    owner: Option<&ProfileId>,
    container: Option<&ContainerId>,
) {
    if let Some(owner) = owner {
        assert!(s.profiles.contains_key(owner), "{name}: {owner} is gone");
        assert!(!listed.is_incognito(), "{name} is private and has an owner");
        assert_ne!(owner, listed, "{name} names its own profile as owner");
        let redundant = s.same_data(listed, owner) && container.is_none();
        assert!(!redundant, "{name}: {owner} has the same data as {listed}");
    }
    if let Some(container) = container {
        let owner = &s.profiles[owner.unwrap_or(listed)];
        let known = owner.container(container).is_some();
        assert!(known, "{name}: {} has no {container}", owner.id);
    }
}

pub fn check_accounts(s: &BrowserState) {
    for (id, t) in s.tabs.iter() {
        let owner = t.data_profile_id.as_ref();
        let name = format!("tab {id}");
        check_account(s, &name, &t.profile_id, owner, t.container_id.as_ref());
    }
    let is_tile = |t: &&Arc<Tab>| t.pin.as_ref().is_some_and(TabPin::is_tile);
    let mut first: HashMap<&str, &Arc<Tab>> = HashMap::new();
    for tile in s.tabs.values().filter(is_tile) {
        let known = *first.entry(tile.pin_key()).or_insert(tile);
        if same_top_app(s, known, tile) {
            let same = s.same_account(known, tile);
            assert!(same, "{} and {} use two accounts", known.id, tile.id);
        }
    }
    for (profile, park) in &s.persisted.parked_pins {
        for pin in &park.tabs {
            let (id, snapshot) = (&pin.id, &pin.snapshot);
            if !s.profiles.contains_key(profile) || snapshot.profile_id != *profile {
                continue;
            }
            let owner = snapshot.data_profile_id.as_ref();
            let name = format!("parked pin {id}");
            check_account(s, &name, profile, owner, snapshot.container_id.as_ref());
            let Some(tile) = first.get(id.as_str()) else {
                continue;
            };
            let shares = |p: &ProfileId| s.profiles.get(p).is_some_and(|p| p.share_top_apps);
            let shared = shares(profile) && shares(&tile.profile_id);
            let is_tile = snapshot.pin.as_ref().is_some_and(TabPin::is_tile);
            if shared && is_tile && pin.group_id.is_none() {
                let same = s.same_data(snapshot.page_profile(), tile.page_profile());
                assert!(same, "parked {id} and {} use two accounts", tile.id);
                assert_eq!(snapshot.container_id, tile.container_id, "parked {id}");
            }
        }
    }
}

fn chooses_an_account(action: &Action) -> bool {
    matches!(
        action,
        Action::MoveTabsToProfile { .. }
            | Action::DropTabsInProfile { .. }
            | Action::MoveGroupToProfile { .. }
            | Action::DeleteProfile { .. }
            | Action::UpdateProfile { .. }
            | Action::ShareProfileData { .. }
            | Action::MoveTabToContainer { .. }
            | Action::DeleteContainer { .. }
            | Action::RestoreLayout { .. }
    )
}

pub fn pages_with_another_account(
    before: &BrowserState,
    action: &Action,
    after: &BrowserState,
) -> Vec<TabId> {
    if chooses_an_account(action) {
        return Vec::new();
    }
    let live = before.tabs.values().filter(|t| t.page.has_page());
    let changed = live.filter(|was| {
        let now = after.tabs.get(&was.id).filter(|now| now.page.has_page());
        now.is_some_and(|now| {
            before.engine_profile_of(was) != after.engine_profile_of(now)
                || was.container_id != now.container_id
        })
    });
    changed.map(|t| t.id.clone()).collect()
}
