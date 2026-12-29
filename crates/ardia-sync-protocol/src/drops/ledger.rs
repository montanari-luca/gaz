use std::collections::HashSet;
use std::sync::Arc;

use ardia_sync_merge::{ExtractContext, IndexMap};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::carry::LaneKind;
use super::{Contents, DROP, DropFile, DropProblem, DropRecord, Dropped, KEPT_MS, Parcel, Stage};
use crate::tabs::RECEIVED_KEPT_MS;

pub const MOST_RECENT: usize = 20;
pub const SENDING_KEPT_MS: i64 = 2 * 86_400_000;
const BLOB_KEPT_MS: i64 = KEPT_MS + 86_400_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "Value", try_from = "Value")]
pub struct Card(pub DropFile);

impl From<Card> for Value {
    fn from(card: Card) -> Value {
        card.0.to_value()
    }
}

impl TryFrom<Value> for Card {
    type Error = &'static str;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        DropFile::from_value(&value)
            .map(Card)
            .ok_or("not a file that can be sent")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outgoing {
    pub to: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<Card>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sending {
    pub file: Card,
    pub to: Vec<String>,
    pub at: i64,
    pub on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<DropProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taking {
    pub file: Card,
    pub keys: Vec<String>,
    pub from: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saving: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub key: String,
    pub from: String,
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<Card>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<DropProblem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub keys: Vec<String>,
    pub at: i64,
    #[serde(default)]
    pub unneeded: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub outgoing: IndexMap<String, Outgoing>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub sending: IndexMap<String, Sending>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub taking: IndexMap<String, Taking>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub received: IndexMap<String, i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<Recent>,
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub blobs: IndexMap<String, Blob>,
}

pub trait Records {
    fn known(&self, key: &str) -> bool;
    fn queued(&self, key: &str) -> bool;
    fn base(&self, key: &str) -> Option<Value>;
    fn remote(&self, key: &str) -> Option<Value>;
    fn base_keys(&self) -> Vec<String>;

    fn is_deleted(&self, key: &str) -> bool {
        self.known(key) && self.remote(key).is_some_and(|value| value.is_null())
    }
}

pub struct Chain<'a, 'b> {
    pub cx: &'a ExtractContext<'b>,
    pub prefix: &'static str,
}

impl Records for Chain<'_, '_> {
    fn known(&self, key: &str) -> bool {
        self.cx.known(key)
    }

    fn queued(&self, key: &str) -> bool {
        self.cx.queued(key)
    }

    fn base(&self, key: &str) -> Option<Value> {
        self.cx.base(key)
    }

    fn remote(&self, key: &str) -> Option<Value> {
        self.cx.remote(key).cloned()
    }

    fn base_keys(&self) -> Vec<String> {
        self.cx.base_keys(self.prefix)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    NotNow,
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unsent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub problem: DropProblem,
}

pub trait Texts {
    fn text(&self, id: &str) -> Result<String, Unread>;
    fn keep(&self, id: &str, text: &str) -> bool;
}

#[derive(Default)]
pub struct Settled {
    pub values: IndexMap<String, Value>,
    pub ignored: HashSet<String>,
    pub arrived: Vec<Recent>,
    pub unkept: Vec<String>,
    pub unsent: Vec<Unsent>,
}

#[must_use]
pub fn new_key() -> String {
    format!("{DROP}{}", uuid::Uuid::new_v4().hyphenated())
}

#[must_use]
pub fn text_id(key: &str) -> &str {
    key.strip_prefix(DROP).unwrap_or(key)
}

fn contents(file: &Card, path: Option<String>) -> Contents {
    Contents::File {
        name: file.0.name.clone(),
        size: file.0.size,
        path,
    }
}

fn waiting(file: &Card) -> Stage {
    Stage::Moving {
        done: 0,
        parts: file.0.parts(),
        waits: None,
    }
}

impl Ledger {
    #[must_use]
    pub fn of(all: &Map<String, Value>, scope: &str) -> Self {
        all.get(scope)
            .and_then(|ledger| Ledger::deserialize(ledger).ok())
            .unwrap_or_default()
    }

    pub fn store(&self, all: &mut Map<String, Value>, scope: &str) {
        match serde_json::to_value(self) {
            Ok(ledger) if *self != Ledger::default() => {
                all.insert(scope.to_owned(), ledger);
            }
            _ => {
                all.shift_remove(scope);
            }
        }
    }

    #[must_use]
    pub fn has_work(&self, kind: LaneKind) -> bool {
        match kind {
            LaneKind::Sending => {
                self.sending.values().any(|job| job.problem.is_none())
                    || self.blobs.values().any(|blob| blob.unneeded)
            }
            LaneKind::Taking => !self.taking.is_empty(),
        }
    }

    #[must_use]
    pub fn has_unsent(&self) -> bool {
        !self.outgoing.is_empty() || self.has_work(LaneKind::Sending)
    }

    #[must_use]
    pub fn parcels(&self, name_of: impl Fn(&str) -> Option<String>) -> Vec<Parcel> {
        let unnamed = || "Unknown Device".to_owned();
        let going = self.sending.iter().map(|(blob, job)| Parcel {
            id: blob.clone(),
            to: job
                .to
                .iter()
                .map(|id| name_of(id).unwrap_or_else(unnamed))
                .collect(),
            from: None,
            at: job.at,
            what: contents(&job.file, None),
            stage: job
                .problem
                .map_or_else(|| waiting(&job.file), Stage::Failed),
        });
        let coming = self.taking.iter().map(|(key, taking)| Parcel {
            id: key.clone(),
            to: Vec::new(),
            from: name_of(&taking.from),
            at: taking.at,
            what: contents(&taking.file, None),
            stage: waiting(&taking.file),
        });
        let recent = self.recent.iter().map(|recent| Parcel {
            id: recent.key.clone(),
            to: Vec::new(),
            from: name_of(&recent.from),
            at: recent.at,
            what: match &recent.file {
                Some(file) => contents(file, recent.path.clone()),
                None => Contents::Text(Arc::from("")),
            },
            stage: recent.problem.map_or(Stage::Here, Stage::Failed),
        });
        going.chain(coming).chain(recent).collect()
    }

    #[must_use]
    pub fn files_in_use(&self) -> HashSet<String> {
        let texts = self.outgoing.values().filter_map(|out| out.text.clone());
        let recent = self.recent.iter().filter(|recent| recent.file.is_none());
        let recent = recent.map(|recent| text_id(&recent.key).to_owned());
        let staged = self.sending.iter().filter(|(_, job)| job.problem.is_none());
        let staged = staged.map(|(blob, _)| blob.clone());
        let partial = self.taking.keys().map(|key| text_id(key).to_owned());
        texts.chain(recent).chain(staged).chain(partial).collect()
    }

    pub fn queue_text(&mut self, id: &str, to: &[String], now: i64) {
        for device in to {
            let out = Outgoing {
                to: device.clone(),
                at: now,
                text: Some(id.to_owned()),
                file: None,
                keys: Vec::new(),
            };
            self.outgoing.insert(new_key(), out);
        }
    }

    pub fn sent(&mut self, blob: &str, make_key: &mut dyn FnMut() -> String) -> bool {
        let Some(job) = self.sending.shift_remove(blob) else {
            return false;
        };
        let keys: Vec<String> = job.to.iter().map(|_| make_key()).collect();
        for (key, device) in keys.iter().zip(&job.to) {
            let out = Outgoing {
                to: device.clone(),
                at: job.at,
                text: None,
                file: Some(job.file.clone()),
                keys: keys.clone(),
            };
            self.outgoing.insert(key.clone(), out);
        }
        let blob_of_job = Blob {
            keys,
            at: job.at,
            unneeded: false,
        };
        self.blobs.insert(blob.to_owned(), blob_of_job);
        true
    }

    fn drop_blob(&mut self, blob: &str, at: i64) {
        let unneeded = Blob {
            keys: Vec::new(),
            at,
            unneeded: true,
        };
        self.blobs.insert(blob.to_owned(), unneeded);
    }

    pub fn failed_to_send(&mut self, blob: &str, problem: DropProblem) -> bool {
        let Some(job) = self.sending.get_mut(blob).filter(|j| j.problem.is_none()) else {
            return false;
        };
        job.problem = Some(problem);
        let at = job.at;
        self.drop_blob(blob, at);
        true
    }

    pub fn saving(&mut self, key: &str, path: Option<&str>) -> bool {
        self.taking.get_mut(key).is_some_and(|taking| {
            taking.saving = path.map(str::to_owned);
            true
        })
    }

    pub fn took(&mut self, key: &str, end: Result<&str, DropProblem>, now: i64) -> Option<Recent> {
        let taking = self.taking.shift_remove(key)?;
        self.received.insert(key.to_owned(), now);
        let blob = Blob {
            keys: taking.keys,
            at: taking.at,
            unneeded: false,
        };
        self.blobs.insert(taking.file.0.blob.clone(), blob);
        let recent = Recent {
            key: key.to_owned(),
            from: taking.from,
            at: now,
            file: Some(taking.file),
            path: end.ok().map(str::to_owned),
            problem: end.err(),
        };
        self.note_recent(recent.clone(), now);
        Some(recent)
    }

    fn note_recent(&mut self, recent: Recent, now: i64) {
        self.recent.retain(|known| known.key != recent.key);
        self.recent.insert(0, recent);
        self.forget_old(now);
    }

    fn forget_old(&mut self, now: i64) {
        self.recent
            .retain(|recent| now.saturating_sub(recent.at) < KEPT_MS);
        self.recent.truncate(MOST_RECENT);
        self.sending
            .retain(|_, job| job.problem.is_none() || now.saturating_sub(job.at) < KEPT_MS);
        self.blobs
            .retain(|_, blob| now.saturating_sub(blob.at) < BLOB_KEPT_MS);
    }

    pub fn forget(&mut self, id: &str) -> bool {
        if let Some(job) = self.sending.shift_remove(id) {
            if job.problem.is_none() {
                self.drop_blob(id, job.at);
            }
            return true;
        }
        let before = self.recent.len();
        self.recent.retain(|recent| recent.key != id);
        self.recent.len() < before
    }

    pub fn forget_recent(&mut self) -> bool {
        let is_changed = !self.recent.is_empty();
        self.recent.clear();
        is_changed
    }

    #[must_use]
    pub fn unneeded_blobs(&self) -> Vec<String> {
        let unneeded = self.blobs.iter().filter(|(_, blob)| blob.unneeded);
        unneeded.map(|(blob, _)| blob.clone()).collect()
    }

    fn settle_outgoing(
        &mut self,
        me: &str,
        now: i64,
        records: &dyn Records,
        texts: &dyn Texts,
        settled: &mut Settled,
    ) {
        let mut given_up = HashSet::new();
        self.outgoing.retain(|key, out| {
            if records.known(key) {
                return records.queued(key);
            }
            let (id, what) = match (&out.text, &out.file) {
                (Some(id), None) => (id, texts.text(id).map(Dropped::Text)),
                (None, Some(card)) => {
                    let (file, keys) = (card.0.clone(), out.keys.clone());
                    (&card.0.blob, Ok(Dropped::File { file, keys }))
                }
                _ => return false,
            };
            let problem = match what {
                _ if now.saturating_sub(out.at) >= KEPT_MS => DropProblem::Waited,
                Err(Unread::NotNow) => return true,
                Err(Unread::Lost) => DropProblem::TextLost,
                Ok(what) => {
                    let record = DropRecord {
                        to: out.to.clone(),
                        from: me.to_owned(),
                        at: out.at,
                        what,
                    };
                    settled.values.insert(key.clone(), record.to_value());
                    return true;
                }
            };
            if given_up.insert(id.clone()) {
                let name = out.file.as_ref().map(|card| card.0.name.clone());
                settled.unsent.push(Unsent { name, problem });
            }
            false
        });
    }

    fn settle_received(&mut self, me: &str, now: i64, records: &dyn Records) {
        let is_for_me = |key: &str, value: Option<Value>| {
            value
                .and_then(|value| DropRecord::from_value(key, &value))
                .is_some_and(|record| record.to == me)
        };
        self.received.retain(|key, at| {
            let is_gone = records.is_deleted(key) && !records.queued(key);
            let awaits_receipt = !records.known(key)
                || is_for_me(key, records.base(key))
                || is_for_me(key, records.remote(key));
            !is_gone && (now.saturating_sub(*at) <= RECEIVED_KEPT_MS || awaits_receipt)
        });
    }

    fn arrive(
        &mut self,
        key: &str,
        record: DropRecord,
        now: i64,
        texts: &dyn Texts,
        settled: &mut Settled,
    ) {
        if record.is_over(now) {
            self.received.insert(key.to_owned(), now);
            return;
        }
        match record.what {
            Dropped::Text(text) => {
                if !texts.keep(text_id(key), &text) {
                    settled.ignored.insert(key.to_owned());
                    settled.unkept.push(key.to_owned());
                    return;
                }
                self.received.insert(key.to_owned(), now);
                let recent = Recent {
                    key: key.to_owned(),
                    from: record.from,
                    at: now,
                    file: None,
                    path: None,
                    problem: None,
                };
                self.note_recent(recent.clone(), now);
                settled.arrived.push(recent);
            }
            Dropped::File { file, keys } => {
                let taking = Taking {
                    file: Card(file),
                    keys,
                    from: record.from,
                    at: record.at,
                    saving: None,
                };
                self.taking.insert(key.to_owned(), taking);
                settled.ignored.insert(key.to_owned());
            }
        }
    }

    pub fn settle(
        &mut self,
        me: &str,
        now: i64,
        records: &dyn Records,
        texts: &dyn Texts,
    ) -> Settled {
        let mut settled = Settled::default();
        self.settle_outgoing(me, now, records, texts, &mut settled);
        self.settle_received(me, now, records);
        let mut waiting = Vec::new();
        for key in records.base_keys() {
            let record = records
                .base(&key)
                .and_then(|value| DropRecord::from_value(&key, &value));
            let is_left_alone = match record {
                Some(record) if record.to == me && record.from != me => {
                    if self.received.contains_key(&key) {
                        false
                    } else {
                        if !self.taking.contains_key(&key) {
                            waiting.push((key, record));
                            continue;
                        }
                        true
                    }
                }
                Some(record) if record.from == me => !record.is_over(now),
                _ => true,
            };
            if is_left_alone {
                settled.ignored.insert(key);
            }
        }
        self.take_in(&mut waiting, now, texts, &mut settled);
        self.settle_blobs(records);
        self.forget_old(now);
        settled
    }

    pub fn hear<'a>(
        &mut self,
        me: &str,
        now: i64,
        news: impl Iterator<Item = (&'a str, &'a Value)>,
        texts: &dyn Texts,
    ) -> Settled {
        let mut settled = Settled::default();
        let mut waiting: Vec<(String, DropRecord)> = news
            .filter(|(key, _)| !self.received.contains_key(*key) && !self.taking.contains_key(*key))
            .filter_map(|(key, value)| Some((key.to_owned(), DropRecord::from_value(key, value)?)))
            .filter(|(_, record)| record.to == me && record.from != me)
            .collect();
        self.take_in(&mut waiting, now, texts, &mut settled);
        settled
    }

    fn take_in(
        &mut self,
        waiting: &mut Vec<(String, DropRecord)>,
        now: i64,
        texts: &dyn Texts,
        settled: &mut Settled,
    ) {
        waiting.sort_by(|(a, one), (b, two)| (one.at, a).cmp(&(two.at, b)));
        for (key, record) in waiting.drain(..) {
            self.arrive(&key, record, now, texts, settled);
        }
    }

    fn settle_blobs(&mut self, records: &dyn Records) {
        let received = &self.received;
        for blob in self.blobs.values_mut().filter(|blob| !blob.unneeded) {
            blob.unneeded = blob
                .keys
                .iter()
                .all(|key| received.contains_key(key) || records.is_deleted(key));
        }
    }
}
