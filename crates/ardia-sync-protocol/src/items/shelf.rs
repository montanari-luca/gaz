use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use ardia_fs::durable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::pile::{Outgoing, Pile, Records, StaysHere};
use super::{Item, edited, parse_record_key, valid_key};

const FOLDER: &str = "synced";
const WRITER: &str = "writer.json";
const BEFORE_KEY: &str = "item-";
const AFTER_KEY: &str = ".json";
const DAMAGED: &str = "damaged";
pub const MOST_VALUE_BYTES: usize = 16 * 1024 * 1024;
pub const MOST_HERE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Problem {
    #[error("an item's key is 1 to 64 lowercase letters, digits and dashes")]
    Key,
    #[error("an item needs a value; use remove to delete it")]
    NoValue,
    #[error("an item is limited to {} MB", MOST_VALUE_BYTES / 1024 / 1024)]
    TooLong,
    #[error("synced items are limited to {} MB on this device", MOST_HERE_BYTES / 1024 / 1024)]
    Full,
    #[error("this plugin was stopped")]
    Closed,
    #[error("couldn't save it: {0}")]
    Disk(#[from] io::Error),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub key: String,
    pub value: Value,
    pub version: String,
    pub edited: i64,
    pub copy_of: Option<String>,
    pub from: Option<String>,
    pub stays: Option<StaysHere>,
}

type Heard = Arc<dyn Fn(&[String]) + Send + Sync>;

#[derive(Default)]
struct State {
    pile: Pile,
    sizes: BTreeMap<String, usize>,
    stays: BTreeMap<String, StaysHere>,
    listeners: BTreeMap<u64, Heard>,
}

pub struct Shelf {
    plugin: String,
    folder: PathBuf,
    name: Arc<str>,
    changes: Arc<AtomicU64>,
    state: Mutex<State>,
}

pub struct Items {
    root: PathBuf,
    name: Arc<str>,
    changes: Arc<AtomicU64>,
    open: Mutex<BTreeMap<String, Weak<Shelf>>>,
}

pub struct Open {
    shelf: Arc<Shelf>,
    listener: u64,
}

fn new_writer() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn file_name(key: &str) -> String {
    format!("{BEFORE_KEY}{key}{AFTER_KEY}")
}

fn read_writer(folder: &Path) -> io::Result<Option<String>> {
    match std::fs::read(folder.join(WRITER)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|saved| saved.get("writer")?.as_str().map(str::to_owned))
            .filter(|writer| valid_key(writer))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn keep_damaged(path: &Path) -> io::Result<()> {
    let aside = path.with_extension(format!("{DAMAGED}-{}", new_writer()));
    std::fs::rename(path, aside)
}

fn read_items(folder: &Path) -> io::Result<(BTreeMap<String, Item>, BTreeMap<String, usize>)> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Default::default()),
        Err(error) => return Err(error),
    };
    let (mut items, mut sizes) = (BTreeMap::new(), BTreeMap::new());
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(key) = name
            .to_str()
            .and_then(|name| name.strip_prefix(BEFORE_KEY)?.strip_suffix(AFTER_KEY))
            .filter(|key| valid_key(key))
        else {
            continue;
        };
        let bytes = std::fs::read(entry.path())?;
        let item = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|saved| Item::from_value(&saved));
        match item {
            Some(item) => {
                sizes.insert(key.to_owned(), bytes.len());
                items.insert(key.to_owned(), item);
            }
            None => keep_damaged(&entry.path())?,
        }
    }
    Ok((items, sizes))
}

fn save(path: &Path, value: &Value) -> io::Result<usize> {
    let bytes = serde_json::to_vec(value)?;
    durable::replace(path, &bytes, durable::Options::PLAIN.private())?;
    Ok(bytes.len())
}

#[must_use]
pub fn records_by_plugin<'a>(
    records: impl IntoIterator<Item = (&'a str, &'a Value)>,
) -> BTreeMap<String, Records> {
    let mut plugins: BTreeMap<String, Records> = BTreeMap::new();
    for (record, value) in records {
        let (Some((plugin, key, writer)), Some(item)) =
            (parse_record_key(record), Item::from_value(value))
        else {
            continue;
        };
        let versions = plugins.entry(plugin.to_owned()).or_default();
        versions
            .entry(key.to_owned())
            .or_default()
            .insert(writer.to_owned(), item);
    }
    plugins
}

impl Items {
    #[must_use]
    pub fn new(root: &Path, name: &str) -> Self {
        Self {
            root: root.to_path_buf(),
            name: name.into(),
            changes: Arc::default(),
            open: Mutex::default(),
        }
    }

    pub fn open(
        &self,
        plugin: &str,
        heard: impl Fn(&[String]) + Send + Sync + 'static,
    ) -> io::Result<Open> {
        let mut open = self.open.lock();
        let known = open.get(plugin).and_then(Weak::upgrade);
        let opened = if let Some(held) = known.filter(|known| known.is_held()) {
            held
        } else {
            let fresh = Arc::new(self.read(plugin)?);
            open.insert(plugin.to_owned(), Arc::downgrade(&fresh));
            fresh
        };
        let listener = self.changes.fetch_add(1, Ordering::AcqRel);
        opened
            .state
            .lock()
            .listeners
            .insert(listener, Arc::new(heard));
        Ok(Open {
            shelf: opened,
            listener,
        })
    }

    fn read(&self, plugin: &str) -> io::Result<Shelf> {
        let folder = self.root.join(plugin).join(FOLDER);
        let (items, sizes) = read_items(&folder)?;
        let writer = read_writer(&folder)?.unwrap_or_default();
        Ok(Shelf {
            plugin: plugin.to_owned(),
            folder,
            name: Arc::clone(&self.name),
            changes: Arc::clone(&self.changes),
            state: Mutex::new(State {
                pile: Pile { writer, items },
                sizes,
                ..State::default()
            }),
        })
    }

    #[must_use]
    pub fn shelves(&self) -> Vec<Arc<Shelf>> {
        let mut open = self.open.lock();
        open.retain(|_, shelf| shelf.upgrade().is_some_and(|shelf| shelf.is_held()));
        open.values().filter_map(Weak::upgrade).collect()
    }

    #[must_use]
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }
}

impl State {
    fn writer(&mut self, folder: &Path) -> io::Result<String> {
        if self.pile.writer.is_empty() {
            let writer = new_writer();
            save(&folder.join(WRITER), &json!({ "writer": writer }))?;
            self.pile.writer = writer;
        }
        Ok(self.pile.writer.clone())
    }

    fn keep(&mut self, folder: &Path, key: &str, item: Item) -> io::Result<()> {
        let size = save(&folder.join(file_name(key)), &item.to_value())?;
        self.sizes.insert(key.to_owned(), size);
        self.pile.items.insert(key.to_owned(), item);
        Ok(())
    }

    fn take_new_name(&mut self, folder: &Path, records: &Records) -> io::Result<()> {
        let writer = new_writer();
        for (key, item) in self.pile.under_a_new_name(&writer, records) {
            self.keep(folder, &key, item)?;
        }
        save(&folder.join(WRITER), &json!({ "writer": writer }))?;
        self.pile.writer = writer;
        Ok(())
    }

    fn listed(&self, key: &str) -> Option<Listed> {
        let item = self.pile.items.get(key)?;
        Some(Listed {
            key: key.to_owned(),
            value: item.value.clone()?,
            version: item.version(),
            edited: item.edit.at,
            copy_of: item.copy_of.clone(),
            from: item.from.clone(),
            stays: self.stays.get(key).copied(),
        })
    }
}

impl Shelf {
    #[must_use]
    pub fn plugin(&self) -> &str {
        &self.plugin
    }

    #[must_use]
    pub fn writer(&self) -> String {
        self.state.lock().pile.writer.clone()
    }

    fn is_held(&self) -> bool {
        !self.state.lock().listeners.is_empty()
    }

    fn tell(&self, keys: &BTreeSet<String>) {
        if keys.is_empty() {
            return;
        }
        self.changes.fetch_add(1, Ordering::AcqRel);
        let keys: Vec<String> = keys.iter().cloned().collect();
        let listeners: Vec<Heard> = self.state.lock().listeners.values().cloned().collect();
        for heard in listeners {
            heard(&keys);
        }
    }

    pub fn hear(&self, records: &Records) -> io::Result<()> {
        let mut heard = BTreeSet::new();
        let outcome = {
            let mut state = self.state.lock();
            if state.listeners.is_empty() {
                return Ok(());
            }
            self.take_in(&mut state, records, &mut heard)
        };
        self.tell(&heard);
        outcome
    }

    fn take_in(
        &self,
        state: &mut State,
        records: &Records,
        heard: &mut BTreeSet<String>,
    ) -> io::Result<()> {
        if !state.pile.writer.is_empty() && state.pile.is_shared(records) {
            state.take_new_name(&self.folder, records)?;
        }
        for (key, item) in state.pile.news(records) {
            let shown = state.listed(&key);
            state.keep(&self.folder, &key, item)?;
            if state.listed(&key) != shown {
                heard.insert(key);
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn outgoing(&self, records: &Records) -> Outgoing {
        let (outgoing, changed) = {
            let mut state = self.state.lock();
            if state.listeners.is_empty() || state.pile.writer.is_empty() {
                return Outgoing::default();
            }
            let outgoing = state.pile.outgoing(records);
            let before = std::mem::replace(&mut state.stays, outgoing.stays.clone());
            let changed = before
                .keys()
                .chain(outgoing.stays.keys())
                .filter(|key| before.get(*key) != outgoing.stays.get(*key))
                .cloned()
                .collect();
            (outgoing, changed)
        };
        self.tell(&changed);
        outgoing
    }

    fn save_edit(
        &self,
        key: &str,
        value: Option<Value>,
        seen: Option<&str>,
        now: i64,
    ) -> Result<(Option<Listed>, BTreeSet<String>), Problem> {
        if !valid_key(key) {
            return Err(Problem::Key);
        }
        let mut state = self.state.lock();
        if state.listeners.is_empty() {
            return Err(Problem::Closed);
        }
        let current = state.pile.items.get(key);
        let is_live = current.is_some_and(|item| item.value.is_some());
        if value.is_none() && !is_live
            || current.is_some_and(|item| item.value == value && seen == Some(&item.version()))
        {
            return Ok((state.listed(key), BTreeSet::new()));
        }
        if let Some(value) = &value {
            let size = serde_json::to_string(value).map_or(usize::MAX, |text| text.len());
            let others = state.sizes.iter().filter(|(other, _)| *other != key);
            let here: usize = others.map(|(_, size)| *size).sum();
            if size > MOST_VALUE_BYTES {
                return Err(Problem::TooLong);
            }
            if here.saturating_add(size) > MOST_HERE_BYTES {
                return Err(Problem::Full);
            }
        }
        let writer = state.writer(&self.folder)?;
        let current = state.pile.items.get(key);
        let settled = edited(key, current, seen, value, &writer, Some(&self.name), now);
        let mut copies = BTreeSet::new();
        for (copy, item) in settled.copies {
            if !state.pile.items.contains_key(&copy) {
                state.keep(&self.folder, &copy, item)?;
                copies.insert(copy);
            }
        }
        state.keep(&self.folder, key, settled.item)?;
        self.changes.fetch_add(1, Ordering::AcqRel);
        Ok((state.listed(key), copies))
    }
}

impl Open {
    #[must_use]
    pub fn list(&self) -> Vec<Listed> {
        let state = self.shelf.state.lock();
        let keys = state.pile.items.keys();
        keys.filter_map(|key| state.listed(key)).collect()
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<Listed> {
        self.shelf.state.lock().listed(key)
    }

    pub fn put(
        &self,
        key: &str,
        value: Value,
        seen: Option<&str>,
        now: i64,
    ) -> Result<Listed, Problem> {
        if value.is_null() {
            return Err(Problem::NoValue);
        }
        let (listed, copies) = self.shelf.save_edit(key, Some(value), seen, now)?;
        self.shelf.tell(&copies);
        listed.ok_or(Problem::NoValue)
    }

    pub fn remove(&self, key: &str, now: i64) -> Result<bool, Problem> {
        let was_here = self.get(key).is_some();
        self.shelf.save_edit(key, None, None, now)?;
        Ok(was_here)
    }

    pub fn close(&self) {
        self.shelf.state.lock().listeners.remove(&self.listener);
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
