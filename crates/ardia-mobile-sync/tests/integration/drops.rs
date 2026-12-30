#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::engine::{SECOND_PROFILE, add_a_profile, browsing, mac_world, options};
use super::relay::{World, clocks, tag};
use crate::common::START;
use crate::common::fuse::Fuse;
use crate::common::relay::{Fault, Loopback};
use ardia_mobile_sync::engine::{
    ArrivedText, Carrier, CarryNotice, CarryWatcher, Enclosure, ParcelToSend, ReceivedFile,
};
use ardia_mobile_sync::relay::RelayWire;
use ardia_mobile_sync::{
    EngineOptions, LocalBrowsing, LocalStore, LocalTabRecord, MemoryFolder, MemoryStore,
    RelayFolder, SyncEngine, SyncError, SyncFolder,
};
use ardia_sync_protocol::drops::carry::{LaneKind, Sea as _};
use ardia_sync_protocol::drops::shelf::Shelf;
use ardia_sync_protocol::drops::{Contents, DropProblem, MAX_TEXT_BYTES, PART_BYTES, Parcel};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

const PROFILE: &str = "personalaaaaaaaaaaaaaaaa";
const HANDED: &str = "handed-over";

#[derive(Default)]
struct Listed(Mutex<BTreeMap<String, String>>);

impl CarryWatcher for Listed {
    fn list(&self, file: &ReceivedFile) {
        let before = self.0.lock().insert(file.id.clone(), file.path.clone());
        assert!(before.is_none_or(|path| path == file.path));
    }

    fn moved(&self) {}
}

struct Retires {
    engine: Mutex<Option<Arc<Mutex<SyncEngine>>>>,
    after: Mutex<usize>,
}

impl CarryWatcher for Retires {
    fn list(&self, _: &ReceivedFile) {}

    fn moved(&self) {
        let mut left = self.after.lock();
        if *left == 0
            && let Some(engine) = self.engine.lock().take()
        {
            engine.lock().retire();
        }
        *left = left.saturating_sub(1);
    }
}

struct Device {
    id: String,
    data: TempDir,
    store: Arc<MemoryStore>,
    listed: Arc<Listed>,
}

struct Phone {
    engine: Arc<Mutex<SyncEngine>>,
    carrier: Carrier,
    texts: Vec<ArrivedText>,
    notices: Vec<CarryNotice>,
}

fn able() -> LocalBrowsing {
    LocalBrowsing {
        can: ardia_mobile_sync::companion::Abilities {
            takes_drops: true,
            ..Default::default()
        },
        ..browsing("iPhone")
    }
}

impl Device {
    fn new(id: String) -> Device {
        let store = Arc::new(MemoryStore::new());
        SyncEngine::prepare_fresh(store.as_ref(), &id, &[]).unwrap();
        Device {
            id,
            data: tempfile::tempdir().unwrap(),
            store,
            listed: Arc::default(),
        }
    }

    fn fused(&self, writes: i64) -> Arc<Fuse> {
        Fuse::new(&self.store, &Arc::new(MemoryFolder::default()), writes)
    }

    fn downloads(&self) -> PathBuf {
        self.data.path().join("Downloads")
    }

    fn phone(
        &self,
        entropy: &[u8],
        folder: Arc<dyn SyncFolder>,
        store: Arc<dyn LocalStore>,
        options: EngineOptions,
    ) -> Phone {
        let options = EngineOptions {
            shelf: Some(Arc::new(Shelf::new(self.data.path()))),
            file_ids: EngineOptions::default().file_ids,
            ..options
        };
        let engine = SyncEngine::new(&self.id, entropy, folder, "place", store, options).unwrap();
        let engine = Arc::new(Mutex::new(engine));
        let carrier = Carrier::new(
            Arc::clone(&engine),
            entropy,
            self.downloads(),
            Arc::clone(&self.listed) as _,
        )
        .unwrap();
        Phone {
            engine,
            carrier,
            texts: Vec::new(),
            notices: Vec::new(),
        }
    }

    fn files(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(self.downloads()).into_iter().flatten();
        entries.map(|entry| entry.unwrap().path()).collect()
    }

    fn leftovers(&self) -> Vec<PathBuf> {
        ["Texts", "Sending", "Receiving"]
            .iter()
            .flat_map(|part| {
                let folder = self.data.path().join("Drops").join(part);
                std::fs::read_dir(folder).into_iter().flatten()
            })
            .map(|entry| entry.unwrap().path())
            .collect()
    }
}

impl Phone {
    fn cycle(&mut self) -> Result<(), SyncError> {
        self.cycle_with(&able())
    }

    fn cycle_with(&mut self, local: &LocalBrowsing) -> Result<(), SyncError> {
        let outcome = self.engine.lock().cycle(local, false, None)?;
        self.texts.extend(outcome.texts);
        self.notices.extend(outcome.unsent);
        Ok(())
    }

    fn carry(&mut self, kind: LaneKind) {
        self.carrier.go_on();
        self.carrier.try_again_now();
        self.notices.extend(self.carrier.carry(kind));
    }

    fn items(&self) -> Vec<Parcel> {
        let profiles = self.carrier.parcels();
        profiles.into_iter().flat_map(|p| p.items).collect()
    }

    fn takers(&self) -> Vec<String> {
        self.carrier.parcels()[0].takers.clone()
    }
}

fn parcel(what: Enclosure) -> ParcelToSend {
    ParcelToSend {
        profile_sync_id: PROFILE.into(),
        to: None,
        what,
        handed_over: Some(HANDED.into()),
    }
}

fn milk() -> ParcelToSend {
    parcel(Enclosure::Text {
        text: "Bring milk".into(),
    })
}

struct Pair {
    folder: Arc<MemoryFolder>,
    entropy: Vec<u8>,
    devices: [Device; 2],
}

impl Pair {
    fn new(seed: u8) -> Pair {
        let (folder, entropy) = mac_world(seed);
        let devices = [0, 1].map(|n| Device::new(tag(usize::from(seed) * 1000 + n)));
        let pair = Pair {
            folder,
            entropy,
            devices,
        };
        for n in [0, 1, 0] {
            pair.phone(n, i64::MAX).cycle().unwrap();
        }
        pair
    }

    fn phone(&self, n: usize, writes: i64) -> Phone {
        self.fused(n, writes).0
    }

    fn fused(&self, n: usize, writes: i64) -> (Phone, Arc<Fuse>) {
        let device = &self.devices[n];
        let fuse = Fuse::new(&device.store, &self.folder, writes);
        let prefix = ['p', 'q'][n];
        let options = options(START, prefix);
        let phone = device.phone(
            &self.entropy,
            Arc::clone(&fuse) as _,
            Arc::clone(&fuse) as _,
            options,
        );
        (phone, fuse)
    }
}

#[test]
fn a_text_arrives_once_wherever_either_phone_stops() {
    let mut steps = [0, 0];
    for stopped in [0, 1] {
        for writes in 0.. {
            let pair = Pair::new(60);
            let limit = |n: usize| if n == stopped { writes } else { i64::MAX };
            let (mut sender, fuse) = pair.fused(0, limit(0));
            let is_sent = sender.carrier.send(&milk()).is_ok();
            let _ = sender.cycle();
            let mut is_blown = fuse.is_blown();
            assert!(is_sent || is_blown);
            drop(sender);
            let mut sender = pair.phone(0, i64::MAX);
            sender.carrier.send(&milk()).unwrap();
            sender.cycle().unwrap();
            let (mut receiver, fuse) = pair.fused(1, limit(1));
            let _ = receiver.cycle();
            let _ = receiver.cycle();
            is_blown |= fuse.is_blown();
            drop(receiver);
            let mut receiver = pair.phone(1, i64::MAX);
            for _ in 0..3 {
                receiver.cycle().unwrap();
                sender.cycle().unwrap();
            }
            let items = receiver.items();
            assert_eq!(items.len(), 1, "phone {stopped} stopped at {writes}");
            assert_eq!(items[0].what, Contents::Text("Bring milk".into()));
            assert_eq!(sender.items(), Vec::new());
            assert!(receiver.carrier.forget(PROFILE, None));
            receiver.carrier.carry(LaneKind::Taking);
            sender.carrier.carry(LaneKind::Sending);
            for device in &pair.devices {
                assert_eq!(device.leftovers(), Vec::<PathBuf>::new());
            }
            if !is_blown {
                break;
            }
            steps[stopped] += 1;
        }
    }
    assert!(steps[0] >= 4 && steps[1] >= 3, "{steps:?}");
}

fn reading(title: usize) -> LocalBrowsing {
    let tabs = [PROFILE, SECOND_PROFILE].map(|profile| LocalTabRecord {
        url: "https://page.example/".into(),
        title: format!("Page {title}"),
        last_active_ms: START - 1000,
        profile_sync_id: Some(profile.into()),
        used_at_ms: None,
    });
    LocalBrowsing {
        tabs: Some(tabs.to_vec()),
        ..able()
    }
}

struct Failing<'a> {
    pair: &'a Pair,
    n: usize,
    phone: Phone,
    fuse: Arc<Fuse>,
    blown: Vec<bool>,
}

impl Failing<'_> {
    fn new(pair: &Pair, n: usize) -> Failing<'_> {
        let (phone, fuse) = pair.fused(n, i64::MAX);
        Failing {
            pair,
            n,
            phone,
            fuse,
            blown: Vec::new(),
        }
    }

    fn fails_after(&mut self, writes: i64, work: impl FnOnce(&mut Phone)) {
        self.fuse.last(writes);
        work(&mut self.phone);
        self.blown.push(self.fuse.is_blown());
    }

    fn killed(self) -> (Phone, Vec<bool>) {
        drop(self.phone);
        (self.pair.phone(self.n, i64::MAX), self.blown)
    }
}

#[test]
fn a_text_survives_a_phone_that_fails_goes_on_and_is_stopped_while_failing_again() {
    let mut rounds = 0;
    for stopped in [0, 1] {
        let mut first = 0;
        while first >= 0 {
            for second in 0.. {
                rounds += 1;
                let at = format!("phone {stopped} failed at {first} and then at {second}");
                let pair = Pair::new(65);
                add_a_profile(&pair.folder, &pair.entropy);
                for n in [0, 1, 0] {
                    pair.phone(n, i64::MAX).cycle_with(&reading(0)).unwrap();
                }
                let mut blown = Vec::new();
                let mut sender = if stopped == 0 {
                    let mut failing = Failing::new(&pair, 0);
                    failing.fails_after(first, |phone| {
                        let _ = phone.carrier.send(&milk());
                        let _ = phone.cycle_with(&reading(1));
                        phone.carry(LaneKind::Sending);
                    });
                    failing.fails_after(second, |phone| {
                        let _ = phone.cycle_with(&reading(2));
                        phone.carry(LaneKind::Sending);
                    });
                    let phone;
                    (phone, blown) = failing.killed();
                    phone
                } else {
                    pair.phone(0, i64::MAX)
                };
                sender.carrier.send(&milk()).unwrap();
                sender.cycle_with(&reading(3)).unwrap();
                let mut receiver = if stopped == 1 {
                    let mut failing = Failing::new(&pair, 1);
                    for (title, writes) in [(1, first), (2, second)] {
                        failing.fails_after(writes, |phone| {
                            let _ = phone.cycle_with(&reading(title));
                            phone.carry(LaneKind::Taking);
                        });
                    }
                    let phone;
                    (phone, blown) = failing.killed();
                    phone
                } else {
                    pair.phone(1, i64::MAX)
                };
                receiver.carry(LaneKind::Taking);
                for title in 4..7 {
                    receiver.cycle_with(&reading(title)).unwrap();
                    receiver.carry(LaneKind::Taking);
                    sender.cycle_with(&reading(title)).unwrap();
                }
                let items: Vec<_> = receiver.items().into_iter().map(|item| item.what).collect();
                assert_eq!(items, [Contents::Text("Bring milk".into())], "{at}");
                assert_eq!(sender.items(), Vec::new(), "{at}");
                if !blown[1] {
                    first = if blown[0] { first + 1 } else { -1 };
                    break;
                }
            }
        }
    }
    assert!(rounds > 80, "{rounds}");
}

#[test]
fn a_text_is_kept_and_told_although_another_profile_never_syncs() {
    let pair = Pair::new(66);
    let work = add_a_profile(&pair.folder, &pair.entropy);
    let mut sender = pair.phone(0, i64::MAX);
    sender.cycle().unwrap();
    sender.carrier.send(&milk()).unwrap();
    sender.cycle().unwrap();
    let (mut receiver, fuse) = pair.fused(1, i64::MAX);
    fuse.never_reaches(&work);
    receiver.cycle().unwrap_err();
    drop(receiver);
    let mut receiver = pair.phone(1, i64::MAX);
    receiver.carry(LaneKind::Taking);
    let [item] = receiver.items().try_into().unwrap();
    assert_eq!(item.what, Contents::Text("Bring milk".into()));
    receiver.cycle().unwrap();
    receiver.cycle().unwrap();
    let told: Vec<_> = receiver.texts.iter().map(|text| &text.text).collect();
    assert_eq!(told, ["Bring milk"]);
}

#[test]
fn a_text_is_told_once_with_its_sender_and_only_to_the_chosen_phone() {
    let pair = Pair::new(61);
    let [mut one, mut two] = [0, 1].map(|n| pair.phone(n, i64::MAX));
    two.cycle().unwrap();
    assert_eq!(one.takers(), [pair.devices[1].id.clone()]);
    let nobody = ParcelToSend {
        to: Some(vec!["elsewhere".into()]),
        ..milk()
    };
    assert_eq!(one.carrier.send(&nobody), Err(DropProblem::NoDevice));
    let to_two = ParcelToSend {
        to: Some(vec![pair.devices[1].id.clone()]),
        handed_over: None,
        ..milk()
    };
    one.carrier.send(&to_two).unwrap();
    one.cycle().unwrap();
    for _ in 0..3 {
        two.cycle().unwrap();
        one.cycle().unwrap();
    }
    let [text] = two.texts.as_slice() else {
        panic!("{:?}", two.texts);
    };
    assert_eq!(
        (text.from_device.as_deref(), text.text.as_str()),
        (Some("iPhone"), "Bring milk")
    );
    assert_eq!(two.items()[0].id, text.key);
    assert_eq!(one.texts, Vec::new());
    let sealed = |device: &Device| {
        let files = device.leftovers();
        files.iter().all(|file| {
            let bytes = std::fs::read(file).unwrap();
            !bytes.windows(10).any(|window| window == b"Bring milk")
        })
    };
    assert!(pair.devices.iter().all(sealed));
}

#[test]
fn a_text_whose_sealed_copy_is_gone_is_told_to_its_sender_also_after_a_failure() {
    let pair = Pair::new(67);
    let work = add_a_profile(&pair.folder, &pair.entropy);
    let mut sender = pair.phone(0, i64::MAX);
    sender.cycle().unwrap();
    sender.carrier.send(&milk()).unwrap();
    drop(sender);
    let lost = pair.devices[0].leftovers();
    assert_eq!(lost.len(), 1);
    std::fs::remove_file(&lost[0]).unwrap();
    let (mut sender, fuse) = pair.fused(0, i64::MAX);
    fuse.never_reaches(&work);
    sender.cycle().unwrap_err();
    assert_eq!(sender.notices, []);
    drop(sender);
    let mut sender = pair.phone(0, i64::MAX);
    sender.cycle().unwrap();
    let problem = DropProblem::TextLost;
    assert_eq!(sender.notices, [CarryNotice::TextNotSent { problem }]);
    sender.cycle().unwrap();
    assert_eq!(sender.notices.len(), 1);
    let mut receiver = pair.phone(1, i64::MAX);
    receiver.cycle().unwrap();
    assert_eq!(receiver.texts, []);
}

#[test]
fn a_folder_carries_no_file_and_says_why() {
    let pair = Pair::new(62);
    let phone = pair.phone(0, i64::MAX);
    let place = pair.devices[0].data.path().join("Plan.pdf");
    std::fs::write(&place, "plan").unwrap();
    let file = |path: &Path| {
        parcel(Enclosure::File {
            path: path.to_string_lossy().into_owned(),
            name: "Plan.pdf".into(),
        })
    };
    assert!(!phone.carrier.takes_files());
    assert_eq!(
        phone.carrier.send(&file(&place)),
        Err(DropProblem::NeedsRelay)
    );
    assert_eq!(
        phone.carrier.send(&file(pair.devices[0].data.path())),
        Err(DropProblem::NotAFile)
    );
    let long = parcel(Enclosure::Text {
        text: "x".repeat(MAX_TEXT_BYTES + 1),
    });
    assert_eq!(phone.carrier.send(&long), Err(DropProblem::NeedsRelay));
    assert_eq!(phone.items(), Vec::new());
}

#[derive(Clone, Copy, Debug)]
enum Stop {
    Save(i64),
    Request(usize, Fault),
}

struct Over {
    world: World,
    devices: [Device; 2],
}

impl Over {
    fn phone(&self, n: usize, stop: Option<Stop>) -> (Phone, Arc<Fuse>, Arc<Loopback>) {
        let wire = Arc::<Loopback>::default();
        if let Some(Stop::Request(at, fault)) = stop {
            wire.break_from(at, 1, fault);
        }
        let writes = match stop {
            Some(Stop::Save(writes)) => writes,
            _ => i64::MAX,
        };
        let device = &self.devices[n];
        let fuse = device.fused(writes);
        let time = clocks(&self.world.time);
        let folder = RelayFolder::timed(
            &self.world.host.address,
            &self.world.keys,
            Arc::clone(&wire) as Arc<dyn RelayWire>,
            Arc::clone(&time),
        );
        let options = EngineOptions {
            clocks: time,
            ..EngineOptions::default()
        };
        let phone = device.phone(
            &self.world.entropy,
            Arc::new(folder.unwrap()),
            Arc::clone(&fuse) as _,
            options,
        );
        (phone, fuse, wire)
    }

    fn holds(&self, blob: &str) -> bool {
        self.world.mac.get(blob, 0).unwrap().is_some()
    }
}

fn deliver(phone: &mut Phone, n: usize, file: &ParcelToSend) {
    if n == 0 {
        let _ = phone.carrier.send(file);
        phone.carry(LaneKind::Sending);
        let _ = phone.cycle();
    } else {
        let _ = phone.cycle();
        phone.carry(LaneKind::Taking);
        let _ = phone.cycle();
        phone.carry(LaneKind::Sending);
    }
}

#[test]
fn a_file_arrives_whole_and_once_wherever_either_phone_or_the_relay_stops() {
    let world = World::with_a_mac(63);
    let sea = Over {
        world,
        devices: [0, 1].map(|n| Device::new(tag(63_000 + n))),
    };
    for n in [0, 1, 0] {
        sea.phone(n, None).0.cycle().unwrap();
    }
    let size = usize::try_from(PART_BYTES).unwrap() + 1_000;
    let mut whole: Vec<u8> = (0..=250).cycle().take(size).collect();
    let source = sea.devices[0].data.path().join("source");
    let mut rounds = 0;
    let faults = [Fault::Unreachable, Fault::LostReply];
    let kinds = 1 + faults.len();
    for (stopped, kind) in (0..2).flat_map(|n| (0..kinds).map(move |kind| (n, kind))) {
        for at in 0.. {
            rounds += 1;
            whole[0] = u8::try_from(rounds % 256).unwrap();
            std::fs::write(&source, &whole).unwrap();
            let file = ParcelToSend {
                handed_over: Some(format!("{HANDED}-{rounds}")),
                ..parcel(Enclosure::File {
                    path: source.to_string_lossy().into_owned(),
                    name: "Plan.pdf".into(),
                })
            };
            let stop = match kind {
                0 => Stop::Save(i64::try_from(at).unwrap()),
                kind => Stop::Request(at, faults[kind - 1]),
            };
            let mut was_reached = false;
            for n in [0, 1] {
                if n == stopped {
                    let (mut phone, fuse, wire) = sea.phone(n, Some(stop));
                    deliver(&mut phone, n, &file);
                    was_reached = match stop {
                        Stop::Save(_) => fuse.is_blown(),
                        Stop::Request(at, _) => wire.asked().len() > at,
                    };
                }
                let mut phone = sea.phone(n, None).0;
                for _ in 0..2 {
                    deliver(&mut phone, n, &file);
                }
                assert!(!phone.carrier.has_work(), "{stopped} {stop:?}");
            }
            let mut sender = sea.phone(0, None).0;
            sender.cycle().unwrap();
            sender.carry(LaneKind::Sending);
            let [taken] = sea.devices[1].files().try_into().unwrap_or_else(|files| {
                panic!("{stopped} {stop:?}: {files:?}");
            });
            assert!(std::fs::read(&taken).unwrap() == whole, "{stop:?}");
            assert_eq!(taken.file_name().unwrap(), "Plan.pdf");
            let listed = std::mem::take(&mut *sea.devices[1].listed.0.lock());
            let listed: Vec<_> = listed.into_values().collect();
            assert_eq!(listed, [taken.to_string_lossy().into_owned()]);
            std::fs::remove_file(taken).unwrap();
            for device in &sea.devices {
                assert_eq!(device.leftovers(), Vec::<PathBuf>::new(), "{stop:?}");
            }
            if !was_reached {
                break;
            }
        }
    }
    assert!(rounds > 40, "{rounds}");
}

#[test]
fn a_file_is_sent_later_when_sync_starts_anew_while_it_goes_out() {
    let world = World::with_a_mac(68);
    let sea = Over {
        world,
        devices: [0, 1].map(|n| Device::new(tag(68_000 + n))),
    };
    for n in [0, 1, 0] {
        sea.phone(n, None).0.cycle().unwrap();
    }
    let size = usize::try_from(PART_BYTES).unwrap() + 1_000;
    let source = sea.devices[0].data.path().join("source");
    for part in 0..2 {
        std::fs::write(&source, vec![7; size]).unwrap();
        let file = ParcelToSend {
            handed_over: Some(format!("{HANDED}-{part}")),
            ..parcel(Enclosure::File {
                path: source.to_string_lossy().into_owned(),
                name: "Plan.pdf".into(),
            })
        };
        let phone = sea.phone(0, None).0;
        let watcher = Retires {
            engine: Mutex::new(Some(Arc::clone(&phone.engine))),
            after: Mutex::new(part + 1),
        };
        let downloads = sea.devices[0].downloads();
        let engine = Arc::clone(&phone.engine);
        let secret = &sea.world.entropy;
        let carrier = Carrier::new(engine, secret, downloads, Arc::new(watcher)).unwrap();
        carrier.send(&file).unwrap();
        std::fs::remove_file(&source).unwrap();
        assert_eq!(carrier.carry(LaneKind::Sending), Vec::new());
        assert!(!carrier.has_work(), "the engine is retired");
        assert_eq!(sea.devices[0].leftovers().len(), 1, "after part {part}");
        let mut phone = sea.phone(0, None).0;
        phone.carry(LaneKind::Sending);
        let sent = matches!(phone.notices[..], [CarryNotice::Sent { .. }]);
        assert!(sent, "{:?}", phone.notices);
        assert_eq!(sea.devices[0].leftovers(), Vec::<PathBuf>::new());
    }
}

#[test]
fn a_file_waits_while_paused_can_be_canceled_and_leaves_nothing_on_the_relay() {
    let world = World::with_a_mac(64);
    let sea = Over {
        world,
        devices: [0, 1].map(|n| Device::new(tag(64_000 + n))),
    };
    for n in [0, 1, 0] {
        sea.phone(n, None).0.cycle().unwrap();
    }
    let source = sea.devices[0].data.path().join("source");
    std::fs::write(&source, "plan").unwrap();
    let file = parcel(Enclosure::File {
        path: source.to_string_lossy().into_owned(),
        name: "../../.Plan.pdf".into(),
    });
    let mut phone = sea.phone(0, None).0;
    phone.carrier.send(&file).unwrap();
    std::fs::remove_file(&source).unwrap();
    phone.carrier.pause();
    assert_eq!(phone.carrier.carry(LaneKind::Sending), Vec::new());
    let [waiting] = phone.items().try_into().unwrap();
    assert!(!sea.holds(&waiting.id));
    phone.carry(LaneKind::Sending);
    assert!(sea.holds(&waiting.id));
    assert_eq!(phone.items(), Vec::new());
    let [CarryNotice::Sent { name, to }] = phone.notices.as_slice() else {
        panic!("{:?}", phone.notices);
    };
    assert_eq!((name.as_str(), to.len()), ("Plan.pdf", 1));
    drop(phone);

    let mut phone = sea.phone(0, None).0;
    std::fs::write(&source, "again").unwrap();
    let again = ParcelToSend {
        handed_over: None,
        ..file
    };
    phone.carrier.send(&again).unwrap();
    let [waiting] = phone.items().try_into().unwrap();
    assert!(phone.carrier.forget(PROFILE, Some(&waiting.id)));
    phone.carry(LaneKind::Sending);
    assert_eq!(phone.items(), Vec::new());
    assert!(!sea.holds(&waiting.id));
    assert_eq!(sea.devices[0].leftovers(), Vec::<PathBuf>::new());
}
