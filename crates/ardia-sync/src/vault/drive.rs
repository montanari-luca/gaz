use std::collections::HashSet;
use std::sync::Arc;

use ardia_state::sync_engine::sync_core::SyncKeys;
use ardia_state::sync_engine::{Listing, TransportError};

use super::remote::Remote;
use super::{Vault, hide_legacy_passwords};
use crate::drive::{Credentials, Drive, Entry, Problem};

enum DriveRead {
    Opened(String),
    Deferred,
    Damaged,
}

impl Vault {
    pub(crate) fn google_drive(keys: Arc<SyncKeys>, credentials: Arc<Credentials>) -> Self {
        Self::remote(keys, Remote::Drive(Drive::new(credentials)))
    }

    pub(crate) fn drive_chain_exists(&self) -> Option<Result<bool, Problem>> {
        match self.remote.as_ref()? {
            Remote::Drive(drive) => Some(drive.state(self.keys.chain_tag())),
            Remote::Relay(_) => None,
        }
    }

    pub(super) fn read_drive_with<F>(
        &self,
        drive: &Drive,
        scope: &str,
        is_known: &F,
    ) -> Result<Listing, TransportError>
    where
        F: Fn(&str) -> bool,
    {
        let chain = self.keys.chain_tag();
        if !drive.state(chain)? {
            return Err(TransportError::ChainMissing);
        }
        let scope = self.keys.scope_tag(scope);
        let mut listing = Listing::default();
        let scope_key = format!("{chain}.{scope}");
        drive.begin_read();
        for (id, candidates) in drive.prioritize(&scope_key, drive.scope(chain, &scope)?) {
            listing.present.push(id.clone());
            if is_known(&id) {
                continue;
            }
            let age = candidates.iter().map(|row| row.age()).min().unwrap_or(0);
            let result = if candidates.iter().all(|row| drive.rejected(row)) {
                DriveRead::Damaged
            } else {
                match self.open_drive_copies(drive, &scope_key, candidates, &scope, &id)? {
                    DriveRead::Damaged if drive.has_read_time() => self.open_drive_copies(
                        drive,
                        &scope_key,
                        drive.candidates(chain, &scope, &id)?,
                        &scope,
                        &id,
                    )?,
                    result => result,
                }
            };
            match result {
                DriveRead::Opened(payload) => listing.files.push((id, payload)),
                DriveRead::Deferred => listing.pending.push(id),
                DriveRead::Damaged => listing.damaged.push((id, age)),
            }
        }
        drive.finish_read(&scope_key);
        Ok(listing)
    }

    fn open_drive_copies(
        &self,
        drive: &Drive,
        scope_key: &str,
        candidates: Vec<Entry>,
        scope: &str,
        id: &str,
    ) -> Result<DriveRead, TransportError> {
        for row in candidates {
            if drive.rejected(&row) {
                continue;
            }
            if !drive.admit_read(scope_key, id, row.size) {
                return Ok(DriveRead::Deferred);
            }
            if let Some(sealed) = drive.download(&row)?
                && let Ok(payload) = self.keys.open(&sealed, scope, id)
                && let Some(payload) = hide_legacy_passwords(&payload, &self.keys)
            {
                return Ok(DriveRead::Opened(payload));
            }
            drive.reject_copy(row);
        }
        Ok(DriveRead::Damaged)
    }

    pub(super) fn write_to_drive(
        &self,
        drive: &Drive,
        scope_tag: &str,
        id: &str,
        sealed: &[u8],
    ) -> Result<(), TransportError> {
        let chain = self.keys.chain_tag();
        if !drive.state(chain)? {
            return Err(TransportError::ChainMissing);
        }
        drive
            .write(chain, scope_tag, id, sealed)
            .map_err(Into::into)
    }

    pub(super) fn remove_from_drive(
        &self,
        drive: &Drive,
        scope_tag: &str,
        ids: &[String],
    ) -> Result<(), TransportError> {
        let chain = self.keys.chain_tag();
        let covered: HashSet<_> = ids.iter().map(String::as_str).collect();
        for (id, copies) in drive.scope(chain, scope_tag)? {
            if covered.contains(id.as_str()) {
                for row in copies {
                    drive.delete(&row)?;
                }
            }
        }
        Ok(())
    }
}
