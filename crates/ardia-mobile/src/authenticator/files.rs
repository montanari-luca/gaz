use std::path::{Path, PathBuf};

use ardia_authenticator::storage::{
    DEVICE_FILE, DeviceDoc, FOLDER, LARGEST_DEVICE, LARGEST_VAULT, SavedVault, Storage, VAULT_FILE,
    is_device_doc, is_vault, read_back,
};
use ardia_fs::durable::{self, Options, Recovered, Source, Validate};
use ardia_otp::Vault;

use crate::logging::{LogLevel, log};

const DAMAGED: &str = "vault.damaged.json";

pub(super) struct Files {
    folder: PathBuf,
    only_reads: bool,
}

fn private(valid: Validate) -> Options {
    Options::keeping_backup(valid).private()
}

fn read_restoring(path: &Path, most: u64, valid: Validate) -> std::io::Result<Recovered> {
    let recovered = durable::read_recovering(path, most, valid)?;
    if recovered.from == Source::Backup
        && let Some(bytes) = recovered.bytes.as_deref()
    {
        log(LogLevel::Warn, "authenticator.restored", None);
        if durable::replace(path, bytes, Options::PLAIN.private()).is_err() {
            log(LogLevel::Warn, "authenticator.restore_failed", None);
        }
    }
    Ok(recovered)
}

fn remove(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Err(problem) if problem.kind() != std::io::ErrorKind::NotFound => {
            log(LogLevel::Error, "authenticator.remove", None);
            false
        }
        _ => true,
    }
}

fn remove_with_backup(path: &Path) -> bool {
    let backup_gone = durable::backup_path(path).is_none_or(|backup| remove(&backup));
    remove(path) && backup_gone
}

impl Files {
    pub(super) fn inside(data_dir: &Path) -> Files {
        Files {
            folder: data_dir.join(FOLDER),
            only_reads: false,
        }
    }

    pub(super) fn only_reading(data_dir: &Path) -> Files {
        Files {
            only_reads: true,
            ..Files::inside(data_dir)
        }
    }

    fn read(&self, name: &str, most: u64, valid: Validate) -> std::io::Result<Recovered> {
        if self.only_reads {
            return durable::read_recovering(&self.path(name), most, valid);
        }
        read_restoring(&self.path(name), most, valid)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn is_out_of_reach(&self) -> bool {
        let opened = std::fs::File::open(self.path(VAULT_FILE));
        opened.is_err_and(|problem| problem.kind() != std::io::ErrorKind::NotFound)
    }

    fn write(&self, name: &str, bytes: &[u8], valid: Validate) -> bool {
        if self.only_reads {
            return false;
        }
        let written = std::fs::create_dir_all(&self.folder)
            .and_then(|()| durable::replace_durably(&self.path(name), bytes, private(valid)));
        if written.is_err() {
            log(LogLevel::Error, "authenticator.save", None);
        }
        written.is_ok()
    }
}

impl Storage for Files {
    fn read_vault(&self) -> SavedVault {
        if self.is_out_of_reach() {
            return SavedVault::NotNow;
        }
        match self.read(VAULT_FILE, LARGEST_VAULT, is_vault) {
            Ok(recovered) => read_back(recovered.bytes.as_deref(), recovered.primary_broken),
            Err(_) => SavedVault::NotNow,
        }
    }

    fn write_vault(&self, vault: &Vault) -> bool {
        vault
            .to_bytes()
            .is_ok_and(|bytes| self.write(VAULT_FILE, &bytes, is_vault))
    }

    fn read_device(&self) -> DeviceDoc {
        self.read(DEVICE_FILE, LARGEST_DEVICE, is_device_doc)
            .ok()
            .and_then(|recovered| serde_json::from_slice(recovered.bytes.as_deref()?).ok())
            .unwrap_or_default()
    }

    fn write_device(&self, doc: &DeviceDoc) -> bool {
        serde_json::to_vec_pretty(doc)
            .is_ok_and(|bytes| self.write(DEVICE_FILE, &bytes, is_device_doc))
    }

    fn keep_damaged_vault_aside(&self) -> bool {
        if self.only_reads {
            return false;
        }
        let vault = self.path(VAULT_FILE);
        let kept = std::fs::rename(&vault, self.path(DAMAGED));
        let moved = match kept {
            Err(problem) => problem.kind() == std::io::ErrorKind::NotFound,
            Ok(()) => true,
        };
        moved && remove_with_backup(&vault)
    }

    fn erase(&self) -> bool {
        if self.only_reads {
            return false;
        }
        let vault = remove_with_backup(&self.path(VAULT_FILE));
        let device = remove_with_backup(&self.path(DEVICE_FILE));
        let damaged = remove(&self.path(DAMAGED));
        vault && device && damaged
    }
}
