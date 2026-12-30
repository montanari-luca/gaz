use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Weak};

use ardia_engine::SecretValue;
use ardia_mobile_sync::engine::{
    Carrier, CarryNotice, CarryWatcher, Enclosure, ParcelToSend, ReceivedFile,
};
use ardia_mobile_sync::keys::{SyncKeys as PhoneKeys, entropy_of};
use ardia_mobile_sync::{
    EngineOptions, LocalBrowsing, LocalStore, MemoryStore, RelayFolder, SyncEngine,
};
use ardia_state::actions::{Action, ActionError, Outcome};
use ardia_state::drops::{Contents, DropNotice, DropProblem, MAX_TEXT_BYTES, Parcel, Stage};
use ardia_state::sync_api::{SendTo, relay_location};
use ardia_state::{BrowserStore, ProfileId, TabId};
use ardia_sync_protocol::drops::shelf::Shelf;
use ardia_sync_protocol::place::Place;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::Relay;
use super::phone_tests::Wire;
use super::tests::{Host, relay_of};
use crate::drops::LaneKind;
use crate::host::{MainJob, MainThread};
use crate::phone_interop_tests::phone_browsing;
use crate::tests::{Mac, cycle, mac_with_main, paired, pstr, tmp};

struct Desktop {
    store: Arc<BrowserStore>,
    downloads: TempDir,
    notices: Mutex<Vec<DropNotice>>,
    listed: Mutex<Vec<(String, PathBuf, u64)>>,
}

impl MainThread for Desktop {
    fn is_shutting_down(&self) -> bool {
        false
    }
    fn on_main_thread(&self) -> bool {
        true
    }
    fn post(&self, job: MainJob) {
        job(self);
    }
    fn store(&self) -> &BrowserStore {
        &self.store
    }
    fn dispatch_action(&self, action: Action) -> Result<Outcome, ActionError> {
        self.store.dispatch(action)
    }
    fn profile_open(&self, _: &ProfileId) -> bool {
        false
    }
    fn history_ready(&self, _: &ProfileId) -> bool {
        false
    }
    fn bookmarks_read(&self, _: &str) -> bool {
        true
    }
    fn data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn keep_place(&self, _: &TabId, _: &str, _: &Place) {}
    fn list_received_file(&self, _: &ProfileId, id: &str, file: &Path, size: u64) {
        let row = (id.to_owned(), file.to_owned(), size);
        self.listed.lock().push(row);
    }
    fn tell_of_drop(&self, _: &ProfileId, notice: &DropNotice) {
        self.notices.lock().push(notice.clone());
    }
    fn tell_of_command(&self, _: &ProfileId, _: &ardia_state::tab_commands::CommandNotice) {}
    fn call(&self, _: &ProfileId, name: &str, _: Value, sender: SyncSender<Option<Value>>) -> bool {
        if name != "ac_downloads_settings" {
            return false;
        }
        let folder = self.downloads.path();
        sender.send(Some(json!({ "folder": folder }))).is_ok()
    }
    fn call_secret(
        &self,
        _: &ProfileId,
        _: &str,
        _: Value,
        _: SyncSender<Option<SecretValue>>,
    ) -> bool {
        false
    }
}

struct Device {
    mac: Mac,
    desktop: Arc<Desktop>,
}

impl Device {
    fn new(name: &str) -> Self {
        let mut desktop = None;
        let mac = mac_with_main(name, |store| {
            let made = Arc::new(Desktop {
                store: Arc::clone(store),
                downloads: tmp(),
                notices: Mutex::default(),
                listed: Mutex::default(),
            });
            desktop = Some(Arc::clone(&made));
            let main: Arc<dyn MainThread> = made;
            Arc::downgrade(&main) as Weak<dyn MainThread>
        });
        let desktop = desktop.unwrap();
        Self { mac, desktop }
    }

    fn carry(&self) {
        self.mac.engine.run_lane(LaneKind::Sending);
        self.mac.engine.run_lane(LaneKind::Taking);
    }

    fn parcels(&self) -> Vec<Parcel> {
        let parcels = self.mac.engine.published().view.parcels;
        parcels[&home()].items.clone()
    }

    fn downloads(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(self.desktop.downloads.path()).unwrap();
        entries.map(|entry| entry.unwrap().path()).collect()
    }

    fn kept(&self) -> usize {
        let folder = self.mac.data.path().join("Drops");
        crate::tests::folder_files(&folder).len()
    }

    fn told(&self) -> Vec<DropNotice> {
        std::mem::take(&mut *self.desktop.notices.lock())
    }

    fn ledger(&self) -> Option<Value> {
        self.mac.engine.doc.lock().extra.get("drops").cloned()
    }
}

struct Trio {
    host: Host,
    one: Device,
    two: Device,
    three: Device,
}

fn home() -> ProfileId {
    ProfileId::default_profile()
}

impl Trio {
    fn new() -> Self {
        let one = Device::new("Mac mini");
        let host = relay_of(&one.mac);
        let location = relay_location(&host.address);
        let [two, three] = ["MacBook", "Office"].map(|name| {
            let device = Device::new(name);
            let phrase = one.mac.words();
            device.mac.engine.enter_phrase(&location, &phrase).unwrap();
            device
        });
        let trio = Self {
            host,
            one,
            two,
            three,
        };
        let knows_both = |device: &&Device| {
            let targets = device.mac.engine.published().view.send_targets;
            let known = targets.get(&home());
            known.is_some_and(|known| known.iter().filter(|to| to.takes_drops).count() == 2)
        };
        for round in 0.. {
            if trio.all().iter().all(knows_both) {
                break;
            }
            let views = trio.all().map(|device| device.mac.engine.published());
            assert!(round < 6, "{views:#?}");
            trio.settle();
        }
        trio
    }

    fn all(&self) -> [&Device; 3] {
        [&self.one, &self.two, &self.three]
    }

    fn settle(&self) {
        for device in self.all() {
            device.mac.cycles(1);
        }
    }

    fn holds(&self, blob: &str) -> bool {
        let engine = &self.one.mac.engine;
        let session = engine.relay.session(&self.host.address);
        let relay = Relay::new(session, &engine.keys.keys().unwrap());
        relay.part(blob, 0).unwrap().is_some()
    }
}

fn blob_in(device: &Device) -> String {
    let ledger = device.ledger().unwrap();
    let scope = ledger.as_object().unwrap().values().next().unwrap();
    let sending = scope["sending"].as_object().unwrap();
    sending.keys().next().unwrap().clone()
}

#[test]
fn a_file_goes_to_every_device_and_leaves_the_relay_once_all_have_it() {
    let trio = Trio::new();
    let source = trio.one.mac.data.path().join("Plan.pdf");
    let whole: Vec<u8> = (0..4_000_000_u32).map(|n| (n % 253) as u8).collect();
    std::fs::write(&source, &whole).unwrap();
    trio.one.mac.engine.drops_stay_put();
    let engine = &trio.one.mac.engine;
    engine
        .send_file(&home(), &source, &SendTo::AllDevices)
        .unwrap();
    std::fs::remove_file(&source).unwrap();
    let blob = blob_in(&trio.one);
    let [parcel] = trio.one.parcels().try_into().unwrap();
    assert_eq!(parcel.to.len(), 2);
    assert!(matches!(
        parcel.stage,
        Stage::Moving {
            done: 0,
            parts: 3,
            waits: None
        }
    ));

    trio.one.carry();
    assert!(trio.holds(&blob) && trio.one.parcels().is_empty());
    let sent = DropNotice::Sent {
        name: "Plan.pdf".into(),
        to: parcel.to,
    };
    assert_eq!(trio.one.told(), [sent]);
    trio.settle();
    trio.two.carry();
    trio.settle();
    trio.settle();
    trio.one.carry();
    trio.two.carry();
    assert!(trio.holds(&blob), "one device still needs it");
    assert!(trio.three.downloads().is_empty());

    trio.three.carry();
    for device in [&trio.two, &trio.three] {
        let [file] = device.downloads().try_into().unwrap();
        assert!(std::fs::read(&file).unwrap() == whole);
        let [(_, listed, size)] = device.desktop.listed.lock().clone().try_into().unwrap();
        assert_eq!((&listed, size), (&file, 4_000_000));
        let notice = DropNotice::File {
            from: Some("Mac mini".into()),
            name: "Plan.pdf".into(),
            path: pstr(&file),
        };
        assert_eq!(device.told(), [notice]);
        let [parcel] = device.parcels().try_into().unwrap();
        assert_eq!(parcel.stage, Stage::Here);
    }
    for _ in 0..3 {
        trio.settle();
        trio.all().iter().for_each(|device| device.carry());
    }
    assert!(!trio.holds(&blob), "nothing stays once all have it");
    assert_eq!(trio.one.ledger(), None);
    assert_eq!(trio.all().map(Device::kept), [0, 0, 0]);
}

#[test]
fn a_text_arrives_in_one_cycle_and_can_be_found_again_until_it_is_forgotten() {
    let trio = Trio::new();
    let to = SendTo::Device(trio.two.mac.dev_id());
    let engine = &trio.one.mac.engine;
    engine
        .send_text(&home(), "Bring milk\nand bread", &to)
        .unwrap();
    trio.settle();
    let told = trio.two.told();
    let [DropNotice::Text { key, from, text }] = told.as_slice() else {
        panic!("a text is told as a text");
    };
    assert_eq!(
        (from.as_deref(), &**text),
        (Some("Mac mini"), "Bring milk\nand bread")
    );
    let [parcel] = trio.two.parcels().try_into().unwrap();
    assert_eq!(
        (&parcel.id, parcel.what),
        (key, Contents::Text(text.clone()))
    );
    assert!(trio.three.told().is_empty() && trio.three.parcels().is_empty());
    let saved = std::fs::read_dir(trio.two.mac.data.path()).unwrap();
    let is_readable = saved.flatten().any(|entry| {
        std::fs::read(entry.path()).is_ok_and(|bytes| {
            let words = b"Bring milk";
            bytes.windows(words.len()).any(|window| window == words)
        })
    });
    assert!(!is_readable, "a text is never kept unsealed");
    trio.settle();
    trio.settle();
    assert!(trio.two.told().is_empty(), "a text is told once");
    assert_eq!(trio.one.ledger(), None);
    assert!(trio.two.mac.engine.forget_drop(&home(), Some(key)));
    trio.two.mac.engine.sweep_drops();
    assert!(trio.two.parcels().is_empty());
    assert_eq!((trio.one.kept(), trio.two.kept()), (1, 0));
    trio.one.mac.engine.sweep_drops();
    assert_eq!(trio.one.kept(), 0);
}

#[test]
fn a_queued_text_waits_until_it_can_be_read_and_its_loss_is_told() {
    let trio = Trio::new();
    let to = SendTo::Device(trio.two.mac.dev_id());
    let engine = &trio.one.mac.engine;
    let texts = trio.one.mac.data.path().join("Drops").join("Texts");
    let queued = || {
        engine.send_text(&home(), "Bring milk", &to).unwrap();
        let entries = std::fs::read_dir(&texts).unwrap();
        let texts: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        let Ok([text]) = <[PathBuf; 1]>::try_from(texts) else {
            panic!("one text is queued");
        };
        text
    };
    let text = queued();
    let aside = text.with_extension("aside");
    std::fs::rename(&text, &aside).unwrap();
    std::fs::create_dir(&text).unwrap();
    trio.settle();
    assert!(trio.one.told().is_empty() && trio.two.told().is_empty());
    std::fs::remove_dir(&text).unwrap();
    std::fs::rename(&aside, &text).unwrap();
    trio.settle();
    assert_eq!(trio.two.told().len(), 1);
    trio.one.mac.engine.sweep_drops();

    std::fs::write(queued(), "damaged").unwrap();
    trio.settle();
    let problem = DropProblem::TextLost;
    assert_eq!(trio.one.told(), [DropNotice::TextNotSent { problem }]);
    trio.settle();
    assert!(trio.one.told().is_empty() && trio.two.told().is_empty());
    assert_eq!(trio.one.ledger(), None);
}

#[test]
fn a_long_text_goes_as_a_file() {
    let trio = Trio::new();
    let text = "long ".repeat(MAX_TEXT_BYTES / 5 + 1);
    let to = SendTo::Device(trio.two.mac.dev_id());
    let engine = &trio.one.mac.engine;
    engine.drops_stay_put();
    engine.send_text(&home(), &text, &to).unwrap();
    trio.one.carry();
    trio.settle();
    trio.two.carry();
    let [file] = trio.two.downloads().try_into().unwrap();
    assert_eq!(file.file_name().unwrap(), "Text.txt");
    assert_eq!(std::fs::read_to_string(file).unwrap(), text);
}

#[test]
fn a_file_can_be_canceled_and_turning_sync_off_keeps_nothing() {
    let trio = Trio::new();
    let engine = &trio.one.mac.engine;
    engine.drops_stay_put();
    let source = trio.one.mac.data.path().join("Plan.pdf");
    std::fs::write(&source, "plan").unwrap();
    let send = || engine.send_file(&home(), &source, &SendTo::AllDevices);
    send().unwrap();
    let blob = blob_in(&trio.one);
    assert!(engine.forget_drop(&home(), Some(&blob)));
    trio.one.carry();
    assert!(!trio.holds(&blob) && trio.one.kept() == 0);
    assert_eq!(trio.one.ledger(), None);
    send().unwrap();
    assert_eq!(trio.one.kept(), 1);
    engine.stop_checked(false).unwrap();
    assert_eq!(trio.one.kept(), 0);
}

#[test]
fn folder_sync_sends_text_and_says_that_files_need_a_relay() {
    let (_folder, one, two) = paired();
    let source = one.data.path().join("Plan.pdf");
    std::fs::write(&source, "plan").unwrap();
    let everyone = SendTo::AllDevices;
    assert_eq!(
        one.engine.send_file(&home(), &source, &everyone),
        Err(DropProblem::NeedsRelay)
    );
    let long = "a".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(
        one.engine.send_text(&home(), &long, &everyone),
        Err(DropProblem::NeedsRelay)
    );
    let folder = one.data.path();
    assert_eq!(
        one.engine.send_file(&home(), folder, &everyone),
        Err(DropProblem::NotAFile)
    );
    let nobody = SendTo::Device("someone else".into());
    assert_eq!(
        one.engine.send_text(&home(), "Bring milk", &nobody),
        Err(DropProblem::NoDevice)
    );
    one.engine
        .send_text(&home(), "Bring milk", &everyone)
        .unwrap();
    cycle(&[&one, &two]);
    let parcels = two.engine.published().view.parcels[&home()].clone();
    assert!(!parcels.takes_files);
    let [parcel] = parcels.items.try_into().unwrap();
    assert_eq!(parcel.what, Contents::Text("Bring milk".into()));
}

struct Quiet;

impl CarryWatcher for Quiet {
    fn list(&self, _: &ReceivedFile) {}
    fn moved(&self) {}
}

fn phone_beside(mac: &Mac, host: &Host, data: &Path) -> (Arc<Mutex<SyncEngine>>, Carrier) {
    let id = "iphoneggggggggggggggggggggg";
    let id = &id[..26];
    let entropy = entropy_of(&mac.words()).unwrap();
    let keys = PhoneKeys::from_entropy(entropy.as_slice()).unwrap();
    let folder = RelayFolder::new(&host.address, &keys, Arc::new(Wire)).unwrap();
    let store: Arc<dyn LocalStore> = Arc::new(MemoryStore::new());
    SyncEngine::prepare_fresh(store.as_ref(), id, &[]).unwrap();
    let options = EngineOptions {
        shelf: Some(Arc::new(Shelf::new(data))),
        ..EngineOptions::default()
    };
    let secret = entropy.as_slice();
    let engine = SyncEngine::new(id, secret, Arc::new(folder), "relay", store, options).unwrap();
    let engine = Arc::new(Mutex::new(engine));
    let downloads = data.join("Downloads");
    let carrier = Carrier::new(Arc::clone(&engine), secret, downloads, Arc::new(Quiet));
    (engine, carrier.unwrap())
}

#[test]
fn a_mac_and_a_phone_send_each_other_texts_and_files() {
    let one = Device::new("Mac mini");
    let host = relay_of(&one.mac);
    let data = tmp();
    let (phone, carrier) = phone_beside(&one.mac, &host, data.path());
    let able = LocalBrowsing {
        can: ardia_mobile_sync::companion::Abilities {
            takes_drops: true,
            ..Default::default()
        },
        ..phone_browsing()
    };
    let phone_cycles = || phone.lock().cycle(&able, false, None).unwrap();
    one.mac.cycles(2);
    phone_cycles();
    one.mac.cycles(2);
    phone_cycles();
    let engine = &one.mac.engine;
    engine.drops_stay_put();
    let whole: Vec<u8> = (0..2_000_000_u32).map(|n| (n % 253) as u8).collect();
    let source = one.mac.data.path().join("Plan.pdf");
    std::fs::write(&source, &whole).unwrap();

    engine
        .send_text(&home(), "From the Mac", &SendTo::AllDevices)
        .unwrap();
    engine
        .send_file(&home(), &source, &SendTo::AllDevices)
        .unwrap();
    one.carry();
    one.mac.cycles(1);
    let outcome = phone_cycles();
    let [text] = outcome.texts.try_into().unwrap();
    assert_eq!(
        (text.from_device.as_deref(), text.text.as_str()),
        (Some("Mac mini"), "From the Mac")
    );
    let [CarryNotice::Received { path, .. }] =
        <[CarryNotice; 1]>::try_from(carrier.carry(LaneKind::Taking)).unwrap()
    else {
        panic!("the phone takes the file");
    };
    assert!(path.ends_with("/Downloads/Plan.pdf"));
    assert!(std::fs::read(path).unwrap() == whole);

    let send = |what: Enclosure| {
        let [profile] = carrier.parcels().try_into().unwrap();
        assert_eq!(profile.takers, [one.mac.dev_id()]);
        carrier.send(&ParcelToSend {
            profile_sync_id: profile.profile_sync_id,
            to: None,
            what,
            handed_over: None,
        })
    };
    let text = "From the phone".to_owned();
    send(Enclosure::Text { text }).unwrap();
    let path = pstr(&source);
    let name = "Photo.pdf".to_owned();
    send(Enclosure::File { path, name }).unwrap();
    assert_eq!(carrier.carry(LaneKind::Sending).len(), 1);
    phone_cycles();
    one.told();
    one.mac.cycles(1);
    let [DropNotice::Text { text, from, .. }] = <[DropNotice; 1]>::try_from(one.told()).unwrap()
    else {
        panic!("the Mac hears the text");
    };
    assert_eq!(
        (&*text, from.as_deref()),
        ("From the phone", Some("Bea's iPhone"))
    );
    one.carry();
    let [file] = one.downloads().try_into().unwrap();
    assert_eq!(file.file_name().unwrap(), "Photo.pdf");
    assert!(std::fs::read(&file).unwrap() == whole);
    for _ in 0..3 {
        one.mac.cycles(1);
        phone_cycles();
        one.carry();
        carrier.carry(LaneKind::Sending);
    }
    assert!(!carrier.has_work());
    let ledger = one.ledger().unwrap();
    let scope = ledger.as_object().unwrap().values().next().unwrap();
    assert_eq!(scope.get("blobs"), None, "nothing stays on the relay");
    assert_eq!(scope.get("taking"), None);
}
