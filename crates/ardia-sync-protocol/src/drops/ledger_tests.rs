use std::collections::{BTreeMap, HashSet, VecDeque};

use serde_json::{Map, Value, json};

use super::ledger::{Card, Ledger, Records, Sending, Texts, Unread, Unsent, new_key};
use super::{DropFile, DropProblem, KEPT_MS};

const START: i64 = 1_800_000_000_000;
const TASKS: usize = 8;
const DAY_MS: i64 = 86_400_000;
const BLOB: &str = "abcdefghijklmnopqrstuvwxyz";
const NAMES: [&str; 3] = ["sender", "first", "second"];
const KEYS: [&str; 2] = [
    "drop:00000000-0000-4000-8000-00000000000a",
    "drop:00000000-0000-4000-8000-00000000000b",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Text,
    File,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Device {
    ledger: Ledger,
    records: BTreeMap<String, Value>,
    outbox: BTreeMap<String, Value>,
    took: usize,
    failed: Vec<DropProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct World {
    chain: BTreeMap<String, Value>,
    blob: bool,
    is_late: bool,
    devices: [Device; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Upload,
    Cancel,
    Expire,
    Settle(usize),
    Publish(usize),
    Pull(usize, usize),
    PullUnheard(usize, usize),
    Carry(usize),
    Delete(usize),
}

struct View<'a>(&'a Device);

impl Records for View<'_> {
    fn known(&self, key: &str) -> bool {
        self.0.records.contains_key(key)
    }

    fn queued(&self, key: &str) -> bool {
        self.0.outbox.contains_key(key)
    }

    fn base(&self, key: &str) -> Option<Value> {
        let value = self.0.outbox.get(key).or(self.0.records.get(key))?;
        (!value.is_null()).then(|| value.clone())
    }

    fn remote(&self, key: &str) -> Option<Value> {
        self.0.records.get(key).cloned()
    }

    fn base_keys(&self) -> Vec<String> {
        let keys = KEYS.iter().map(|key| (*key).to_owned());
        keys.filter(|key| self.base(key).is_some()).collect()
    }
}

struct Notes;

impl Texts for Notes {
    fn text(&self, _: &str) -> Result<String, Unread> {
        Ok("Bring milk".into())
    }

    fn keep(&self, _: &str, _: &str) -> bool {
        true
    }
}

fn file() -> Card {
    Card(DropFile {
        name: "Plan.pdf".into(),
        size: 9,
        sha256: "0".repeat(64),
        blob: BLOB.into(),
    })
}

fn receivers() -> Vec<String> {
    vec![NAMES[1].into(), NAMES[2].into()]
}

impl World {
    fn new(kind: Kind) -> Self {
        let mut world = Self {
            chain: BTreeMap::new(),
            blob: false,
            is_late: false,
            devices: Default::default(),
        };
        let ledger = &mut world.devices[0].ledger;
        match kind {
            Kind::File => {
                world.blob = true;
                let job = Sending {
                    file: file(),
                    to: receivers(),
                    at: START,
                    on: "relay".into(),
                    problem: None,
                };
                ledger.sending.insert(BLOB.into(), job);
            }
            Kind::Text => {
                ledger.queue_text("text", &receivers(), START);
                let sent: Vec<_> = ledger.outgoing.drain(..).map(|(_, out)| out).collect();
                for (key, out) in KEYS.iter().zip(sent) {
                    ledger.outgoing.insert((*key).to_owned(), out);
                }
            }
        }
        world
    }

    fn now(&self) -> i64 {
        START + if self.is_late { KEPT_MS + 1 } else { 1 }
    }

    fn acts(&self) -> Vec<Act> {
        let mut acts = Vec::new();
        if !self.devices[0].ledger.sending.is_empty() {
            acts.extend([Act::Upload, Act::Cancel]);
        }
        if !self.is_late {
            acts.push(Act::Expire);
        }
        for (at, device) in self.devices.iter().enumerate() {
            acts.push(Act::Settle(at));
            if !device.outbox.is_empty() {
                acts.push(Act::Publish(at));
            }
            for (n, key) in KEYS.iter().enumerate() {
                if self.chain.get(*key) != device.records.get(*key) {
                    acts.extend([Act::Pull(at, n), Act::PullUnheard(at, n)]);
                }
            }
            if !device.ledger.taking.is_empty() {
                acts.push(Act::Carry(at));
            }
            if !device.ledger.unneeded_blobs().is_empty() {
                acts.push(Act::Delete(at));
            }
        }
        acts
    }

    fn has_finished(&self, key: &str) -> bool {
        let at = KEYS.iter().position(|known| *known == key).unwrap() + 1;
        self.devices[at].took + self.devices[at].failed.len() > 0
    }

    fn act(&mut self, act: Act) {
        let now = self.now();
        match act {
            Act::Upload => {
                let mut keys = KEYS.iter().map(|key| (*key).to_owned());
                let sent = self.devices[0]
                    .ledger
                    .sent(BLOB, &mut || keys.next().unwrap());
                assert!(sent);
            }
            Act::Cancel => assert!(self.devices[0].ledger.forget(BLOB)),
            Act::Expire => {
                self.is_late = true;
                self.blob = false;
            }
            Act::Settle(at) => self.settle(at, now),
            Act::Publish(at) => {
                let outbox = std::mem::take(&mut self.devices[at].outbox);
                for (key, value) in outbox {
                    let is_deleted = self.chain.get(&key).is_some_and(Value::is_null);
                    let value = if is_deleted { Value::Null } else { value };
                    self.devices[at].records.insert(key.clone(), value.clone());
                    self.devices[at].ledger.outgoing.shift_remove(&key);
                    self.chain.insert(key, value);
                }
            }
            Act::PullUnheard(at, n) => {
                let value = self.chain[KEYS[n]].clone();
                self.devices[at].records.insert(KEYS[n].into(), value);
            }
            Act::Pull(at, n) => {
                self.act(Act::PullUnheard(at, n));
                let device = &mut self.devices[at];
                let news = [(KEYS[n], &device.records[KEYS[n]])];
                let news = news.into_iter();
                let settled = device.ledger.hear(NAMES[at], now, news, &Notes);
                device.took += settled.arrived.len();
            }
            Act::Carry(at) => self.carry(at, now),
            Act::Delete(at) => {
                let ledger = &mut self.devices[at].ledger;
                let blob = ledger.blobs.shift_remove(BLOB).unwrap();
                let is_safe = self.is_late || blob.keys.iter().all(|key| self.has_finished(key));
                assert!(is_safe, "a file was deleted before every device had it");
                self.blob = false;
            }
        }
    }

    fn settle(&mut self, at: usize, now: i64) {
        let mut ledger = self.devices[at].ledger.clone();
        let view = View(&self.devices[at]);
        let settled = ledger.settle(NAMES[at], now, &view, &Notes);
        let mut changes: Vec<(String, Value)> = Vec::new();
        for (key, value) in &settled.values {
            if view.base(key).as_ref() != Some(value) {
                changes.push((key.clone(), value.clone()));
            }
        }
        for key in view.base_keys() {
            if !settled.values.contains_key(&key) && !settled.ignored.contains(&key) {
                changes.push((key, Value::Null));
            }
        }
        let device = &mut self.devices[at];
        device.outbox.extend(changes);
        device.took += settled.arrived.len();
        device.ledger = ledger;
        let mut doc = Map::<String, Value>::new();
        device.ledger.store(&mut doc, "p:one");
        assert_eq!(Ledger::of(&doc, "p:one"), device.ledger);
    }

    fn carry(&mut self, at: usize, now: i64) {
        let device = &mut self.devices[at];
        let key = device.ledger.taking.keys().next().unwrap().clone();
        let end = match (self.is_late, self.blob) {
            (true, _) => Err(DropProblem::Expired),
            (false, true) => Ok("/Downloads/Plan.pdf"),
            (false, false) => Err(DropProblem::Lost),
        };
        assert!(device.ledger.took(&key, end, now).is_some());
        match end {
            Ok(_) => device.took += 1,
            Err(problem) => device.failed.push(problem),
        }
    }

    fn check(&self) {
        assert_eq!(self.devices[0].took, 0, "a device received its own file");
        for device in &self.devices {
            assert!(device.took + device.failed.len() <= 1, "taken twice");
            let is_lost = device.failed.contains(&DropProblem::Lost);
            assert!(!is_lost, "deleted before it was taken");
        }
    }

    fn finish(mut self, was_canceled: bool, kind: Kind) {
        for _ in 0..12 {
            for act in self.acts() {
                if !matches!(act, Act::Expire | Act::Cancel | Act::PullUnheard(..))
                    && self.acts().contains(&act)
                {
                    self.act(act);
                    self.check();
                }
            }
        }
        if self.is_late {
            (0..3).for_each(|at| self.settle(at, START + KEPT_MS + 2 * DAY_MS));
        }
        assert!(self.chain.values().all(Value::is_null), "{:?}", self.chain);
        if kind == Kind::File {
            assert!(!self.blob, "the file stays on the relay");
        }
        for device in &self.devices {
            let ledger = &device.ledger;
            assert!(ledger.outgoing.is_empty() && ledger.sending.is_empty());
            assert!(ledger.taking.is_empty(), "{ledger:?}");
            assert!(ledger.blobs.is_empty(), "{ledger:?}");
            assert!(ledger.received.is_empty() && device.outbox.is_empty());
        }
        if !was_canceled && !self.is_late {
            assert_eq!([self.devices[1].took, self.devices[2].took], [1, 1]);
        }
    }
}

fn explore(kind: Kind) -> usize {
    let first = World::new(kind);
    let mut seen = HashSet::from([format!("{first:?}")]);
    let mut waiting = VecDeque::from([(first, false)]);
    let mut worlds = Vec::new();
    while let Some((world, was_canceled)) = waiting.pop_front() {
        for act in world.acts() {
            let mut next = world.clone();
            next.act(act);
            next.check();
            if seen.insert(format!("{next:?}")) {
                waiting.push_back((next, was_canceled || act == Act::Cancel));
            }
        }
        worlds.push((world, was_canceled));
    }
    std::thread::scope(|threads| {
        for some in worlds.chunks(worlds.len().div_ceil(TASKS)) {
            threads.spawn(move || {
                let ends = some.iter().cloned();
                ends.for_each(|(world, was_canceled)| world.finish(was_canceled, kind));
            });
        }
    });
    seen.len()
}

#[test]
fn a_file_reaches_both_devices_once_and_is_deleted_only_then_in_every_order() {
    let states = explore(Kind::File);
    assert!(states > 1_000, "{states} states");
}

#[test]
fn a_text_reaches_both_devices_once_in_every_order() {
    let states = explore(Kind::Text);
    assert!(states > 300, "{states} states");
}

#[test]
fn a_record_that_is_not_understood_is_left_alone() {
    let mut device = Device::default();
    let odd = json!({ "to": NAMES[1], "from": NAMES[0], "at": START, "v2": true });
    device.records.insert(KEYS[0].into(), odd);
    let settled = Ledger::default().settle(NAMES[1], START, &View(&device), &Notes);
    assert!(settled.values.is_empty() && settled.arrived.is_empty());
    assert!(settled.ignored.contains(KEYS[0]));
}

#[test]
fn a_text_that_cannot_be_kept_is_tried_again() {
    struct Full;
    impl Texts for Full {
        fn text(&self, _: &str) -> Result<String, Unread> {
            Err(Unread::NotNow)
        }
        fn keep(&self, _: &str, _: &str) -> bool {
            false
        }
    }
    let mut device = Device::default();
    let text = json!({ "to": NAMES[1], "from": NAMES[0], "at": START, "x": "Bring milk" });
    device.records.insert(KEYS[0].into(), text);
    let mut ledger = Ledger::default();
    let settled = ledger.settle(NAMES[1], START, &View(&device), &Full);
    assert!(settled.arrived.is_empty() && settled.ignored.contains(KEYS[0]));
    let settled = ledger.settle(NAMES[1], START, &View(&device), &Notes);
    assert_eq!(settled.arrived.len(), 1);
    assert!(
        settled.ignored.is_empty(),
        "the record goes once it is here"
    );
}

#[test]
fn what_can_never_be_sent_is_told_once_and_what_cannot_be_read_now_waits() {
    struct Kept(Result<String, Unread>);
    impl Texts for Kept {
        fn text(&self, _: &str) -> Result<String, Unread> {
            self.0.clone()
        }
        fn keep(&self, _: &str, _: &str) -> bool {
            true
        }
    }
    let late = START + KEPT_MS;
    let mut text = Ledger::default();
    text.queue_text("a-text", &receivers(), START);
    let mut sent = Ledger::default();
    let job = Sending {
        file: file(),
        to: receivers(),
        at: START,
        on: "relay".into(),
        problem: None,
    };
    sent.sending.insert(BLOB.into(), job);
    assert!(sent.sent(BLOB, &mut new_key));
    let here = || Ok("Bring milk".into());
    let told = |name: Option<&str>, problem| {
        let name = name.map(str::to_owned);
        vec![Unsent { name, problem }]
    };
    let nothing = Vec::new();
    for (ledger, read, now, values, left, unsent) in [
        (&text, here(), START, 2, 2, nothing.clone()),
        (&text, Err(Unread::NotNow), START, 0, 2, nothing.clone()),
        (
            &text,
            Err(Unread::Lost),
            START,
            0,
            0,
            told(None, DropProblem::TextLost),
        ),
        (
            &text,
            Err(Unread::NotNow),
            late,
            0,
            0,
            told(None, DropProblem::Waited),
        ),
        (&text, here(), late - 1, 2, 2, nothing.clone()),
        (&text, here(), late, 0, 0, told(None, DropProblem::Waited)),
        (&sent, here(), late - 1, 2, 2, nothing),
        (
            &sent,
            here(),
            late,
            0,
            0,
            told(Some("Plan.pdf"), DropProblem::Waited),
        ),
    ] {
        let mut ledger = ledger.clone();
        let device = Device::default();
        let settled = ledger.settle(NAMES[0], now, &View(&device), &Kept(read));
        assert_eq!(settled.values.len(), values);
        assert_eq!((ledger.outgoing.len(), settled.unsent), (left, unsent));
    }
}
