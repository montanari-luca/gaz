#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::{HashSet, VecDeque};

use serde_json::{Map, Value, json};

use super::ledger::{Settled, Waiting};
use super::{Command, PageAnswer, Verb};
use crate::drops::ledger::Records;

const START: i64 = 1_800_000_000_000;
const MINUTE: i64 = 60_000;
const TIMES: [i64; 5] = [
    START,
    START + 9 * MINUTE,
    START + 11 * MINUTE,
    START + 13 * MINUTE,
    START + 3 * 86_400_000,
];
const NAMES: [&str; 2] = ["asker", "doer"];
const KEY: &str = "cmd:00000000-0000-4000-8000-00000000000a";
const PAGE: &str = "https://page.example/";
const TASKS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tab {
    None,
    First,
    Reopened,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Session {
    tab: Tab,
    is_marked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Device {
    waiting: Waiting,
    record: Option<Value>,
    outbox: Option<Value>,
    live: Session,
    saved: Session,
    is_running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct World {
    chain: Option<Value>,
    time: usize,
    has_asked: bool,
    told: Option<bool>,
    devices: [Device; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Open,
    Ask,
    Later,
    Do,
    Reopen,
    Save(usize),
    Crash(usize),
    Launch(usize),
    Settle(usize),
    Look(usize),
    Publish(usize),
    Pull(usize),
    PullUnheard(usize),
}

struct View<'a>(&'a Device);

impl View<'_> {
    fn now_shown(&self) -> Option<&Value> {
        self.0.outbox.as_ref().or(self.0.record.as_ref())
    }
}

impl Records for View<'_> {
    fn known(&self, _: &str) -> bool {
        self.0.record.is_some()
    }

    fn queued(&self, _: &str) -> bool {
        self.0.outbox.is_some()
    }

    fn base(&self, _: &str) -> Option<Value> {
        self.now_shown().filter(|value| !value.is_null()).cloned()
    }

    fn remote(&self, _: &str) -> Option<Value> {
        self.0.record.clone()
    }

    fn base_keys(&self) -> Vec<String> {
        self.base(KEY).map(|_| KEY.to_owned()).into_iter().collect()
    }
}

fn command(verb: Verb) -> Command {
    Command {
        to: NAMES[1].into(),
        from: NAMES[0].into(),
        at: START,
        verb,
        pages: vec![PAGE.into()],
        answer: None,
    }
}

impl World {
    fn new() -> Self {
        let device = |tab| Device {
            waiting: Waiting::default(),
            record: None,
            outbox: None,
            live: Session {
                tab,
                is_marked: false,
            },
            saved: Session {
                tab,
                is_marked: false,
            },
            is_running: true,
        };
        Self {
            chain: None,
            time: 0,
            has_asked: false,
            told: None,
            devices: [device(Tab::None), device(Tab::First)],
        }
    }

    fn now(&self) -> i64 {
        TIMES[self.time]
    }

    fn asked_of_doer(&self) -> Option<Command> {
        let value = self.devices[1].record.as_ref()?;
        Command::from_value(KEY, value)
    }

    fn can_do(&self) -> bool {
        let doer = &self.devices[1];
        doer.is_running
            && !doer.live.is_marked
            && self
                .asked_of_doer()
                .is_some_and(|command| command.is_due(self.now()))
    }

    fn acts(&self, verb: Verb) -> Vec<Act> {
        let mut acts = Vec::new();
        let asker = &self.devices[0];
        if asker.is_running && !self.has_asked {
            if verb == Verb::Bring && asker.live.tab == Tab::None {
                acts.push(Act::Open);
            }
            let is_safe = verb == Verb::Close || asker.saved.tab != Tab::None;
            if is_safe {
                acts.push(Act::Ask);
            }
        }
        if self.time + 1 < TIMES.len() {
            acts.push(Act::Later);
        }
        if self.can_do() {
            acts.push(Act::Do);
        }
        let doer = &self.devices[1];
        if doer.is_running && doer.live.is_marked && doer.live.tab == Tab::None {
            acts.push(Act::Reopen);
        }
        for (at, device) in self.devices.iter().enumerate() {
            if !device.is_running {
                acts.push(Act::Launch(at));
                continue;
            }
            acts.extend([Act::Crash(at), Act::Settle(at), Act::Look(at)]);
            if device.live != device.saved {
                acts.push(Act::Save(at));
            }
            if device.outbox.is_some() {
                acts.push(Act::Publish(at));
            }
            if self.chain != device.record && self.chain.is_some() {
                acts.extend([Act::Pull(at), Act::PullUnheard(at)]);
            }
        }
        acts
    }

    fn act(&mut self, act: Act, verb: Verb) {
        match act {
            Act::Open => self.devices[0].live.tab = Tab::First,
            Act::Ask => {
                self.has_asked = true;
                self.devices[0].waiting.ask(KEY.into(), command(verb));
            }
            Act::Later => self.time += 1,
            Act::Do => {
                let age = self.now() - START;
                assert!(age < 10 * MINUTE, "a command was carried out late");
                let doer = &mut self.devices[1].live;
                assert_ne!(doer.tab, Tab::Reopened, "a reopened tab was closed again");
                *doer = Session {
                    tab: Tab::None,
                    is_marked: true,
                };
            }
            Act::Reopen => self.devices[1].live.tab = Tab::Reopened,
            Act::Save(at) => self.devices[at].saved = self.devices[at].live.clone(),
            Act::Crash(at) => {
                let device = &mut self.devices[at];
                device.live = device.saved.clone();
                device.is_running = false;
            }
            Act::Launch(at) => self.devices[at].is_running = true,
            Act::Settle(at) => self.settle(at, false),
            Act::Look(at) => {
                if self.chain.is_some() {
                    self.act(Act::PullUnheard(at), verb);
                }
                self.settle(at, true);
            }
            Act::Publish(at) => {
                let value = self.devices[at].outbox.take();
                self.devices[at].record = value.clone();
                self.chain = value;
            }
            Act::PullUnheard(at) => self.devices[at].record = self.chain.clone(),
            Act::Pull(at) => {
                self.act(Act::PullUnheard(at), verb);
                let device = &mut self.devices[at];
                let news = device.record.iter().map(|value| (KEY, value));
                let settled = device.waiting.hear(news);
                self.hear(at, &settled);
            }
        }
    }

    fn hear(&mut self, at: usize, settled: &Settled) {
        for told in &settled.told {
            assert_eq!(at, 0, "only the asker is told");
            assert_eq!(told.command.pages, [PAGE]);
            assert_eq!(self.told, None, "told twice");
            let answers = |value: &Value| value.get("a").is_some();
            let is_missed =
                told.command.answer.is_none() && self.chain.as_ref().is_some_and(answers);
            assert!(!is_missed, "an answer that came was not heard");
            self.told = Some(told.command.answer.is_some());
        }
    }

    fn settle(&mut self, at: usize, has_looked: bool) {
        let now = self.now();
        let device = &self.devices[at];
        let mut waiting = device.waiting.clone();
        let is_marked = device.live.is_marked;
        let view = View(device);
        let answers = |_: &str| is_marked.then(|| vec![PageAnswer::default()]);
        let settled = waiting.settle(NAMES[at], now, &view, &answers, has_looked);
        let base = view.base(KEY);
        let next = match settled.values.get(KEY) {
            Some(value) => (base.as_ref() != Some(value)).then(|| value.clone()),
            None => (base.is_some() && !settled.ignored.contains(KEY)).then_some(Value::Null),
        };
        let device = &mut self.devices[at];
        device.outbox = next.or(device.outbox.take());
        device.waiting = waiting;
        let mut doc = Map::new();
        device.waiting.store(&mut doc, "p:one");
        assert_eq!(Waiting::of(&doc, "p:one"), device.waiting);
        self.hear(at, &settled);
    }

    fn check(&self, verb: Verb) {
        let [asker, doer] = &self.devices;
        if verb == Verb::Bring {
            for here in [&asker.live, &asker.saved] {
                for there in [&doer.live, &doer.saved] {
                    let is_somewhere = here.tab != Tab::None || there.tab != Tab::None;
                    assert!(is_somewhere, "the tab is on neither device");
                }
            }
        }
        if self.told == Some(true) {
            assert!(self.has_asked, "an answer nobody asked for");
        }
    }

    fn finish(mut self, verb: Verb) {
        self.time = TIMES.len() - 1;
        for _ in 0..4 {
            for at in 0..2 {
                self.devices[at].is_running = true;
                self.settle(at, false);
                self.act(Act::Look(at), verb);
                if self.devices[at].outbox.is_some() {
                    self.act(Act::Publish(at), verb);
                }
                if self.chain != self.devices[1 - at].record && self.chain.is_some() {
                    self.act(Act::Pull(1 - at), verb);
                }
                self.check(verb);
            }
        }
        let is_deleted = self.chain.as_ref().is_none_or(Value::is_null);
        assert!(is_deleted, "the record stays: {:?}", self.chain);
        assert_eq!(
            self.told.is_some(),
            self.has_asked,
            "the asker always hears"
        );
        for device in &self.devices {
            assert!(device.outbox.is_none());
            assert_eq!(device.waiting, Waiting::default());
        }
    }
}

fn explore(verb: Verb) -> (usize, usize) {
    let first = World::new();
    let mut seen = HashSet::from([format!("{first:?}")]);
    let mut waiting = VecDeque::from([first]);
    let mut worlds = Vec::new();
    let mut carried_out = 0;
    while let Some(world) = waiting.pop_front() {
        for act in world.acts(verb) {
            let mut next = world.clone();
            next.act(act, verb);
            next.check(verb);
            carried_out += usize::from(act == Act::Do);
            if seen.insert(format!("{next:?}")) {
                waiting.push_back(next);
            }
        }
        worlds.push(world);
    }
    std::thread::scope(|threads| {
        for some in worlds.chunks(worlds.len().div_ceil(TASKS)) {
            threads.spawn(move || some.iter().cloned().for_each(|world| world.finish(verb)));
        }
    });
    (seen.len(), carried_out)
}

#[test]
fn a_brought_tab_is_never_lost_and_closes_once_in_every_order_of_crashes_and_delays() {
    let (states, carried_out) = explore(Verb::Bring);
    assert!(states > 1_500 && carried_out >= 8, "{states} {carried_out}");
}

#[test]
fn a_tab_closes_once_and_never_late_and_the_asker_always_hears() {
    let (states, carried_out) = explore(Verb::Close);
    assert!(states > 1_500 && carried_out >= 8, "{states} {carried_out}");
}

#[test]
fn records_of_others_and_ones_not_understood_are_left_alone() {
    let others = Command {
        to: "third".into(),
        from: "fourth".into(),
        ..command(Verb::Close)
    };
    let odd =
        json!({ "to": NAMES[1], "from": NAMES[0], "at": START, "do": "archive", "p": [PAGE] });
    for value in [others.to_value(), odd] {
        let mut world = World::new();
        world.devices[1].record = Some(value);
        world.devices[1].live.is_marked = true;
        world.settle(1, false);
        assert_eq!(world.devices[1].outbox, None);
    }
}

#[test]
fn an_answer_to_another_question_is_not_taken_for_this_one() {
    let mut waiting = Waiting::default();
    waiting.ask(KEY.into(), command(Verb::Close));
    let answered = Command {
        answer: Some(vec![PageAnswer::default()]),
        ..command(Verb::Bring)
    };
    let value = answered.to_value();
    assert_eq!(waiting.hear([(KEY, &value)].into_iter()).told, []);
    let value = Command {
        verb: Verb::Close,
        ..answered
    }
    .to_value();
    assert_eq!(waiting.hear([(KEY, &value)].into_iter()).told.len(), 1);
}
