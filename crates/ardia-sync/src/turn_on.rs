use std::path::Path;

use ardia_state::sync_api::{google_drive_account, is_remote, relay_address, relay_location};
use ardia_state::sync_engine::sync_core::{SyncKeys, new_file_id, phrase};

use super::{SECRET_STORE, SYNC_FOLDERS_UNSUPPORTED, SyncEngine, TurnOnError, drive, vault};

const HOLDS_DATA: &str = "it already holds synced data. Enter your recovery phrase to join it.";

impl SyncEngine {
    pub fn turn_on(&self, folder: &str) -> Result<(), TurnOnError> {
        self.set_up_in(folder, true)
    }

    pub fn turn_on_in_empty(&self, folder: &str) -> Result<(), TurnOnError> {
        self.set_up_in(folder, false)
    }

    pub fn turn_on_relay(
        &self,
        deploy: impl FnOnce(&str) -> Result<String, String>,
    ) -> Result<(), TurnOnError> {
        if self.enabled() {
            return Err(TurnOnError::Unavailable);
        }
        self.set_up_with(|keys| {
            deploy(&crate::relay::token_hash(keys)).map(|address| relay_location(&address))
        })
    }

    fn set_up_in(&self, folder: &str, beside_data: bool) -> Result<(), TurnOnError> {
        if !self.policy().folder_sync_supported && !is_remote(folder) {
            return Err(TurnOnError::Folder(SYNC_FOLDERS_UNSUPPORTED.to_owned()));
        }
        self.check_location(folder, beside_data)?;
        self.set_up_with(|_| Ok(folder.to_owned()))
    }

    fn set_up_with(
        &self,
        place: impl FnOnce(&SyncKeys) -> Result<String, String>,
    ) -> Result<(), TurnOnError> {
        let device = new_file_id().map_err(|_| TurnOnError::Unavailable)?;
        let entropy = phrase::generate_entropy().map_err(|_| TurnOnError::Unavailable)?;
        let keys = SyncKeys::new(&entropy[..]);
        let folder = &*place(&keys).map_err(TurnOnError::Folder)?;
        if !self.key_store.save(&entropy[..], &device) {
            return Err(TurnOnError::Keychain(SECRET_STORE.to_owned()));
        }
        self.keys.set(Some(&entropy[..]));
        let ready = if is_remote(folder) {
            Ok(())
        } else {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())
        };
        let created = ready.and_then(|_| {
            self.vault(folder)
                .ok_or_else(|| "locked".to_owned())?
                .create_chain()
                .map_err(|e| e.to_string())
        });
        if let Err(problem) = created {
            self.forget(&device);
            return Err(TurnOnError::Folder(problem));
        }
        if let Err(problem) = self.begin(folder, &device, false) {
            if let Some(vault) = self.vault(folder)
                && let Err(left) = vault.delete_chain()
            {
                log::warn!("[sync] the new sync data couldn't be removed: {left}");
            }
            self.forget(&device);
            return Err(TurnOnError::Folder(problem));
        }
        Ok(())
    }

    fn check_location(&self, location: &str, beside_data: bool) -> Result<(), TurnOnError> {
        if relay_address(location).is_some() {
            return Ok(());
        }
        let holds_data = match google_drive_account(location) {
            Some(_) if beside_data => return Ok(()),
            Some(account) => drive::Drive::new(self.drive_credentials(account))
                .chains()
                .map(|chains| !chains.is_empty())
                .map_err(|problem| problem.to_string()),
            None => {
                vault::has_sync_data(Path::new(location)).map_err(|problem| problem.to_string())
            }
        };
        match holds_data {
            Ok(true) if !beside_data => Err(TurnOnError::Folder(HOLDS_DATA.to_owned())),
            Ok(_) => Ok(()),
            Err(problem) => Err(TurnOnError::Folder(problem)),
        }
    }
}
