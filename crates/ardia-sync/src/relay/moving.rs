use std::collections::BTreeSet;
use std::time::Duration;

use ardia_state::sync_api::{SyncState, relay_address, relay_location};
use ardia_state::sync_engine::Transport as _;
use serde_json::{Value, json};

use super::cloudflare::{Cloudflare, Problem, Published};
use super::setup::{Existing, RelaySetup};
use crate::vault::Vault;
use crate::{RESEED_CYCLE_OWED, RESEED_SCOPES, SyncEngine, has_scope_data, reseed_scopes};

const MOVED: &str = "moved";
const TO: &str = "to";
const MOST_PLACES: usize = 4;
const NOT_READY: &str = "Let sync finish first, then move it. It says “Updated” when it’s done.";
const NOT_MOVED: &str = "Sync couldn’t move yet. It stays where it is; try again in a moment.";

impl SyncEngine {
    pub(super) fn move_onto(
        &self,
        cloudflare: &Cloudflare,
        existing: Existing,
        settle: impl FnOnce(Published) -> Result<String, Problem>,
    ) -> Result<RelaySetup, String> {
        let folder = self.published().folder.unwrap_or_default();
        let (Some(keys), Some(old)) = (self.keys.keys(), self.vault(&folder)) else {
            return Err(NOT_READY.to_owned());
        };
        if self.status().state != SyncState::Updated || relay_address(&folder).is_some() {
            return Err(NOT_READY.to_owned());
        }
        let text = |problem: Problem| problem.to_string();
        if let Some(address) = cloudflare.find().map_err(text)? {
            let location = relay_location(&address);
            if self.holds_this_sync(&location) {
                return self.announce(&old, &location);
            }
            if existing == Existing::Keep {
                return Ok(RelaySetup::Found(location));
            }
            cloudflare.remove().map_err(text)?;
        }
        let published = cloudflare
            .publish(&super::token_hash(&keys))
            .map_err(text)?;
        let moved = settle(published).map_err(text).and_then(|address| {
            let location = relay_location(&address);
            self.relayed(&location, &keys)
                .ok_or(NOT_MOVED)?
                .create_chain()
                .map_err(|problem| problem.to_string())?;
            self.announce(&old, &location)
        });
        if moved.is_err()
            && let Err(left) = cloudflare.remove()
        {
            log::warn!("[sync] the unused relay couldn't be removed: {left}");
        }
        moved
    }

    fn announce(&self, old: &Vault, location: &str) -> Result<RelaySetup, String> {
        let address = relay_address(location).ok_or(NOT_MOVED)?;
        let note = json!({ TO: address }).to_string();
        old.write(MOVED, &note)
            .map_err(|problem| problem.to_string())?;
        self.run_cycle_now(false, true);
        Ok(RelaySetup::Ready)
    }

    pub(crate) fn follow_move(&self, vault: &Vault, folder: &str) -> bool {
        if relay_address(folder).is_some() {
            return false;
        }
        let Ok(notes) = vault.read(MOVED, &[]) else {
            return false;
        };
        let places: BTreeSet<_> = notes
            .files
            .iter()
            .filter_map(|(_, note)| {
                let note = serde_json::from_str::<Value>(note).ok()?;
                let location = relay_location(note.get(TO)?.as_str()?);
                relay_address(&location).is_some().then_some(location)
            })
            .take(MOST_PLACES)
            .collect();
        let Some(place) = places.into_iter().find(|place| self.holds_this_sync(place)) else {
            return false;
        };
        match self.live_at(&place) {
            Ok(()) => {
                self.schedule(Duration::ZERO);
                true
            }
            Err(problem) => {
                log::warn!("[sync] following the move to a relay couldn't be saved: {problem}");
                false
            }
        }
    }

    fn holds_this_sync(&self, location: &str) -> bool {
        self.keys
            .keys()
            .and_then(|keys| self.relayed(location, &keys)?.relay_chain_exists())
            == Some(Ok(true))
    }

    fn live_at(&self, location: &str) -> Result<(), String> {
        let before = self.doc.lock().clone();
        self.owe_everything();
        self.doc.lock().folder = Some(location.to_owned());
        let using = |folder: Option<&str>| {
            let inner = self.inner.lock();
            inner
                .writer
                .outside()
                .using(before.device_id.as_deref(), folder);
        };
        using(Some(location));
        if let Err(problem) = self.save_doc_now() {
            {
                let mut doc = self.doc.lock();
                doc.folder = before.folder.clone();
                doc.extra = before.extra.clone();
            }
            using(before.folder.as_deref());
            return Err(problem);
        }
        self.publish(None);
        Ok(())
    }

    pub(crate) fn owe_everything(&self) {
        let inner = self.inner.lock();
        let with_data = inner
            .scopes
            .iter()
            .filter(|(_, state)| has_scope_data(state))
            .map(|(scope, _)| scope.clone());
        let mut doc = inner.doc.lock();
        let mut all = reseed_scopes(&doc);
        for scope in with_data {
            if !all.contains(&scope) {
                all.push(scope);
            }
        }
        if !all.is_empty() {
            doc.extra.insert(RESEED_SCOPES.into(), Value::from(all));
        }
        doc.extra
            .insert(RESEED_CYCLE_OWED.into(), Value::Bool(true));
    }
}
