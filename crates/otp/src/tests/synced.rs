use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};

use super::{draft, QUICK};
use crate::synced::{combine, drop_from_sync, heal, outgoing, receive, records, Key, Remote};
use crate::vault::{Made, Vault, VaultKey};

type Stamp = (u64, usize);
type Records = BTreeMap<String, (Stamp, Value)>;

#[derive(Clone, PartialEq)]
struct Device {
    vault: Option<Vault>,
    backup: Option<Vault>,
    seen: Records,
    base: BTreeMap<String, Value>,
}

#[derive(Clone)]
struct World {
    devices: Vec<Device>,
    folder: Records,
    keys: BTreeMap<String, VaultKey>,
    made: u8,
    deleted: BTreeSet<String>,
}

thread_local! {
    static NAMES: RefCell<HashMap<String, String>> = RefCell::default();
}

fn names(vault: &Vault, key: &VaultKey) -> Vec<(String, String)> {
    let name = |id: &String, sealed: &String| {
        if let Some(name) = NAMES.with_borrow(|names| names.get(sealed).cloned()) {
            return name;
        }
        let name = vault.open(key, id).unwrap().name;
        NAMES.with_borrow_mut(|names| names.insert(sealed.clone(), name.clone()));
        name
    };
    let accounts = vault.accounts.iter();
    accounts
        .map(|(id, record)| (name(id, &record.sealed), id.clone()))
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Sync(usize),
    Add(usize),
    Delete(usize),
    Password(usize),
    Combine(usize),
    Restore(usize),
}

fn merge(into: &mut Records, from: &Records) {
    for (key, (stamp, value)) in from {
        if into.get(key).is_none_or(|(known, _)| known < stamp) {
            into.insert(key.clone(), (*stamp, value.clone()));
        }
    }
}

impl Device {
    fn remote(&self) -> Remote {
        Remote::read(
            self.seen
                .iter()
                .map(|(key, (_, value))| (key.as_str(), value)),
        )
    }

    fn save(&mut self, vault: Option<Vault>) {
        if vault.is_some() {
            self.backup = std::mem::replace(&mut self.vault, vault);
        }
    }

    fn publish(&mut self, me: usize) {
        let remote = self.remote();
        let healed = heal(self.vault.as_ref(), &remote, &|key| {
            self.base.get(key).cloned()
        });
        self.save(healed);
        let out = outgoing(self.vault.as_ref(), &remote, &|key| {
            self.base.get(key).cloned()
        });
        let known: BTreeSet<String> = self.base.keys().chain(out.values.keys()).cloned().collect();
        for key in known.into_iter().filter(|key| out.speaks_for(key)) {
            let local = out.values.get(&key).cloned();
            if self.base.get(&key) != local.as_ref() {
                let newest = self
                    .seen
                    .values()
                    .map(|((at, _), _)| *at)
                    .max()
                    .unwrap_or(0);
                let value = local.clone().unwrap_or(Value::Null);
                self.seen.insert(key.clone(), ((newest + 1, me), value));
                self.settle(&key, local);
            }
        }
    }

    fn settle(&mut self, key: &str, value: Option<Value>) {
        match value {
            Some(value) => self.base.insert(key.to_owned(), value),
            None => self.base.remove(key),
        };
    }

    fn apply(&mut self) {
        let live = |value: &Value| (!value.is_null()).then(|| value.clone());
        let changed: Vec<(String, Option<Value>)> = self
            .seen
            .iter()
            .map(|(key, (_, value))| (key.clone(), live(value)))
            .filter(|(key, value)| self.base.get(key) != value.as_ref())
            .collect();
        let keys = changed.iter().map(|(key, _)| key.as_str());
        let base = |key: &str| self.base.get(key).cloned();
        let received = receive(self.vault.as_ref(), &self.remote(), &base, keys);
        self.save(received.vault);
        for (key, value) in changed {
            if !received.waiting.contains(&key) {
                self.settle(&key, value);
            }
        }
    }
}

impl World {
    fn new(owners: &[Option<usize>]) -> World {
        let mut world = World {
            devices: Vec::new(),
            folder: Records::new(),
            keys: BTreeMap::new(),
            made: 0,
            deleted: BTreeSet::new(),
        };
        for (me, owner) in owners.iter().enumerate() {
            let vault = owner.map(|owner| match world.devices.get(owner) {
                Some(shared) => shared.vault.clone().unwrap(),
                None => {
                    let Made { vault, key, .. } =
                        Vault::create("correct horse", QUICK, 100).unwrap();
                    world.keys.insert(vault.id.clone(), key);
                    vault
                }
            });
            world.devices.push(Device {
                vault,
                backup: None,
                seen: Records::new(),
                base: BTreeMap::new(),
            });
            if *owner == Some(me) {
                world.take(Step::Add(me));
            }
        }
        world
    }

    fn accounts(&self, device: usize) -> BTreeSet<String> {
        let Some(vault) = &self.devices[device].vault else {
            return BTreeSet::new();
        };
        let all = names(vault, &self.keys[&vault.id]);
        let count = all.len();
        let names: BTreeSet<String> = all.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), count, "an account is there twice");
        names
    }

    fn names_beyond(&self, me: usize) -> BTreeSet<String> {
        let others = (0..self.devices.len()).filter(|other| *other != me);
        let mut names: BTreeSet<String> = others.flat_map(|other| self.accounts(other)).collect();
        for (_, value) in self.folder.values() {
            let sealed = value.get("s").and_then(Value::as_str);
            names.extend(
                sealed.and_then(|sealed| NAMES.with_borrow(|known| known.get(sealed).cloned())),
            );
        }
        names
    }

    fn sync(&mut self, me: usize) {
        let device = &mut self.devices[me];
        merge(&mut device.seen, &self.folder);
        device.publish(me);
        merge(&mut self.folder, &device.seen);
        device.apply();
    }

    fn take(&mut self, step: Step) {
        match step {
            Step::Sync(me) => self.sync(me),
            Step::Add(me) => {
                let Some(vault) = &mut self.devices[me].vault else {
                    return;
                };
                self.made += 1;
                let name = format!("n{}", self.made);
                let draft = draft("Site", &name, &[self.made; 10]);
                let before = vault.clone();
                vault.add(&self.keys[&vault.id], vec![draft], 200).unwrap();
                self.devices[me].backup = Some(before);
            }
            Step::Delete(me) => {
                let Some(vault) = &mut self.devices[me].vault else {
                    return;
                };
                if let Some((name, id)) = names(vault, &self.keys[&vault.id]).into_iter().min() {
                    let before = vault.clone();
                    vault.remove(&id);
                    self.deleted.insert(name);
                    self.devices[me].backup = Some(before);
                }
            }
            Step::Password(me) => {
                if let Some(vault) = &mut self.devices[me].vault {
                    vault.keys.changed += 1;
                    self.devices[me].backup = self.devices[me].vault.clone();
                }
            }
            Step::Combine(me) => {
                let device = &self.devices[me];
                let Some(vault) = &device.vault else {
                    return;
                };
                let remote = device.remote();
                let Some(other) = remote.other_than(vault) else {
                    return;
                };
                let ours = (vault, &self.keys[&vault.id]);
                let (vault, _, _) = combine(ours, (other, &self.keys[&other.id]), 300).unwrap();
                self.devices[me].save(Some(vault));
            }
            Step::Restore(me) => {
                let Some(backup) = self.devices[me].backup.take() else {
                    return;
                };
                let had = self.accounts(me);
                self.devices[me].vault = Some(backup);
                let kept = self.accounts(me);
                let elsewhere = self.names_beyond(me);
                let gone = had.into_iter().filter(|name| !kept.contains(name));
                let gone: Vec<String> = gone.filter(|name| !elsewhere.contains(name)).collect();
                self.deleted.extend(gone);
            }
        }
    }

    fn walk(&self, steps: &[Step], left: usize, taken: &mut Vec<Step>, seen: &mut usize) {
        *seen += 1;
        self.clone().settle(taken);
        if left == 0 {
            return;
        }
        let before: Vec<_> = (0..self.devices.len())
            .map(|me| self.accounts(me))
            .collect();
        for step in steps {
            let mut next = self.clone();
            next.take(*step);
            if next.devices == self.devices && next.folder == self.folder {
                continue;
            }
            taken.push(*step);
            for (me, before) in before.iter().enumerate() {
                let kept = next.accounts(me);
                if matches!(step, Step::Restore(_)) {
                    continue;
                }
                let gone = |name: &&String| !kept.contains(*name) && !next.deleted.contains(*name);
                let lost: Vec<&String> = before.iter().filter(gone).collect();
                assert!(lost.is_empty(), "device {me} lost {lost:?} after {taken:?}");
            }
            next.walk(steps, left - 1, taken, seen);
            taken.pop();
        }
    }

    fn settle(mut self, taken: &[Step]) {
        let count = self.devices.len();
        for _ in 0..count + 1 {
            for me in (0..count).chain(0..count) {
                self.sync(me);
            }
            for me in 0..count {
                self.take(Step::Combine(me));
            }
        }
        let expected: BTreeSet<String> = (1..=self.made)
            .map(|n| format!("n{n}"))
            .filter(|name| !self.deleted.contains(name))
            .collect();
        let first = self.devices[0].vault.clone().unwrap();
        for me in 0..count {
            let kept = self.accounts(me);
            assert!(
                kept.is_superset(&expected),
                "device {me} has {kept:?} after {taken:?}"
            );
            assert_eq!(
                kept,
                self.accounts(0),
                "device {me} differs after {taken:?}"
            );
            let vault = self.devices[me].vault.as_ref().unwrap();
            assert_eq!(vault.id, first.id, "{taken:?}");
            assert_eq!(vault.keys, first.keys, "{taken:?}");
            assert_eq!(
                self.devices[me].remote().other_than(vault),
                None,
                "{taken:?}"
            );
        }
        let live = |key: &&String| !self.folder[*key].1.is_null();
        let left: BTreeSet<&str> = self
            .folder
            .keys()
            .filter(live)
            .filter_map(|key| Key::read(key))
            .map(Key::vault)
            .collect();
        assert_eq!(
            left,
            BTreeSet::from([first.id.as_str()]),
            "leftovers after {taken:?}"
        );
    }
}

fn walk_all(owners: &[Option<usize>], steps: &[Step], length: usize) -> usize {
    let mut seen = 0;
    World::new(owners).walk(steps, length, &mut Vec::new(), &mut seen);
    seen
}

const TWO: [Step; 9] = [
    Step::Sync(0),
    Step::Sync(1),
    Step::Add(0),
    Step::Add(1),
    Step::Combine(0),
    Step::Combine(1),
    Step::Delete(0),
    Step::Password(1),
    Step::Restore(0),
];

const THREE: [Step; 8] = [
    Step::Sync(0),
    Step::Sync(1),
    Step::Sync(2),
    Step::Combine(0),
    Step::Combine(1),
    Step::Add(2),
    Step::Password(2),
    Step::Restore(1),
];

#[test]
fn two_devices_that_each_made_a_vault_end_with_one_holding_everything() {
    assert!(walk_all(&[Some(0), Some(1)], &TWO, 4) > 1_000);
}

#[test]
fn two_devices_that_share_a_vault_never_lose_an_account() {
    assert!(walk_all(&[Some(0), Some(0)], &TWO, 4) > 1_000);
}

#[test]
fn a_new_device_takes_the_vault_it_finds() {
    assert!(walk_all(&[Some(0), None], &TWO, 5) > 300);
}

#[test]
fn three_devices_that_each_made_a_vault_end_with_one_holding_everything() {
    assert!(walk_all(&[Some(0), Some(1), Some(2)], &THREE, 4) > 500);
}

#[test]
fn three_devices_with_two_vaults_end_with_one_holding_everything() {
    assert!(walk_all(&[Some(0), Some(1), Some(1)], &THREE, 4) > 500);
}

#[test]
fn a_third_new_device_never_loses_what_the_other_two_have() {
    assert!(walk_all(&[Some(0), Some(1), None], &THREE, 4) > 100);
}

fn vault_with(names: &[&str]) -> (Vault, VaultKey) {
    let Made { mut vault, key, .. } = Vault::create("correct horse", QUICK, 100).unwrap();
    let drafts = names
        .iter()
        .map(|name| draft("Site", name, name.repeat(4).as_bytes()));
    vault.add(&key, drafts.collect(), 100).unwrap();
    (vault, key)
}

fn remote_of(values: &BTreeMap<String, Value>) -> Remote {
    Remote::read(values.iter().map(|(key, value)| (key.as_str(), value)))
}

#[test]
fn a_vault_left_out_of_sync_goes_from_the_folder_until_it_changes() {
    let (mut ours, _) = vault_with(&["ours"]);
    let (mut other, other_key) = vault_with(&["theirs"]);
    let mut folder = records(&other);
    folder.extend(records(&ours));
    assert_eq!(remote_of(&folder).other_than(&ours), Some(&other));
    drop_from_sync(&mut ours, &other);
    let remote = remote_of(&folder);
    assert_eq!(remote.other_than(&ours), None);
    let out = outgoing(Some(&ours), &remote, &|key| folder.get(key).cloned());
    for key in records(&other).keys() {
        assert!(
            out.speaks_for(key) && !out.values.contains_key(key),
            "{key}"
        );
    }
    other
        .add(
            &other_key,
            vec![draft("Site", "new", b"another-secret")],
            101,
        )
        .unwrap();
    folder.extend(records(&other));
    let remote = remote_of(&folder);
    assert_eq!(remote.other_than(&ours), Some(&other));
    let out = outgoing(Some(&ours), &remote, &|key| folder.get(key).cloned());
    assert!(!records(&other).keys().any(|key| out.speaks_for(key)));
}

#[test]
fn a_vault_saved_by_a_newer_gaz_is_neither_read_nor_written() {
    let (ours, _) = vault_with(&["ours"]);
    let mut folder = records(&ours);
    let own = Key::Vault(&ours.id).text();
    folder.get_mut(&own).unwrap()["v"] = json!(2);
    let remote = remote_of(&folder);
    let base = |key: &str| folder.get(key).cloned();
    let out = outgoing(Some(&ours), &remote, &base);
    assert!(out.values.is_empty() && !folder.keys().any(|key| out.speaks_for(key)));
    let keys = folder.keys().map(String::as_str);
    assert_eq!(receive(Some(&ours), &remote, &base, keys).vault, None);
    assert_eq!(heal(Some(&ours), &remote, &base), None);
    assert_eq!(remote.to_adopt(), None);
}

#[test]
fn records_that_make_no_sense_change_nothing() {
    let (ours, _) = vault_with(&["ours"]);
    let id = &ours.id;
    let before = records(&ours);
    let mut folder = before.clone();
    for (key, value) in [
        ("otp:".to_owned(), json!({})),
        ("otpv:".to_owned(), json!({})),
        (
            "otpv:../../vault".to_owned(),
            json!({ "v": 1, "c": 1, "k": {} }),
        ),
        (format!("otp:{id}"), json!("text")),
        (format!("otp:{id}:short"), json!({ "s": "x", "m": 1 })),
        (
            format!("otp:{id}:{}", "a".repeat(26)),
            json!({ "s": 5, "m": "later" }),
        ),
        (format!("otpv:{}", "b".repeat(26)), json!([1, 2, 3])),
    ] {
        folder.insert(key, value);
    }
    let remote = remote_of(&folder);
    let base = |key: &str| before.get(key).cloned();
    let keys = folder.keys().map(String::as_str);
    let received = receive(Some(&ours), &remote, &base, keys);
    assert_eq!((received.vault, received.waiting.len()), (None, 0));
    assert_eq!(remote.other_than(&ours), None);
    assert_eq!(outgoing(Some(&ours), &remote, &base).values, before);
}

#[test]
fn an_edit_made_while_syncing_waits_for_its_own_turn() {
    let (ours, key) = vault_with(&["one", "two"]);
    let before = records(&ours);
    let mut edited = ours.clone();
    let mut theirs = ours.clone();
    let ids: Vec<String> = ours.accounts.keys().cloned().collect();
    for vault in [&mut edited, &mut theirs] {
        let mut account = vault.open(&key, &ids[0]).unwrap();
        account.name = "renamed".into();
        vault.put(&key, &account, 200).unwrap();
    }
    theirs.remove(&ids[1]);
    let mut folder = before.clone();
    folder.extend(records(&theirs));
    let gone = Key::Account {
        vault: &ours.id,
        id: &ids[1],
    }
    .text();
    folder.insert(gone.clone(), Value::Null);
    let base = |key: &str| before.get(key).cloned();
    let keys = folder.keys().map(String::as_str);
    let received = receive(Some(&edited), &remote_of(&folder), &base, keys);
    let after = received.vault.unwrap();
    assert_eq!(after.accounts.get(&ids[0]), edited.accounts.get(&ids[0]));
    assert!(!after.accounts.contains_key(&ids[1]));
    let waits = Key::Account {
        vault: &ours.id,
        id: &ids[0],
    }
    .text();
    assert_eq!(received.waiting, BTreeSet::from([waits]));
}
