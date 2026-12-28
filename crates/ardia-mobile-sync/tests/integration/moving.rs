#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::engine::browsing;
use super::relay::{PROFILE, World, clocks, tag};
use crate::common::START;
use crate::common::relay::{Loopback, exchange};
use ardia_mobile_sync::folder::MemoryFolder;
use ardia_mobile_sync::relay::{
    MOVED, RelayLost, RelayReply, RelayRequest, RelayWire, relay_location,
};
use ardia_mobile_sync::store::{LocalFile, StoreError};
use ardia_mobile_sync::{
    ChainStatus, EngineOptions, FolderEntry, FolderError, LocalStore, MemoryStore, RelayFolder,
    SyncEngine, SyncFolder,
};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const FOLDER: &str = "file:///sync/";
const ENDLESS: usize = usize::MAX / 2;
static FILES: AtomicUsize = AtomicUsize::new(0);

struct Life {
    lasts: usize,
    done: AtomicUsize,
}

impl Life {
    fn of(lasts: usize) -> Arc<Life> {
        let done = AtomicUsize::new(0);
        Arc::new(Life { lasts, done })
    }

    fn step(&self) -> bool {
        self.done.fetch_add(1, Ordering::SeqCst) < self.lasts
    }

    fn is_over(&self) -> bool {
        self.done.load(Ordering::SeqCst) > self.lasts
    }
}

struct Mortal<T> {
    inner: Arc<T>,
    life: Arc<Life>,
}

impl<T> Mortal<T> {
    fn new(inner: &Arc<T>, life: &Arc<Life>) -> Arc<Self> {
        let (inner, life) = (Arc::clone(inner), Arc::clone(life));
        Arc::new(Mortal { inner, life })
    }
}

fn gone() -> FolderError {
    FolderError::Io("the app is gone".into())
}

fn lost() -> StoreError {
    StoreError::Io("the app is gone".into())
}

impl LocalStore for Mortal<MemoryStore> {
    fn read(&self, file: LocalFile) -> Result<Option<Vec<u8>>, StoreError> {
        if self.life.is_over() {
            return Err(lost());
        }
        self.inner.read(file)
    }

    fn write(&self, file: LocalFile, bytes: &[u8]) -> Result<(), StoreError> {
        if !self.life.step() {
            return Err(lost());
        }
        self.inner.write(file, bytes)
    }

    fn remove(&self, file: LocalFile) -> Result<(), StoreError> {
        if !self.life.step() {
            return Err(lost());
        }
        self.inner.remove(file)
    }

    fn set_aside(&self, file: LocalFile, reason: &str) -> Result<(), StoreError> {
        if !self.life.step() {
            return Err(lost());
        }
        self.inner.set_aside(file, reason)
    }
}

impl SyncFolder for Mortal<MemoryFolder> {
    fn list(&self, path: &str) -> Result<Vec<FolderEntry>, FolderError> {
        if self.life.is_over() {
            return Err(gone());
        }
        self.inner.list(path)
    }

    fn read(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, FolderError> {
        if self.life.is_over() {
            return Err(gone());
        }
        self.inner.read(path, max_bytes)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FolderError> {
        if !self.life.step() {
            return Err(gone());
        }
        self.inner.write(path, bytes)
    }

    fn create_directory(&self, path: &str) -> Result<(), FolderError> {
        if !self.life.step() {
            return Err(gone());
        }
        self.inner.create_directory(path)
    }

    fn remove(&self, path: &str) -> Result<(), FolderError> {
        if !self.life.step() {
            return Err(gone());
        }
        self.inner.remove(path)
    }

    fn start_download(&self, path: &str) {
        self.inner.start_download(path);
    }
}

impl RelayWire for Mortal<Loopback> {
    fn send(&self, request: RelayRequest) -> Result<RelayReply, RelayLost> {
        if !self.life.step() {
            return Err(RelayLost::Stopped);
        }
        exchange(&request).ok_or(RelayLost::Unreachable)
    }
}

struct Device {
    phone: String,
    world: World,
    folder: Arc<MemoryFolder>,
    store: Arc<MemoryStore>,
    paired: Mutex<Option<String>>,
}

impl Device {
    fn on_a_folder_the_mac_has_left(number: usize) -> Device {
        let world = World::with_a_mac(21);
        let phone = tag(500_000 + number);
        let folder = Arc::new(MemoryFolder::new());
        for scope in ["app", PROFILE] {
            let directory = format!("{}/{}", world.keys.chain_tag(), world.keys.scope_tag(scope));
            for entry in world.mac.list(&directory).unwrap() {
                let path = format!("{directory}/{}", entry.name);
                let sealed = world.mac.read(&path, u64::MAX).unwrap();
                folder.put(&path, &sealed, START, true);
            }
        }
        let store = Arc::new(MemoryStore::new());
        SyncEngine::prepare_fresh(store.as_ref(), &phone, &[]).unwrap();
        let device = Device {
            phone,
            world,
            folder,
            store,
            paired: Mutex::new(None),
        };
        let mut engine = device.session(&Life::of(ENDLESS)).unwrap();
        assert_eq!(*device.paired.lock(), None);
        assert!(
            engine
                .add_bookmark("https://waiting.example/", "Waiting", &PROFILE[2..])
                .unwrap()
        );
        drop(engine);

        let (keys, id) = (&device.world.keys, tag(77_777));
        let note = format!(r#"{{"to":"{}"}}"#, device.world.host.address);
        let sealed = keys
            .seal(note.as_bytes(), &keys.scope_tag(MOVED), &id)
            .unwrap();
        let path = format!("{}/{}/{id}.nns", keys.chain_tag(), keys.scope_tag(MOVED));
        device.folder.put(&path, &sealed, START, true);
        device.world.mac_visits(2, "https://after.example/");
        device.world.later(3_000);
        device
    }

    fn session(&self, life: &Arc<Life>) -> Option<SyncEngine> {
        let paired = self.paired.lock().clone();
        let wire: Arc<dyn RelayWire> = Mortal::new(&Arc::new(Loopback::default()), life);
        let (folder, identity): (Arc<dyn SyncFolder>, _) = match &paired {
            None => (Mortal::new(&self.folder, life), FOLDER.to_owned()),
            Some(address) => {
                let clocks = clocks(&self.world.time);
                let relay =
                    RelayFolder::timed(address, &self.world.keys, Arc::clone(&wire), clocks);
                (Arc::new(relay.unwrap()), relay_location(address))
            }
        };
        let options = EngineOptions {
            clocks: clocks(&self.world.time),
            file_ids: Arc::new(|| Ok(tag(100_000 + FILES.fetch_add(1, Ordering::SeqCst)))),
            ..EngineOptions::default()
        };
        let store: Arc<dyn LocalStore> = Mortal::new(&self.store, life);
        let entropy = &self.world.entropy;
        let sound = |problem: &dyn std::fmt::Debug| assert!(life.is_over(), "{problem:?}");
        let mut engine = SyncEngine::new(&self.phone, entropy, folder, &identity, store, options)
            .inspect_err(|problem| sound(problem))
            .ok()?;
        for _ in 0..3 {
            self.world.later(3_000);
            let outcome = engine
                .cycle(&browsing("Phone"), false, None)
                .inspect_err(|problem| sound(problem))
                .ok()?;
            if outcome.status != ChainStatus::Ok {
                continue;
            }
            if let Some(relay) = engine
                .moved_to(&wire)
                .inspect_err(|problem| sound(problem))
                .ok()?
            {
                let address = relay.address().to_owned();
                engine
                    .change_folder(Arc::new(relay), &relay_location(&address))
                    .inspect_err(|problem| sound(problem))
                    .ok()?;
                if !life.step() {
                    return None;
                }
                *self.paired.lock() = Some(address);
            }
        }
        (!life.is_over()).then_some(engine)
    }

    fn assert_moved(&self, engine: &mut SyncEngine, when: &str) {
        assert_eq!(
            *self.paired.lock(),
            Some(self.world.host.address.clone()),
            "{when}"
        );
        engine.forget_view();
        let outcome = engine.cycle(&browsing("Phone"), false, None).unwrap();
        assert_eq!(outcome.status, ChainStatus::Ok, "{when}");
        let view = outcome.snapshot.unwrap().view;
        assert_eq!(view.devices.len(), 2, "{when}");
        let mut urls: Vec<_> = view.profiles[0]
            .history
            .iter()
            .map(|h| h.url.as_str())
            .collect();
        urls.sort_unstable();
        let expected = [
            "https://after.example/",
            "https://example.com/a",
            "https://mac.example/",
        ];
        assert_eq!(urls, expected, "{when}");
        let mut sent = self.world.sent_by_phone();
        sent.dedup();
        assert_eq!(sent, ["bm", "dev", "h", "tabs"], "{when}");
    }
}

#[test]
fn an_app_killed_at_any_step_of_a_move_ends_on_the_relay_with_everything() {
    let sound = Device::on_a_folder_the_mac_has_left(0);
    let life = Life::of(ENDLESS);
    let mut engine = sound.session(&life).unwrap();
    let steps = life.done.load(Ordering::SeqCst);
    sound.assert_moved(&mut engine, "never killed");
    assert!(steps > 12, "{steps} steps");
    let kills: Vec<usize> = (0..steps).collect();
    std::thread::scope(|threads| {
        for some in kills.chunks(steps.div_ceil(6)) {
            threads.spawn(move || {
                for kill in some {
                    let device = Device::on_a_folder_the_mac_has_left(1 + kill);
                    assert!(device.session(&Life::of(*kill)).is_none(), "{kill}");
                    let mut engine = device.session(&Life::of(ENDLESS)).unwrap();
                    device.assert_moved(&mut engine, &format!("killed at {kill} of {steps}"));
                }
            });
        }
    });
}
