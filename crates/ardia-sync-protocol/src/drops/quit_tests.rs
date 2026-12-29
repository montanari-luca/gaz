use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ardia_sync_core::SyncKeys;
use serde_json::{Map, Value};
use tempfile::TempDir;

use super::carry::{Desk, Lane, LaneKind, Moves, Pace, Sea, Way};
use super::ledger::{Card, Ledger, Recent, Sending, Taking};
use super::shelf::Shelf;
use super::steps::{self, point, quits_after};
use super::{DropFile, DropProblem, KEPT_MS, PART_BYTES};
use crate::relay::Problem;

const SCOPE: &str = "p:one";
const BLOB: &str = "abcdefghijklmnopqrstuvwxyz";
const KEY: &str = "drop:00000000-0000-4000-8000-00000000000a";
const START: i64 = 1_800_000_000_000;
const TASKS: usize = 8;

#[derive(Default)]
struct Relay {
    parts: RefCell<BTreeMap<(String, u64), Vec<u8>>>,
    loses: Cell<Option<usize>>,
    gives_next_part: Cell<bool>,
    refuses: Cell<Option<Problem>>,
    deletes: Cell<usize>,
    puts: Cell<usize>,
}

impl Relay {
    fn is_heard(&self) -> Result<(), Problem> {
        point();
        let left = self.loses.get();
        self.loses.set(left.and_then(|left| left.checked_sub(1)));
        match left {
            Some(0) => Err(Problem::Unavailable),
            _ => Ok(()),
        }
    }
}

impl Sea for Relay {
    fn place(&self) -> String {
        "relay".into()
    }

    fn put(&self, blob: &str, part: u64, sealed: Vec<u8>) -> Result<(), Problem> {
        self.puts.set(self.puts.get() + 1);
        self.is_heard()?;
        self.refuses.get().map_or(Ok(()), Err)?;
        let mut parts = self.parts.borrow_mut();
        let kept = parts
            .entry((blob.to_owned(), part))
            .or_insert(sealed.clone());
        assert!(*kept == sealed, "a part changed on its way");
        drop(parts);
        self.is_heard()
    }

    fn get(&self, blob: &str, part: u64) -> Result<Option<Vec<u8>>, Problem> {
        self.is_heard()?;
        let part = part + u64::from(self.gives_next_part.get());
        Ok(self.parts.borrow().get(&(blob.to_owned(), part)).cloned())
    }

    fn delete(&self, blob: &str) -> Result<(), Problem> {
        self.is_heard()?;
        self.parts
            .borrow_mut()
            .retain(|(known, _), _| known != blob);
        self.deletes.set(self.deletes.get() + 1);
        self.is_heard()
    }
}

struct Device {
    data: TempDir,
    downloads: PathBuf,
    saved: RefCell<Map<String, Value>>,
    memory: RefCell<Map<String, Value>>,
    now: Cell<i64>,
    refuses_to_save: Cell<bool>,
    retires_after: Cell<Option<usize>>,
    stops_midway: Cell<bool>,
    is_stopped: Cell<bool>,
    listed: RefCell<BTreeMap<String, PathBuf>>,
    told: Cell<usize>,
    whole: Vec<u8>,
}

impl Device {
    fn new(whole: Vec<u8>) -> Self {
        let data = tempfile::tempdir().unwrap();
        Self {
            downloads: data.path().join("Downloads"),
            data,
            saved: RefCell::default(),
            memory: RefCell::default(),
            now: Cell::new(START),
            refuses_to_save: Cell::new(false),
            retires_after: Cell::new(None),
            stops_midway: Cell::new(false),
            is_stopped: Cell::new(false),
            listed: RefCell::default(),
            told: Cell::new(0),
            whole,
        }
    }

    fn ledger(&self) -> Ledger {
        Ledger::of(&self.memory.borrow(), SCOPE)
    }

    fn is_retired(&self) -> bool {
        let left = self.retires_after.get();
        let next = left.map(|left| left.saturating_sub(1));
        self.retires_after.set(next);
        left == Some(0)
    }

    fn start(&self, change: impl FnOnce(&mut Ledger)) {
        let mut ledger = self.ledger();
        change(&mut ledger);
        ledger.store(&mut self.saved.borrow_mut(), SCOPE);
        self.reload();
    }

    fn reload(&self) {
        self.memory.replace(self.saved.borrow().clone());
    }

    fn shown(&self) -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(&self.downloads) else {
            return Vec::new();
        };
        let paths = entries.map(|entry| entry.unwrap().path());
        let hidden = |path: &PathBuf| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with(".ardia-download-")
        };
        paths.filter(|path| !hidden(path)).collect()
    }

    fn has_no_half_file(&self) {
        for path in self.shown() {
            let is_whole = std::fs::read(&path).unwrap() == self.whole;
            assert!(is_whole, "a half file shows up as {path:?}");
        }
    }

    fn leftovers(&self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for folder in ["Drops/Sending", "Drops/Receiving", "Downloads"] {
            let entries = std::fs::read_dir(self.data.path().join(folder));
            let entries = entries.into_iter().flatten();
            left.extend(entries.map(|entry| entry.unwrap().path()));
        }
        let shown = self.shown();
        left.retain(|path| !shown.contains(path));
        left
    }
}

impl Desk for Device {
    fn now(&self) -> i64 {
        self.now.get()
    }

    fn stopped(&self) -> bool {
        self.is_stopped.get()
    }

    fn ledger(&self) -> Option<Ledger> {
        (!self.is_retired()).then(|| self.ledger())
    }

    fn edit(&self, change: &mut dyn FnMut(&mut Ledger) -> bool) -> bool {
        point();
        if self.is_retired() {
            return false;
        }
        let mut ledger = self.ledger();
        if !change(&mut ledger) || self.refuses_to_save.get() {
            return false;
        }
        ledger.store(&mut self.memory.borrow_mut(), SCOPE);
        point();
        self.saved.replace(self.memory.borrow().clone());
        point();
        true
    }

    fn download_folder(&self) -> Option<PathBuf> {
        Some(self.downloads.clone())
    }

    fn list(&self, id: &str, _: &DropFile, path: &Path) {
        point();
        let known = self
            .listed
            .borrow_mut()
            .insert(id.to_owned(), path.to_owned());
        assert!(known.is_none_or(|known| known == path));
    }

    fn progress(&self, _: &str, _: u64) {
        self.is_stopped.set(self.stops_midway.get());
    }

    fn arrived(&self, _: &Recent) {
        self.told.set(self.told.get() + 1);
    }

    fn sent(&self, _: &DropFile, _: &[String], _: Option<DropProblem>) {
        self.told.set(self.told.get() + 1);
    }
}

fn keys() -> SyncKeys {
    SyncKeys::new(&[7; 32])
}

fn contents() -> Vec<u8> {
    let size = usize::try_from(PART_BYTES).unwrap() + 1_000;
    (0..=250).cycle().take(size).collect()
}

fn lane<'a>(device: &'a Device, shelf: &'a Shelf, keys: &'a SyncKeys, sea: &'a Relay) -> Lane<'a> {
    Lane {
        desk: device,
        shelf,
        keys,
        way: Way::Relay(sea),
    }
}

fn every_step(run: impl Fn(usize) -> bool + Sync) -> usize {
    let runs = |first: usize| {
        let mut steps = (first..).step_by(TASKS);
        steps.find(|step| run(*step)).unwrap()
    };
    std::thread::scope(|threads| {
        let runs = &runs;
        let tasks: [_; TASKS] = std::array::from_fn(|first| threads.spawn(move || runs(first)));
        let ends = tasks.map(|task| task.join().unwrap());
        ends.into_iter().min().unwrap()
    })
}

struct Sent {
    device: Device,
    shelf: Shelf,
    sea: Relay,
}

impl Sent {
    fn new(keys: &SyncKeys) -> Self {
        let device = Device::new(contents());
        let source = device.data.path().join("Plan.pdf");
        std::fs::write(&source, &device.whole).unwrap();
        let shelf = Shelf::new(device.data.path());
        let file = shelf.stage(&source, BLOB, keys).unwrap();
        let job = Sending {
            file: Card(file),
            to: vec!["first".into(), "second".into()],
            at: START,
            on: "relay".into(),
            problem: None,
        };
        device.start(|ledger| {
            ledger.sending.insert(BLOB.into(), job);
        });
        Self {
            device,
            shelf,
            sea: Relay::default(),
        }
    }

    fn run(&self, keys: &SyncKeys) {
        let lane = lane(&self.device, &self.shelf, keys, &self.sea);
        for (blob, job) in &self.device.ledger().sending {
            if job.problem.is_none() {
                let _ = lane.send(blob, job);
            }
        }
        lane.delete_unneeded();
    }

    fn restart(&self) {
        self.device.reload();
        let in_use = self.device.ledger().files_in_use();
        self.shelf.sweep(|| Some(in_use));
    }
}

#[test]
fn a_file_is_sent_once_whenever_the_app_quits_or_a_reply_is_lost() {
    let keys = keys();
    let steps = every_step(|quit| {
        let mut is_through = true;
        for lost in [None, Some(0), Some(1), Some(2), Some(3)] {
            let sent = Sent::new(&keys);
            sent.sea.loses.set(lost);
            let done = quits_after(quit, || sent.run(&keys));
            is_through &= done.is_some();
            sent.sea.loses.set(None);
            for _ in 0..2 {
                sent.restart();
                sent.run(&keys);
            }
            let ledger = sent.device.ledger();
            assert!(ledger.sending.is_empty(), "quit at {quit}, lost {lost:?}");
            assert_eq!(ledger.outgoing.len(), 2, "quit at {quit}, lost {lost:?}");
            assert_eq!(sent.sea.parts.borrow().len(), 2);
            sent.restart();
            assert_eq!(sent.device.leftovers(), Vec::<PathBuf>::new());
        }
        is_through
    });
    assert!(steps > 8, "{steps} steps");
}

#[test]
fn a_file_is_sent_later_whenever_the_engine_is_retired_midway() {
    let keys = keys();
    for retired in 0.. {
        let sent = Sent::new(&keys);
        sent.device.retires_after.set(Some(retired));
        sent.run(&keys);
        let is_through = sent.device.retires_after.get() != Some(0);
        let is_sent = sent.device.ledger().sending.is_empty();
        assert_eq!(sent.device.told.get(), usize::from(is_sent));
        assert_eq!(sent.device.leftovers().is_empty(), is_sent);
        sent.device.retires_after.set(None);
        sent.restart();
        sent.run(&keys);
        let ledger = sent.device.ledger();
        assert!(ledger.sending.is_empty(), "retired at {retired}");
        assert_eq!(ledger.outgoing.len(), 2, "retired at {retired}");
        assert_eq!(sent.device.leftovers(), Vec::<PathBuf>::new());
        if is_through {
            assert!(retired > 3, "{retired} looks");
            return;
        }
    }
}

#[test]
fn a_file_that_is_canceled_leaves_nothing_on_the_relay_whenever_the_app_quits() {
    let keys = keys();
    let steps = every_step(|quit| {
        let sent = Sent::new(&keys);
        let done = quits_after(quit, || sent.run(&keys));
        let was_sent = sent.device.ledger().outgoing.len() == 2;
        let canceled = !was_sent;
        if canceled {
            assert!(sent.device.edit(&mut |ledger| ledger.forget(BLOB)));
        }
        for _ in 0..2 {
            sent.restart();
            sent.run(&keys);
        }
        if canceled {
            assert!(sent.device.ledger().outgoing.is_empty());
            assert!(sent.sea.parts.borrow().is_empty());
            assert!(sent.device.ledger().blobs.is_empty());
        }
        sent.restart();
        assert_eq!(sent.device.leftovers(), Vec::<PathBuf>::new());
        done.is_some()
    });
    assert!(steps > 8, "{steps} steps");
}

#[test]
fn a_file_that_fails_pauses_longer_each_time_until_something_changes() {
    let keys = keys();
    let sent = Sent::new(&keys);
    let moves = Moves::default();
    sent.sea.refuses.set(Some(Problem::Unavailable));
    let relay = lane(&sent.device, &sent.shelf, &keys, &sent.sea);
    let tries_at = |now: i64| {
        sent.device.now.set(now);
        let before = sent.sea.puts.get();
        relay.run(LaneKind::Sending, &moves, &|_| {});
        sent.sea.puts.get() > before
    };
    let mut now = START;
    assert!(tries_at(now));
    for pause in [10, 20, 40, 80, 160, 320, 640, 900, 900] {
        assert!(!tries_at(now) && !tries_at(now + pause * 1_000 - 1));
        now += pause * 1_000;
        assert!(tries_at(now), "after {pause} s");
    }
    moves.try_again_now();
    assert!(tries_at(now) && !tries_at(now));
    assert!(tries_at(now - 1), "a clock set back never holds a file");

    let sent = Sent::new(&keys);
    let moves = Moves::default();
    let relay = lane(&sent.device, &sent.shelf, &keys, &sent.sea);
    for (stops, puts) in [(true, 1), (false, 2)] {
        sent.device.stops_midway.set(stops);
        sent.device.is_stopped.set(false);
        relay.run(LaneKind::Sending, &moves, &|_| {});
        assert_eq!(sent.sea.puts.get(), puts);
    }
    assert!(
        sent.device.ledger().sending.is_empty(),
        "a stop is no failure"
    );
}

#[test]
fn a_file_that_cannot_be_sent_says_why() {
    let keys = keys();
    let sent = Sent::new(&keys);
    let job = sent.device.ledger().sending[BLOB].clone();
    let folder = Lane {
        way: Way::Folder,
        ..lane(&sent.device, &sent.shelf, &keys, &sent.sea)
    };
    assert_eq!(folder.send(BLOB, &job), Pace::Done);
    let problem = |sent: &Sent| sent.device.ledger().sending[BLOB].problem;
    assert_eq!(problem(&sent), Some(DropProblem::NeedsRelay));

    let sent = Sent::new(&keys);
    let mut elsewhere = job.clone();
    elsewhere.on = "another relay".into();
    let relay = lane(&sent.device, &sent.shelf, &keys, &sent.sea);
    assert_eq!(relay.send(BLOB, &elsewhere), Pace::Done);
    assert_eq!(problem(&sent), Some(DropProblem::SetUpAnew));

    let sent = Sent::new(&keys);
    sent.device.now.set(START + 3 * 86_400_000);
    sent.run(&keys);
    assert_eq!(problem(&sent), Some(DropProblem::GivenUp));
    assert_eq!(sent.device.told.get(), 1);

    for (refusal, told) in [
        (Problem::Full, DropProblem::Full),
        (Problem::TooLarge, DropProblem::Refused),
    ] {
        let sent = Sent::new(&keys);
        sent.sea.refuses.set(Some(refusal));
        sent.run(&keys);
        assert_eq!(problem(&sent), Some(told));
        assert!(sent.device.ledger().blobs.is_empty());
        assert_eq!(sent.device.leftovers(), Vec::<PathBuf>::new());
    }
    for (refusal, told) in [
        (Problem::DayLimit, DropProblem::DayLimit),
        (Problem::Unavailable, DropProblem::Unreachable),
    ] {
        let sent = Sent::new(&keys);
        sent.sea.refuses.set(Some(refusal));
        let relay = lane(&sent.device, &sent.shelf, &keys, &sent.sea);
        assert_eq!(relay.send(BLOB, &job), Pace::Later(told));
        assert_eq!(problem(&sent), None);
    }
}

struct Received {
    device: Device,
    shelf: Shelf,
    sea: Relay,
}

fn on_relay(keys: &SyncKeys) -> (DropFile, BTreeMap<(String, u64), Vec<u8>>) {
    let sent = Sent::new(keys);
    let file = sent.device.ledger().sending[BLOB].file.0.clone();
    sent.run(keys);
    (file, sent.sea.parts.into_inner())
}

impl Received {
    fn new(file: &DropFile, parts: &BTreeMap<(String, u64), Vec<u8>>) -> Self {
        let device = Device::new(contents());
        let taking = Taking {
            file: Card(file.clone()),
            keys: vec![KEY.into()],
            from: "sender".into(),
            at: START,
            saving: None,
        };
        device.start(|ledger| {
            ledger.taking.insert(KEY.into(), taking);
        });
        let shelf = Shelf::new(device.data.path());
        let sea = Relay::default();
        sea.parts.replace(parts.clone());
        Self { device, shelf, sea }
    }

    fn run(&self, keys: &SyncKeys) {
        let lane = lane(&self.device, &self.shelf, keys, &self.sea);
        for (key, taking) in &self.device.ledger().taking {
            let _ = lane.take(key, taking);
        }
    }

    fn restart(&self) {
        self.device.reload();
        self.device.has_no_half_file();
        let in_use = self.device.ledger().files_in_use();
        self.shelf.sweep(|| Some(in_use));
    }

    fn assert_here_once(&self, when: &str) {
        let shown = self.device.shown();
        assert_eq!(shown.len(), 1, "{when}: {shown:?}");
        self.device.has_no_half_file();
        let ledger = self.device.ledger();
        assert!(ledger.taking.is_empty(), "{when}");
        assert_eq!(ledger.recent.len(), 1, "{when}");
        let recent = &ledger.recent[0];
        assert_eq!(
            (recent.problem, recent.path.as_deref()),
            (None, shown[0].to_str())
        );
        let listed = self.device.listed.borrow();
        assert!(listed.len() == 1 && listed.values().all(|path| *path == shown[0]));
        self.restart();
        assert_eq!(self.device.leftovers(), Vec::<PathBuf>::new(), "{when}");
    }
}

fn arrives_whenever_it_quits(is_another_disk: bool) {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let steps = every_step(|quit| {
        steps::ANOTHER_DISK.set(is_another_disk);
        let mut is_through = false;
        for again in (0..).step_by(3) {
            let received = Received::new(&file, &parts);
            is_through = quits_after(quit, || received.run(&keys)).is_some();
            received.restart();
            let is_all = quits_after(again, || received.run(&keys)).is_some();
            received.restart();
            received.run(&keys);
            received.assert_here_once(&format!("quit at {quit}, then at {again}"));
            if is_all || is_through {
                break;
            }
        }
        is_through
    });
    assert!(steps > 12, "{steps} steps");
}

#[test]
fn a_file_arrives_whole_and_once_whenever_the_app_quits_even_twice() {
    arrives_whenever_it_quits(false);
}

#[test]
fn a_file_arrives_whole_and_once_on_another_disk_whenever_the_app_quits() {
    arrives_whenever_it_quits(true);
}

#[test]
fn a_lost_reply_only_waits_and_the_parts_already_here_are_kept() {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let received = Received::new(&file, &parts);
    received.sea.loses.set(Some(1));
    received.run(&keys);
    let waits = received.device.ledger();
    assert_eq!(waits.taking.len(), 1);
    received
        .sea
        .parts
        .borrow_mut()
        .remove(&(BLOB.to_owned(), 0));
    received.run(&keys);
    received.assert_here_once("the first part is not asked for again");
}

#[test]
fn a_part_out_of_place_is_never_accepted() {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let received = Received::new(&file, &parts);
    received.sea.gives_next_part.set(true);
    received.run(&keys);
    let ledger = received.device.ledger();
    assert_eq!(ledger.recent[0].problem, Some(DropProblem::Damaged));
    assert!(received.device.shown().is_empty() && received.device.leftovers().is_empty());
}

#[test]
fn a_file_whose_bytes_are_not_the_announced_ones_never_shows_up() {
    let keys = keys();
    let (mut file, parts) = on_relay(&keys);
    file.sha256 = "0".repeat(64);
    let received = Received::new(&file, &parts);
    received.run(&keys);
    let ledger = received.device.ledger();
    assert_eq!(ledger.recent[0].problem, Some(DropProblem::Damaged));
    assert!(received.device.shown().is_empty() && received.device.leftovers().is_empty());
}

#[test]
fn a_file_that_expires_or_is_gone_says_so() {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let received = Received::new(&file, &parts);
    received.sea.loses.set(Some(1));
    received.run(&keys);
    received.device.now.set(START + KEPT_MS);
    received.run(&keys);
    let problem = |received: &Received| received.device.ledger().recent[0].problem;
    assert_eq!(problem(&received), Some(DropProblem::Expired));
    assert!(received.device.leftovers().is_empty() && received.device.shown().is_empty());

    let received = Received::new(&file, &BTreeMap::new());
    received.run(&keys);
    assert_eq!(problem(&received), Some(DropProblem::Lost));
}

#[test]
fn an_edit_that_cannot_be_saved_changes_nothing_and_is_tried_again() {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let received = Received::new(&file, &parts);
    received.device.refuses_to_save.set(true);
    received.run(&keys);
    assert!(received.device.shown().is_empty() && received.device.told.get() == 0);
    received.device.refuses_to_save.set(false);
    received.run(&keys);
    received.assert_here_once("after a refused save");
}

#[test]
fn a_taken_name_gets_a_number_and_the_other_file_stays() {
    let keys = keys();
    let (file, parts) = on_relay(&keys);
    let received = Received::new(&file, &parts);
    std::fs::create_dir(&received.device.downloads).unwrap();
    let mine = received.device.downloads.join("Plan.pdf");
    std::fs::write(&mine, "mine").unwrap();
    received.run(&keys);
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
    let theirs = received.device.downloads.join("Plan (1).pdf");
    assert!(std::fs::read(&theirs).unwrap() == received.device.whole);
    let recent = received.device.ledger().recent;
    assert_eq!(recent[0].path.as_deref(), theirs.to_str());
}
