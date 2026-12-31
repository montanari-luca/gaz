use std::collections::HashSet;

use ardia_engine::EngineProfileId;
use ardia_state::windows::BrowserWindow;
use ardia_state::{BrowserState, ProfileId, TabId, WindowId};

use crate::coordinator::AppCoordinator;
use crate::reconcile::canonical_profile_folder;

pub(crate) struct LinkHome {
    pub(crate) profile: ProfileId,
    pub(crate) owner: Option<ProfileId>,
}

pub(crate) fn lent_engine_profiles(state: &BrowserState) -> HashSet<String> {
    state
        .windows
        .values()
        .flat_map(|window| {
            window
                .tab_ids
                .iter()
                .filter_map(|id| state.tab(id.as_str()))
                .filter(|tab| tab.profile_id == window.profile_id && state.borrows_data(tab))
                .filter(|tab| {
                    tab.live.engine_tab_id.is_some() || window.active_tab() == Some(&tab.id)
                })
        })
        .map(|tab| canonical_profile_folder(state, tab.page_profile()))
        .collect()
}

pub(crate) fn strip_index(state: &BrowserState, tab: &ardia_state::tabs::Tab) -> usize {
    let Some(window) = state.window(tab.window_id.as_str()) else {
        return 0;
    };
    window
        .tab_ids
        .iter()
        .take_while(|id| **id != tab.id)
        .filter_map(|id| state.tab(id.as_str()))
        .filter(|before| before.page_profile() == tab.page_profile())
        .count()
}

pub(crate) fn uses_data_of(tab: &ardia_state::tabs::Tab, profile: &ProfileId) -> bool {
    let owner = tab.page_profile();
    owner == profile || (owner.is_incognito() && owner.incognito_original() == *profile)
}

impl AppCoordinator {
    pub(crate) fn profile_to_front<'a>(
        &self,
        state: &'a BrowserState,
        window: &'a BrowserWindow,
    ) -> &'a ProfileId {
        let front = state.front_profile(window);
        if front == &window.profile_id {
            return front;
        }
        let _ = self.resolve_profile(&window.profile_id);
        if self.profile_unreachable(state, front) {
            return &window.profile_id;
        }
        front
    }

    pub(crate) fn space_sharing_engine_profile(
        &self,
        owner: ProfileId,
        engine_profile: Option<EngineProfileId>,
        opener: Option<&TabId>,
        window: &WindowId,
    ) -> LinkHome {
        let state = self.store().snapshot();
        let opener = opener.and_then(|tab| state.tab(tab.as_str()));
        let listed = state.window(window.as_str());
        let front = listed.map(|window| (&window.profile_id, state.front_profile(window)));
        let candidates = opener
            .map(|tab| (&tab.profile_id, tab.page_profile()))
            .into_iter()
            .chain(listed.map(|window| (&window.profile_id, &window.profile_id)))
            .chain(front);
        let owner_folder = state
            .profiles
            .contains_key(&owner)
            .then(|| canonical_profile_folder(&state, &owner));
        let bridge = self.bridge.lock();
        let shares = |profile: &ProfileId| {
            *profile == owner
                || engine_profile.is_some_and(|id| bridge.profiles.engine_of(profile) == Some(id))
                || owner_folder.as_deref().is_some_and(|folder| {
                    !profile.is_incognito()
                        && state.profiles.contains_key(profile)
                        && canonical_profile_folder(&state, profile) == folder
                })
        };
        let chosen = candidates
            .into_iter()
            .find(|(_, page)| shares(page))
            .map(|(listed, page)| LinkHome {
                profile: listed.clone(),
                owner: (page != listed).then(|| page.clone()),
            });
        drop(bridge);
        let Some(chosen) = chosen else {
            return LinkHome {
                profile: owner,
                owner: None,
            };
        };
        if chosen.profile != owner {
            ardia_telemetry::counts::count("page_tabs_kept_in_their_space");
        }
        chosen
    }
}

#[cfg(test)]
mod tests;
