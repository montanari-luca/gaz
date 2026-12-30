use std::collections::BTreeSet;

use ardia_authenticator::sync::{SyncedVault, VaultToSync};
use ardia_otp::vault::VaultKey;
use ardia_otp::{Algorithm, Cost, Draft, Generator, Vault};
use parking_lot::Mutex;

use super::*;

const CODES_PHONE: &str = "iphoneoooooooooooooooooooo";
const PASSWORD: &str = "correct horse battery";
const CHEAP: Cost = Cost {
    memory: 19 * 1024,
    passes: 1,
    lanes: 1,
};

#[derive(Default)]
struct Kept(Mutex<Option<Vault>>);

impl SyncedVault for Kept {
    fn saved(&self) -> VaultToSync {
        let vault = self.0.lock().clone();
        vault.map_or(VaultToSync::Nothing, |vault| {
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

impl Kept {
    fn names(&self, key: &VaultKey) -> BTreeSet<String> {
        let vault = self.0.lock().clone();
        let accounts = vault.map_or_else(Vec::new, |vault| vault.list(key).unwrap().accounts);
        accounts.into_iter().map(|account| account.name).collect()
    }

    fn edit(&self, work: impl FnOnce(&mut Vault)) {
        work(self.0.lock().as_mut().unwrap());
    }
}

fn add(vault: &mut Vault, key: &VaultKey, name: &str, at: i64) {
    let secret = name.repeat(10).into_bytes();
    let generator = Generator::new(secret.into(), Algorithm::Sha1, 6, 30).unwrap();
    let draft = Draft::new("Site", name, generator);
    vault.add(key, vec![draft], at).unwrap();
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn codes_travel_both_ways_through_a_relay_while_every_device_stays_locked() {
    let (host, mac) = mac_on_a_relay();
    let on_mac = Arc::new(Kept::default());
    *mac.engine.host.codes.lock() = Some(on_mac.clone());
    let made = Vault::create(PASSWORD, CHEAP, 100).unwrap();
    let (mut vault, key) = (made.vault, made.key);
    add(&mut vault, &key, "one", 200);
    add(&mut vault, &key, "two", 201);
    *on_mac.0.lock() = Some(vault);
    mac_cycles(&mac, 2);

    let mut phone = Phone::on(&mac, relay_at(&host), CODES_PHONE);
    let on_phone = Arc::new(Kept::default());
    phone.engine.share_codes(Some(on_phone.clone()));
    phone.cycle();
    assert_eq!(on_phone.names(&key), set(&["one", "two"]));
    let received = on_phone.0.lock().clone().unwrap();
    assert_eq!(received.unlock(PASSWORD).unwrap().bytes(), key.bytes());

    let gone = received.list(&key).unwrap().accounts;
    let gone = gone.iter().find(|account| account.name == "one").unwrap();
    on_phone.edit(|vault| {
        assert!(vault.remove(&gone.id));
        add(vault, &key, "three", 300);
    });
    phone.cycle();
    mac_cycles(&mac, 2);
    assert_eq!(on_mac.names(&key), set(&["two", "three"]));

    assert!(mac.engine.set_type_synced("authenticator", false));
    on_mac.edit(|vault| add(vault, &key, "four", 400));
    mac_cycles(&mac, 2);
    phone.cycle();
    assert_eq!(on_phone.names(&key), set(&["two", "three"]));
}
