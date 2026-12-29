#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::common::START;
use crate::common::fuse::Fuse;
use crate::engine::{browsing, mac_world, options};
use ardia_mobile_sync::companion::{AnsweredPage, LocalTime, PageToSchedule, ScheduledPage};
use ardia_mobile_sync::{LocalBrowsing, MemoryFolder, MemoryStore, SyncEngine, SyncError};
use ardia_sync_protocol::schedule::{DAY, WallTime};
use std::sync::Arc;

const PROFILE: &str = "personalaaaaaaaaaaaaaaaa";
const PHONE: &str = "schedaaaaaaaaaaaaaaaaaaaaa";
const OTHER: &str = "schedbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "sched:one";
const HOUR: i64 = 3_600_000;

struct World {
    folder: Arc<MemoryFolder>,
    entropy: Vec<u8>,
    seed: u8,
}

struct Phone {
    engine: SyncEngine,
    at: i64,
}

fn at(ms: i64) -> LocalTime {
    LocalTime {
        ms,
        utc_offset_seconds: 0,
    }
}

fn wall(ms: i64) -> String {
    WallTime::at(ms, 0).to_string()
}

fn able() -> LocalBrowsing {
    LocalBrowsing {
        can: ardia_mobile_sync::companion::Abilities {
            opens_schedules: true,
            ..Default::default()
        },
        ..browsing("iPhone")
    }
}

fn page(is_new: bool, opens: i64) -> PageToSchedule {
    PageToSchedule {
        key: if is_new { "one" } else { KEY }.into(),
        is_new,
        profile_sync_id: PROFILE.into(),
        url: "https://example.com/morning".into(),
        title: "Morning".into(),
        opens: wall(opens),
        to: None,
    }
}

impl World {
    fn new(seed: u8) -> World {
        let (folder, entropy) = mac_world(seed);
        World {
            folder,
            entropy,
            seed,
        }
    }

    fn id(&self, device: &str) -> String {
        let tag = char::from(self.seed % 26 + b'a');
        format!("{}{tag}", &device[..25])
    }

    fn phone(&self, device: &str, store: &Arc<MemoryStore>, now: i64) -> Phone {
        self.phone_on(device, &Fuse::new(store, &self.folder, i64::MAX), now)
    }

    fn phone_on(&self, device: &str, fuse: &Arc<Fuse>, now: i64) -> Phone {
        let prefix = char::from(u8::try_from(now.rem_euclid(26)).unwrap() + b'a');
        let engine = SyncEngine::new(
            &self.id(device),
            &self.entropy,
            Arc::clone(fuse) as _,
            "file:///sync/",
            Arc::clone(fuse) as _,
            ardia_mobile_sync::EngineOptions {
                file_ids: ardia_mobile_sync::EngineOptions::default().file_ids,
                ..options(now, prefix)
            },
        )
        .unwrap();
        Phone { engine, at: now }
    }

    fn joined(&self, device: &str, now: i64) -> (Arc<MemoryStore>, Phone) {
        let store = Arc::new(MemoryStore::new());
        SyncEngine::prepare_fresh(store.as_ref(), &self.id(device), &[]).unwrap();
        let mut phone = self.phone(device, &store, now);
        phone.cycle().unwrap();
        (store, phone)
    }
}

impl Phone {
    fn cycle(&mut self) -> Result<(), SyncError> {
        self.engine.cycle(&able(), false, None).map(|_| ())
    }

    fn listed(&mut self, now: i64) -> Vec<ScheduledPage> {
        self.engine.scheduled(at(now)).unwrap()
    }

    fn opens(&mut self) -> Vec<String> {
        let now = self.at;
        self.listed(now).into_iter().map(|p| p.opens).collect()
    }

    fn answer(&mut self, page: &ScheduledPage, now: i64) {
        let answer = AnsweredPage {
            key: page.key.clone(),
            opens: page.opens.clone(),
        };
        self.engine.answer_schedules(&[answer], at(now)).unwrap();
    }
}

#[test]
fn a_page_scheduled_here_is_edited_and_canceled_everywhere() {
    let world = World::new(41);
    let (_a, mut phone) = world.joined(PHONE, START);
    let (_b, mut other) = world.joined(OTHER, START);
    phone.engine.schedule(&page(true, START + HOUR)).unwrap();
    assert_eq!(
        phone.opens(),
        [wall(START + HOUR)],
        "listed before it is told"
    );
    phone.cycle().unwrap();
    other.cycle().unwrap();
    assert_eq!(other.opens(), [wall(START + HOUR)]);
    other
        .engine
        .schedule(&page(false, START + 2 * HOUR))
        .unwrap();
    other.cycle().unwrap();
    phone.cycle().unwrap();
    assert_eq!(phone.opens(), [wall(START + 2 * HOUR)]);
    phone.engine.cancel_schedule(KEY, PROFILE).unwrap();
    assert_eq!(phone.opens(), Vec::<String>::new());
    phone.cycle().unwrap();
    other.cycle().unwrap();
    assert_eq!(other.opens(), Vec::<String>::new());
    for refused in [
        other.engine.cancel_schedule(KEY, PROFILE),
        other.engine.schedule(&page(false, START + HOUR)),
        other.engine.schedule(&PageToSchedule {
            to: Some(Vec::new()),
            ..page(true, START + HOUR)
        }),
        other.engine.schedule(&PageToSchedule {
            url: "file:///etc/hosts".into(),
            ..page(true, START + HOUR)
        }),
        other.engine.schedule(&PageToSchedule {
            profile_sync_id: "nobody".into(),
            ..page(true, START + HOUR)
        }),
        other.engine.schedule(&PageToSchedule {
            opens: "tomorrow".into(),
            ..page(true, START + HOUR)
        }),
    ] {
        assert_eq!(refused, Err(SyncError::Refused));
    }
}

#[test]
fn a_phone_that_says_nothing_of_schedules_publishes_only_what_it_did_before() {
    let world = World::new(42);
    let (_a, mut phone) = world.joined(PHONE, START);
    let store = Arc::new(MemoryStore::new());
    SyncEngine::prepare_fresh(store.as_ref(), &world.id(OTHER), &[]).unwrap();
    let mut plain = world.phone(OTHER, &store, START);
    phone.cycle().unwrap();
    let outcome = plain.engine.cycle(&browsing("Old"), false, None).unwrap();
    let devices = outcome.snapshot.unwrap().view.devices;
    let can = |id: &str| {
        let device = devices.iter().find(|d| d.id == id).unwrap();
        (device.can_receive_tabs, device.can.opens_schedules)
    };
    assert_eq!(
        (can(&world.id(PHONE)), can(&world.id(OTHER))),
        ((true, true), (true, false))
    );
}

#[test]
fn nothing_agreed_to_is_lost_when_the_phone_stops_at_any_write() {
    let steps: [(&str, Option<Vec<i64>>); 6] = [
        ("schedule", Some(vec![1])),
        ("cycle", None),
        ("edit", Some(vec![2])),
        ("cycle", None),
        ("cancel", Some(vec![])),
        ("cycle", None),
    ];
    let mut writes = 0;
    loop {
        let world = World::new(43);
        let (store, phone) = world.joined(PHONE, START);
        drop(phone);
        let fuse = Fuse::new(&store, &world.folder, writes);
        let mut phone = world.phone_on(PHONE, &fuse, START);
        let (mut sure, mut maybe): (Vec<i64>, Vec<i64>) = (vec![], vec![]);
        for (step, hours) in &steps {
            let result = match *step {
                "schedule" => phone.engine.schedule(&page(true, START + HOUR)),
                "edit" => phone.engine.schedule(&page(false, START + 2 * HOUR)),
                "cancel" => phone.engine.cancel_schedule(KEY, PROFILE),
                _ => phone.cycle(),
            };
            if let Some(hours) = hours {
                maybe.clone_from(hours);
                if result.is_ok() {
                    sure.clone_from(hours);
                }
            }
            if fuse.is_blown() {
                break;
            }
        }
        let is_over = !fuse.is_blown();
        drop(phone);
        let mut phone = world.phone(PHONE, &store, START + 1);
        let expected = |hours: &[i64]| -> Vec<String> {
            hours.iter().map(|h| wall(START + h * HOUR)).collect()
        };
        let found = phone.opens();
        assert!(
            found == expected(&sure) || found == expected(&maybe),
            "stopped after {writes} writes: {found:?} for {sure:?} or {maybe:?}"
        );
        phone.cycle().unwrap();
        phone.cycle().unwrap();
        let (_b, mut other) = world.joined(OTHER, START + 2);
        assert_eq!(other.opens(), found, "stopped after {writes} writes");
        assert_eq!(phone.opens(), found, "stopped after {writes} writes");
        if is_over {
            break;
        }
        writes += 1;
    }
    assert!(writes > 8, "{writes} writes is too few to be the whole run");
}

#[test]
fn a_page_is_due_once_for_each_time_it_is_set_to_and_only_for_a_day() {
    const EVENTS: usize = 7;
    let opens = START + 2 * HOUR;
    for round in 0..EVENTS.pow(4) {
        let world = World::new(44);
        let (store, mut phone) = world.joined(PHONE, START);
        phone.engine.schedule(&page(true, opens)).unwrap();
        let (mut now, mut set) = (START, Some(opens));
        let mut answered: Option<i64> = None;
        let (mut code, mut told) = (round, String::new());
        for _ in 0..4 {
            let event = code % EVENTS;
            code /= EVENTS;
            match event {
                0 => now += 2 * HOUR,
                1 => now += 23 * HOUR,
                2 => {
                    for page in phone.listed(now).iter().filter(|page| page.is_due) {
                        phone.answer(page, now);
                        answered = answered.max(set);
                    }
                }
                3 if set.is_some() => {
                    phone.engine.schedule(&page(false, now + HOUR)).unwrap();
                    set = Some(now + HOUR);
                }
                4 if set.is_some() => {
                    phone.engine.schedule(&page(false, opens)).unwrap();
                    set = Some(opens);
                }
                5 if set.is_some() => {
                    phone.engine.cancel_schedule(KEY, PROFILE).unwrap();
                    set = None;
                }
                6 => {
                    drop(phone);
                    phone = world.phone(PHONE, &store, START);
                    phone.cycle().unwrap();
                }
                _ => {}
            }
            told += &event.to_string();
            told.push(' ');
            let is_waiting = set.is_some_and(|set| answered.is_none_or(|told| told < set));
            let late = set.map_or(0, |set| now - set);
            let listed = phone.listed(now);
            let due = listed.iter().filter(|page| page.is_due).count();
            if is_waiting && late >= DAY * 60_000 {
                answered = answered.max(set);
            }
            assert_eq!(
                (due, listed.len()),
                (
                    usize::from(is_waiting && (0..DAY * 60_000).contains(&late)),
                    usize::from(is_waiting && late < DAY * 60_000)
                ),
                "after {told}"
            );
        }
    }
}

#[test]
fn a_page_older_than_the_phones_sync_or_for_another_device_never_opens_here() {
    let world = World::new(45);
    let (_a, mut phone) = world.joined(PHONE, START);
    phone.engine.schedule(&page(true, START + HOUR)).unwrap();
    phone.cycle().unwrap();
    let (_b, mut late) = world.joined(OTHER, START + 2 * HOUR);
    assert_eq!(late.listed(START + 2 * HOUR), Vec::new());
    assert!(phone.listed(START + 2 * HOUR)[0].is_due);
    let elsewhere = PageToSchedule {
        to: Some(vec![world.id(OTHER)]),
        ..page(false, START + 5 * HOUR)
    };
    phone.engine.schedule(&elsewhere).unwrap();
    let listed = phone.listed(START + 3 * HOUR);
    assert!(!listed[0].is_for_here && !listed[0].is_due);
    assert_eq!(phone.listed(START + 6 * HOUR), Vec::new());
}
