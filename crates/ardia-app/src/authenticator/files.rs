use std::path::{Path, PathBuf};

use ardia_authenticator::storage::{
    DEVICE_FILE, DeviceDoc, FOLDER, LARGEST_DEVICE, LARGEST_VAULT, SavedVault, Storage, VAULT_FILE,
    is_device_doc, is_vault, read_back,
};
use ardia_fs::durable::{self, Options};
use ardia_otp::Vault;

use crate::state_files::{Restore, read_recovering};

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
        self.folder.join(VAULT_FILE)
    }

    fn device_path(&self) -> PathBuf {
        self.folder.join(DEVICE_FILE)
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
}

impl Storage for Files {
    fn read_vault(&self) -> SavedVault {
        let read = read_recovering(
            &self.vault_path(),
            LARGEST_VAULT,
            is_vault,
            Restore::NowUnderCallersLock,
        );
        let Ok(recovered) = read else {
            return SavedVault::Damaged;
        };
        read_back(recovered.bytes.as_deref(), recovered.primary_broken)
    }

    fn write_vault(&self, vault: &Vault) -> bool {
        let Ok(bytes) = vault.to_bytes() else {
            return false;
        };
        self.write(&self.vault_path(), &bytes, is_vault)
    }

    fn read_device(&self) -> DeviceDoc {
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

    fn write_device(&self, doc: &DeviceDoc) -> bool {
        serde_json::to_vec_pretty(doc)
            .is_ok_and(|bytes| self.write(&self.device_path(), &bytes, is_device_doc))
    }

    fn keep_damaged_vault_aside(&self) -> bool {
        let path = self.vault_path();
        let aside = crate::state_files::keep_aside(&path);
        if let Err(problem) = &aside {
            log::warn!("[authenticator] couldn't keep the damaged file: {problem}");
        }
        aside.is_ok()
            && remove(&path)
            && durable::backup_path(&path).is_none_or(|backup| remove(&backup))
    }

    fn erase(&self) -> bool {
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
