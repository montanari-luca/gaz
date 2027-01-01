use super::SyncEngine;
use super::actions::saved;
use crate::error::SyncError;
use crate::folder::SyncFolder;
use crate::relay::{MOVED, RelayFolder, RelayWire, moved_places};
use crate::vault::Vault;
use std::sync::Arc;

impl SyncEngine {
    pub fn change_folder(
        &mut self,
        folder: Arc<dyn SyncFolder>,
        folder_identity: &str,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let identity = folder_identity.to_owned();
        let is_a_relay = folder.knows_when_it_is_empty();
        let (result, _) = self.with_host(|companion, host, now| {
            if is_a_relay {
                companion.move_with_everything_written_here(identity, host, now)
            } else {
                companion.change_folder(Some(identity), host, now)
            }
        });
        saved(result)?;
        self.folder = folder;
        folder_identity.clone_into(&mut self.folder_identity);
        self.chain_seen.set(false);
        Ok(())
    }

    pub fn moved_to(&self, wire: &Arc<dyn RelayWire>) -> Result<Option<RelayFolder>, SyncError> {
        self.check_live()?;
        if self.folder.knows_when_it_is_empty() {
            return Ok(None);
        }
        let vault = Vault {
            folder: self.folder.as_ref(),
            keys: &self.keys,
            cancel: &self.cancel,
            limits: self.options.limits,
            now: self.now(),
        };
        let notes = vault.read(MOVED, &[])?.listing.files;
        Ok(moved_places(notes.iter().map(|(_, note)| note.as_str()))
            .iter()
            .filter_map(|place| {
                let clocks = Arc::clone(&self.options.clocks);
                RelayFolder::timed(place, &self.keys, Arc::clone(wire), clocks)
            })
            .find(|relay| relay.holds_the_chain() == Ok(true)))
    }
}
