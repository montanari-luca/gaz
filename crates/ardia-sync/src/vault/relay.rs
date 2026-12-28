use std::sync::Arc;

use ardia_state::sync_engine::scope::{Listing, TransportError};
use ardia_state::sync_engine::sync_core::SyncKeys;

use super::remote::Remote;
use super::{Vault, hide_legacy_passwords};
use crate::relay::{Problem, Relay, Session};

impl Vault {
    pub(crate) fn relayed(keys: Arc<SyncKeys>, session: Arc<Session>) -> Self {
        let relay = Relay::new(session, &keys);
        Self::remote(keys, Remote::Relay(relay))
    }

    pub(crate) fn relay_chain_exists(&self) -> Option<Result<bool, Problem>> {
        match self.remote.as_ref()? {
            Remote::Relay(relay) => Some(relay.exists()),
            Remote::Drive(_) => None,
        }
    }

    pub(super) fn read_relay_with<F>(
        &self,
        relay: &Relay,
        scope: &str,
        is_known: &F,
    ) -> Result<Listing, TransportError>
    where
        F: Fn(&str) -> bool,
    {
        let scope = self.keys.scope_tag(scope);
        let now = super::clock_now();
        let mut listing = Listing::default();
        let mut wanted = Vec::new();
        for (id, entry) in relay.scope(&scope)? {
            listing.present.push(id.clone());
            if is_known(&id) {
                continue;
            }
            if entry.damaged {
                listing.damaged.push((id, now.saturating_sub(entry.made)));
            } else {
                wanted.push((id, entry.made));
            }
        }
        let ids: Vec<_> = wanted.iter().map(|(id, _)| id.clone()).collect();
        let mut settled = std::collections::HashSet::new();
        relay.fetch(&scope, &ids, |at, sealed| {
            let (id, made) = &wanted[at];
            settled.insert(at);
            let opened = self
                .keys
                .open(sealed, &scope, id)
                .ok()
                .and_then(|payload| hide_legacy_passwords(&payload, &self.keys));
            match opened {
                Some(payload) => listing.files.push((id.clone(), payload)),
                None => {
                    relay.reject(&scope, id);
                    listing
                        .damaged
                        .push((id.clone(), now.saturating_sub(*made)));
                }
            }
        })?;
        let waiting = wanted.into_iter().enumerate();
        listing.pending.extend(
            waiting
                .filter(|(at, _)| !settled.contains(at))
                .map(|(_, (id, _))| id),
        );
        Ok(listing)
    }
}
