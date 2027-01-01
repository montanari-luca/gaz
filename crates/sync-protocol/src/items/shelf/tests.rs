#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::*;
use crate::items::{MOST_ITEM_BYTES, MOST_TOTAL_BYTES, record_key};
use std::sync::mpsc::{Receiver, channel};

const PLUGIN: &str = "notes-chat";

struct Computer {
    root: tempfile::TempDir,
    items: Items,
    open: Open,
    heard: Receiver<Vec<String>>,
    view: BTreeMap<String, Value>,
}

fn open(root: &Path, name: &str) -> (Items, Open, Receiver<Vec<String>>) {
    let items = Items::new(root, name);
    let (tell, heard) = channel();
    let open = items
        .open(PLUGIN, move |keys| tell.send(keys.to_vec()).unwrap())
        .unwrap();
    (items, open, heard)
}

impl Computer {
    fn new(name: &str) -> Self {
        Self::at(tempfile::tempdir().unwrap(), name)
    }

    fn at(root: tempfile::TempDir, name: &str) -> Self {
        let (items, open, heard) = open(root.path(), name);
        Self {
            root,
            items,
            open,
            heard,
            view: BTreeMap::new(),
        }
    }

    fn restart(self) -> Self {
        let Self { root, view, .. } = self;
        Self {
            view,
            ..Self::at(root, "restarted")
        }
    }

    fn records(&self) -> Records {
        let records = self.view.iter().map(|(key, value)| (key.as_str(), value));
        records_by_plugin(records)
            .remove(PLUGIN)
            .unwrap_or_default()
    }

    fn send(&mut self, chain: &mut BTreeMap<String, Value>) -> Outgoing {
        let outgoing = self.open.shelf.outgoing(&self.records());
        let writer = self.open.shelf.writer();
        for (key, value) in &outgoing.values {
            let place = record_key(PLUGIN, key, &writer);
            if self.view.get(&place) != Some(value) {
                self.view.insert(place.clone(), value.clone());
                chain.insert(place, value.clone());
            }
        }
        for key in &outgoing.withdrawn {
            let place = record_key(PLUGIN, key, &writer);
            self.view.remove(&place);
            chain.remove(&place);
        }
        outgoing
    }

    fn hear(&mut self, chain: &BTreeMap<String, Value>) {
        self.view.clone_from(chain);
        self.open.shelf.hear(&self.records()).unwrap();
    }

    fn texts(&self) -> Vec<String> {
        let mut texts: Vec<String> = self
            .open
            .list()
            .iter()
            .map(|item| item.value.as_str().unwrap().to_owned())
            .collect();
        texts.sort();
        texts
    }

    fn file(&self, key: &str) -> PathBuf {
        let folder = self.root.path().join(PLUGIN).join(FOLDER);
        folder.join(file_name(key))
    }
}

fn agree(computers: &mut [Computer], chain: &mut BTreeMap<String, Value>) {
    for _ in 0..12 {
        let before = chain.clone();
        let mut heard = false;
        for computer in computers.iter_mut() {
            computer.send(chain);
            heard |= computer.view != *chain;
            computer.hear(chain);
        }
        if !heard && *chain == before {
            return;
        }
    }
    panic!("the computers never stop sending");
}

#[test]
fn an_item_reaches_the_other_computer_and_stays_after_a_restart() {
    let mut chain = BTreeMap::new();
    let mut both = [Computer::new("Mac"), Computer::new("PC")];
    both[0].open.put("one", json!("text"), None, 10).unwrap();
    agree(&mut both, &mut chain);
    assert_eq!(
        both[1].heard.try_iter().flatten().collect::<Vec<_>>(),
        ["one"]
    );
    assert_eq!(both[0].heard.try_iter().count(), 0);
    let there = both[1].open.get("one").unwrap();
    assert_eq!((there.edited, there.from.as_deref()), (10, Some("Mac")));
    let [_, second] = both;
    assert_eq!(second.restart().texts(), ["text"]);
}

#[test]
fn a_clash_keeps_both_texts_on_both_computers() {
    let mut chain = BTreeMap::new();
    let mut both = [Computer::new("Mac"), Computer::new("PC")];
    both[0].open.put("one", json!("base"), None, 10).unwrap();
    agree(&mut both, &mut chain);
    for (computer, text) in both.iter().zip(["mac", "pc"]) {
        let seen = computer.open.get("one").unwrap().version;
        computer
            .open
            .put("one", json!(text), Some(&seen), 20)
            .unwrap();
    }
    agree(&mut both, &mut chain);
    for computer in &both {
        assert_eq!(computer.texts(), ["mac", "pc"]);
        let copies = computer.open.list();
        let copy = copies.iter().find(|item| item.copy_of.is_some()).unwrap();
        assert_eq!(copy.copy_of.as_deref(), Some("one"));
    }
    assert_eq!(chain.len(), 2);
}

#[test]
fn a_missing_or_damaged_file_is_never_a_deletion() {
    let mut chain = BTreeMap::new();
    let mut both = [Computer::new("Mac"), Computer::new("PC")];
    for key in ["one", "two"] {
        both[0].open.put(key, json!(key), None, 10).unwrap();
    }
    agree(&mut both, &mut chain);
    let [first, second] = both;
    std::fs::remove_file(first.file("one")).unwrap();
    std::fs::write(first.file("two"), b"{\"e\": [").unwrap();
    let folder = first.file("two").parent().unwrap().to_path_buf();
    let mut both = [first.restart(), second];
    assert_eq!(both[0].texts(), [""; 0]);
    let kept = std::fs::read_dir(&folder).unwrap().flatten();
    let is_kept = |name: &str| name.contains(DAMAGED);
    assert_eq!(
        kept.filter(|file| is_kept(&file.file_name().to_string_lossy()))
            .count(),
        1
    );
    agree(&mut both, &mut chain);
    for computer in &both {
        assert_eq!(computer.texts(), ["one", "two"]);
    }
}

#[test]
fn a_deletion_travels_and_the_item_does_not_come_back() {
    let mut chain = BTreeMap::new();
    let mut both = [Computer::new("Mac"), Computer::new("PC")];
    both[0].open.put("one", json!("text"), None, 10).unwrap();
    agree(&mut both, &mut chain);
    assert!(both[1].open.remove("one", 20).unwrap());
    assert!(!both[1].open.remove("one", 20).unwrap());
    agree(&mut both, &mut chain);
    let both = both.map(Computer::restart);
    assert_eq!(both.map(|computer| computer.texts().len()), [0, 0]);
}

#[test]
fn a_copied_profile_takes_its_own_name_and_loses_no_edit() {
    let mut chain = BTreeMap::new();
    let mut first = Computer::new("Mac");
    for key in ["one", "two"] {
        first.open.put(key, json!("base"), None, 10).unwrap();
    }
    first.send(&mut chain);
    first.hear(&chain);
    let other = tempfile::tempdir().unwrap();
    let folder = other.path().join(PLUGIN).join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    for file in std::fs::read_dir(first.file("one").parent().unwrap())
        .unwrap()
        .flatten()
    {
        std::fs::copy(file.path(), folder.join(file.file_name())).unwrap();
    }
    let second = Computer::at(other, "New Mac");
    assert_eq!(first.open.shelf.writer(), second.open.shelf.writer());
    for (computer, at) in [(&first, 20), (&second, 30)] {
        for key in ["one", "two"] {
            let seen = computer.open.get(key).unwrap().version;
            let text = json!(format!("{key} at {at}"));
            computer.open.put(key, text, Some(&seen), at).unwrap();
        }
    }
    let mut both = [second, first];
    agree(&mut both, &mut chain);
    assert_ne!(both[0].open.shelf.writer(), both[1].open.shelf.writer());
    for computer in &both {
        assert_eq!(
            computer.texts(),
            ["one at 20", "one at 30", "two at 20", "two at 30"]
        );
    }
}

#[test]
fn what_is_too_long_or_does_not_fit_stays_here_and_says_so() {
    let mut chain = BTreeMap::new();
    let mut one = Computer::new("Mac");
    let text = |bytes: usize| json!("x".repeat(bytes));
    one.open
        .put("long", text(MOST_ITEM_BYTES), None, 1)
        .unwrap();
    let fits = MOST_TOTAL_BYTES / (MOST_ITEM_BYTES / 2);
    for n in 0..=fits {
        let key = format!("n{n}");
        let half = text(MOST_ITEM_BYTES / 2);
        one.open.put(&key, half, None, 10).unwrap();
    }
    let sent = one.send(&mut chain);
    assert_eq!(sent.stays.get("long"), Some(&StaysHere::TooLong));
    let no_room = |out: &Outgoing| {
        let stays = out.stays.values();
        stays.filter(|why| **why == StaysHere::NoRoom).count()
    };
    assert_eq!(no_room(&sent), 2);
    assert_eq!(
        one.open.get("long").unwrap().stays,
        Some(StaysHere::TooLong)
    );
    assert_eq!(one.send(&mut chain).stays, sent.stays, "a steady choice");
    let heard: BTreeSet<String> = one.heard.try_iter().flatten().collect();
    assert_eq!(heard.len(), 3);
    let stuck = sent.stays.keys().next_back().unwrap().clone();
    let seen = one.open.get("long").unwrap().version;
    one.open
        .put("long", json!("short"), Some(&seen), 20)
        .unwrap();
    for key in ["n0", "n1", "n2"].iter().filter(|key| **key != stuck) {
        one.open.remove(key, 20).unwrap();
    }
    assert!(one.send(&mut chain).stays.is_empty());
}

#[test]
fn a_failed_save_changes_nothing_and_a_later_one_goes_through() {
    let mut chain = BTreeMap::new();
    let mut both = [Computer::new("Mac"), Computer::new("PC")];
    both[0].open.put("one", json!("text"), None, 10).unwrap();
    both[0].send(&mut chain);
    let refused = durable::refuse_writes_to(&both[1].file("one"));
    both[1].view.clone_from(&chain);
    let records = both[1].records();
    assert!(both[1].open.shelf.hear(&records).is_err());
    assert!(both[1].open.put("one", json!("x"), None, 10).is_err());
    assert_eq!(both[1].texts(), [""; 0]);
    drop(refused);
    both[1].hear(&chain);
    assert_eq!(both[1].texts(), ["text"]);
}

#[test]
fn a_closed_plugin_neither_saves_nor_hears() {
    let mut chain = BTreeMap::new();
    let mut one = Computer::new("Mac");
    one.open.put("one", json!("text"), None, 10).unwrap();
    one.send(&mut chain);
    let mut other = Computer::new("PC");
    let shelf = Arc::clone(&other.open.shelf);
    assert_eq!(other.items.shelves().len(), 1);
    other.open.close();
    assert!(other.items.shelves().is_empty());
    other.hear(&chain);
    assert_eq!(shelf.outgoing(&other.records()), Outgoing::default());
    assert!(matches!(
        other.open.put("two", json!(1), None, 10),
        Err(Problem::Closed)
    ));
    assert!(!other.file("one").exists());
    let _again = other.items.open(PLUGIN, |_| {}).unwrap();
    assert_eq!(other.items.shelves().len(), 1);
}

#[test]
fn bad_keys_and_values_are_refused() {
    let one = Computer::new("Mac");
    for key in ["", "Note", "../x", "a/b", &"k".repeat(65)] {
        assert!(matches!(
            one.open.put(key, json!(1), None, 1),
            Err(Problem::Key)
        ));
    }
    assert!(matches!(
        one.open.put("k", Value::Null, None, 1),
        Err(Problem::NoValue)
    ));
    let long = json!("x".repeat(MOST_VALUE_BYTES));
    assert!(matches!(
        one.open.put("k", long, None, 1),
        Err(Problem::TooLong)
    ));
    assert!(!one.root.path().join(PLUGIN).exists());
}
