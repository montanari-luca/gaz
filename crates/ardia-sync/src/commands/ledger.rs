use std::collections::HashSet;

use ardia_state::sync::SyncDoc;
use ardia_state::sync_engine::IndexMap;
use ardia_state::sync_engine::scope::ScopeState;
use ardia_state::tab_commands::{COMMAND, Command, PageAnswer, TabCommand};
use serde_json::{Map, Value};

use crate::drops::ledger::Records;

const COMMANDS: &str = "commands";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Waiting(IndexMap<String, Command>);

#[derive(Debug, Default)]
pub(crate) struct Settled {
    pub(crate) values: IndexMap<String, Value>,
    pub(crate) ignored: HashSet<String>,
    pub(crate) told: Vec<TabCommand>,
}

pub(crate) type Answers<'a> = dyn Fn(&str) -> Option<Vec<PageAnswer>> + 'a;

fn is_answer_to(asked: &Command, heard: &Command) -> bool {
    heard.answer.is_some()
        && *asked
            == Command {
                answer: None,
                ..heard.clone()
            }
}

impl Waiting {
    pub(crate) fn of(doc: &SyncDoc, scope: &str) -> Self {
        let all = doc.extra.get(COMMANDS).and_then(|all| all.get(scope));
        let waiting = all.and_then(Value::as_object).into_iter().flatten();
        Self(
            waiting
                .filter_map(|(key, value)| Some((key.clone(), Command::from_value(key, value)?)))
                .collect(),
        )
    }

    pub(crate) fn store(&self, doc: &mut SyncDoc, scope: &str) {
        let mut all = match doc.extra.get(COMMANDS) {
            Some(Value::Object(all)) => all.clone(),
            _ => Map::new(),
        };
        if self.0.is_empty() {
            all.shift_remove(scope);
        } else {
            let waiting = self.0.iter();
            let waiting = waiting.map(|(key, command)| (key.clone(), command.to_value()));
            all.insert(scope.to_owned(), Value::Object(waiting.collect()));
        }
        if all.is_empty() {
            doc.extra.shift_remove(COMMANDS);
        } else {
            doc.extra.insert(COMMANDS.into(), Value::Object(all));
        }
    }

    pub(crate) fn ask(&mut self, key: String, command: Command) {
        self.0.insert(key, command);
    }

    pub(crate) fn has_asked(&self, like: &Command) -> bool {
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

    fn settle_waiting(&mut self, now: i64, records: &dyn Records, settled: &mut Settled) {
        for (key, asked) in self.0.clone() {
            let base = records.base(&key);
            let heard = base.and_then(|value| Command::from_value(&key, &value));
            let is_deleted = records.is_deleted(&key) && !records.queued(&key);
            match heard {
                Some(heard) if is_answer_to(&asked, &heard) => self.tell(&key, heard, settled),
                _ if is_deleted || asked.is_given_up(now) => self.tell(&key, asked, settled),
                Some(_) => {
                    settled.ignored.insert(key);
                }
                None => {
                    settled.values.insert(key, asked.to_value());
                }
            }
        }
    }

    pub(crate) fn settle(
        &mut self,
        me: &str,
        now: i64,
        records: &dyn Records,
        answers: &Answers<'_>,
    ) -> Settled {
        let mut settled = Settled::default();
        self.settle_waiting(now, records, &mut settled);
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

    pub(crate) fn hear<'a>(&mut self, news: impl Iterator<Item = (&'a str, &'a Value)>) -> Settled {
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

pub(crate) fn to_do(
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
