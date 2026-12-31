use super::*;
use crate::page_owners::PagePlace;

struct Account {
    owner: ProfileId,
    container: Option<ContainerId>,
}

struct Moves {
    alone: Vec<ProfileId>,
    heirs: HashMap<ProfileId, ProfileId>,
}

impl Moves {
    fn between(prev: &BrowserState, now: &BrowserState) -> Moves {
        let shared = |s: &BrowserState, id: &ProfileId| {
            let profile = s.profiles.get(id);
            profile.is_some_and(|p| p.share_top_apps)
        };
        let gone = prev.profiles.keys();
        let gone = gone.filter(|id| !now.profiles.contains_key(*id));
        let first = || {
            let mut left = now.profile_order.iter();
            left.find(|id| now.profiles.contains_key(*id)).cloned()
        };
        let default = ProfileId::new(&now.settings.default_profile_id);
        let default = Some(default)
            .filter(|id| now.profiles.contains_key(id))
            .or_else(first);
        let heirs = gone.filter_map(|id| {
            let same_data = prev.heir_of_data(id, |left| now.profiles.contains_key(left));
            Some((id.clone(), same_data.or_else(|| default.clone())?))
        });
        let stopped = now.profiles.keys();
        Moves {
            heirs: heirs.collect(),
            alone: stopped
                .filter(|id| shared(prev, id) && !shared(now, id))
                .cloned()
                .collect(),
        }
    }

    fn account(
        &self,
        listed: &ProfileId,
        tile: bool,
        owner: &ProfileId,
        container: Option<ContainerId>,
    ) -> Account {
        if tile && owner != listed && self.alone.contains(listed) {
            return Account {
                owner: listed.clone(),
                container: None,
            };
        }
        match self.heirs.get(owner) {
            Some(heir) => Account {
                owner: heir.clone(),
                container: None,
            },
            None => Account {
                owner: owner.clone(),
                container,
            },
        }
    }
}

struct Settled {
    place: PagePlace,
    same_page: bool,
}

impl Tx<'_> {
    pub(super) fn settle_page_owners(&mut self, prev: &BrowserState) {
        if Arc::ptr_eq(&self.s.profiles, &prev.profiles) {
            return;
        }
        let moves = Moves::between(prev, self.s);
        self.settle_open_owners(prev, &moves);
        self.settle_saved_owners(prev, &moves);
    }

    fn settled_place(
        &self,
        prev: &BrowserState,
        moves: &Moves,
        snapshot: &TabSnapshot,
        tile: bool,
    ) -> Option<Settled> {
        snapshot.data_profile_id.as_ref()?;
        let (listed, owner) = (&snapshot.profile_id, snapshot.page_profile());
        let account = moves.account(listed, tile, owner, snapshot.container_id.clone());
        let place = self
            .s
            .page_place(listed, &account.owner, account.container.clone());
        let same_page =
            account.container == snapshot.container_id && prev.same_data(owner, &account.owner);
        (!snapshot.is_at(&place)).then_some(Settled { place, same_page })
    }

    fn settle_open_owners(&mut self, prev: &BrowserState, moves: &Moves) {
        let settled: Vec<(TabId, Settled)> = self
            .s
            .tabs
            .values()
            .filter(|tab| tab.data_profile_id.is_some())
            .filter_map(|tab| {
                let tile = crate::pin_share::is_top_app(tab);
                let settled = self.settled_place(prev, moves, &tab.snapshot(), tile)?;
                Some((tab.id.clone(), settled))
            })
            .collect();
        for (id, settled) in settled {
            let Some(tab) = self.tab_mut(&id) else {
                continue;
            };
            tab.set_page_place(settled.place);
            tab.live.new_tab_home = None;
            if settled.same_page {
                continue;
            }
            tab.page = if tab.page.has_page() && !tab.url.is_empty() {
                TabPage::loaded_at(&tab.url)
            } else {
                TabPage {
                    wake: None,
                    ..tab.page.clone()
                }
            };
        }
    }

    fn settle_saved_owners(&mut self, prev: &BrowserState, moves: &Moves) {
        let is_foreign = |snapshot: &TabSnapshot| snapshot.data_profile_id.is_some();
        if self.s.closed.snapshots().any(is_foreign) {
            let mut closed = self.s.closed.clone();
            for snapshot in Arc::make_mut(&mut closed).snapshots_mut() {
                if let Some(settled) = self.settled_place(prev, moves, snapshot, false) {
                    snapshot.set_page_place(settled.place);
                }
            }
            if closed != self.s.closed {
                *self.closed_mut() = Arc::unwrap_or_clone(closed);
            }
        }
        let parks = &self.s.persisted.parked_pins;
        let mut parked = parks.values().flat_map(|park| &park.tabs);
        if !parked.any(|p| is_foreign(&p.snapshot)) {
            return;
        }
        let mut parks = parks.clone();
        for pin in parks.values_mut().flat_map(|park| &mut park.tabs) {
            let tile = super::top_app_mirror::is_parked_tile(pin);
            let Some(settled) = self.settled_place(prev, moves, &pin.snapshot, tile) else {
                continue;
            };
            pin.snapshot.set_page_place(settled.place);
            if !settled.same_page {
                pin.restore_from = None;
            }
        }
        if parks != self.s.persisted.parked_pins {
            Arc::make_mut(&mut self.s.persisted).parked_pins = parks;
            self.out.changes.note(Topics::PINS, false);
        }
    }
}
