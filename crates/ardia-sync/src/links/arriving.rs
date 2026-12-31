use std::collections::HashSet;

use ardia_state::BrowserState;
use ardia_state::sync::SyncDoc;
use ardia_state::sync_engine::scope::pull_settled;
use serde_json::{Value, json};

use super::{
    being_removed, device_being_removed, remote_profile_record, retiring_link, shared_data_chain,
};
use crate::{APP_SCOPE, Scopes, summary};

const DELETED_HERE: &str = "deletedHere";

pub(super) fn shares_top_apps(details: &Value) -> Option<bool> {
    details.get("topApps").and_then(Value::as_bool)
}

fn deleted_here(doc: &SyncDoc) -> Vec<String> {
    super::string_list(doc.extra.get(DELETED_HERE)).unwrap_or_default()
}

fn keep(doc: &mut SyncDoc, deleted: Vec<String>) {
    super::set_extra(
        doc,
        DELETED_HERE,
        (!deleted.is_empty()).then(|| json!(deleted)),
    );
}

pub fn note_deleted_here(doc: &mut SyncDoc, sync_id: &str) {
    let mut deleted = deleted_here(doc);
    if !deleted.iter().any(|id| id == sync_id) {
        deleted.push(sync_id.to_owned());
        keep(doc, deleted);
    }
}

pub fn note_wanted_here(doc: &mut SyncDoc, sync_id: &str) {
    let deleted = deleted_here(doc);
    if deleted.iter().any(|id| id == sync_id) {
        keep(
            doc,
            deleted.into_iter().filter(|id| id != sync_id).collect(),
        );
    }
}

pub fn forget_vanished(doc: &mut SyncDoc, scopes: &Scopes) {
    let settled = scopes
        .get(APP_SCOPE)
        .is_some_and(|app| app.joined && pull_settled(app));
    let deleted = deleted_here(doc);
    if !settled || deleted.is_empty() {
        return;
    }
    let left: Vec<String> = deleted
        .iter()
        .filter(|id| remote_profile_record(scopes, id).is_some())
        .cloned()
        .collect();
    if left.len() != deleted.len() {
        keep(doc, left);
    }
}

fn shown_elsewhere(doc: &SyncDoc, scopes: &Scopes) -> Vec<String> {
    let mut seen = HashSet::new();
    summary::device_records(scopes)
        .iter()
        .filter(|(id, _)| {
            Some(id) != doc.device_id.as_ref() && !device_being_removed(doc, scopes, id)
        })
        .filter_map(|(_, device)| device.get("o").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .filter(|sync_id| seen.insert((*sync_id).to_owned()))
        .map(str::to_owned)
        .collect()
}

fn plain(name: &str) -> String {
    name.trim().to_lowercase()
}

pub fn arriving(doc: &SyncDoc, scopes: &Scopes, state: &BrowserState) -> Vec<String> {
    let Some(app) = scopes.get(APP_SCOPE) else {
        return Vec::new();
    };
    if !doc.enabled || doc.joining || !app.joined || !pull_settled(app) {
        return Vec::new();
    }
    let linked: HashSet<&str> = doc
        .profiles
        .values()
        .map(|link| link.sync_id.as_str())
        .collect();
    let deleted: HashSet<String> = deleted_here(doc).into_iter().collect();
    let mut names: HashSet<String> = state
        .profiles
        .values()
        .map(|profile| plain(&profile.name))
        .collect();
    shown_elsewhere(doc, scopes)
        .into_iter()
        .filter(|sync_id| {
            let Some(record) = remote_profile_record(scopes, sync_id) else {
                return false;
            };
            if linked.contains(sync_id.as_str())
                || retiring_link(doc, state, sync_id)
                || being_removed(doc, scopes, state, sync_id)
            {
                return false;
            }
            let chain = shared_data_chain(doc, scopes, state, sync_id);
            chain.waiting_for.is_none()
                && !chain.adds.iter().any(|id| deleted.contains(id))
                && names.insert(plain(&record.n))
        })
        .collect()
}
