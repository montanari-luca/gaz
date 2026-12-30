use ardia_state::ProfileId;
use ardia_state::schedule::{Edits, SCHEDULE, Scheduled, ScheduledPage};
use ardia_state::sync::SyncDoc;
use ardia_state::sync_engine::scope::{
    Adapter, ApplyRecords, ExtractContext, Extraction, ScopeState,
};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_sync_protocol::schedule;
use serde_json::{Map, Value};

use super::CycleContext;
use crate::profile_scope;

const EDITS: &str = "schedules";

pub(crate) fn linked_scope(doc: &SyncDoc, profile: &ProfileId) -> Option<String> {
    let link = doc.profiles.get(profile.as_str())?;
    let takes_part =
        doc.enabled && link.enabled && link.extra.get("retire") != Some(&Value::Bool(true));
    takes_part.then(|| profile_scope(&link.sync_id))
}

fn edits_of(doc: &SyncDoc, scope: &str) -> Edits {
    let edits = doc.extra.get(EDITS).and_then(|all| all.get(scope));
    edits
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn store_edits(doc: &mut SyncDoc, scope: &str, edits: Edits) {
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
    schedule::listed(scope.visible(SCHEDULE), edits_of(doc, name))
        .into_iter()
        .map(|(key, page)| ScheduledPage { key, page })
        .collect()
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
}

impl Adapter for SchedulesAdapter {
    fn prefix(&self) -> &str {
        SCHEDULE
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let mut edits = edits_of(&self.cx.doc.lock(), &self.scope);
        let telling = schedule::to_tell(&mut edits, &self.cx.device_id, cx);
        store_edits(&mut self.cx.doc.lock(), &self.scope, edits.clone());
        let deleted = telling.deleted;
        let (doc, scope) = (self.cx.doc.clone(), self.scope.clone());
        Some(
            Extraction::of(telling.values)
                .ignoring(move |key| !deleted.contains(key))
                .on_published(move |keys| {
                    let mut doc = doc.lock();
                    let mut waiting = edits_of(&doc, &scope);
                    schedule::forget_told(&mut waiting, &edits, keys);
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
