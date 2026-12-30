#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use serde_json::{Value, json};

use super::pile::{Pile, Records};
use super::{Item, edited};

const NOTE: &str = "note";
const CLOCKS: [i64; 3] = [100, 10, 55];
const NAMES: [&str; 3] = ["a", "b", "c"];

type Chain = BTreeMap<(String, String), Option<Item>>;

#[derive(Clone, Debug)]
struct Computer {
    pile: Pile,
    view: Chain,
    editor: Option<Item>,
}

#[derive(Clone, Debug)]
struct World {
    computers: Vec<Computer>,
    chain: Chain,
    typed: u32,
    replaced: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Type(usize),
    Look(usize),
    Delete(usize),
    Send(usize),
    Hear(usize, usize),
    HearAndStop(usize, usize, usize),
}

fn records(view: &Chain) -> Records {
    let mut records = Records::new();
    for ((key, writer), item) in view {
        if let Some(item) = item {
            let versions = records.entry(key.clone()).or_default();
            versions.insert(writer.clone(), item.clone());
        }
    }
    records
}

fn number(value: Option<&Value>) -> Option<u32> {
    value?.as_u64()?.try_into().ok()
}

impl World {
    fn new(computers: usize) -> Self {
        let computer = |name: &&str| Computer {
            pile: Pile {
                writer: (*name).to_owned(),
                items: BTreeMap::new(),
            },
            view: Chain::new(),
            editor: None,
        };
        Self {
            computers: NAMES.iter().take(computers).map(computer).collect(),
            chain: Chain::new(),
            typed: 0,
            replaced: BTreeSet::new(),
        }
    }

    fn hear(&mut self, who: usize, from: Option<usize>, most: usize) {
        for (place, item) in &self.chain {
            if from.is_none_or(|from| place.1 == NAMES[from]) {
                self.computers[who].view.insert(place.clone(), item.clone());
            }
        }
        let computer = &mut self.computers[who];
        let news = computer.pile.news(&records(&computer.view));
        computer.pile.items.extend(news.into_iter().take(most));
    }

    fn send(&mut self, who: usize) {
        let computer = &mut self.computers[who];
        let outgoing = computer.pile.outgoing(&records(&computer.view));
        assert!(outgoing.stays.is_empty());
        let me = &computer.pile.writer;
        let withdrawn = outgoing.withdrawn.into_iter().map(|key| (key, None));
        let values = outgoing
            .values
            .into_iter()
            .map(|(key, value)| (key, Some(Item::from_value(&value).unwrap())));
        for (key, item) in values.chain(withdrawn) {
            let place = (key, me.clone());
            computer.view.insert(place.clone(), item.clone());
            self.chain.insert(place, item);
        }
    }

    fn save(&mut self, who: usize, value: Option<Value>) {
        let computer = &mut self.computers[who];
        let current = computer.pile.items.get(NOTE);
        let seen = if value.is_some() {
            computer.editor.as_ref()
        } else {
            current
        };
        self.replaced
            .extend(seen.and_then(|item| number(item.value.as_ref())));
        let version = seen.map(Item::version);
        let settled = edited(
            NOTE,
            current,
            version.as_deref(),
            value,
            NAMES[who],
            None,
            CLOCKS[who],
        );
        for (key, copy) in settled.copies {
            computer.pile.items.entry(key).or_insert(copy);
        }
        computer.editor = Some(settled.item.clone());
        computer.pile.items.insert(NOTE.into(), settled.item);
    }

    fn take(&mut self, step: Step) -> bool {
        match step {
            Step::Type(who) => {
                self.typed += 1;
                self.save(who, Some(json!(self.typed)));
            }
            Step::Look(who) => {
                let computer = &mut self.computers[who];
                let current = computer.pile.items.get(NOTE).cloned();
                if computer.editor == current {
                    return false;
                }
                computer.editor = current;
            }
            Step::Delete(who) => {
                let current = self.computers[who].pile.items.get(NOTE);
                if current.is_none_or(|item| item.value.is_none()) {
                    return false;
                }
                self.save(who, None);
            }
            Step::Send(who) => self.send(who),
            Step::Hear(who, from) => self.hear(who, Some(from), usize::MAX),
            Step::HearAndStop(who, from, after) => self.hear(who, Some(from), after),
        }
        true
    }

    fn print(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        format!("{self:?}").hash(&mut hasher);
        hasher.finish()
    }

    fn come_to_rest(&mut self) -> usize {
        for round in 1..=12 {
            let before = self.print();
            for who in 0..self.computers.len() {
                self.send(who);
                self.hear(who, None, usize::MAX);
            }
            if self.print() == before {
                return round;
            }
        }
        panic!("the computers never stop sending: {self:#?}");
    }

    fn check(mut self, steps: &[Step]) {
        self.come_to_rest();
        let shown = |computer: &Computer| -> BTreeSet<u32> {
            let items = computer.pile.items.values();
            items
                .filter_map(|item| number(item.value.as_ref()))
                .collect()
        };
        let first = &self.computers[0];
        for computer in &self.computers {
            assert_eq!(computer.pile.items, first.pile.items, "{steps:?}");
        }
        let shown = shown(first);
        for text in 1..=self.typed {
            assert!(
                shown.contains(&text) || self.replaced.contains(&text),
                "{text} is gone after {steps:?}: {first:#?}"
            );
        }
        for (key, item) in &first.pile.items {
            let carriers = self
                .chain
                .iter()
                .filter(|(place, sent)| place.0 == *key && sent.as_ref() == Some(item))
                .count();
            assert_eq!(carriers, 1, "{key} after {steps:?}");
        }
        assert!(
            self.chain.values().flatten().count() == first.pile.items.len(),
            "old versions stay behind after {steps:?}"
        );
    }
}

fn steps(computers: usize, stops: bool) -> Vec<Step> {
    let mut all = Vec::new();
    for who in 0..computers {
        all.extend([
            Step::Type(who),
            Step::Look(who),
            Step::Delete(who),
            Step::Send(who),
        ]);
        for from in (0..computers).filter(|from| *from != who) {
            all.push(Step::Hear(who, from));
            if stops {
                all.push(Step::HearAndStop(who, from, 1));
            }
        }
    }
    all
}

fn shared(computers: usize) -> World {
    let mut world = World::new(computers);
    world.take(Step::Type(0));
    world.come_to_rest();
    for who in 0..computers {
        world.take(Step::Look(who));
    }
    world
}

fn try_every_order(start: World, depth: usize, stops: bool) -> usize {
    let every_step = steps(start.computers.len(), stops);
    let mut seen = HashSet::from([start.print()]);
    let mut open = vec![(start, Vec::new())];
    for _ in 0..depth {
        let mut next = Vec::new();
        for (world, path) in open {
            for step in &every_step {
                let mut after = world.clone();
                if after.take(*step) && seen.insert(after.print()) {
                    let mut path = path.clone();
                    path.push(*step);
                    after.clone().check(&path);
                    next.push((after, path));
                }
            }
        }
        open = next;
    }
    seen.len()
}

fn deeper() -> usize {
    std::env::var("ARDIA_ITEM_ORDERS")
        .ok()
        .and_then(|more| more.parse().ok())
        .unwrap_or(0)
}

#[test]
fn two_computers_agree_and_lose_nothing_in_any_order() {
    assert!(try_every_order(World::new(2), 6 + deeper(), true) > 1_000);
    assert!(try_every_order(shared(2), 6 + deeper(), true) > 1_000);
}

#[test]
fn three_computers_agree_and_lose_nothing_in_any_order() {
    assert!(try_every_order(World::new(3), 5 + deeper(), false) > 1_000);
    assert!(try_every_order(shared(3), 5 + deeper(), false) > 1_000);
}
