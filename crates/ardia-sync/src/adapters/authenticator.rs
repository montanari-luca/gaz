use std::sync::Arc;

use ardia_otp::Vault;
use ardia_otp::synced::{self, Remote};
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState,
};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use serde_json::Value;

pub enum SavedVault {
    Unreadable,
    Nothing,
    Vault(Box<Vault>),
}

impl SavedVault {
    fn is_readable(&self) -> bool {
        !matches!(self, SavedVault::Unreadable)
    }

    fn vault(&self) -> Option<&Vault> {
        match self {
            SavedVault::Vault(vault) => Some(vault),
            SavedVault::Unreadable | SavedVault::Nothing => None,
        }
    }
}

pub trait SyncedVault: Send + Sync {
    fn saved(&self) -> SavedVault;
    fn replace(&self, before: Option<&Vault>, after: Vault) -> bool;
    fn found(&self, other: Option<&Vault>);
}

pub struct AuthenticatorAdapter {
    vault: Arc<dyn SyncedVault>,
}

fn remote_of(state: &ScopeState) -> Remote {
    let records = state.records_with(synced::PREFIX);
    Remote::read(
        records
            .into_iter()
            .map(|(key, record)| (key.as_str(), &record.v)),
    )
}

impl AuthenticatorAdapter {
    pub fn new(vault: Arc<dyn SyncedVault>) -> Option<AuthenticatorAdapter> {
        let readable = vault.saved().is_readable();
        readable.then_some(AuthenticatorAdapter { vault })
    }

    fn look_beside(&self, ours: Option<&Vault>, remote: &Remote) {
        self.vault
            .found(ours.and_then(|ours| remote.other_than(ours)));
    }

    fn healed(&self, cx: &ExtractContext, remote: &Remote) -> SavedVault {
        let saved = self.vault.saved();
        if cx.has_overrides() || !saved.is_readable() {
            return saved;
        }
        let ours = saved.vault();
        match synced::heal(ours, remote, &|key| cx.base(key)) {
            Some(healed) if self.vault.replace(ours, healed.clone()) => {
                SavedVault::Vault(Box::new(healed))
            }
            Some(_) => SavedVault::Unreadable,
            None => saved,
        }
    }
}

impl Adapter for AuthenticatorAdapter {
    fn prefix(&self) -> &str {
        synced::PREFIX
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let remote = remote_of(cx.state());
        let saved = self.healed(cx, &remote);
        if !saved.is_readable() {
            return None;
        }
        let ours = saved.vault();
        if !cx.has_overrides() {
            self.look_beside(ours, &remote);
        }
        let out = synced::outgoing(ours, &remote, &|key| cx.base(key));
        let values: IndexMap<String, Value> = out.values.clone().into_iter().collect();
        Some(Extraction::of(values).ignoring(move |key| !out.speaks_for(key)))
    }

    fn apply(
        &mut self,
        _visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let saved = self.vault.saved();
        if !saved.is_readable() {
            return false;
        }
        let ours = saved.vault();
        let remote = remote_of(records.state());
        let keys = changed.iter().map(String::as_str);
        let received = synced::receive(ours, &remote, &|key| records.base(key), keys);
        for key in &received.waiting {
            records.defer(key);
        }
        let Some(vault) = received.vault else {
            self.look_beside(ours, &remote);
            return true;
        };
        let saved = self.vault.replace(ours, vault.clone());
        if saved {
            self.look_beside(Some(&vault), &remote);
        }
        saved
    }

    fn edited_at(&self, value: &Value) -> Option<i64> {
        synced::changed_at(value)
    }

    fn extract_uses_base(&self) -> bool {
        true
    }

    fn saves_whole(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests;
