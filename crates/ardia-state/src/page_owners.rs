use std::collections::HashMap;
use std::sync::Arc;

use crate::actions::is_parked_tile;
use crate::ids::{ContainerId, ProfileId};
use crate::model::TabPage;
use crate::pin_share::is_top_app;
use crate::profile_circles::top_app_siblings;
use crate::profiles::Profile;
use crate::state::BrowserState;
use crate::tabs::{Tab, TabSnapshot};
use crate::windows::BrowserWindow;
use indexmap::IndexMap;

fn other_than(owner: &ProfileId, listed: &ProfileId) -> Option<ProfileId> {
    (owner != listed).then(|| owner.clone())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PagePlace {
    pub owner: Option<ProfileId>,
    pub container: Option<ContainerId>,
}

impl Tab {
    pub fn page_profile(&self) -> &ProfileId {
        self.data_profile_id.as_ref().unwrap_or(&self.profile_id)
    }

    pub(crate) fn take_account(&mut self, from: &Tab) {
        self.data_profile_id = other_than(from.page_profile(), &self.profile_id);
        self.container_id = from.container_id.clone();
    }

    pub(crate) fn set_page_place(&mut self, place: PagePlace) {
        self.data_profile_id = place.owner;
        self.container_id = place.container;
    }

    pub(crate) fn is_at(&self, place: &PagePlace) -> bool {
        self.data_profile_id == place.owner && self.container_id == place.container
    }

    pub(crate) fn leave_account(&mut self) {
        self.page = if self.page.has_page() && !self.url.is_empty() {
            TabPage::loaded_at(&self.url)
        } else {
            TabPage {
                wake: None,
                ..self.page.clone()
            }
        };
    }
}

impl TabSnapshot {
    pub fn page_profile(&self) -> &ProfileId {
        self.data_profile_id.as_ref().unwrap_or(&self.profile_id)
    }

    pub(crate) fn set_page_place(&mut self, place: PagePlace) {
        self.data_profile_id = place.owner;
        self.container_id = place.container;
    }

    pub(crate) fn is_at(&self, place: &PagePlace) -> bool {
        self.data_profile_id == place.owner && self.container_id == place.container
    }
}

pub(crate) struct SavedAccounts<'a> {
    profiles: &'a IndexMap<ProfileId, Profile>,
    heir: Option<ProfileId>,
}

impl<'a> SavedAccounts<'a> {
    pub(crate) fn of(
        profiles: &'a IndexMap<ProfileId, Profile>,
        default_profile: &str,
    ) -> SavedAccounts<'a> {
        let heir = Some(ProfileId::new(default_profile))
            .filter(|id| profiles.contains_key(id))
            .or_else(|| profiles.keys().next().cloned());
        SavedAccounts { profiles, heir }
    }

    pub(crate) fn settle(
        &self,
        listed: &ProfileId,
        owner: &mut Option<ProfileId>,
        container: &mut Option<ContainerId>,
    ) {
        let is_gone = |o: &ProfileId| !self.profiles.contains_key(o);
        if owner.as_ref().is_some_and(is_gone) {
            owner.clone_from(&self.heir);
            *container = None;
        }
        owner.take_if(|o| o == listed || listed.is_incognito());
        let page_profile = self.profiles.get(owner.as_ref().unwrap_or(listed));
        container.take_if(|c| page_profile.is_none_or(|p| p.container(c).is_none()));
    }
}

impl BrowserState {
    pub fn data_key<'a>(&'a self, profile: &'a ProfileId) -> &'a str {
        self.profiles
            .get(profile)
            .and_then(|p| p.data_id.as_deref())
            .unwrap_or(profile.as_str())
    }

    pub fn same_data(&self, a: &ProfileId, b: &ProfileId) -> bool {
        a == b || self.data_key(a) == self.data_key(b)
    }

    pub fn same_account(&self, a: &Tab, b: &Tab) -> bool {
        a.container_id == b.container_id && self.same_data(a.page_profile(), b.page_profile())
    }

    pub fn engine_profile_of(&self, tab: &Tab) -> String {
        self.engine_profile(tab.page_profile())
    }

    pub fn front_profile<'a>(&'a self, window: &'a BrowserWindow) -> &'a ProfileId {
        self.active_tab(window.id.as_str())
            .filter(|tab| tab.profile_id == window.profile_id && self.borrows_data(tab))
            .map_or(&window.profile_id, |tab| tab.page_profile())
    }

    pub fn borrows_data(&self, tab: &Tab) -> bool {
        !self.same_data(&tab.profile_id, tab.page_profile())
    }

    pub(crate) fn owns_container(&self, profile: &ProfileId, container: &ContainerId) -> bool {
        let owner = self.profiles.get(profile);
        owner.is_some_and(|p| p.container(container).is_some())
    }

    pub(crate) fn page_place(
        &self,
        listed: &ProfileId,
        owner: &ProfileId,
        container: Option<ContainerId>,
    ) -> PagePlace {
        let container = container.filter(|c| self.owns_container(owner, c));
        let same_data = self.same_data(listed, owner);
        let known = !listed.is_incognito() && self.profiles.contains_key(owner);
        let owned = |c: &ContainerId| self.owns_container(listed, c);
        let needed = !same_data || !container.as_ref().is_none_or(owned);
        let owner = other_than(owner, listed).filter(|_| known && needed);
        let container = container.filter(|_| owner.is_some() || same_data);
        PagePlace { owner, container }
    }

    pub(crate) fn page_place_in(&self, listed: &ProfileId, tab: &Tab) -> PagePlace {
        self.page_place(listed, tab.page_profile(), tab.container_id.clone())
    }

    pub(crate) fn listed_in(&self, profile: &ProfileId, tab: &Tab) -> Tab {
        let mut listed = Tab {
            profile_id: profile.clone(),
            ..tab.clone()
        };
        listed.set_page_place(self.page_place_in(profile, tab));
        listed
    }

    pub fn tile_owners(&self, profile: &ProfileId) -> HashMap<String, ProfileId> {
        let open = self.tabs.values();
        let open = open
            .filter(|tab| tab.profile_id == *profile && is_top_app(tab))
            .map(|tab| (tab.pin_key().to_owned(), tab.page_profile().clone()));
        let parked = self.persisted.parked_pins.get(profile);
        parked
            .into_iter()
            .flat_map(|park| &park.tabs)
            .filter(|pin| is_parked_tile(pin))
            .map(|pin| (pin.id.clone(), pin.snapshot.page_profile().clone()))
            .chain(open)
            .collect()
    }

    pub fn with_tile_owner(
        &self,
        listed: &ProfileId,
        key: &str,
        owner: &ProfileId,
    ) -> Option<BrowserState> {
        let mut listing = top_app_siblings(self, listed);
        listing.push(listed.clone());
        let same_page = |was: &ProfileId, container: &Option<ContainerId>, place: &PagePlace| {
            self.same_data(was, owner) && *container == place.container
        };
        let mut next = self.clone();
        let mut moved = false;
        for tab in self.tabs.values() {
            if !is_top_app(tab) || tab.pin_key() != key || !listing.contains(&tab.profile_id) {
                continue;
            }
            let place = self.page_place(&tab.profile_id, owner, tab.container_id.clone());
            if tab.is_at(&place) {
                continue;
            }
            let Some(changed) = Arc::make_mut(&mut next.tabs).get_mut(&tab.id) else {
                continue;
            };
            let changed = Arc::make_mut(changed);
            if !same_page(tab.page_profile(), &tab.container_id, &place) {
                changed.leave_account();
            }
            changed.set_page_place(place);
            moved = true;
        }
        for profile in &listing {
            let Some(park) = self.persisted.parked_pins.get(profile) else {
                continue;
            };
            let mut park = park.clone();
            let mut parked = false;
            for pin in &mut park.tabs {
                let snapshot = &pin.snapshot;
                let place = self.page_place(profile, owner, snapshot.container_id.clone());
                if pin.id != key || !is_parked_tile(pin) || snapshot.is_at(&place) {
                    continue;
                }
                if !same_page(snapshot.page_profile(), &snapshot.container_id, &place) {
                    pin.restore_from = None;
                }
                pin.snapshot.set_page_place(place);
                parked = true;
            }
            if parked {
                let persisted = Arc::make_mut(&mut next.persisted);
                persisted.parked_pins.insert(profile.clone(), park);
                moved = true;
            }
        }
        moved.then_some(next)
    }

    pub(crate) fn heir_of_data(
        &self,
        leaving: &ProfileId,
        stays: impl Fn(&ProfileId) -> bool,
    ) -> Option<ProfileId> {
        let mut left = self.profile_order.iter().filter(|p| *p != leaving);
        left.find(|p| stays(p) && self.same_data(p, leaving))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{TabId, WindowId};

    fn profiles() -> BrowserState {
        let mut state = BrowserState::default();
        let shared = [("work", None), ("side", Some("work")), ("home", None)];
        for (id, data) in shared {
            let id = ProfileId::new(id);
            let mut profile = Profile::new(id.clone(), "x", ardia_theme::ProfileColor::Plum, 0);
            profile.data_id = data.map(str::to_owned);
            Arc::make_mut(&mut state.profiles).insert(id.clone(), Arc::new(profile));
            Arc::make_mut(&mut state.profile_order).push(id);
        }
        state
    }

    #[test]
    fn a_page_belongs_to_another_profile_only_when_its_data_or_container_does() {
        let state = profiles();
        let id = |name: &str| ProfileId::new(name);
        let owner =
            |listed: &str, owner: &str| state.page_place(&id(listed), &id(owner), None).owner;
        assert_eq!(owner("home", "work"), Some(id("work")));
        assert_eq!(owner("work", "work"), None);
        assert_eq!(owner("side", "work"), None);
        assert_eq!(owner("home", "gone"), None);
        assert_eq!(owner("incognito:w@home", "work"), None);
        let banking = state.profiles["work"].containers[2].id.clone();
        let walled = state.page_place(&id("side"), &id("work"), Some(banking.clone()));
        assert_eq!(walled.owner, Some(id("work")));
        assert_eq!(walled.container, Some(banking.clone()));
        let private = state.page_place(&id("incognito:w@home"), &id("work"), Some(banking));
        assert_eq!(private, PagePlace::default());
        assert_eq!(state.heir_of_data(&id("work"), |_| true), Some(id("side")));
        assert_eq!(state.heir_of_data(&id("work"), |p| *p != id("side")), None);
        assert_eq!(state.heir_of_data(&id("home"), |_| true), None);
    }

    #[test]
    fn listing_a_tab_elsewhere_keeps_whose_page_it_is() {
        let state = profiles();
        let id = |name: &str| ProfileId::new(name);
        let tab = Tab::new(TabId::new("t"), WindowId::new("w"), id("work"), "", 0);
        let there = state.listed_in(&id("home"), &tab);
        assert_eq!(there.profile_id, id("home"));
        assert_eq!(there.page_profile(), &id("work"));
        assert_eq!(there.snapshot().page_profile(), &id("work"));
        assert!(state.same_account(&tab, &there) && state.borrows_data(&there));
        let back = state.listed_in(&id("work"), &there);
        assert_eq!(back.data_profile_id, None);
        assert_eq!(back.page_profile(), &id("work"));
        let circle = state.listed_in(&id("side"), &there);
        assert_eq!(circle.data_profile_id, None);
        assert!(state.same_account(&circle, &tab) && !state.borrows_data(&circle));
    }
}
