use std::collections::BTreeMap;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::account::{Account, Draft};
use crate::kdf::{self, Cost, KEY_BYTES, SALT_BYTES};
use crate::recovery::RecoveryKey;
use crate::{base32, seal, Error};

pub const VERSION: u32 = 1;
pub const MOST_ACCOUNTS: usize = 2_000;
const ID_LENGTH: usize = 26;

#[derive(Clone)]
pub struct VaultKey(Zeroizing<[u8; KEY_BYTES]>);

impl VaultKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<VaultKey, Error> {
        let bytes: [u8; KEY_BYTES] = bytes.try_into().map_err(|_| Error::Format)?;
        Ok(VaultKey(Zeroizing::new(bytes)))
    }

    pub fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordSlot {
    pub salt: String,
    #[serde(flatten)]
    pub cost: Cost,
    pub sealed: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySlots {
    pub changed: i64,
    pub password: PasswordSlot,
    pub recovery: String,
    pub proof: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub sealed: String,
    pub changed: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vault {
    pub version: u32,
    pub id: String,
    pub created: i64,
    pub keys: KeySlots,
    #[serde(default)]
    pub accounts: BTreeMap<String, Sealed>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

pub struct Made {
    pub vault: Vault,
    pub key: VaultKey,
    pub recovery: RecoveryKey,
}

#[derive(Debug, Default)]
pub struct Listing {
    pub accounts: Vec<Account>,
    pub unreadable: Vec<String>,
}

pub fn new_id() -> Result<String, Error> {
    Ok(base32::encode(&seal::random::<16>()?).to_ascii_lowercase())
}

pub fn is_id(text: &str) -> bool {
    text.len() == ID_LENGTH && text.bytes().all(|b| matches!(b, b'a'..=b'z' | b'2'..=b'7'))
}

fn password_slot(
    vault: &str,
    key: &VaultKey,
    password: &str,
    cost: Cost,
) -> Result<PasswordSlot, Error> {
    if !kdf::acceptable(password) {
        return Err(Error::WeakPassword);
    }
    let salt = seal::random::<SALT_BYTES>()?;
    let wrapping = kdf::stretch(password, &salt, cost)?;
    let salt = BASE64.encode(salt);
    let sealed = seal::seal(
        &wrapping,
        &slot_context(vault, &salt, cost)
            .each_ref()
            .map(String::as_str),
        key.bytes(),
    )?;
    Ok(PasswordSlot { salt, cost, sealed })
}

fn slot_context(vault: &str, salt: &str, cost: Cost) -> [String; 4] {
    [
        "password".to_owned(),
        vault.to_owned(),
        salt.to_owned(),
        format!("{}/{}/{}", cost.memory, cost.passes, cost.lanes),
    ]
}

impl KeySlots {
    pub fn unlock(&self, vault: &str, password: &str) -> Result<VaultKey, Error> {
        let slot = &self.password;
        let salt: [u8; SALT_BYTES] = BASE64
            .decode(&slot.salt)
            .ok()
            .and_then(|salt| salt.try_into().ok())
            .ok_or(Error::Format)?;
        let wrapping = kdf::stretch(password, &salt, slot.cost)?;
        let context = slot_context(vault, &slot.salt, slot.cost);
        let key = VaultKey::from_bytes(&seal::open(
            &wrapping,
            &context.each_ref().map(String::as_str),
            &slot.sealed,
        )?)?;
        self.check(vault, key)
    }

    pub fn check(&self, vault: &str, key: VaultKey) -> Result<VaultKey, Error> {
        seal::open(
            &*seal::derive(key.bytes(), vault, "proof")?,
            &["proof", vault],
            &self.proof,
        )?;
        Ok(key)
    }
}

impl Vault {
    pub fn create(password: &str, cost: Cost, now: i64) -> Result<Made, Error> {
        let id = new_id()?;
        let key = VaultKey(Zeroizing::new(seal::random()?));
        let recovery = RecoveryKey::new()?;
        let keys = KeySlots {
            changed: now,
            password: password_slot(&id, &key, password, cost)?,
            recovery: seal::seal(
                &*recovery.wrapping_key(&id)?,
                &["recovery", &id],
                key.bytes(),
            )?,
            proof: seal::seal(
                &*seal::derive(key.bytes(), &id, "proof")?,
                &["proof", &id],
                b"",
            )?,
            extra: Map::new(),
        };
        let vault = Vault {
            version: VERSION,
            id,
            created: now,
            keys,
            accounts: BTreeMap::new(),
            extra: Map::new(),
        };
        Ok(Made {
            vault,
            key,
            recovery,
        })
    }

    pub fn parse(bytes: &[u8]) -> Result<Vault, Error> {
        let raw: Value = serde_json::from_slice(bytes).map_err(|_| Error::Format)?;
        match raw.get("version").and_then(Value::as_u64) {
            Some(version) if version == u64::from(VERSION) => {}
            Some(version) if version > u64::from(VERSION) => return Err(Error::NewerVersion),
            _ => return Err(Error::Format),
        }
        let vault: Vault = serde_json::from_value(raw).map_err(|_| Error::Format)?;
        let known = is_id(&vault.id) && vault.accounts.keys().all(|id| is_id(id));
        known.then_some(vault).ok_or(Error::Format)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec_pretty(self).map_err(|_| Error::Format)
    }

    pub fn unlock(&self, password: &str) -> Result<VaultKey, Error> {
        self.keys.unlock(&self.id, password)
    }

    pub fn unlock_with_recovery(&self, text: &str) -> Result<VaultKey, Error> {
        let wrapping = RecoveryKey::parse(text)?.wrapping_key(&self.id)?;
        let key = VaultKey::from_bytes(&seal::open(
            &wrapping,
            &["recovery", &self.id],
            &self.keys.recovery,
        )?)?;
        self.check(key)
    }

    pub fn check(&self, key: VaultKey) -> Result<VaultKey, Error> {
        self.keys.check(&self.id, key)
    }

    pub fn set_password(
        &mut self,
        key: &VaultKey,
        password: &str,
        cost: Cost,
        now: i64,
    ) -> Result<(), Error> {
        self.check(key.clone())?;
        self.keys.password = password_slot(&self.id, key, password, cost)?;
        self.keys.changed = now.max(self.keys.changed + 1);
        Ok(())
    }

    pub fn new_recovery_key(&mut self, key: &VaultKey, now: i64) -> Result<RecoveryKey, Error> {
        self.check(key.clone())?;
        let recovery = RecoveryKey::new()?;
        self.keys.recovery = seal::seal(
            &*recovery.wrapping_key(&self.id)?,
            &["recovery", &self.id],
            key.bytes(),
        )?;
        self.keys.changed = now.max(self.keys.changed + 1);
        Ok(recovery)
    }

    fn account_key(&self, key: &VaultKey) -> Result<Zeroizing<[u8; KEY_BYTES]>, Error> {
        seal::derive(key.bytes(), &self.id, "account")
    }

    pub fn put(&mut self, key: &VaultKey, account: &Account, now: i64) -> Result<(), Error> {
        self.check(key.clone())?;
        if !is_id(&account.id) {
            return Err(Error::Format);
        }
        if !self.accounts.contains_key(&account.id) && self.accounts.len() >= MOST_ACCOUNTS {
            return Err(Error::TooLarge);
        }
        let sealed = seal::seal(
            &*self.account_key(key)?,
            &["account", &self.id, &account.id],
            &account.to_bytes()?,
        )?;
        let changed = self
            .accounts
            .get(&account.id)
            .map_or(now, |known| now.max(known.changed + 1));
        self.accounts
            .insert(account.id.clone(), Sealed { sealed, changed });
        Ok(())
    }

    pub fn open(&self, key: &VaultKey, id: &str) -> Result<Account, Error> {
        let record = self.accounts.get(id).ok_or(Error::Format)?;
        self.open_sealed(&*self.account_key(key)?, id, record)
    }

    fn open_sealed(
        &self,
        key: &[u8; KEY_BYTES],
        id: &str,
        record: &Sealed,
    ) -> Result<Account, Error> {
        let plain = seal::open(key, &["account", &self.id, id], &record.sealed)?;
        Account::from_bytes(id, &plain)
    }

    pub fn list(&self, key: &VaultKey) -> Result<Listing, Error> {
        let account_key = self.account_key(key)?;
        let mut listing = Listing::default();
        for (id, record) in &self.accounts {
            match self.open_sealed(&account_key, id, record) {
                Ok(account) => listing.accounts.push(account),
                Err(_) => listing.unreadable.push(id.clone()),
            }
        }
        listing.accounts.sort_by_cached_key(|account| {
            (
                account.title().to_lowercase(),
                account.name.to_lowercase(),
                account.created,
                account.id.clone(),
            )
        });
        Ok(listing)
    }

    pub fn add(&mut self, key: &VaultKey, drafts: Vec<Draft>, now: i64) -> Result<Added, Error> {
        let mut next = self.clone();
        let mut added = Added::default();
        let accounts = drafts
            .into_iter()
            .map(|draft| Ok(draft.save_as(new_id()?, now)));
        next.keep_all(
            key,
            accounts.collect::<Result<_, Error>>()?,
            now,
            &mut added,
        )?;
        *self = next;
        Ok(added)
    }

    fn keep_all(
        &mut self,
        key: &VaultKey,
        accounts: Vec<Account>,
        now: i64,
        added: &mut Added,
    ) -> Result<(), Error> {
        let mut known = self.list(key)?.accounts;
        for account in accounts {
            if let Some(same) = known
                .iter_mut()
                .find(|known| known.generator == account.generator)
            {
                let before = same.sites.len();
                let sites = same.sites.iter().chain(&account.sites).map(String::as_str);
                let sites = crate::account::clean_sites(sites);
                if sites.len() > before {
                    same.sites = sites;
                    self.put(key, same, now)?;
                }
                added.already += 1;
                continue;
            }
            self.put(key, &account, now)?;
            added.ids.push(account.id.clone());
            known.push(account);
        }
        Ok(())
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let removed = self.accounts.remove(id).is_some();
        if removed {
            crate::synced::note_removed(self, id);
        }
        removed
    }

    pub fn absorb(
        &mut self,
        key: &VaultKey,
        other: &Vault,
        other_key: &VaultKey,
        now: i64,
    ) -> Result<Added, Error> {
        let listing = other.list(other_key)?;
        if !listing.unreadable.is_empty() {
            return Err(Error::Authentication);
        }
        let mut next = self.clone();
        let mut added = Added::default();
        let mut accounts = listing.accounts;
        for account in &mut accounts {
            if self.accounts.contains_key(&account.id) {
                account.id = new_id()?;
            }
        }
        next.keep_all(key, accounts, now, &mut added)?;
        *self = next;
        Ok(added)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Added {
    pub ids: Vec<String>,
    pub already: usize,
}
