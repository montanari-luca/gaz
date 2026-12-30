use ardia_otp::{Error, Vault};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const FOLDER: &str = "Authenticator";
pub const VAULT_FILE: &str = "vault.json";
pub const DEVICE_FILE: &str = "device.json";
pub const LARGEST_VAULT: u64 = 64 << 20;
pub const LARGEST_DEVICE: u64 = 4 << 20;
const DEVICE_VERSION: u32 = 1;

#[derive(Debug)]
pub enum SavedVault {
    NotNow,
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

pub fn is_vault(bytes: &[u8]) -> bool {
    matches!(Vault::parse(bytes), Ok(_) | Err(Error::NewerVersion))
}

pub fn is_device_doc(bytes: &[u8]) -> bool {
    serde_json::from_slice::<DeviceDoc>(bytes).is_ok()
}

pub trait Storage: Send + Sync {
    fn read_vault(&self) -> SavedVault;
    fn write_vault(&self, vault: &Vault) -> bool;
    fn read_device(&self) -> DeviceDoc;
    fn write_device(&self, doc: &DeviceDoc) -> bool;
    fn keep_damaged_vault_aside(&self) -> bool;
    fn erase(&self) -> bool;

    fn write_vault_over_its_backup(&self, vault: &Vault) -> bool {
        self.write_vault(vault) && self.write_vault(vault)
    }
}

pub fn read_back(bytes: Option<&[u8]>, primary_broken: bool) -> SavedVault {
    match bytes.map(Vault::parse) {
        Some(Ok(vault)) => SavedVault::Good(Box::new(vault)),
        Some(Err(Error::NewerVersion)) => SavedVault::TooNew,
        Some(Err(_)) => SavedVault::Damaged,
        None if primary_broken => SavedVault::Damaged,
        None => SavedVault::Missing,
    }
}
