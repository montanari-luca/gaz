use std::collections::HashSet;

use ardia_sync_merge::{IndexMap, ScopeState};
use serde_json::{Map, Value};

use super::{COMMAND, Command, PageAnswer, TabCommand};
use crate::drops::ledger::Records;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting(IndexMap<String, Command>);

#[derive(Debug, Default)]
pub struct Settled {
    pub values: IndexMap<String, Value>,
    pub ignored: HashSet<String>,
    pub told: Vec<TabCommand>,
}

pub type Answers<'a> = dyn Fn(&str) -> Option<Vec<PageAnswer>> + 'a;

fn is_answer_to(asked: &Command, heard: &Command) -> bool {
    heard.answer.is_some()
        && *asked
            == Command {
                answer: None,
                ..heard.clone()
            }
}

impl Waiting {
    #[must_use]
    pub fn of(all: &Map<String, Value>, scope: &str) -> Self {
        let waiting = all.get(scope).and_then(Value::as_object);
        Self(
            waiting
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| Some((key.clone(), Command::from_value(key, value)?)))
                .collect(),
        )
    }

    pub fn store(&self, all: &mut Map<String, Value>, scope: &str) {
        if self.0.is_empty() {
            all.shift_remove(scope);
        } else {
            let waiting = self.0.iter();
            let waiting = waiting.map(|(key, command)| (key.clone(), command.to_value()));
            all.insert(scope.to_owned(), Value::Object(waiting.collect()));
        }
    }

    pub fn ask(&mut self, key: String, command: Command) {
        self.0.insert(key, command);
    }

    #[must_use]
    pub fn awaits(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    #[must_use]
    pub fn has_asked(&self, like: &Command) -> bool {
        self.0.values().any(|asked| {
            asked.to == like.to && asked.verb == like.verb && asked.pages == like.pages
        })
    }

    fn tell(&mut self, key: &str, command: Command, settled: &mut Settled) {
        self.0.shift_remove(key);
        settled.told.push(TabCommand {
            key: key.to_owned(),
            command,
        });
    }

    fn settle_waiting(
        &mut self,
        now: i64,
        records: &dyn Records,
        has_looked: bool,
        settled: &mut Settled,
    ) {
        for (key, asked) in self.0.clone() {
            let base = records.base(&key);
            let is_told = base
                .as_ref()
                .is_some_and(|value| Command::from_value(&key, value).is_some());
            let heard = [records.remote(&key), base]
                .into_iter()
                .flatten()
                .filter_map(|value| Command::from_value(&key, &value))
                .find(|heard| is_answer_to(&asked, heard));
            let is_deleted = records.is_deleted(&key) && !records.queued(&key);
            if let Some(heard) = heard {
                self.tell(&key, heard, settled);
            } else if is_deleted || (has_looked && asked.is_given_up(now)) {
                self.tell(&key, asked, settled);
            } else if is_told {
                settled.ignored.insert(key);
            } else {
                settled.values.insert(key, asked.to_value());
            }
        }
    }

    pub fn settle(
        &mut self,
        me: &str,
        now: i64,
        records: &dyn Records,
        answers: &Answers<'_>,
        has_looked: bool,
    ) -> Settled {
        let mut settled = Settled::default();
        self.settle_waiting(now, records, has_looked, &mut settled);
        for key in records.base_keys() {
            if self.0.contains_key(&key) {
                continue;
            }
            let record = records.base(&key);
            let Some(command) = record.and_then(|value| Command::from_value(&key, &value)) else {
                settled.ignored.insert(key);
                continue;
            };
            if command.from == me || command.is_left_over(me, now) {
                continue;
            }
            let answer = answers(&key).filter(|answer| {
                command.to == me && command.answer.is_none() && answer.len() == command.pages.len()
            });
            if answer.is_some() {
                let answered = Command { answer, ..command };
                settled.values.insert(key, answered.to_value());
            } else {
                settled.ignored.insert(key);
            }
        }
        settled
    }

    pub fn hear<'a>(&mut self, news: impl Iterator<Item = (&'a str, &'a Value)>) -> Settled {
        let mut settled = Settled::default();
        for (key, value) in news {
            let Some(asked) = self.0.get(key) else {
                continue;
            };
            let heard = Command::from_value(key, value);
            if let Some(heard) = heard.filter(|heard| is_answer_to(asked, heard)) {
                self.tell(key, heard, &mut settled);
            }
        }
        settled
    }
}

#[must_use]
pub fn to_do(
    scope: &ScopeState,
    me: Option<&String>,
    is_known: impl Fn(&str) -> bool,
) -> Vec<TabCommand> {
    let records = scope.visible(COMMAND);
    let commands = records.into_iter().filter_map(|(key, value)| {
        let command = Command::from_value(&key, &value)?;
        let is_mine = Some(&command.to) == me && command.answer.is_none();
        (is_mine && is_known(&command.from)).then_some(TabCommand { key, command })
    });
    let mut commands: Vec<TabCommand> = commands.collect();
    commands.sort_by(|a, b| (a.command.at, &a.key).cmp(&(b.command.at, &b.key)));
    commands
}
