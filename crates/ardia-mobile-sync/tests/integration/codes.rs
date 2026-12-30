#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::Arc;

use ardia_authenticator::sync::{SyncedVault, VaultToSync};
use ardia_mobile_sync::{ChainStatus, MemoryFolder, MemoryStore, SyncEngine};
use ardia_otp::vault::VaultKey;
use ardia_otp::{Algorithm, Cost, Draft, Generator, Vault};
use parking_lot::Mutex;

use crate::engine::{browsing, mac_world, phone};

const CHEAP: Cost = Cost {
    memory: 19 * 1024,
    passes: 1,
    lanes: 1,
};
const PASSWORD: &str = "correct horse battery";

#[derive(Default)]
struct Kept(Mutex<Option<Vault>>);

impl SyncedVault for Kept {
    fn saved(&self) -> VaultToSync {
        self.0.lock().clone().map_or(VaultToSync::Nothing, |vault| {
            VaultToSync::Vault(Box::new(vault))
        })
    }

    fn replace(&self, before: Option<&Vault>, after: Vault) -> bool {
        let mut kept = self.0.lock();
        let unchanged = kept.as_ref() == before;
        if unchanged {
            *kept = Some(after);
        }
        unchanged
    }

    fn found(&self, _: Option<&Vault>) {}
}

struct Phone {
    engine: SyncEngine,
    codes: Arc<Kept>,
}

impl Phone {
    fn new(device: &str, folder: &Arc<MemoryFolder>, entropy: &[u8], prefix: char) -> Phone {
        let store = Arc::new(MemoryStore::new());
        let mut engine = phone(device, Arc::clone(folder), store, entropy, prefix);
        let codes = Arc::new(Kept::default());
        engine.share_codes(Some(codes.clone()));
        Phone { engine, codes }
    }

    fn cycle(&mut self) {
        let done = self.engine.cycle(&browsing("Phone"), false, None).unwrap();
        assert_eq!(done.status, ChainStatus::Ok);
    }

    fn names(&self, key: &VaultKey) -> Vec<String> {
        let vault = self.codes.0.lock().clone();
        let accounts = vault.map_or_else(Vec::new, |vault| vault.list(key).unwrap().accounts);
        let mut names: Vec<_> = accounts.into_iter().map(|account| account.name).collect();
        names.sort();
        names
    }
}

fn add(vault: &mut Vault, key: &VaultKey, name: &str, now: i64) {
    let secret = name.repeat(10).into_bytes();
    let generator = Generator::new(secret.into(), Algorithm::Sha1, 6, 30).unwrap();
    let draft = Draft::new("Site", name, generator);
    vault.add(key, vec![draft], now).unwrap();
}

#[test]
fn codes_travel_between_phones_while_both_stay_locked() {
    let (folder, entropy) = mac_world(9);
    let mut first = Phone::new("codaaaaaaaaaaaaaaaaaaaaaaa", &folder, &entropy, 'a');
    let mut second = Phone::new("codbbbbbbbbbbbbbbbbbbbbbbb", &folder, &entropy, 'b');
    let made = Vault::create(PASSWORD, CHEAP, 100).unwrap();
    let (mut vault, key) = (made.vault, made.key);
    add(&mut vault, &key, "one", 200);
    add(&mut vault, &key, "two", 201);
    *first.codes.0.lock() = Some(vault);

    first.cycle();
    second.cycle();
    assert_eq!(second.names(&key), ["one", "two"]);
    let received = second.codes.0.lock().clone().unwrap();
    let typed = received.unlock(PASSWORD).unwrap();
    assert_eq!(typed.bytes(), key.bytes());

    {
        let mut kept = second.codes.0.lock();
        let vault = kept.as_mut().unwrap();
        let gone = vault.list(&key).unwrap().accounts;
        let gone = gone.iter().find(|account| account.name == "one").unwrap();
        assert!(vault.remove(&gone.id));
        add(vault, &key, "three", 300);
    }
    second.cycle();
    first.cycle();
    assert_eq!(first.names(&key), ["three", "two"]);
}

#[test]
fn a_phone_that_stops_syncing_codes_keeps_them_and_takes_nothing_new() {
    let (folder, entropy) = mac_world(10);
    let mut first = Phone::new("codccccccccccccccccccccccc", &folder, &entropy, 'c');
    let mut second = Phone::new("codddddddddddddddddddddddd", &folder, &entropy, 'd');
    let made = Vault::create(PASSWORD, CHEAP, 100).unwrap();
    let (mut vault, key) = (made.vault, made.key);
    add(&mut vault, &key, "one", 200);
    *first.codes.0.lock() = Some(vault);
    first.cycle();
    second.cycle();

    second.engine.share_codes(None);
    add(first.codes.0.lock().as_mut().unwrap(), &key, "two", 300);
    first.cycle();
    second.cycle();
    assert_eq!(second.names(&key), ["one"]);
    first.cycle();
    assert_eq!(first.names(&key), ["one", "two"]);

    let codes = second.codes.clone();
    second.engine.share_codes(Some(codes));
    second.cycle();
    assert_eq!(second.names(&key), ["one", "two"]);
}

#[test]
fn codes_that_arrived_before_this_phone_knew_them_appear_after_the_update() {
    let (folder, entropy) = mac_world(11);
    let mut first = Phone::new("codeeeeeeeeeeeeeeeeeeeeeee", &folder, &entropy, 'e');
    let mut older = Phone::new("codfffffffffffffffffffffff", &folder, &entropy, 'f');
    older.engine.share_codes(None);
    let made = Vault::create(PASSWORD, CHEAP, 100).unwrap();
    let (mut vault, key) = (made.vault, made.key);
    add(&mut vault, &key, "one", 200);
    *first.codes.0.lock() = Some(vault);
    first.cycle();
    older.cycle();
    older.cycle();
    assert!(older.codes.0.lock().is_none());

    let codes = older.codes.clone();
    older.engine.share_codes(Some(codes));
    older.cycle();
    assert_eq!(older.names(&key), ["one"]);
    let gone = older.codes.0.lock().as_ref().unwrap().list(&key).unwrap();
    first
        .codes
        .0
        .lock()
        .as_mut()
        .unwrap()
        .remove(&gone.accounts[0].id);
    older.engine.share_codes(None);
    first.cycle();
    older.cycle();
    let codes = older.codes.clone();
    older.engine.share_codes(Some(codes));
    older.cycle();
    assert_eq!(older.names(&key), [""; 0]);
}
