#[cfg(test)]
mod tests;

use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::sync::SyncDoc;
use ardia_state::sync_api::SyncState;
use ardia_state::tab_commands::{Command, TAKES_COMMANDS, Verb};
use ardia_sync_protocol::commands::ledger::Waiting;
use serde_json::{Map, Value};

use crate::adapters::schedules::linked_scope;
use crate::{APP_SCOPE, SyncEngine, now_ms, summary};

pub use ardia_sync_protocol::commands::new_key;

const COMMANDS: &str = "commands";

fn asked(doc: &SyncDoc) -> Map<String, Value> {
    let asked = doc.extra.get(COMMANDS).and_then(Value::as_object);
    asked.cloned().unwrap_or_default()
}

pub(crate) fn waiting(doc: &SyncDoc, scope: &str) -> Waiting {
    Waiting::of(&asked(doc), scope)
}

pub(crate) fn keep(waiting: &Waiting, doc: &mut SyncDoc, scope: &str) {
    let mut all = asked(doc);
    waiting.store(&mut all, scope);
    if all.is_empty() {
        doc.extra.shift_remove(COMMANDS);
    } else {
        doc.extra.insert(COMMANDS.into(), Value::Object(all));
    }
}

impl SyncEngine {
    pub fn send_command(
        &self,
        profile: &ProfileId,
        device: &str,
        verb: Verb,
        pages: &[String],
        key: String,
    ) -> bool {
        if !verb.can_ask_for(pages) || self.stopping() || self.status().state == SyncState::Locked {
            return false;
        }
        let is_queued = {
            let inner = self.inner.lock();
            let mut doc = inner.doc.lock();
            let me = doc.device_id.clone().filter(|me| me != device);
            let scope = linked_scope(&doc, profile).filter(|s| inner.scopes.contains_key(s));
            let takes = inner
                .scopes
                .get(APP_SCOPE)
                .is_some_and(|app| summary::device_can(app, device, TAKES_COMMANDS));
            match (me, scope) {
                (Some(from), Some(scope)) if takes => {
                    let command = Command {
                        to: device.to_owned(),
                        from,
                        at: now_ms(),
                        verb,
                        pages: pages.to_vec(),
                        answer: None,
                    };
                    let mut waiting = waiting(&doc, &scope);
                    let is_new = !waiting.has_asked(&command);
                    if is_new {
                        waiting.ask(key, command);
                        keep(&waiting, &mut doc, &scope);
                    }
                    is_new
                }
                _ => false,
            }
        };
        if is_queued {
            self.save();
            self.schedule(Duration::ZERO);
        }
        is_queued
    }
}
