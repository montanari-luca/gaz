use std::collections::HashSet;

use ardia_state::ProfileId;
use ardia_state::schedule::{DAY, SCHEDULE, Scheduled, ScheduledPage, WallTime};
use ardia_state::sync::SyncDoc;
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState,
};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use serde_json::{Map, Value};

use super::CycleContext;
use crate::profile_scope;

const EDITS: &str = "schedules";
const OWN_KEPT: i64 = 8 * DAY;
const OTHERS_KEPT: i64 = 30 * DAY;
const MOST_LISTED: usize = 500;

pub(crate) fn linked_scope(doc: &SyncDoc, profile: &ProfileId) -> Option<String> {
    let link = doc.profiles.get(profile.as_str())?;
    let takes_part =
        doc.enabled && link.enabled && link.extra.get("retire") != Some(&Value::Bool(true));
    takes_part.then(|| profile_scope(&link.sync_id))
}

fn edits_of(doc: &SyncDoc, scope: &str) -> Map<String, Value> {
    let edits = doc.extra.get(EDITS).and_then(|all| all.get(scope));
    edits
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn store_edits(doc: &mut SyncDoc, scope: &str, edits: Map<String, Value>) {
    let mut all = match doc.extra.get(EDITS) {
        Some(Value::Object(all)) => all.clone(),
        _ => Map::new(),
    };
    if edits.is_empty() {
        all.shift_remove(scope);
    } else {
        all.insert(scope.to_owned(), Value::Object(edits));
    }
    if all.is_empty() {
        doc.extra.shift_remove(EDITS);
    } else {
        doc.extra.insert(EDITS.into(), Value::Object(all));
    }
}

pub(crate) fn edit(doc: &mut SyncDoc, scope: &str, key: String, page: Option<&Scheduled>) {
    let mut edits = edits_of(doc, scope);
    edits.insert(key, page.map_or(Value::Null, Scheduled::to_value));
    store_edits(doc, scope, edits);
}

pub(crate) fn listed(doc: &SyncDoc, name: &str, scope: &ScopeState) -> Vec<ScheduledPage> {
    let mut records = scope.visible(SCHEDULE);
    records.extend(edits_of(doc, name));
    let mut pages: Vec<ScheduledPage> = records
        .into_iter()
        .filter_map(|(key, value)| {
            let page = Scheduled::from_value(&value)?;
            Some(ScheduledPage { key, page })
        })
        .collect();
    pages.sort_by(|a, b| (b.page.opens, &b.key).cmp(&(a.page.opens, &a.key)));
    pages.truncate(MOST_LISTED);
    pages.reverse();
    pages
}

pub struct SchedulesAdapter {
    cx: CycleContext,
    scope: String,
}

impl SchedulesAdapter {
    pub fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        let link = cx.doc.lock().profiles.get(profile.as_str()).cloned();
        SchedulesAdapter {
            cx: cx.clone(),
            scope: link
                .map(|link| profile_scope(&link.sync_id))
                .unwrap_or_default(),
        }
    }

    fn is_past_keeping(&self, record: Option<&Value>, now: WallTime) -> bool {
        record.and_then(Scheduled::from_value).is_some_and(|page| {
            let kept = if page.from == self.cx.device_id {
                OWN_KEPT
            } else {
                OTHERS_KEPT
            };
            now.since(page.opens) > kept
        })
    }
}

impl Adapter for SchedulesAdapter {
    fn prefix(&self) -> &str {
        SCHEDULE
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let mut edits = edits_of(&self.cx.doc.lock(), &self.scope);
        edits.retain(|key, edit| {
            let told = cx.base(key).unwrap_or(Value::Null);
            cx.queued(key) || told != *edit
        });
        store_edits(&mut self.cx.doc.lock(), &self.scope, edits.clone());
        let now = WallTime::at(cx.now, 0);
        let mut deleted: HashSet<String> = cx
            .base_keys(SCHEDULE)
            .into_iter()
            .filter(|key| {
                !edits.contains_key(key) && self.is_past_keeping(cx.base(key).as_ref(), now)
            })
            .collect();
        let mut values = IndexMap::new();
        for (key, edit) in edits.clone() {
            if edit.is_null() {
                deleted.insert(key);
            } else {
                values.insert(key, edit);
            }
        }
        let (doc, scope) = (self.cx.doc.clone(), self.scope.clone());
        Some(
            Extraction::of(values)
                .ignoring(move |key| !deleted.contains(key))
                .on_published(move |keys| {
                    let mut doc = doc.lock();
                    let mut waiting = edits_of(&doc, &scope);
                    waiting.retain(|key, edit| {
                        !keys.contains(key) || edits.get(key.as_str()) != Some(edit)
                    });
                    store_edits(&mut doc, &scope, waiting);
                }),
        )
    }

    fn apply(
        &mut self,
        _visible: &IndexMap<String, Value>,
        _changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        true
    }
}
