use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::vault::{is_id, Added, KeySlots, Sealed, Vault, VaultKey, VERSION};
use crate::Error;

pub const PREFIX: &str = "otp";
const VAULT: &str = "otpv:";
const ACCOUNT: &str = "otp:";
const ABSORBED: &str = "absorbed";
const REMOVED: &str = "removed";
const MOST_REMOVED: usize = 4_000;

pub type Base<'a> = &'a dyn Fn(&str) -> Option<Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    Vault(&'a str),
    Account { vault: &'a str, id: &'a str },
}

impl<'a> Key<'a> {
    pub fn read(text: &'a str) -> Option<Key<'a>> {
        if let Some(vault) = text.strip_prefix(VAULT) {
            return is_id(vault).then_some(Key::Vault(vault));
        }
        let (vault, id) = text.strip_prefix(ACCOUNT)?.split_once(':')?;
        (is_id(vault) && is_id(id)).then_some(Key::Account { vault, id })
    }

    pub fn vault(self) -> &'a str {
        match self {
            Key::Vault(vault) | Key::Account { vault, .. } => vault,
        }
    }

    pub fn text(self) -> String {
        match self {
            Key::Vault(vault) => format!("{VAULT}{vault}"),
            Key::Account { vault, id } => format!("{ACCOUNT}{vault}:{id}"),
        }
    }
}

fn account_value(record: &Sealed) -> Value {
    json!({ "s": record.sealed, "m": record.changed })
}

fn vault_value(vault: &Vault) -> Value {
    json!({ "v": vault.version, "c": vault.created, "k": vault.keys })
}

fn account_of(value: &Value) -> Option<Sealed> {
    Some(Sealed {
        sealed: value.get("s")?.as_str()?.to_owned(),
        changed: value.get("m")?.as_i64()?,
    })
}

fn vault_of(id: &str, value: &Value) -> Option<Vault> {
    if value.get("v")?.as_u64()? != u64::from(VERSION) {
        return None;
    }
    let keys: KeySlots = serde_json::from_value(value.get("k")?.clone()).ok()?;
    Some(Vault {
        version: VERSION,
        id: id.to_owned(),
        created: value.get("c")?.as_i64()?,
        keys,
        accounts: BTreeMap::new(),
        extra: Map::new(),
    })
}

pub fn changed_at(value: &Value) -> Option<i64> {
    let time = value.get("m").or_else(|| value.get("k")?.get("changed"));
    time?.as_i64()
}

pub fn records(vault: &Vault) -> BTreeMap<String, Value> {
    let accounts = vault.accounts.iter().map(|(id, record)| {
        let key = Key::Account {
            vault: &vault.id,
            id,
        };
        (key.text(), account_value(record))
    });
    accounts
        .chain([(Key::Vault(&vault.id).text(), vault_value(vault))])
        .collect()
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Remote {
    vaults: BTreeMap<String, Vault>,
    unread: BTreeSet<String>,
    deleted: BTreeSet<String>,
}

impl Remote {
    pub fn read<'a>(records: impl IntoIterator<Item = (&'a str, &'a Value)>) -> Remote {
        let mut remote = Remote::default();
        let mut accounts = Vec::new();
        for (text, value) in records {
            match Key::read(text) {
                Some(Key::Vault(vault)) if value.is_null() => {
                    remote.deleted.insert(vault.to_owned());
                }
                Some(_) if value.is_null() => {}
                Some(Key::Vault(vault)) => match vault_of(vault, value) {
                    Some(read) => {
                        remote.vaults.insert(vault.to_owned(), read);
                    }
                    None => {
                        remote.unread.insert(vault.to_owned());
                    }
                },
                Some(Key::Account { vault, id }) => accounts.push((vault, id, value)),
                None => {}
            }
        }
        for (vault, id, value) in accounts {
            if let (Some(vault), Some(record)) = (remote.vaults.get_mut(vault), account_of(value)) {
                vault.accounts.insert(id.to_owned(), record);
            }
        }
        remote
    }

    pub fn to_adopt(&self) -> Option<&Vault> {
        self.vaults
            .values()
            .min_by(|a, b| seniority(a).cmp(&seniority(b)))
    }

    pub fn other_than(&self, ours: &Vault) -> Option<&Vault> {
        let absorbed = absorbed(ours);
        let retired = |vault: &Vault| {
            absorbed
                .get(&vault.id)
                .is_some_and(|ids| holds_all(ids, vault))
        };
        self.vaults
            .values()
            .filter(|vault| vault.id != ours.id && !retired(vault))
            .min_by(|a, b| seniority(a).cmp(&seniority(b)))
    }
}

fn seniority(vault: &Vault) -> (i64, &str) {
    (vault.created, &vault.id)
}

type Absorbed = BTreeMap<String, BTreeSet<String>>;

fn ids_of(list: Option<&Value>) -> Vec<String> {
    let ids = list.and_then(Value::as_array).into_iter().flatten();
    ids.filter_map(Value::as_str)
        .filter(|id| is_id(id))
        .map(str::to_owned)
        .collect()
}

fn holds_all(ids: &BTreeSet<String>, vault: &Vault) -> bool {
    vault.accounts.keys().all(|id| ids.contains(id))
}

fn absorbed(vault: &Vault) -> Absorbed {
    let vaults = vault.extra.get(ABSORBED).and_then(Value::as_object);
    let vaults = vaults.into_iter().flatten().filter(|(id, _)| is_id(id));
    vaults
        .map(|(id, ids)| (id.clone(), ids_of(Some(ids)).into_iter().collect()))
        .collect()
}

fn note_absorbed(vault: &mut Vault, more: Absorbed) {
    let mut all = absorbed(vault);
    for (id, ids) in more {
        all.entry(id).or_default().extend(ids);
    }
    all.remove(&vault.id);
    vault.extra.insert(ABSORBED.to_owned(), json!(all));
}

fn whole(vault: &Vault) -> Absorbed {
    [(vault.id.clone(), vault.accounts.keys().cloned().collect())].into()
}

pub(crate) fn note_removed(vault: &mut Vault, id: &str) {
    let mut ids = ids_of(vault.extra.get(REMOVED));
    ids.push(id.to_owned());
    let old = ids.len().saturating_sub(MOST_REMOVED);
    vault.extra.insert(REMOVED.to_owned(), json!(ids[old..]));
}

fn forget_removed(vault: &mut Vault, id: &str) {
    let mut ids = ids_of(vault.extra.get(REMOVED));
    if ids.iter().any(|removed| removed == id) {
        ids.retain(|removed| removed != id);
        vault.extra.insert(REMOVED.to_owned(), json!(ids));
    }
}

pub fn drop_from_sync(ours: &mut Vault, other: &Vault) {
    note_absorbed(ours, whole(other));
}

pub fn stays<'a>(ours: &'a Vault, other: &'a Vault) -> &'a Vault {
    std::cmp::min_by_key(ours, other, |vault| (vault.created, vault.id.clone()))
}

pub fn combine(
    ours: (&Vault, &VaultKey),
    other: (&Vault, &VaultKey),
    now: i64,
) -> Result<(Vault, VaultKey, Added), Error> {
    let (stays, goes) = match stays(ours.0, other.0).id == ours.0.id {
        true => (ours, other),
        false => (other, ours),
    };
    let mut vault = stays.0.clone();
    let taken = absorbed(&vault).remove(&goes.0.id).unwrap_or_default();
    let mut new = goes.0.clone();
    new.accounts.retain(|id, _| !taken.contains(id));
    let added = vault.absorb(stays.1, &new, goes.1, now)?;
    note_absorbed(&mut vault, absorbed(goes.0));
    note_absorbed(&mut vault, whole(goes.0));
    Ok((vault, stays.1.clone(), added))
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub values: BTreeMap<String, Value>,
    gone_vaults: BTreeSet<String>,
    gone_accounts: BTreeSet<String>,
}

impl Outgoing {
    pub fn speaks_for(&self, key: &str) -> bool {
        self.values.contains_key(key)
            || match Key::read(key) {
                Some(Key::Vault(vault)) => self.gone_vaults.contains(vault),
                Some(Key::Account { vault, .. }) => {
                    self.gone_vaults.contains(vault) || self.gone_accounts.contains(key)
                }
                None => false,
            }
    }
}

fn is_older(value: &Value, than: &Value) -> bool {
    changed_at(value) < changed_at(than)
}

pub fn outgoing(ours: Option<&Vault>, remote: &Remote, base: Base) -> Outgoing {
    let Some(ours) = ours else {
        return Outgoing::default();
    };
    let mut out = Outgoing {
        gone_vaults: absorbed(ours)
            .into_iter()
            .filter(|(id, ids)| {
                remote
                    .vaults
                    .get(id)
                    .is_none_or(|vault| holds_all(ids, vault))
            })
            .map(|(id, _)| id)
            .collect(),
        ..Outgoing::default()
    };
    let replaced = remote.deleted.contains(&ours.id) && remote.other_than(ours).is_some();
    if replaced || remote.unread.contains(&ours.id) {
        return out;
    }
    out.values = records(ours);
    out.values
        .retain(|key, value| base(key).is_none_or(|base| !is_older(value, &base)));
    out.gone_accounts = ids_of(ours.extra.get(REMOVED))
        .iter()
        .filter(|id| !ours.accounts.contains_key(*id))
        .map(|id| {
            Key::Account {
                vault: &ours.id,
                id,
            }
            .text()
        })
        .collect();
    out
}

fn value_in(vault: &Vault, key: Key) -> Option<Value> {
    match key {
        Key::Vault(_) => Some(vault_value(vault)),
        Key::Account { id, .. } => vault.accounts.get(id).map(account_value),
    }
}

enum Local {
    Behind,
    Edited,
}

fn standing(ours: &Vault, removed: &BTreeSet<String>, key: Key, base: Base) -> Local {
    match (value_in(ours, key), base(&key.text())) {
        (Some(local), Some(base)) if local == base || is_older(&local, &base) => Local::Behind,
        (Some(_), _) => Local::Edited,
        (None, Some(_)) if matches!(key, Key::Account { id, .. } if removed.contains(id)) => {
            Local::Edited
        }
        (None, _) => Local::Behind,
    }
}

fn take(ours: &mut Vault, theirs: &Vault, key: Key) {
    match key {
        Key::Vault(_) => ours.keys = theirs.keys.clone(),
        Key::Account { id, .. } => match theirs.accounts.get(id) {
            Some(record) => {
                ours.accounts.insert(id.to_owned(), record.clone());
                forget_removed(ours, id);
            }
            None => {
                ours.accounts.remove(id);
            }
        },
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Received {
    pub vault: Option<Vault>,
    pub waiting: BTreeSet<String>,
}

pub fn receive<'a>(
    ours: Option<&Vault>,
    remote: &Remote,
    base: Base,
    changed: impl IntoIterator<Item = &'a str>,
) -> Received {
    let Some(ours) = ours else {
        return Received {
            vault: remote.to_adopt().cloned(),
            waiting: BTreeSet::new(),
        };
    };
    let Some(theirs) = remote.vaults.get(&ours.id) else {
        return Received::default();
    };
    let removed: BTreeSet<String> = ids_of(ours.extra.get(REMOVED)).into_iter().collect();
    let mut next = ours.clone();
    let mut waiting = BTreeSet::new();
    for text in changed {
        let Some(key) = Key::read(text).filter(|key| key.vault() == ours.id) else {
            continue;
        };
        match standing(ours, &removed, key, base) {
            Local::Behind => take(&mut next, theirs, key),
            Local::Edited if value_in(ours, key) == value_in(theirs, key) => {}
            Local::Edited => {
                waiting.insert(text.to_owned());
            }
        }
    }
    Received {
        vault: (next != *ours).then_some(next),
        waiting,
    }
}

pub fn heal(ours: Option<&Vault>, remote: &Remote, base: Base) -> Option<Vault> {
    let theirs = match ours {
        Some(ours) => remote.vaults.get(&ours.id),
        None => remote.to_adopt(),
    }?;
    let settled: Vec<String> = records(theirs)
        .into_iter()
        .filter(|(key, value)| base(key).as_ref() == Some(value))
        .map(|(key, _)| key)
        .collect();
    if ours.is_none() && settled.is_empty() {
        return None;
    }
    receive(ours, remote, base, settled.iter().map(String::as_str)).vault
}
