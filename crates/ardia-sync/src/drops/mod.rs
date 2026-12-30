pub(crate) mod ledger;
mod sea;

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::drops::{
    DropFile, DropNotice, DropProblem, MOST_DEVICES, Parcels, as_a_file, file_to_send,
};
use ardia_state::sync::SyncDoc;
use ardia_state::sync_api::{SendTo, SyncEngineView, SyncState, relay_address};
use ardia_state::sync_engine::sync_core::{SyncKeys, new_file_id};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::adapters::schedules::linked_scope;
use crate::host::ENGINE_TIMEOUT;
use crate::relay::Relay;
use crate::{SyncEngine, now_ms, summary};
pub(crate) use ardia_sync_protocol::drops::carry::LaneKind;
use ardia_sync_protocol::drops::carry::{self, Desk, Lane, Moves, Pace, Way, dress};
pub(crate) use ardia_sync_protocol::drops::shelf::SealedTexts;
use ardia_sync_protocol::drops::shelf::Shelf;
use ledger::{Card, InDoc as _, Ledger, Recent, Sending, Texts as _};
use sea::RelaySea;

#[derive(Default)]
struct Turn {
    is_running: bool,
    is_wanted: bool,
}

pub struct Drops {
    pub(crate) shelf: Shelf,
    moving: Moves,
    sending: Mutex<Turn>,
    taking: Mutex<Turn>,
}

impl Drops {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            shelf: Shelf::new(data_dir),
            moving: Moves::default(),
            sending: Mutex::default(),
            taking: Mutex::default(),
        }
    }

    pub(crate) fn clear(&self) {
        self.moving.clear();
        self.shelf.clear();
    }

    fn turn(&self, kind: LaneKind) -> &Mutex<Turn> {
        match kind {
            LaneKind::Sending => &self.sending,
            LaneKind::Taking => &self.taking,
        }
    }

    fn starts(&self, kind: LaneKind) -> bool {
        let mut turn = self.turn(kind).lock();
        let starts = !turn.is_running;
        turn.is_wanted = !starts;
        turn.is_running = true;
        starts
    }

    fn breaks_off(&self, kind: LaneKind) {
        *self.turn(kind).lock() = Turn::default();
    }

    fn ends(&self, kind: LaneKind) -> bool {
        let mut turn = self.turn(kind).lock();
        turn.is_running = std::mem::take(&mut turn.is_wanted);
        !turn.is_running
    }

    pub(crate) fn dress(&self, view: &mut SyncEngineView, keys: Option<&SyncKeys>) {
        let texts = keys.map(|keys| self.shelf.texts(keys));
        for parcels in view.parcels.values_mut() {
            dress(&mut parcels.items, &self.moving, texts.as_ref());
        }
    }
}

pub(crate) fn listed(
    doc: &SyncDoc,
    scope: &str,
    name_of: impl Fn(&str) -> Option<String>,
) -> Parcels {
    Parcels {
        takes_files: doc.folder.as_deref().and_then(relay_address).is_some(),
        items: Ledger::of_doc(doc, scope).parcels(name_of),
    }
}

struct EngineDesk<'a> {
    engine: &'a SyncEngine,
    profile: ProfileId,
    scope: String,
}

impl EngineDesk<'_> {
    fn names(&self) -> HashMap<String, String> {
        let devices = self.engine.published().view.devices;
        let names = devices.into_iter().map(|device| (device.id, device.name));
        names.filter(|(_, name)| !name.is_empty()).collect()
    }

    fn tell(&self, notice: DropNotice) {
        self.engine.tell_of_drop(&self.profile, notice);
    }
}

impl Desk for EngineDesk<'_> {
    fn now(&self) -> i64 {
        now_ms()
    }

    fn stopped(&self) -> bool {
        self.engine.stopping() || self.engine.host.quitting()
    }

    fn ledger(&self) -> Option<Ledger> {
        Some(Ledger::of_doc(&self.engine.doc.lock(), &self.scope))
    }

    fn edit(&self, change: &mut dyn FnMut(&mut Ledger) -> bool) -> bool {
        !self.stopped() && self.engine.edit_drops(&self.scope, change)
    }

    fn download_folder(&self) -> Option<PathBuf> {
        let settings = self.engine.host.engine_call(
            &self.profile,
            "ac_downloads_settings",
            json!({}),
            ENGINE_TIMEOUT,
        )?;
        let chosen = settings.get("folder").and_then(Value::as_str);
        chosen
            .filter(|folder| !folder.is_empty())
            .map(PathBuf::from)
            .or_else(|| Some(std::env::home_dir()?.join("Downloads")))
    }

    fn list(&self, id: &str, file: &DropFile, path: &Path) {
        let (profile, id) = (self.profile.clone(), id.to_owned());
        let (path, size) = (path.to_path_buf(), file.size);
        self.engine.host.post(move |app| {
            app.list_received_file(&profile, &id, &path, size);
        });
    }

    fn progress(&self, id: &str, done: u64) {
        self.engine.drops.moving.progress(id, done);
        self.engine.publish(None);
    }

    fn arrived(&self, recent: &Recent) {
        let from = self.names().remove(&recent.from);
        let Some(file) = &recent.file else {
            return;
        };
        let name = file.0.name.clone();
        self.tell(match (&recent.path, recent.problem) {
            (Some(path), None) => DropNotice::File {
                from,
                name,
                path: path.clone(),
            },
            (_, problem) => DropNotice::NotReceived {
                from,
                name,
                problem: problem.unwrap_or(DropProblem::Lost),
            },
        });
    }

    fn sent(&self, file: &DropFile, to: &[String], problem: Option<DropProblem>) {
        let name = file.name.clone();
        self.tell(match problem {
            Some(problem) => DropNotice::NotSent { name, problem },
            None => {
                let names = self.names();
                let to = to.iter().filter_map(|id| names.get(id).cloned()).collect();
                DropNotice::Sent { name, to }
            }
        });
    }
}

pub(crate) fn forget_sends(doc: &mut SyncDoc, scope: &str) {
    if let Some(Value::Object(sends)) = doc.extra.get_mut("sends") {
        sends.shift_remove(scope);
    }
    Ledger::forget_scope(doc, scope);
}

impl SyncEngine {
    pub(crate) fn show_drops(&self, view: &mut SyncEngineView) {
        self.drops.dress(view, self.keys.keys().as_deref());
    }

    pub(crate) fn forget_what_is_running(&self) {
        self.memory.lock().clear();
        self.drops.clear();
    }

    pub(crate) fn tell_of_drop(&self, profile: &ProfileId, notice: DropNotice) {
        let profile = profile.clone();
        self.host
            .post(move |app| app.tell_of_drop(&profile, &notice));
    }

    fn edit_drops(&self, scope: &str, change: &mut dyn FnMut(&mut Ledger) -> bool) -> bool {
        self.edit_doc_saved(|doc, _| {
            let mut ledger = Ledger::of_doc(doc, scope);
            let is_changed = change(&mut ledger);
            if is_changed {
                ledger.store_in(doc, scope);
            }
            is_changed
        })
        .unwrap_or(false)
    }

    fn drop_keys(&self) -> Result<Arc<SyncKeys>, DropProblem> {
        let is_ready = !self.stopping() && self.status().state != SyncState::Locked;
        let keys = is_ready.then(|| self.keys.keys()).flatten();
        keys.ok_or(DropProblem::NotNow)
    }

    fn drop_targets(
        &self,
        profile: &ProfileId,
        to: &SendTo,
    ) -> Result<(String, Vec<String>), DropProblem> {
        let inner = self.inner.lock();
        let doc = inner.doc.lock();
        let scope = linked_scope(&doc, profile)
            .filter(|scope| inner.scopes.contains_key(scope))
            .ok_or(DropProblem::NotNow)?;
        let targets = summary::send_targets(&doc, &inner.scopes, profile, now_ms());
        let targets: Vec<String> = targets
            .into_iter()
            .filter(|target| target.takes_drops && to.takes(&target.id))
            .map(|target| target.id)
            .take(MOST_DEVICES)
            .collect();
        if targets.is_empty() {
            return Err(DropProblem::NoDevice);
        }
        Ok((scope, targets))
    }

    pub fn send_text(
        self: &Arc<Self>,
        profile: &ProfileId,
        text: &str,
        to: &SendTo,
    ) -> Result<(), DropProblem> {
        if let Some(name) = as_a_file(text) {
            return self.send_bytes(profile, to, |shelf, blob, keys| {
                let size = text.len() as u64;
                shelf.stage_from(&mut text.as_bytes(), size, name, blob, keys)
            });
        }
        let keys = self.drop_keys()?;
        let (scope, targets) = self.drop_targets(profile, to)?;
        let id = uuid::Uuid::new_v4().hyphenated().to_string();
        let _making = self.drops.shelf.make(&id);
        if !self.drops.shelf.texts(&keys).keep(&id, text) {
            return Err(DropProblem::NoSpace);
        }
        let now = now_ms();
        let is_saved = self.edit_drops(&scope, &mut |ledger| {
            ledger.queue_text(&id, &targets, now);
            true
        });
        if !is_saved {
            self.edit_drops(&scope, &mut |ledger| {
                let before = ledger.outgoing.len();
                let is_other = |text: &Option<String>| text.as_ref() != Some(&id);
                ledger.outgoing.retain(|_, out| is_other(&out.text));
                ledger.outgoing.len() < before
            });
            return Err(DropProblem::NotNow);
        }
        self.schedule(Duration::ZERO);
        Ok(())
    }

    pub fn send_file(
        self: &Arc<Self>,
        profile: &ProfileId,
        file: &Path,
        to: &SendTo,
    ) -> Result<(), DropProblem> {
        file_to_send(file)?;
        self.send_bytes(profile, to, |shelf, blob, keys| {
            shelf.stage(file, blob, keys)
        })
    }

    fn send_bytes(
        self: &Arc<Self>,
        profile: &ProfileId,
        to: &SendTo,
        stage: impl FnOnce(&Shelf, &str, &SyncKeys) -> Result<DropFile, DropProblem>,
    ) -> Result<(), DropProblem> {
        let keys = self.drop_keys()?;
        let sea = self.sea(&keys).ok_or(DropProblem::NeedsRelay)?;
        let (scope, targets) = self.drop_targets(profile, to)?;
        let blob = new_file_id().map_err(|_| DropProblem::NotNow)?;
        let shelf = &self.drops.shelf;
        let _making = shelf.make(&blob);
        let job = stage(shelf, &blob, &keys).map(|file| Sending {
            file: Card(file),
            to: targets,
            at: now_ms(),
            on: carry::Sea::place(&sea),
            problem: None,
        });
        let is_saved = job.as_ref().is_ok_and(|job| {
            self.edit_drops(&scope, &mut |ledger| {
                ledger.sending.insert(blob.clone(), job.clone());
                true
            })
        });
        if !is_saved {
            self.edit_drops(&scope, &mut |ledger| {
                ledger.sending.shift_remove(&blob).is_some()
            });
            shelf.drop_staged(&blob);
            return Err(job.err().unwrap_or(DropProblem::NotNow));
        }
        self.publish(None);
        self.drops.moving.try_again_now();
        self.carry_drops();
        Ok(())
    }

    pub fn forget_drop(self: &Arc<Self>, profile: &ProfileId, id: Option<&str>) -> bool {
        let scope = linked_scope(&self.doc.lock(), profile);
        let Some(scope) = scope else {
            return false;
        };
        let is_forgotten = self.edit_drops(&scope, &mut |ledger| match id {
            Some(id) => ledger.forget(id),
            None => ledger.forget_recent(),
        });
        if let Some(id) = id {
            self.drops.moving.ended(id);
        }
        self.publish(None);
        self.carry_drops();
        is_forgotten
    }

    fn sea(&self, keys: &SyncKeys) -> Option<RelaySea> {
        let folder = self.doc.lock().folder.clone()?;
        let session = self.relay.session(relay_address(&folder)?);
        Some(RelaySea(Relay::new(session, keys)))
    }

    fn drop_desks(&self) -> Vec<EngineDesk<'_>> {
        let doc = self.doc.lock();
        let profiles = doc.profiles.keys().map(|id| ProfileId::new(id.as_str()));
        profiles
            .filter_map(|profile| {
                Some(EngineDesk {
                    engine: self,
                    scope: linked_scope(&doc, &profile)?,
                    profile,
                })
            })
            .collect()
    }

    fn has_work(&self, kind: LaneKind) -> bool {
        let desks = self.drop_desks();
        let mut ledgers = desks.iter().filter_map(EngineDesk::ledger);
        ledgers.any(|ledger| ledger.has_work(kind))
    }

    pub(crate) fn sweep_drops(&self) {
        self.drops.shelf.sweep(|| {
            let doc = self.doc.lock();
            let scopes = doc.extra.get("drops").and_then(Value::as_object);
            let scopes = scopes.into_iter().flat_map(|scopes| scopes.keys());
            let in_use = scopes
                .flat_map(|scope| Ledger::of_doc(&doc, scope).files_in_use())
                .collect::<HashSet<String>>();
            Some(in_use)
        });
    }

    pub(crate) fn carry_drops(self: &Arc<Self>) {
        if self.host.quitting() || self.stopping() {
            return;
        }
        for kind in [LaneKind::Sending, LaneKind::Taking] {
            if !self.has_work(kind) || !self.drops.starts(kind) {
                continue;
            }
            let me = Arc::downgrade(self);
            let lane = ardia_platform::scheduling::background(move || {
                while let Some(me) = me.upgrade() {
                    let run = catch_unwind(AssertUnwindSafe(|| me.run_lane(kind)));
                    if run.is_err() {
                        log::error!("[sync] sent files stopped moving until the next cycle");
                        me.drops.breaks_off(kind);
                        return;
                    }
                    if me.drops.ends(kind) {
                        return;
                    }
                }
            });
            let started = std::thread::Builder::new()
                .name("ardia-drops".into())
                .spawn(lane);
            if let Err(problem) = started {
                self.drops.breaks_off(kind);
                log::warn!("[sync] sent files can't move now: {problem}");
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn drops_stay_put(&self) {
        for kind in [LaneKind::Sending, LaneKind::Taking] {
            assert!(self.drops.starts(kind));
        }
    }

    pub(crate) fn run_lane(&self, kind: LaneKind) {
        let Ok(keys) = self.drop_keys() else {
            return;
        };
        self.sweep_drops();
        let sea = self.sea(&keys);
        for desk in self.drop_desks() {
            let lane = Lane {
                desk: &desk,
                shelf: &self.drops.shelf,
                keys: &keys,
                way: sea.as_ref().map_or(Way::Folder, |sea| Way::Relay(sea)),
            };
            lane.run(kind, &self.drops.moving, &|pace| {
                if pace == Pace::Done {
                    self.schedule(Duration::ZERO);
                }
                self.publish(None);
            });
        }
    }
}
