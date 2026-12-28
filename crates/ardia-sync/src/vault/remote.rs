use std::path::PathBuf;
use std::sync::Arc;

use ardia_state::sync_engine::scope::PART_BYTES;
use ardia_state::sync_engine::sync_core::SyncKeys;
use ardia_state::sync_engine::{Listing, TransportError};

use super::{ChainStatus, PlainFolders, Vault};
use crate::drive::Drive;
use crate::relay::Relay;

pub(super) enum Remote {
    Drive(Drive),
    Relay(Relay),
}

impl Remote {
    fn file_limit(&self) -> usize {
        match self {
            Self::Drive(_) => crate::drive::MEDIA_LIMIT,
            Self::Relay(_) => crate::relay::MEDIA_LIMIT,
        }
    }

    pub(super) fn create_chain(&self, chain: &str) -> std::io::Result<()> {
        match self {
            Self::Drive(drive) => drive.create_chain(chain).map_err(Into::into),
            Self::Relay(relay) => relay.create_chain().map_err(Into::into),
        }
    }

    pub(super) fn delete_chain(&self, chain: &str) -> std::io::Result<()> {
        match self {
            Self::Drive(drive) => drive.delete_chain(chain).map_err(Into::into),
            Self::Relay(relay) => relay.delete_chain().map_err(Into::into),
        }
    }
}

impl Vault {
    pub(super) fn remote(keys: Arc<SyncKeys>, remote: Remote) -> Self {
        Self {
            folder: PathBuf::new(),
            keys,
            ubiquity: Arc::new(PlainFolders),
            sealed_limit: remote.file_limit(),
            part_bytes: PART_BYTES,
            fills_the_trash: false,
            remote: Some(remote),
            rejected: Arc::default(),
        }
    }

    pub(super) fn remote_status(&self) -> Option<ChainStatus> {
        let exists = match self.remote.as_ref()? {
            Remote::Drive(drive) => drive.state(self.keys.chain_tag()).ok(),
            Remote::Relay(relay) => relay.exists().ok(),
        };
        Some(match exists {
            Some(true) => ChainStatus::Ok,
            Some(false) => ChainStatus::Missing,
            None => ChainStatus::Unavailable,
        })
    }

    pub(super) fn read_remote_with<F>(
        &self,
        remote: &Remote,
        scope: &str,
        is_known: &F,
    ) -> Result<Listing, TransportError>
    where
        F: Fn(&str) -> bool,
    {
        match remote {
            Remote::Drive(drive) => self.read_drive_with(drive, scope, is_known),
            Remote::Relay(relay) => self.read_relay_with(relay, scope, is_known),
        }
    }
}
