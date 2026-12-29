use super::SyncEngine;
use crate::companion::ArrivedDrop;
use crate::folder::SyncFolder;
use crate::keys::SyncKeys;
use ardia_sync_core::new_file_id;
use ardia_sync_protocol::drops::carry::{Desk, Lane, LaneKind, Moves, Pace, Way, dress};
use ardia_sync_protocol::drops::ledger::{
    Card, Ledger, Recent, Sending, Texts, Unsent, new_key, text_id,
};
use ardia_sync_protocol::drops::shelf::Shelf;
use ardia_sync_protocol::drops::{DropFile, DropProblem, Parcel, as_a_file, file_to_send};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrivedText {
    pub key: String,
    pub from_device: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enclosure {
    Text { text: String },
    File { path: String, name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParcelToSend {
    pub profile_sync_id: String,
    pub to: Option<Vec<String>>,
    pub what: Enclosure,
    pub handed_over: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileParcels {
    pub profile_sync_id: String,
    pub takers: Vec<String>,
    pub items: Vec<Parcel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub path: String,
    pub at_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CarryNotice {
    Received {
        key: String,
        from_device: Option<String>,
        path: String,
    },
    NotReceived {
        key: String,
        from_device: Option<String>,
        name: String,
        problem: DropProblem,
    },
    Sent {
        name: String,
        to: Vec<String>,
    },
    NotSent {
        name: String,
        problem: DropProblem,
    },
    TextNotSent {
        problem: DropProblem,
    },
}

impl From<Unsent> for CarryNotice {
    fn from(Unsent { name, problem }: Unsent) -> Self {
        match name {
            Some(name) => CarryNotice::NotSent { name, problem },
            None => CarryNotice::TextNotSent { problem },
        }
    }
}

pub trait CarryWatcher: Send + Sync {
    fn list(&self, file: &ReceivedFile);
    fn moved(&self);
}

impl SyncEngine {
    pub(super) fn told_texts(&self, arrived: &[ArrivedDrop]) -> Vec<ArrivedText> {
        let Some(texts) = self.options.shelf.as_ref() else {
            return Vec::new();
        };
        let texts = texts.texts(self.keys.core());
        let names: HashMap<_, _> = self.companion.device_names().into_iter().collect();
        arrived
            .iter()
            .filter_map(|drop| {
                Some(ArrivedText {
                    key: drop.key.clone(),
                    from_device: names.get(&drop.from).cloned(),
                    text: texts.text(text_id(&drop.key)).ok()?,
                })
            })
            .collect()
    }

    fn is_ready(&mut self) -> bool {
        self.check_live().and_then(|()| self.load()).is_ok()
    }

    fn edit_drops(
        &mut self,
        scope: &str,
        handed: Option<&str>,
        change: &mut dyn FnMut(&mut Ledger) -> bool,
    ) -> bool {
        self.is_ready()
            && self
                .with_host(|companion, host, now| {
                    companion.edit_drops(scope, handed, change, host, now)
                })
                .0
    }
}

pub struct Carrier {
    engine: Arc<Mutex<SyncEngine>>,
    shelf: Arc<Shelf>,
    keys: SyncKeys,
    moves: Moves,
    downloads: PathBuf,
    watcher: Arc<dyn CarryWatcher>,
    is_paused: AtomicBool,
}

struct EngineDesk<'a> {
    carrier: &'a Carrier,
    scope: String,
    told: &'a RefCell<Vec<CarryNotice>>,
}

impl EngineDesk<'_> {
    fn name_of(&self, device: &str) -> Option<String> {
        self.carrier.names().remove(device)
    }
}

impl Desk for EngineDesk<'_> {
    fn now(&self) -> i64 {
        self.carrier.engine.lock().now()
    }

    fn stopped(&self) -> bool {
        self.carrier.is_paused.load(Ordering::Acquire)
    }

    fn ledger(&self) -> Option<Ledger> {
        self.carrier.engine.lock().companion.ledger(&self.scope)
    }

    fn edit(&self, change: &mut dyn FnMut(&mut Ledger) -> bool) -> bool {
        let mut engine = self.carrier.engine.lock();
        engine.edit_drops(&self.scope, None, change)
    }

    fn download_folder(&self) -> Option<PathBuf> {
        Some(self.carrier.downloads.clone())
    }

    fn list(&self, id: &str, file: &DropFile, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.carrier.watcher.list(&ReceivedFile {
            id: id.to_owned(),
            name: name.into_owned(),
            size: file.size,
            path: path.to_string_lossy().into_owned(),
            at_ms: self.now(),
        });
    }

    fn progress(&self, id: &str, done: u64) {
        self.carrier.moves.progress(id, done);
        self.carrier.watcher.moved();
    }

    fn arrived(&self, recent: &Recent) {
        let Some(file) = &recent.file else {
            return;
        };
        let (key, from_device) = (recent.key.clone(), self.name_of(&recent.from));
        self.told
            .borrow_mut()
            .push(match (&recent.path, recent.problem) {
                (Some(path), None) => CarryNotice::Received {
                    key,
                    from_device,
                    path: path.clone(),
                },
                (_, problem) => CarryNotice::NotReceived {
                    key,
                    from_device,
                    name: file.0.name.clone(),
                    problem: problem.unwrap_or(DropProblem::Lost),
                },
            });
    }

    fn sent(&self, file: &DropFile, to: &[String], problem: Option<DropProblem>) {
        let name = file.name.clone();
        let mut names = self.carrier.names();
        self.told.borrow_mut().push(match problem {
            Some(problem) => CarryNotice::NotSent { name, problem },
            None => CarryNotice::Sent {
                name,
                to: to.iter().filter_map(|id| names.remove(id)).collect(),
            },
        });
    }
}

impl Carrier {
    pub fn new(
        engine: Arc<Mutex<SyncEngine>>,
        secret: &[u8],
        downloads: PathBuf,
        watcher: Arc<dyn CarryWatcher>,
    ) -> Option<Carrier> {
        let shelf = engine.lock().options.shelf.clone()?;
        Some(Carrier {
            keys: SyncKeys::from_secret(secret).ok()?,
            engine,
            shelf,
            moves: Moves::default(),
            downloads,
            watcher,
            is_paused: AtomicBool::new(false),
        })
    }

    fn names(&self) -> HashMap<String, String> {
        let names = self.engine.lock().companion.device_names();
        names.into_iter().collect()
    }

    fn folder(&self) -> Arc<dyn SyncFolder> {
        Arc::clone(&self.engine.lock().folder)
    }

    pub fn takes_files(&self) -> bool {
        self.folder().files().is_some()
    }

    pub fn parcels(&self) -> Vec<ProfileParcels> {
        let mut engine = self.engine.lock();
        if !engine.is_ready() {
            return Vec::new();
        }
        let names: HashMap<_, _> = engine.companion.device_names().into_iter().collect();
        let mut all: Vec<ProfileParcels> = engine
            .companion
            .drop_profiles()
            .into_iter()
            .map(|(profile_sync_id, scope)| ProfileParcels {
                profile_sync_id,
                takers: engine.companion.drop_takers(&scope),
                items: engine
                    .companion
                    .ledger(&scope)
                    .unwrap_or_default()
                    .parcels(|id| names.get(id).cloned()),
            })
            .collect();
        drop(engine);
        let texts = self.shelf.texts(self.keys.core());
        for profile in &mut all {
            dress(&mut profile.items, &self.moves, Some(&texts));
        }
        all
    }

    fn address(&self, parcel: &ParcelToSend) -> Result<(String, Vec<String>), DropProblem> {
        let mut engine = self.engine.lock();
        if !engine.is_ready() {
            return Err(DropProblem::NotNow);
        }
        let companion = &engine.companion;
        let scope = companion
            .drop_profiles()
            .into_iter()
            .find(|(profile, _)| *profile == parcel.profile_sync_id)
            .map(|(_, scope)| scope)
            .ok_or(DropProblem::NotNow)?;
        let wanted = |id: &String| parcel.to.as_ref().is_none_or(|to| to.contains(id));
        let mut takers = companion.drop_takers(&scope);
        takers.retain(wanted);
        if takers.is_empty() {
            return Err(DropProblem::NoDevice);
        }
        Ok((scope, takers))
    }

    pub fn send(&self, parcel: &ParcelToSend) -> Result<(), DropProblem> {
        let handed = parcel.handed_over.as_deref();
        if handed.is_some_and(|id| self.was_handed_over(id)) {
            return Ok(());
        }
        match &parcel.what {
            Enclosure::Text { text } if text.is_empty() => Err(DropProblem::Unreadable),
            Enclosure::Text { text } => match as_a_file(text) {
                None => self.send_text(parcel, text),
                Some(name) => self.send_bytes(parcel, |shelf, blob, keys| {
                    let size = text.len() as u64;
                    shelf.stage_from(&mut text.as_bytes(), size, name, blob, keys)
                }),
            },
            Enclosure::File { path, name } => {
                let size = file_to_send(Path::new(path))?;
                self.send_bytes(parcel, |shelf, blob, keys| {
                    let mut file =
                        std::fs::File::open(path).map_err(|_| DropProblem::Unreadable)?;
                    shelf.stage_from(&mut file, size, name, blob, keys)
                })
            }
        }
    }

    pub fn was_handed_over(&self, id: &str) -> bool {
        let mut engine = self.engine.lock();
        engine.is_ready() && engine.companion.was_handed_over(id)
    }

    fn send_text(&self, parcel: &ParcelToSend, text: &str) -> Result<(), DropProblem> {
        let (scope, takers) = self.address(parcel)?;
        let key = new_key();
        let id = text_id(&key);
        let _making = self.shelf.make(id);
        if !self.shelf.texts(self.keys.core()).keep(id, text) {
            return Err(DropProblem::NoSpace);
        }
        let mut engine = self.engine.lock();
        let now = engine.now();
        let is_saved = engine.edit_drops(&scope, parcel.handed_over.as_deref(), &mut |ledger| {
            ledger.queue_text(id, &takers, now);
            true
        });
        is_saved.then_some(()).ok_or(DropProblem::NotNow)
    }

    fn send_bytes(
        &self,
        parcel: &ParcelToSend,
        stage: impl FnOnce(&Shelf, &str, &ardia_sync_core::SyncKeys) -> Result<DropFile, DropProblem>,
    ) -> Result<(), DropProblem> {
        let folder = self.folder();
        let place = folder.files().ok_or(DropProblem::NeedsRelay)?.place();
        let (scope, takers) = self.address(parcel)?;
        let blob = new_file_id().map_err(|_| DropProblem::NotNow)?;
        let _making = self.shelf.make(&blob);
        let job = stage(&self.shelf, &blob, self.keys.core()).map(|file| Sending {
            file: Card(file),
            to: takers,
            at: self.engine.lock().now(),
            on: place,
            problem: None,
        });
        let is_saved = job.as_ref().is_ok_and(|job| {
            let handed = parcel.handed_over.as_deref();
            let mut engine = self.engine.lock();
            engine.edit_drops(&scope, handed, &mut |ledger| {
                ledger.sending.insert(blob.clone(), job.clone());
                true
            })
        });
        if !is_saved {
            self.shelf.drop_staged(&blob);
            return Err(job.err().unwrap_or(DropProblem::NotNow));
        }
        self.moves.try_again_now();
        self.watcher.moved();
        Ok(())
    }

    pub fn forget(&self, profile_sync_id: &str, id: Option<&str>) -> bool {
        let mut engine = self.engine.lock();
        let is_ready = engine.is_ready();
        let mut profiles = engine.companion.drop_profiles().into_iter();
        let scope = profiles.find(|(profile, _)| is_ready && profile == profile_sync_id);
        let is_forgotten = scope.is_some_and(|(_, scope)| {
            engine.edit_drops(&scope, None, &mut |ledger| match id {
                Some(id) => ledger.forget(id),
                None => ledger.forget_recent(),
            })
        });
        drop(engine);
        if let Some(id) = id.filter(|_| is_forgotten) {
            self.moves.ended(id);
        }
        self.watcher.moved();
        is_forgotten
    }

    pub fn pause(&self) {
        self.is_paused.store(true, Ordering::Release);
    }

    pub fn go_on(&self) {
        self.is_paused.store(false, Ordering::Release);
    }

    pub fn try_again_now(&self) {
        self.moves.try_again_now();
    }

    pub fn has_work(&self) -> bool {
        let told = RefCell::default();
        let desks = self.desks_with(&told);
        desks
            .iter()
            .filter_map(EngineDesk::ledger)
            .any(|ledger| ledger.has_work(LaneKind::Sending) || ledger.has_work(LaneKind::Taking))
    }

    pub fn has_unsent(&self) -> bool {
        let told = RefCell::default();
        let desks = self.desks_with(&told);
        let mut ledgers = desks.iter().filter_map(EngineDesk::ledger);
        ledgers.any(|ledger| ledger.has_unsent())
    }

    fn desks_with<'a>(&'a self, told: &'a RefCell<Vec<CarryNotice>>) -> Vec<EngineDesk<'a>> {
        let mut engine = self.engine.lock();
        if !engine.is_ready() {
            return Vec::new();
        }
        let scopes = engine.companion.drop_profiles().into_iter();
        scopes
            .map(|(_, scope)| EngineDesk {
                carrier: self,
                scope,
                told,
            })
            .collect()
    }

    fn sweep(&self) {
        self.shelf
            .sweep(|| self.engine.lock().companion.drop_files_in_use());
    }

    pub fn carry(&self, kind: LaneKind) -> Vec<CarryNotice> {
        let told = RefCell::default();
        let desks = self.desks_with(&told);
        if desks.is_empty() {
            return Vec::new();
        }
        self.sweep();
        let folder = self.folder();
        for desk in &desks {
            let lane = Lane {
                desk,
                shelf: &self.shelf,
                keys: self.keys.core(),
                way: folder.files().map_or(Way::Folder, Way::Relay),
            };
            lane.run(kind, &self.moves, &|_: Pace| self.watcher.moved());
        }
        drop(desks);
        told.into_inner()
    }
}
