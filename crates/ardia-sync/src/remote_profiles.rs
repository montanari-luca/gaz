use std::sync::atomic::Ordering;
use std::time::Duration;

use ardia_state::ProfileId;

use crate::{SyncEngine, SyncState, links};

impl SyncEngine {
    pub fn add_remote_profile(&self, sync_id: &str) -> Option<ProfileId> {
        self.add_remote_profile_if(sync_id, || true)
    }

    pub fn add_remote_profile_if(
        &self,
        sync_id: &str,
        still_wanted: impl FnOnce() -> bool,
    ) -> Option<ProfileId> {
        let added = self.add_from_sync(sync_id, still_wanted);
        if self.enabled() {
            self.schedule(Duration::ZERO);
        }
        added
    }

    pub fn bring_profiles(&self) -> usize {
        if self.status().state != SyncState::Updated {
            return 0;
        }
        let arriving = {
            let inner = self.inner.lock();
            let doc = inner.doc.lock().clone();
            links::arriving(&doc, &inner.scopes, &self.host.state())
        };
        let brought = arriving
            .iter()
            .take_while(|_| !self.stopping() && !self.quitting.load(Ordering::Acquire))
            .filter(|sync_id| self.add_from_sync(sync_id, || true).is_some())
            .count();
        if brought > 0 {
            self.schedule(Duration::ZERO);
        }
        brought
    }
}
