#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use super::engine::{browsing, mac_world, options};
use super::relay::tag;
use crate::common::START;
use crate::common::fuse::Fuse;
use ardia_mobile_sync::companion::{CommandAnswers, DeviceCommand, PagesToAsk};
use ardia_mobile_sync::{
    EngineOptions, LocalBrowsing, LocalTabRecord, MemoryFolder, MemoryStore, SyncEngine, SyncError,
};
use ardia_sync_protocol::commands::{PageAnswer, Stay, Verb, new_key};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::sync::Arc;

const PROFILE: &str = "personalaaaaaaaaaaaaaaaa";
const PAGE: &str = "https://page.example/";
const OTHER: &str = "https://other.example/";

#[derive(Default)]
struct Tabs {
    open: Mutex<Vec<String>>,
    answered: Mutex<BTreeMap<String, Vec<PageAnswer>>>,
}

impl CommandAnswers for Tabs {
    fn command_answer(&self, key: &str) -> Option<Vec<PageAnswer>> {
        self.answered.lock().get(key).cloned()
    }
}

impl Tabs {
    fn open(&self, url: &str) {
        self.open.lock().push(url.to_owned());
    }

    fn act(&self, one: &DeviceCommand) {
        let mut open = self.open.lock();
        let pages = one.asked.command.pages.iter();
        let answers = pages.map(|page| match open.iter().position(|url| url == page) {
            Some(at) => {
                open.remove(at);
                PageAnswer::default()
            }
            None => PageAnswer::stays(Stay::Gone),
        });
        let before = self
            .answered
            .lock()
            .insert(one.asked.key.clone(), answers.collect());
        assert_eq!(before, None, "carried out twice");
    }
}

struct Device {
    id: String,
    store: Arc<MemoryStore>,
    tabs: Arc<Tabs>,
}

struct Pair {
    folder: Arc<MemoryFolder>,
    entropy: Vec<u8>,
    devices: [Device; 2],
}

struct Phone {
    engine: SyncEngine,
    tabs: Arc<Tabs>,
    takes: bool,
    told: Vec<DeviceCommand>,
}

impl Phone {
    fn cycle(&mut self) -> Result<(), SyncError> {
        let tabs = self.tabs.open.lock().clone();
        let tabs = tabs.into_iter().map(|url| LocalTabRecord {
            url,
            title: "A page".into(),
            last_active_ms: START,
            profile_sync_id: Some(PROFILE.into()),
            used_at_ms: None,
        });
        let local = LocalBrowsing {
            tabs: Some(tabs.collect()),
            can: ardia_mobile_sync::companion::Abilities {
                takes_commands: self.takes,
                ..Default::default()
            },
            ..browsing("iPhone")
        };
        self.told
            .extend(self.engine.cycle(&local, false, None)?.told);
        Ok(())
    }

    fn act(&mut self) -> usize {
        let to_do = self.engine.commands_to_do().unwrap_or_default();
        for one in &to_do {
            self.tabs.act(one);
        }
        to_do.len()
    }

    fn ask(&mut self, to: &str, verb: Verb, pages: &[&str]) -> Result<(), SyncError> {
        self.engine.ask_device(&PagesToAsk {
            key: new_key(),
            profile_sync_id: PROFILE.into(),
            to: to.to_owned(),
            verb,
            pages: pages.iter().map(|page| (*page).to_owned()).collect(),
        })
    }
}

impl Pair {
    fn new(seed: u8, takes: bool) -> Pair {
        let (folder, entropy) = mac_world(seed);
        let devices = [0, 1].map(|n| {
            let id = tag(usize::from(seed) * 1000 + n);
            let store = Arc::new(MemoryStore::new());
            SyncEngine::prepare_fresh(store.as_ref(), &id, &[]).unwrap();
            Device {
                id,
                store,
                tabs: Arc::default(),
            }
        });
        let pair = Pair {
            folder,
            entropy,
            devices,
        };
        pair.devices[1].tabs.open(PAGE);
        for n in [0, 1, 0] {
            let mut phone = pair.phone(n, i64::MAX).0;
            phone.takes = takes;
            phone.cycle().unwrap();
        }
        pair
    }

    fn phone(&self, n: usize, writes: i64) -> (Phone, Arc<Fuse>) {
        self.phone_at(n, writes, START)
    }

    fn phone_at(&self, n: usize, writes: i64, at: i64) -> (Phone, Arc<Fuse>) {
        let device = &self.devices[n];
        let fuse = Fuse::new(&device.store, &self.folder, writes);
        let options = EngineOptions {
            answers: Some(Arc::clone(&device.tabs) as _),
            file_ids: EngineOptions::default().file_ids,
            ..options(at, ['p', 'q'][n])
        };
        let engine = SyncEngine::new(
            &device.id,
            &self.entropy,
            Arc::clone(&fuse) as _,
            "place",
            Arc::clone(&fuse) as _,
            options,
        )
        .unwrap();
        let phone = Phone {
            engine,
            tabs: Arc::clone(&device.tabs),
            takes: true,
            told: Vec::new(),
        };
        (phone, fuse)
    }
}

#[test]
fn a_tab_closes_once_and_the_asker_hears_wherever_either_phone_stops() {
    let mut steps = [0, 0];
    for stopped in [0, 1] {
        for writes in 0.. {
            let pair = Pair::new(70, true);
            let limit = |n: usize| if n == stopped { writes } else { i64::MAX };
            let to = &pair.devices[1].id;
            let (mut asker, fuse) = pair.phone(0, limit(0));
            let is_asked = asker.ask(to, Verb::Close, &[PAGE]).is_ok();
            let _ = asker.cycle();
            let mut is_blown = fuse.is_blown();
            assert!(is_asked || is_blown);
            drop(asker);
            let mut asker = pair.phone(0, i64::MAX).0;
            let asked_again = asker.ask(to, Verb::Close, &[PAGE]).is_ok();
            assert_ne!(is_asked, asked_again, "asked once in all");
            asker.cycle().unwrap();

            let (mut doer, fuse) = pair.phone(1, limit(1));
            let _ = doer.cycle();
            let mut acted = doer.act();
            let _ = doer.cycle();
            is_blown |= fuse.is_blown();
            drop(doer);
            let mut doer = pair.phone(1, i64::MAX).0;
            for _ in 0..3 {
                doer.cycle().unwrap();
                acted += doer.act();
                asker.cycle().unwrap();
            }
            assert_eq!(acted, 1, "phone {stopped} stopped at {writes}");
            assert_eq!(*pair.devices[1].tabs.open.lock(), Vec::<String>::new());
            let [told] = asker.told.as_slice() else {
                panic!("{:?}", asker.told);
            };
            let answer = told.asked.command.answer.as_deref();
            assert_eq!(answer, Some(&[PageAnswer::default()][..]));
            assert_eq!(doer.told, []);
            if !is_blown {
                break;
            }
            steps[stopped] += 1;
        }
    }
    assert!(steps[0] >= 3 && steps[1] >= 3, "{steps:?}");
}

#[test]
fn an_asker_whose_save_fails_while_the_answer_comes_hears_once() {
    let mut steps = 0;
    for writes in 0.. {
        let pair = Pair::new(71, true);
        let mut asker = pair.phone(0, i64::MAX).0;
        asker
            .ask(&pair.devices[1].id, Verb::Bring, &[PAGE])
            .unwrap();
        asker.cycle().unwrap();
        drop(asker);
        let mut doer = pair.phone(1, i64::MAX).0;
        doer.cycle().unwrap();
        assert_eq!(doer.act(), 1);
        doer.cycle().unwrap();
        let (mut asker, fuse) = pair.phone(0, writes);
        let is_heard = asker.cycle().is_ok();
        let is_blown = fuse.is_blown();
        assert!(is_heard || is_blown);
        fuse.mend();
        for _ in 0..2 {
            asker.cycle().unwrap();
            doer.cycle().unwrap();
        }
        assert_eq!(asker.told.len(), 1, "a save failed at {writes}");
        assert!(
            asker
                .ask(&pair.devices[1].id, Verb::Bring, &[OTHER])
                .is_ok()
        );
        if !is_blown {
            break;
        }
        steps += 1;
    }
    assert!(steps >= 2, "{steps}");
}

#[test]
fn a_phone_that_never_answers_is_given_up_and_never_acts_late() {
    let pair = Pair::new(72, true);
    let minutes = |n: i64| START + n * 60_000;
    let mut asker = pair.phone(0, i64::MAX).0;
    asker
        .ask(&pair.devices[1].id, Verb::Close, &[PAGE])
        .unwrap();
    asker.cycle().unwrap();
    drop(asker);
    let mut asker = pair.phone_at(0, i64::MAX, minutes(11)).0;
    asker.cycle().unwrap();
    assert!(asker.told.is_empty(), "the answer may still be on its way");
    drop(asker);
    let mut late = pair.phone_at(1, i64::MAX, minutes(11)).0;
    late.cycle().unwrap();
    assert_eq!(late.act(), 0);
    assert_eq!(pair.devices[1].tabs.open.lock().len(), 1);
    let mut asker = pair.phone_at(0, i64::MAX, minutes(13)).0;
    asker.cycle().unwrap();
    let [told] = asker.told.as_slice() else {
        panic!("{:?}", asker.told);
    };
    assert_eq!(told.asked.command.answer, None);
    asker.told.clear();
    asker.cycle().unwrap();
    assert_eq!(asker.told, []);
}

#[test]
fn only_a_listed_page_on_a_phone_that_takes_requests_can_be_asked_for() {
    let pair = Pair::new(73, true);
    let mut asker = pair.phone(0, i64::MAX).0;
    let there = pair.devices[1].id.clone();
    let me = pair.devices[0].id.clone();
    let listed = asker.engine.listed(PROFILE, &there).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].url, PAGE);
    assert_eq!(asker.engine.listed(PROFILE, &me).unwrap(), []);
    assert_eq!(asker.engine.listed("nowhere", &there).unwrap(), []);
    let refused = |result: Result<(), SyncError>| assert_eq!(result, Err(SyncError::Refused));
    refused(asker.ask(&there, Verb::Close, &[OTHER]));
    refused(asker.ask(&there, Verb::Close, &[]));
    refused(asker.ask(&there, Verb::Bring, &["file:///etc/hosts"]));
    refused(asker.ask(&me, Verb::Bring, &[PAGE]));
    refused(asker.ask("elsewhere", Verb::Bring, &[PAGE]));
    asker.ask(&there, Verb::Close, &[PAGE]).unwrap();
    refused(asker.ask(&there, Verb::Close, &[PAGE]));

    let pair = Pair::new(74, false);
    let mut asker = pair.phone(0, i64::MAX).0;
    let there = &pair.devices[1].id;
    assert_eq!(asker.engine.listed(PROFILE, there).unwrap(), []);
    refused(asker.ask(there, Verb::Bring, &[PAGE]));
}
