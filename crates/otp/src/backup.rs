use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::account::{Account, Draft};
use crate::formats::{Imported, Skipped, Source};
use crate::kdf::{self, Cost, SALT_BYTES};
use crate::{seal, uri, Error};

const FORMAT: &str = "gaz-authenticator-backup";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Backup {
    format: String,
    version: u32,
    created: i64,
    salt: String,
    #[serde(flatten)]
    cost: Cost,
    sealed: String,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    link: Zeroizing<String>,
    #[serde(default)]
    sites: Vec<String>,
}

pub fn is_backup(value: &Value) -> bool {
    value.get("format").and_then(Value::as_str) == Some(FORMAT)
}

pub fn looks_like_backup(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| is_backup(&value))
}

fn context(salt: &str, cost: Cost, created: i64) -> [String; 4] {
    [
        "backup".to_owned(),
        salt.to_owned(),
        format!("{}/{}/{}", cost.memory, cost.passes, cost.lanes),
        created.to_string(),
    ]
}

pub fn write(accounts: &[Account], password: &str, cost: Cost, now: i64) -> Result<Vec<u8>, Error> {
    if !kdf::acceptable(password) {
        return Err(Error::WeakPassword);
    }
    let entries: Vec<Entry> = accounts
        .iter()
        .map(|account| Entry {
            link: account.setup_link(),
            sites: account.sites.clone(),
        })
        .collect();
    let mut plain = Zeroizing::new(Vec::with_capacity(512 * (entries.len() + 1)));
    serde_json::to_writer(&mut *plain, &entries).map_err(|_| Error::Format)?;
    let salt = seal::random::<SALT_BYTES>()?;
    let key = kdf::stretch(password, &salt, cost)?;
    let salt = BASE64.encode(salt);
    let sealed = seal::seal(
        &key,
        &context(&salt, cost, now).each_ref().map(String::as_str),
        &plain,
    )?;
    let backup = Backup {
        format: FORMAT.to_owned(),
        version: VERSION,
        created: now,
        salt,
        cost,
        sealed,
    };
    serde_json::to_vec_pretty(&backup).map_err(|_| Error::Format)
}

pub fn read(bytes: &[u8], password: &str) -> Result<Imported, Error> {
    if bytes.len() > seal::LONGEST_SEALED + 4096 {
        return Err(Error::TooLarge);
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| Error::Format)?;
    if !is_backup(&value) {
        return Err(Error::Format);
    }
    if value.get("version").and_then(Value::as_u64) > Some(u64::from(VERSION)) {
        return Err(Error::NewerVersion);
    }
    let backup: Backup = serde_json::from_value(value).map_err(|_| Error::Format)?;
    let salt: [u8; SALT_BYTES] = BASE64
        .decode(&backup.salt)
        .ok()
        .and_then(|salt| salt.try_into().ok())
        .ok_or(Error::Format)?;
    let key = kdf::stretch(password, &salt, backup.cost)?;
    let context = context(&backup.salt, backup.cost, backup.created);
    let plain = seal::open(
        &key,
        &context.each_ref().map(String::as_str),
        &backup.sealed,
    )?;
    let entries: Vec<Entry> = serde_json::from_slice(&plain).map_err(|_| Error::Format)?;
    let mut out = Imported::from(Source::Backup);
    for entry in entries {
        match uri::parse(&entry.link) {
            Ok(draft) => out.drafts.push(Draft {
                sites: entry.sites,
                ..draft
            }),
            Err(reason) => out.skipped.push(Skipped::new("", "", reason)),
        }
    }
    Ok(out)
}
