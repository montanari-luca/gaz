#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::engine::{MAC, browsing, counter_ids, entropy};
use crate::common::START;
use crate::common::relay::{Fault, Host, Loopback, exchange};
use ardia_mobile_sync::keys::SyncKeys;
use ardia_mobile_sync::relay::{Problem, RelayMethod, RelayRequest};
use ardia_mobile_sync::{
    ChainStatus, CycleOutcome, EngineOptions, FolderCheck, FolderError, LocalStore, MemoryStore,
    RelayFolder, SyncEngine, SyncFolder,
};
use ardia_sync_merge::clocks::{ClockSource, Clocks};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

pub(crate) const PROFILE: &str = "p:personalaaaaaaaaaaaaaaaa";
static PHONES: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct World {
    pub(crate) host: Host,
    pub(crate) entropy: Vec<u8>,
    pub(crate) keys: SyncKeys,
    pub(crate) mac: Arc<RelayFolder>,
    pub(crate) time: Arc<AtomicI64>,
}

pub(crate) fn tag(n: usize) -> String {
    let letters = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut left = n;
    let mut id = String::from("m");
    for _ in 0..25 {
        id.push(char::from(letters[left % 32]));
        left /= 32;
    }
    id
}

pub(crate) fn clocks(time: &Arc<AtomicI64>) -> ClockSource {
    let time = Arc::clone(time);
    Arc::new(move || {
        let passed = time.load(Ordering::SeqCst);
        Clocks {
            wall: START + passed,
            passed,
        }
    })
}

fn folder(
    host: &Host,
    keys: &SyncKeys,
    wire: &Arc<Loopback>,
    time: &Arc<AtomicI64>,
) -> Arc<RelayFolder> {
    let wire = Arc::clone(wire) as Arc<dyn ardia_mobile_sync::relay::RelayWire>;
    Arc::new(RelayFolder::timed(&host.address, keys, wire, clocks(time)).unwrap())
}

impl World {
    fn new(seed: u8) -> World {
        let entropy = entropy(seed);
        let keys = SyncKeys::from_entropy(&entropy).unwrap();
        let host = Host::for_keys(&keys);
        let time = Arc::new(AtomicI64::new(1_000_000));
        let mac = folder(&host, &keys, &Arc::default(), &time);
        World {
            host,
            entropy,
            keys,
            mac,
            time,
        }
    }

    pub(crate) fn with_a_mac(seed: u8) -> World {
        let world = World::new(seed);
        world.mac.create_directory(world.keys.chain_tag()).unwrap();
        world.mac_writes(
            "app",
            1,
            &json!([
                { "k": format!("dev:{MAC}"), "h": "0muorpc00.0000.macaaaaaaaaaaaaaaaaaaaaaaa", "v": { "n": "MacBook", "k": "mac", "f": ["send"] } },
                { "k": "prof:personalaaaaaaaaaaaaaaaa", "h": "0muorpc00.0001.macaaaaaaaaaaaaaaaaaaaaaaa", "v": { "n": "Personal", "d": true } },
            ]),
        );
        world.mac_visits(1, "https://mac.example/");
        world
    }

    fn path(&self, scope: &str, id: &str) -> String {
        let (chain, scope) = (self.keys.chain_tag(), self.keys.scope_tag(scope));
        format!("{chain}/{scope}/{id}.nns")
    }

    fn mac_writes(&self, scope: &str, seq: usize, ops: &Value) -> String {
        let payload =
            json!({ "v": 1, "kind": "log", "device": MAC, "seq": seq, "at": START, "ops": ops })
                .to_string();
        let id = tag(seq + if scope == "app" { 0 } else { 10_000 });
        let sealed = self
            .keys
            .seal(payload.as_bytes(), &self.keys.scope_tag(scope), &id)
            .unwrap();
        self.mac.write(&self.path(scope, &id), &sealed).unwrap();
        id
    }

    pub(crate) fn mac_visits(&self, seq: usize, url: &str) -> String {
        let h = format!("0muorpc00.{seq:04x}.macaaaaaaaaaaaaaaaaaaaaaaa");
        let visit = json!([{ "k": format!("h:{url}"), "h": h, "v": { "t": "Mac", "n": 1, "vt": [START - 60_000] } }]);
        self.mac_writes(PROFILE, seq, &visit)
    }

    pub(crate) fn later(&self, ms: i64) {
        self.time.fetch_add(ms, Ordering::SeqCst);
    }

    fn phone(&self) -> Phone {
        let wire = Arc::new(Loopback::default());
        let store = Arc::new(MemoryStore::new());
        let device = tag(PHONES.fetch_add(1, Ordering::SeqCst)).replacen('m', "p", 1);
        SyncEngine::prepare_fresh(store.as_ref(), &device, &[]).unwrap();
        let folder = folder(&self.host, &self.keys, &wire, &self.time);
        let options = EngineOptions {
            clocks: clocks(&self.time),
            file_ids: counter_ids('p'),
            ..EngineOptions::default()
        };
        let engine = SyncEngine::new(
            &device,
            &self.entropy,
            Arc::clone(&folder) as Arc<dyn SyncFolder>,
            "ardia-relay:test",
            Arc::clone(&store) as Arc<dyn LocalStore>,
            options,
        )
        .unwrap();
        Phone {
            engine,
            folder,
            wire,
        }
    }

    fn batches_of_phones(&self) -> BTreeMap<(&str, Option<u64>), Value> {
        self.later(3_000);
        let mut batches = BTreeMap::new();
        for name in ["app", PROFILE] {
            let tag = self.keys.scope_tag(name);
            let directory = format!("{}/{tag}", self.keys.chain_tag());
            for entry in self.mac.list(&directory).unwrap() {
                let path = format!("{directory}/{}", entry.name);
                let sealed = self.mac.read(&path, u64::MAX).unwrap();
                let id = entry.name.trim_end_matches(".nns");
                let file: Value =
                    serde_json::from_slice(&self.keys.open(&sealed, &tag, id).unwrap()).unwrap();
                if file["device"] != MAC {
                    let known = batches.insert((name, file["seq"].as_u64()), file["ops"].clone());
                    assert!(known.is_none_or(|ops| ops == file["ops"]));
                }
            }
        }
        batches
    }

    pub(crate) fn sent_by_phone(&self) -> Vec<String> {
        let batches = self.batches_of_phones();
        let ops = batches.values().flat_map(|ops| ops.as_array().unwrap());
        let mut kinds: Vec<_> = ops
            .filter_map(|op| op["k"].as_str()?.split(':').next())
            .map(str::to_owned)
            .collect();
        kinds.sort();
        kinds
    }

    fn present(&self) -> usize {
        self.later(3_000);
        ["app", PROFILE]
            .iter()
            .map(|scope| {
                let scope = self.keys.scope_tag(scope);
                self.mac
                    .list(&format!("{}/{scope}", self.keys.chain_tag()))
                    .unwrap()
                    .len()
            })
            .sum()
    }
}

struct Phone {
    engine: SyncEngine,
    folder: Arc<RelayFolder>,
    wire: Arc<Loopback>,
}

impl Phone {
    fn cycle(&mut self) -> CycleOutcome {
        self.engine
            .cycle(&browsing("Phone"), false, None)
            .expect("a cycle over a relay never fails outright")
    }

    fn history(&mut self) -> Vec<String> {
        self.engine.forget_view();
        let view = self.cycle().snapshot.unwrap().view;
        let mut urls: Vec<_> = view
            .profiles
            .iter()
            .flat_map(|profile| profile.history.iter().map(|visit| visit.url.clone()))
            .collect();
        urls.sort();
        urls
    }
}

#[test]
fn a_phone_and_a_computer_share_everything_through_a_relay() {
    let world = World::with_a_mac(1);
    let mut phone = world.phone();
    let before = world.present();
    let first = phone.cycle();
    assert_eq!(first.status, ChainStatus::Ok);
    assert!(first.chain_seen && first.published > 0);
    assert_eq!(
        phone.history(),
        ["https://example.com/a", "https://mac.example/"]
    );
    assert!(world.present() > before);
    assert_eq!(phone.folder.problem(), None);

    world.mac_visits(2, "https://later.example/");
    world.later(3_000);
    phone.wire.asked();
    assert_eq!(phone.history().len(), 3);
    world.later(3_000);
    phone.wire.asked();
    phone.cycle();
    assert_eq!(phone.wire.asked(), ["changes"], "a quiet check asks once");
}

#[test]
fn a_change_made_right_after_a_check_is_seen_by_the_next_one() {
    let world = World::with_a_mac(9);
    let mut phone = world.phone();
    assert_eq!(phone.history().len(), 2);
    world.mac_visits(2, "https://later.example/");
    phone.wire.asked();
    assert_eq!(phone.history().len(), 3);
    let asked = phone.wire.asked();
    let looks = asked.iter().filter(|kind| *kind == "changes").count();
    assert_eq!(looks, 1, "{asked:?}");
}

#[test]
fn many_files_are_read_with_few_questions() {
    let world = World::with_a_mac(2);
    for seq in 2..620 {
        world.mac_visits(seq, &format!("https://{seq}.example/"));
    }
    let mut phone = world.phone();
    assert_eq!(phone.cycle().status, ChainStatus::Ok);
    let asked = phone.wire.asked();
    let reads = asked.iter().filter(|kind| *kind == "read").count();
    assert!(reads <= 4, "{asked:?}");
    assert_eq!(phone.history().len(), 620);
}

#[test]
fn a_relay_that_answers_tells_an_empty_place_from_one_that_cannot_be_reached() {
    let world = World::new(3);
    let mut phone = world.phone();
    assert_eq!(phone.folder.holds_the_chain(), Ok(false));
    assert_eq!(phone.cycle().status, ChainStatus::Missing);
    assert_eq!(
        SyncEngine::check(&world.entropy, phone.folder.as_ref()),
        FolderCheck::NoSyncData
    );
    phone.wire.break_from(0, usize::MAX / 2, Fault::Unreachable);
    world.later(3_000);
    assert_eq!(phone.cycle().status, ChainStatus::Unavailable);
    assert_eq!(phone.folder.problem(), Some(Problem::Unavailable));
    assert_eq!(
        SyncEngine::check(&world.entropy, phone.folder.as_ref()),
        FolderCheck::Unavailable
    );

    let other = SyncKeys::from_entropy(&entropy(4)).unwrap();
    let stranger = folder(&world.host, &other, &Arc::default(), &world.time);
    assert_eq!(stranger.holds_the_chain(), Err(Problem::Denied));
}

#[test]
fn whatever_breaks_at_whichever_request_everything_still_arrives_on_both_sides() {
    let sound = World::with_a_mac(5);
    sound.mac_visits(2, "https://second.example/");
    let mut phone = sound.phone();
    phone.cycle();
    let steps = phone.wire.asked().len();
    let expected = phone.history();
    let sent = sound.sent_by_phone();
    assert!(steps > 5 && sent.len() > 2, "{steps} requests, {sent:?}");
    let faults = [
        Fault::Unreachable,
        Fault::LostReply,
        Fault::Stopped,
        Fault::Cut,
        Fault::Answer(500, "failed"),
        Fault::Answer(302, ""),
        Fault::Answer(200, "<html>Sign in to this network</html>"),
        Fault::Answer(429, r#"{"error":"busy"}"#),
        Fault::Answer(429, r#"{"error":"day-limit"}"#),
        Fault::Answer(507, r#"{"error":"full"}"#),
    ];
    let runs: Vec<_> = (0..steps)
        .flat_map(|at| faults.map(|fault| (at, fault)))
        .flat_map(|(at, fault)| [1, 2, usize::MAX / 2].map(|count| (at, count, fault)))
        .collect();
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(6);
    let (runs, expected, sent) = (&runs, &expected, &sent);
    std::thread::scope(|scope| {
        for worker in 0..workers {
            scope.spawn(move || {
                for (at, count, fault) in runs.iter().skip(worker).step_by(workers).copied() {
                    let world = World::with_a_mac(5);
                    world.mac_visits(2, "https://second.example/");
                    let mut phone = world.phone();
                    phone.wire.break_from(at, count, fault);
                    let broken = phone.engine.cycle(&browsing("Phone"), false, None);
                    if let Ok(outcome) = &broken {
                        assert_ne!(
                            outcome.status,
                            ChainStatus::Missing,
                            "{at} {count} {fault:?} looked like an empty relay"
                        );
                    }
                    phone.wire.heal();
                    world.later(16 * 60_000);
                    for _ in 0..3 {
                        phone.cycle();
                        world.later(16 * 60_000);
                    }
                    let about = format!("{at} {count} {fault:?}");
                    assert_eq!(&phone.history(), expected, "{about}");
                    assert_eq!(&world.sent_by_phone(), sent, "{about}");
                }
            });
        }
    });
}

#[test]
fn a_file_is_never_called_damaged_because_the_relay_did_not_answer() {
    let world = World::with_a_mac(6);
    let phone = world.phone();
    let scope = format!(
        "{}/{}",
        world.keys.chain_tag(),
        world.keys.scope_tag(PROFILE)
    );
    let name = phone.folder.list(&scope).unwrap()[0].name.clone();
    let path = format!("{scope}/{name}");
    for fault in [
        Fault::Unreachable,
        Fault::Cut,
        Fault::Answer(401, r#"{"error":"denied"}"#),
        Fault::Answer(404, "nothing here"),
        Fault::Answer(507, r#"{"error":"full"}"#),
    ] {
        phone.wire.break_from(0, 9, fault);
        assert_eq!(
            phone.folder.read(&path, u64::MAX),
            Err(FolderError::TimedOut),
            "{fault:?}"
        );
        phone.wire.heal();
    }
    assert!(phone.folder.read(&path, u64::MAX).is_ok());
    assert_eq!(phone.folder.read(&path, 3), Err(FolderError::TooLarge));
}

#[test]
fn what_was_read_before_the_network_went_away_is_kept() {
    let world = World::with_a_mac(7);
    for seq in 2..620 {
        world.mac_visits(seq, &format!("https://{seq}.example/"));
    }
    let mut phone = world.phone();
    let mut asked = Vec::new();
    for at in 0..6 {
        phone.wire.asked();
        phone
            .wire
            .break_from(at, usize::MAX / 2, Fault::Unreachable);
        phone.cycle();
        asked.extend(phone.wire.asked());
        world.later(3_000);
    }
    phone.wire.heal();
    assert_eq!(phone.history().len(), 620);
    assert!(asked.iter().any(|kind| kind == "read"));
}

#[test]
fn a_slow_first_sync_goes_on_where_it_left_off() {
    let world = World::with_a_mac(8);
    let scope = format!(
        "{}/{}",
        world.keys.chain_tag(),
        world.keys.scope_tag(PROFILE)
    );
    for seq in 2..620 {
        world.mac_visits(seq, &format!("https://{seq}.example/"));
    }
    world.later(3_000);
    let phone = world.phone();
    let names: Vec<_> = phone
        .folder
        .list(&scope)
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    let ids: Vec<_> = names
        .iter()
        .map(|name| name.trim_end_matches(".nns").to_owned())
        .collect();
    phone.folder.read_ahead(&scope, &ids);
    let read = |name: &String| phone.folder.read(&format!("{scope}/{name}"), u64::MAX);
    assert!(read(&names[0]).is_ok());
    world.later(25_000);
    assert!(read(&names[499]).is_ok(), "what arrived is still used");
    assert_eq!(read(&names[500]), Err(FolderError::NotYet));
    assert!(phone.folder.take_left_off());
    assert!(!phone.folder.take_left_off());
    phone.folder.read_ahead(&scope, &ids[500..]);
    assert!(read(&names[500]).is_ok());
}

#[test]
fn a_rebuilt_relay_is_read_again_from_the_start() {
    let first = World::with_a_mac(9);
    let mut phone = first.phone();
    phone.cycle();
    let mut second = World::with_a_mac(9);
    second.mac_visits(2, "https://rebuilt.example/");
    second.time = Arc::clone(&first.time);
    let moved = folder(&second.host, &second.keys, &phone.wire, &first.time);
    first.later(3_000);
    phone
        .engine
        .change_folder(moved, "ardia-relay:elsewhere")
        .unwrap();
    assert_eq!(phone.cycle().status, ChainStatus::Ok);
    assert!(
        phone
            .history()
            .contains(&"https://rebuilt.example/".to_owned())
    );
    assert!(second.present() > 3, "the phone sent what it had again");
}

#[test]
fn a_paused_relay_is_left_alone_until_the_pause_ends() {
    let world = World::with_a_mac(10);
    let mut phone = world.phone();
    phone
        .wire
        .break_from(0, 1, Fault::Answer(429, r#"{"error":"busy"}"#));
    assert_eq!(phone.cycle().status, ChainStatus::Unavailable);
    assert_eq!(phone.folder.problem(), Some(Problem::Busy));
    phone.wire.asked();
    world.later(20_000);
    assert_eq!(phone.cycle().status, ChainStatus::Unavailable);
    assert_eq!(phone.wire.asked().len(), 0);
    world.later(11_000);
    assert_eq!(phone.cycle().status, ChainStatus::Ok);
    assert_eq!(phone.folder.problem(), None);
}

#[test]
fn a_deleted_sync_is_reported_and_nothing_of_the_phone_is_lost() {
    let world = World::with_a_mac(11);
    let mut phone = world.phone();
    phone.cycle();
    let live = phone.folder.live().unwrap();
    assert!(live.url.contains("/v1/live/"));
    let gone = RelayRequest {
        method: RelayMethod::Put,
        url: format!(
            "http://{}/v1/chain/{}",
            world.host.address,
            world.keys.chain_tag()
        ),
        token: live.token,
        device: None,
        body: None,
        most_bytes: 1024,
        wait_ms: 1000,
    };
    assert_eq!(exchange(&gone).unwrap().status, 200);
    phone.wire.break_from(
        0,
        usize::MAX / 2,
        Fault::Answer(410, r#"{"error":"chain-deleted"}"#),
    );
    world.later(3_000);
    let outcome = phone.cycle();
    assert_eq!(outcome.status, ChainStatus::Missing);
    phone.wire.heal();
    world.later(3_000);
    assert_eq!(phone.history().len(), 2);
}

#[test]
fn only_paths_of_this_chain_reach_the_relay() {
    let world = World::with_a_mac(12);
    let phone = world.phone();
    let chain = world.keys.chain_tag();
    for path in [
        "elsewhere",
        "elsewhere/app/x.nns",
        &format!("{chain}/app/../x.nns"),
        &format!("{chain}/app/notes.txt"),
        &format!("{chain}/a/b/c.nns"),
    ] {
        assert!(matches!(
            phone.folder.write(path, b"x"),
            Err(FolderError::Io(_))
        ));
        assert!(matches!(
            phone.folder.read(path, 10),
            Err(FolderError::Io(_))
        ));
    }
    assert_eq!(phone.wire.asked().len(), 0);
    let whole = vec![0; 4_000_001];
    assert_eq!(
        phone.folder.write(&world.path("app", &tag(77)), &whole),
        Err(FolderError::TooLarge)
    );
}
