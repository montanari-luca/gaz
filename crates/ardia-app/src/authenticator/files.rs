use std::path::{Path, PathBuf};

use ardia_fs::durable::{self, Options};
use ardia_otp::{Error, Vault};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::state_files::{Restore, read_recovering};

pub const FOLDER: &str = "Authenticator";
const VAULT: &str = "vault.json";
const DEVICE: &str = "device.json";
const LARGEST_VAULT: u64 = 64 << 20;
const LARGEST_DEVICE: u64 = 4 << 20;
const DEVICE_VERSION: u32 = 1;

#[derive(Debug)]
pub enum SavedVault {
    Missing,
    Damaged,
    TooNew,
    Good(Box<Vault>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceKey {
    pub vault: String,
    pub sealed: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDoc {
    pub version: u32,
    #[serde(default)]
    pub lock_after: u64,
    #[serde(default = "yes")]
    pub offers: bool,
    #[serde(default)]
    pub marks: Vec<String>,
    #[serde(default)]
    pub unlock: Option<DeviceKey>,
    #[serde(default)]
    pub unlock_changed: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn yes() -> bool {
    true
}

impl Default for DeviceDoc {
    fn default() -> DeviceDoc {
        DeviceDoc {
            version: DEVICE_VERSION,
            lock_after: 0,
            offers: true,
            marks: Vec::new(),
            unlock: None,
            unlock_changed: false,
            extra: Map::new(),
        }
    }
}

fn is_vault(bytes: &[u8]) -> bool {
    matches!(Vault::parse(bytes), Ok(_) | Err(Error::NewerVersion))
}

fn is_device_doc(bytes: &[u8]) -> bool {
    serde_json::from_slice::<DeviceDoc>(bytes).is_ok()
}

pub struct Files {
    folder: PathBuf,
}

impl Files {
    pub fn beside(data_dir: &Path) -> Files {
        Files {
            folder: data_dir.join(FOLDER),
        }
    }

    fn vault_path(&self) -> PathBuf {
        self.folder.join(VAULT)
    }

    fn device_path(&self) -> PathBuf {
        self.folder.join(DEVICE)
    }

    pub fn read_vault(&self) -> SavedVault {
        let read = read_recovering(
            &self.vault_path(),
            LARGEST_VAULT,
            is_vault,
            Restore::NowUnderCallersLock,
        );
        let Ok(recovered) = read else {
            return SavedVault::Damaged;
        };
        match recovered.bytes.as_deref().map(Vault::parse) {
            Some(Ok(vault)) => SavedVault::Good(Box::new(vault)),
            Some(Err(Error::NewerVersion)) => SavedVault::TooNew,
            Some(Err(_)) => SavedVault::Damaged,
            None if recovered.primary_broken => SavedVault::Damaged,
            None => SavedVault::Missing,
        }
    }

    pub fn write_vault(&self, vault: &Vault) -> bool {
        let Ok(bytes) = vault.to_bytes() else {
            return false;
        };
        self.write(&self.vault_path(), &bytes, is_vault)
    }

    pub fn write_vault_over_its_backup(&self, vault: &Vault) -> bool {
        self.write_vault(vault) && self.write_vault(vault)
    }

    pub fn read_device(&self) -> DeviceDoc {
        read_recovering(
            &self.device_path(),
            LARGEST_DEVICE,
            is_device_doc,
            Restore::NowUnderCallersLock,
        )
        .ok()
        .and_then(|recovered| serde_json::from_slice(recovered.bytes.as_deref()?).ok())
        .unwrap_or_default()
    }

    pub fn write_device(&self, doc: &DeviceDoc) -> bool {
        serde_json::to_vec_pretty(doc)
            .is_ok_and(|bytes| self.write(&self.device_path(), &bytes, is_device_doc))
    }

    fn write(&self, path: &Path, bytes: &[u8], valid: durable::Validate) -> bool {
        if let Err(problem) = crate::private_folder::ensure(&self.folder) {
            log::warn!("[authenticator] couldn't make its folder: {problem}");
            return false;
        }
        let written =
            durable::replace_durably(path, bytes, Options::keeping_backup(valid).private());
        if let Err(problem) = &written {
            log::warn!("[authenticator] couldn't save: {problem}");
        }
        written.is_ok()
    }

    pub fn keep_damaged_vault_aside(&self) -> bool {
        let path = self.vault_path();
        let aside = crate::state_files::keep_aside(&path);
        if let Err(problem) = &aside {
            log::warn!("[authenticator] couldn't keep the damaged file: {problem}");
        }
        aside.is_ok()
            && remove(&path)
            && durable::backup_path(&path).is_none_or(|backup| remove(&backup))
    }

    pub fn erase(&self) -> bool {
        let mut gone = true;
        for path in [self.vault_path(), self.device_path()] {
            gone &= crate::state_files::remove_kept_aside(&path).is_ok();
            gone &= remove(&path);
            gone &= durable::backup_path(&path).is_none_or(|backup| remove(&backup));
        }
        gone
    }
}

fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => {
            log::warn!("[authenticator] couldn't remove a file: {problem}");
            false
        }
        _ => true,
    }
}
