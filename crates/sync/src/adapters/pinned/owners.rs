use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState};
use state::sync_engine::{IndexMap, IndexSet};
use state::{BrowserState, ProfileId};

use super::{PIN_TAB, unpinned_remotely};
use crate::adapters::{CycleContext, CycleView};
use crate::links::linked_profile_id;
use crate::{Scopes, profile_scope};

pub const PIN_OWNER: &str = "pown:";

const AWAITED: &str = "awaited-tile-owners";

pub struct OwnersAdapter {
    cx: CycleContext,
    profile: ProfileId,
    unpinned: HashSet<String>,
}

fn named(value: Option<&Value>) -> Option<&str> {
    let id = value?.as_object()?.get("p")?.as_str()?;
    (!id.is_empty()).then_some(id)
}

fn record_of(sync_id: &str) -> Value {
    json!({ "p": sync_id })
}

#[derive(Default)]
pub struct NamedOwners(HashMap<String, Option<ProfileId>>);

impl NamedOwners {
    pub fn is_same_account(
        &self,
        state: &BrowserState,
        listed: &ProfileId,
        key: &str,
        owner: &ProfileId,
    ) -> bool {
        let named = self.0.get(key).map_or(Some(listed), Option::as_ref);
        named.is_some_and(|named| state.same_data(named, owner))
    }
}

pub fn named_owners(cx: &CycleContext, state: &BrowserState, scope: &ScopeState) -> NamedOwners {
    let doc = cx.doc.lock();
    let records = scope.records.iter();
    let owners = records.filter_map(|(k, record)| {
        let key = k.strip_prefix(PIN_OWNER)?;
        let owner = linked_profile_id(&doc, state, named(Some(&record.v))?);
        Some((key.to_owned(), owner))
    });
    NamedOwners(owners.collect())
}

pub(crate) fn settle_awaited(cx: &CycleContext, scopes: &Scopes, view: &CycleView) {
    let state = cx.host.state();
    let doc = cx.doc.lock().clone();
    let mut arrived = Vec::new();
    let mut awaited = HashSet::new();
    for (profile, link) in &doc.profiles {
        let profile = ProfileId::new(profile.as_str());
        let Some(scope) = scopes.get(&profile_scope(&link.sync_id)) else {
            continue;
        };
        for k in &scope.unapplied {
            let id = named(scope.records.get(k).map(|record| &record.v));
            let Some((key, id)) = k.strip_prefix(PIN_OWNER).zip(id) else {
                continue;
            };
            match linked_profile_id(&doc, &state, id) {
                Some(owner) => arrived.push((profile.clone(), key.to_owned(), owner)),
                None => {
                    awaited.insert(key.to_owned());
                }
            }
        }
    }
    cx.memory
        .lock()
        .update(AWAITED, |kept: &mut HashSet<String>| *kept = awaited);
    if arrived.is_empty() {
        return;
    }
    cx.host.update_state(|s| {
        let mut next = None;
        for (profile, key, owner) in &arrived {
            let now = next.as_ref().unwrap_or(s);
            if let Some(changed) = now.with_tile_owner(profile, key, owner) {
                next = Some(changed);
            }
        }
        (next, ())
    });
    view.refresh();
}

impl OwnersAdapter {
    pub fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        OwnersAdapter {
            cx: cx.clone(),
            profile: profile.clone(),
            unpinned: HashSet::new(),
        }
    }

    fn awaited(&self) -> HashSet<String> {
        let mut memory = self.cx.memory.lock();
        memory.read::<HashSet<String>>(AWAITED).clone()
    }

    fn await_owner_of(&self, key: &str) {
        let mut memory = self.cx.memory.lock();
        memory.update(AWAITED, |awaited: &mut HashSet<String>| {
            awaited.insert(key.to_owned())
        });
    }

    fn shares(&self, state: &BrowserState) -> bool {
        let profile = state.profiles.get(&self.profile);
        profile.is_some_and(|p| p.share_top_apps)
    }
}

impl Adapter for OwnersAdapter {
    fn prefix(&self) -> &str {
        PIN_OWNER
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let s = self.cx.view.profile_view(&self.profile)?;
        let shares = self.shares(&s);
        let doc = self.cx.doc.lock();
        let sync_id = |profile: &ProfileId| {
            let link = doc.profiles.get(profile.as_str());
            link.map(|link| link.sync_id.clone())
        };
        let mut awaited = self.awaited();
        let waiting = cx.state().unapplied.iter();
        awaited.extend(waiting.filter_map(|k| k.strip_prefix(PIN_OWNER).map(str::to_owned)));
        let tiles: HashMap<String, ProfileId> = s.tile_owners(&self.profile);
        let mut values = IndexMap::new();
        for (key, owner) in &tiles {
            if awaited.contains(key) {
                continue;
            }
            let k = format!("{PIN_OWNER}{key}");
            let base = cx.base(&k);
            let foreign = *owner != self.profile;
            let known = sync_id(owner).filter(|_| shares && (foreign || base.is_some()));
            let value = match known {
                Some(id) if named(base.as_ref()) != Some(id.as_str()) => Some(record_of(&id)),
                _ => base,
            };
            if let Some(value) = value {
                values.insert(k, value);
            }
        }
        values.sort_unstable_keys();
        self.unpinned = cx
            .state()
            .records
            .keys()
            .filter_map(|k| k.strip_prefix(PIN_TAB))
            .filter(|key| unpinned_remotely(cx, key))
            .map(str::to_owned)
            .collect();
        let gone: HashSet<String> = cx
            .base_keys(PIN_TAB)
            .iter()
            .filter_map(|k| k.strip_prefix(PIN_TAB))
            .chain(self.unpinned.iter().map(String::as_str))
            .filter(|key| !tiles.contains_key(*key))
            .map(str::to_owned)
            .collect();
        Some(Extraction::of(values).ignoring(move |k| {
            let key = k.strip_prefix(PIN_OWNER).unwrap_or(k);
            !gone.contains(key)
        }))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let host = self.cx.host.clone();
        host.update_state(|s| {
            if !self.shares(s) {
                return (None, ());
            }
            let tiles = s.tile_owners(&self.profile);
            let mut next: Option<BrowserState> = None;
            for k in changed {
                let key = k.strip_prefix(PIN_OWNER).unwrap_or(k);
                let Some(id) = named(visible.get(k)) else {
                    continue;
                };
                if !tiles.contains_key(key) {
                    if !self.unpinned.contains(key) {
                        records.defer(k);
                    }
                    continue;
                }
                let owner = linked_profile_id(&self.cx.doc.lock(), s, id);
                let Some(owner) = owner else {
                    self.await_owner_of(key);
                    records.defer(k);
                    continue;
                };
                let now = next.as_ref().unwrap_or(s);
                if let Some(changed) = now.with_tile_owner(&self.profile, key, &owner) {
                    next = Some(changed);
                }
            }
            (next, ())
        })
        .is_some()
    }
}
