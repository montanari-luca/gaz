use super::*;

pub(super) struct Place {
    id: TabId,
    listed: Option<(ProfileId, String)>,
}

impl Tx<'_> {
    pub(super) fn kept_pin_key(
        &self,
        tab: &Tab,
        spec: &saved_layout::LayoutTab,
        pinned: bool,
    ) -> Option<String> {
        let key = spec
            .pin_key
            .as_deref()
            .filter(|k| pinned && !k.is_empty())?;
        let mirrors_pins = |window: &WindowId| {
            let window = self.s.windows.get(window);
            window.is_some_and(|w| w.kind == WindowKind::Main)
        };
        let is_same_pin_in_another_window = |t: &Tab| {
            t.window_id != tab.window_id
                && mirrors_pins(&t.window_id)
                && mirrors_pins(&tab.window_id)
                && t.pin.is_some()
                && tab.pin.is_some()
                && t.pin_home() == tab.pin_home()
                && self.s.same_account(t, tab)
        };
        let taken = self.s.tabs.values().any(|t| {
            t.profile_id == tab.profile_id
                && (t.pin_key() == key || t.id.as_str() == key)
                && !is_same_pin_in_another_window(t)
        });
        if taken {
            return None;
        }
        super::pin_mirror::key_field(tab.id.as_str(), key)
    }

    pub(super) fn place_of(&self, id: &TabId) -> Place {
        let tab = self.s.tabs.get(id);
        Place {
            id: id.clone(),
            listed: tab.map(|t| (t.profile_id.clone(), t.pin_key().to_owned())),
        }
    }

    pub(super) fn held_here(&self, window: &WindowId, place: &Place) -> TabId {
        let is_in_place = |t: &Tab| {
            let listed = place.listed.as_ref();
            t.window_id == *window
                && listed
                    .is_some_and(|(profile, key)| t.profile_id == *profile && t.pin_key() == key)
        };
        let stays = self.s.tabs.get(&place.id).is_some_and(|t| is_in_place(t));
        let listed = self.s.windows.get(window).filter(|_| !stays);
        listed
            .into_iter()
            .flat_map(|w| &w.tab_ids)
            .find(|id| self.s.tabs.get(*id).is_some_and(|t| is_in_place(t)))
            .unwrap_or(&place.id)
            .clone()
    }
}
