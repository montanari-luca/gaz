use std::collections::BTreeSet;
use std::sync::Arc;

use ardia_otp::synced::{Key, combine};
use ardia_otp::vault::{Made, VaultKey};
use ardia_otp::{Cost, Draft, Generator, Vault};
use ardia_state::sync_engine::scope::{Adapter, ScopeState};
use parking_lot::Mutex;

use super::{AuthenticatorAdapter, SyncedVault, VaultToSync};
use crate::adapters::tests_support::{MemoryTransport, run_cycle};

const CHEAP: Cost = Cost {
    memory: 19 * 1024,
    passes: 1,
    lanes: 1,
};
const SCOPE: &str = "app";

#[derive(Default)]
struct Kept {
    vault: Option<Vault>,
    other: Option<Vault>,
    unreadable: bool,
    refuses: bool,
    saves: usize,
}

#[derive(Default)]
struct Keeper(Mutex<Kept>);

impl SyncedVault for Keeper {
    fn saved(&self) -> VaultToSync {
        let kept = self.0.lock();
        match &kept.vault {
            _ if kept.unreadable => VaultToSync::Unreadable,
            Some(vault) => VaultToSync::Vault(Box::new(vault.clone())),
            None => VaultToSync::Nothing,
        }
    }

    fn replace(&self, before: Option<&Vault>, after: Vault) -> bool {
        let mut kept = self.0.lock();
        if kept.refuses || kept.vault.as_ref() != before {
            return false;
        }
        kept.vault = Some(after);
        kept.saves += 1;
        true
    }

    fn found(&self, other: Option<&Vault>) {
        self.0.lock().other = other.cloned();
    }
}

struct Device {
    name: &'static str,
    keeper: Arc<Keeper>,
    state: ScopeState,
}

impl Device {
    fn new(name: &'static str, vault: Option<&Vault>) -> Device {
        let keeper = Arc::new(Keeper::default());
        keeper.0.lock().vault = vault.cloned();
        Device {
            name,
            keeper,
            state: ScopeState::default(),
        }
    }

    fn sync(&mut self, folder: &MemoryTransport) {
        let adapter = AuthenticatorAdapter::new(self.keeper.clone());
        let adapters = adapter.map(|adapter| Box::new(adapter) as Box<dyn Adapter>);
        run_cycle(
            folder,
            SCOPE,
            &mut self.state,
            self.name,
            adapters.into_iter().collect(),
        );
    }

    fn vault(&self) -> Vault {
        self.keeper.0.lock().vault.clone().expect("it has a vault")
    }

    fn other(&self) -> Option<Vault> {
        self.keeper.0.lock().other.clone()
    }

    fn edit(&self, work: impl FnOnce(&mut Vault)) {
        work(self.keeper.0.lock().vault.as_mut().expect("it has a vault"));
    }

    fn names(&self, key: &VaultKey) -> BTreeSet<String> {
        let accounts = self.vault().list(key).expect("the key opens it").accounts;
        accounts.into_iter().map(|account| account.name).collect()
    }
}

fn draft(name: &str) -> Draft {
    let secret = name.repeat(10).into_bytes();
    let generator = Generator::new(secret.into(), ardia_otp::Algorithm::Sha1, 6, 30);
    Draft::new("Site", name, generator.expect("the key is long enough"))
}

fn made(names: &[&str]) -> (Vault, VaultKey) {
    made_at(100, names)
}

fn made_at(created: i64, names: &[&str]) -> (Vault, VaultKey) {
    let Made { mut vault, key, .. } =
        Vault::create("correct horse", CHEAP, created).expect("a vault is made");
    add(&mut vault, &key, names);
    (vault, key)
}

fn add(vault: &mut Vault, key: &VaultKey, names: &[&str]) {
    let drafts = names.iter().map(|name| draft(name)).collect();
    vault.add(key, drafts, 200).expect("they fit");
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn live_vaults(folder: &MemoryTransport, reader: &Device) -> BTreeSet<String> {
    assert!(!folder.all_ops().is_empty());
    let live = reader.state.records.iter().filter(|(_, r)| !r.v.is_null());
    live.filter_map(|(key, _)| Some(Key::read(key)?.vault().to_owned()))
        .collect()
}

#[test]
fn accounts_edits_and_deletions_reach_the_other_device_while_it_stays_locked() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one", "two"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    second.sync(&folder);
    assert_eq!(second.vault().keys, vault.keys);
    assert_eq!(second.names(&key), set(&["one", "two"]));

    let gone = second.vault().list(&key).expect("it opens").accounts[0]
        .id
        .clone();
    second.edit(|vault| assert!(vault.remove(&gone)));
    second.edit(|vault| add(vault, &key, &["three"]));
    first.edit(|vault| add(vault, &key, &["four"]));
    for _ in 0..2 {
        second.sync(&folder);
        first.sync(&folder);
    }
    assert_eq!(first.names(&key), set(&["two", "three", "four"]));
    assert_eq!(second.names(&key), first.names(&key));
}

#[test]
fn nothing_readable_reaches_the_folder() {
    let folder = MemoryTransport::default();
    let (vault, _) = made(&["luca@example.com"]);
    Device::new("first", Some(&vault)).sync(&folder);
    let written = format!("{:?}", folder.all_ops());
    assert!(written.contains(&vault.id));
    for word in ["luca", "example", "Site", "correct horse"] {
        assert!(!written.contains(word), "{word}");
    }
}

#[test]
fn nothing_is_written_again_when_nothing_changed() {
    let folder = MemoryTransport::default();
    let (vault, _) = made(&["one"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    for _ in 0..3 {
        first.sync(&folder);
        second.sync(&folder);
    }
    assert_eq!(folder.all_ops().len(), 2);
    assert_eq!(first.keeper.0.lock().saves, 0);
    assert_eq!(second.keeper.0.lock().saves, 1);
}

fn combined(device: &mut Device, own: &VaultKey, other_key: &VaultKey) -> VaultKey {
    let other = device.other().expect("another vault is there");
    let (vault, key, _) =
        combine((&device.vault(), own), (&other, other_key), 300).expect("both keys are right");
    device.edit(|mine| *mine = vault);
    key
}

#[test]
fn two_authenticators_ask_to_be_combined_and_end_as_one() {
    for (our_time, their_time) in [(100, 200), (200, 100)] {
        let folder = MemoryTransport::default();
        let (ours, our_key) = made_at(our_time, &["one", "both"]);
        let (theirs, their_key) = made_at(their_time, &["two", "both"]);
        let mut first = Device::new("first", Some(&ours));
        let mut second = Device::new("second", Some(&theirs));
        for _ in 0..2 {
            first.sync(&folder);
            second.sync(&folder);
        }
        assert_eq!(first.vault(), ours);
        assert_eq!(second.vault(), theirs);
        assert_eq!(first.other().map(|other| other.id), Some(theirs.id.clone()));
        assert_eq!(second.other().map(|other| other.id), Some(ours.id));

        let key = combined(&mut first, &our_key, &their_key);
        first.sync(&folder);
        second.sync(&folder);
        if our_time < their_time {
            assert_eq!(second.vault().id, theirs.id);
            combined(&mut second, &their_key, &key);
        }
        for _ in 0..2 {
            second.sync(&folder);
            first.sync(&folder);
        }
        assert_eq!(first.names(&key), set(&["one", "two", "both"]));
        assert_eq!(second.names(&key), first.names(&key));
        assert_eq!((first.other(), second.other()), (None, None));
        let kept = BTreeSet::from([first.vault().id]);
        assert_eq!(live_vaults(&folder, &first), kept);
    }
}

#[test]
fn an_unreadable_vault_sends_and_takes_nothing() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    second.sync(&folder);
    second.keeper.0.lock().unreadable = true;
    first.edit(|vault| add(vault, &key, &["two"]));
    first.sync(&folder);
    second.sync(&folder);
    let before = folder.all_ops().len();
    assert_eq!(second.names(&key), set(&["one"]));
    second.keeper.0.lock().unreadable = false;
    second.sync(&folder);
    assert_eq!(second.names(&key), set(&["one", "two"]));
    assert_eq!(folder.all_ops().len(), before);
}

#[test]
fn a_change_that_could_not_be_saved_comes_again() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    second.keeper.0.lock().refuses = true;
    second.sync(&folder);
    assert_eq!(second.keeper.0.lock().vault, None);
    second.keeper.0.lock().refuses = false;
    second.sync(&folder);
    assert_eq!(second.names(&key), set(&["one"]));
}

#[test]
fn a_crash_after_saving_the_vault_but_not_the_sync_state_loses_nothing() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one", "two"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    let mut before = second.state.clone();
    second.sync(&folder);
    for name in ["three", "four"] {
        second.state = before;
        second.sync(&folder);
        first.edit(|vault| add(vault, &key, &[name]));
        first.sync(&folder);
        before = second.state.clone();
        second.sync(&folder);
    }
    let gone = first.vault().accounts.keys().next().cloned();
    first.edit(|vault| assert!(vault.remove(&gone.expect("it has accounts"))));
    first.sync(&folder);
    before = second.state.clone();
    second.sync(&folder);
    second.state = before;
    for _ in 0..2 {
        second.sync(&folder);
        first.sync(&folder);
    }
    assert_eq!(first.names(&key).len(), 3);
    assert_eq!(second.names(&key), first.names(&key));
}

#[test]
fn an_older_copy_of_the_vault_catches_up_and_erases_nothing() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    second.sync(&folder);
    first.edit(|vault| add(vault, &key, &["two"]));
    first.sync(&folder);
    second.sync(&folder);
    second.edit(|mine| *mine = vault.clone());
    second.sync(&folder);
    first.sync(&folder);
    assert_eq!(first.names(&key), set(&["one", "two"]));
    assert_eq!(second.names(&key), first.names(&key));
}

#[test]
fn a_device_that_starts_over_takes_the_vault_again() {
    let folder = MemoryTransport::default();
    let (vault, key) = made(&["one"]);
    let mut first = Device::new("first", Some(&vault));
    let mut second = Device::new("second", None);
    first.sync(&folder);
    second.sync(&folder);
    second.keeper.0.lock().vault = None;
    second.sync(&folder);
    first.sync(&folder);
    assert_eq!(second.names(&key), set(&["one"]));
    assert_eq!(first.names(&key), set(&["one"]));
}
