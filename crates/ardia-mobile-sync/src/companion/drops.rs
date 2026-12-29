use super::cycle::profile_scope;
use super::state::{Companion, Num};
use super::view::{DeviceKind, build_view, live_profiles};
use crate::host::Host;
use ardia_sync_merge::Millis;
use ardia_sync_protocol::drops::MOST_DEVICES;
use ardia_sync_protocol::drops::ledger::Ledger;
use std::collections::HashSet;

#[expect(
    clippy::cast_precision_loss,
    reason = "millisecond times are far below 2^53"
)]
fn float(ms: Millis) -> f64 {
    ms as f64
}

impl Companion {
    pub(crate) fn drop_profiles(&self) -> Vec<(String, String)> {
        self.state().map_or_default(|c| {
            live_profiles(c.scopes.get("app"))
                .keys()
                .map(|profile| (profile.clone(), profile_scope(profile)))
                .collect()
        })
    }

    pub(crate) fn drop_takers(&self, scope: &str) -> Vec<String> {
        let Some(c) = self.state() else {
            return Vec::new();
        };
        let seen = |id: &str| c.scopes.get(scope).and_then(|scope| scope.seen.get(id));
        build_view(&c.scopes, &c.device)
            .devices
            .into_iter()
            .filter(|device| !device.is_current && device.can.takes_drops)
            .filter(|device| device.kind == DeviceKind::Phone || seen(&device.id).is_some())
            .map(|device| device.id)
            .take(MOST_DEVICES)
            .collect()
    }

    pub(crate) fn device_names(&self) -> Vec<(String, String)> {
        self.state().map_or_default(|c| {
            let devices = build_view(&c.scopes, &c.device).devices;
            devices.into_iter().map(|d| (d.id, d.name)).collect()
        })
    }

    pub(crate) fn ledger(&self, scope: &str) -> Ledger {
        self.state().map_or_default(|c| Ledger::of(&c.drops, scope))
    }

    pub(crate) fn drop_files_in_use(&self) -> Option<HashSet<String>> {
        self.state().map(|c| {
            let scopes = c.drops.keys();
            scopes
                .flat_map(|scope| Ledger::of(&c.drops, scope).files_in_use())
                .collect()
        })
    }

    pub(crate) fn was_handed_over(&self, id: &str) -> bool {
        self.state().is_some_and(|c| c.handed.contains_key(id))
    }

    pub(crate) fn edit_drops(
        &mut self,
        scope: &str,
        handed: Option<&str>,
        change: &mut dyn FnMut(&mut Ledger) -> bool,
        host: &dyn Host,
        now: Millis,
    ) -> bool {
        let Ok(c) = self.state_mut() else {
            return false;
        };
        let mut ledger = Ledger::of(&c.drops, scope);
        if !change(&mut ledger) {
            return false;
        }
        let before = (c.drops.clone(), c.handed.clone());
        ledger.store(&mut c.drops, scope);
        if let Some(id) = handed {
            c.handed.insert(id.to_owned(), Num(float(now)));
        }
        if self.save(true, host) {
            return true;
        }
        if let Ok(c) = self.state_mut() {
            (c.drops, c.handed) = before;
        }
        false
    }
}
