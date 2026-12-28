pub(crate) mod ledger;
#[cfg(test)]
mod ledger_tests;
#[cfg(test)]
mod tests;

use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::sync_api::SyncState;
use ardia_state::tab_commands::{COMMAND, Command, TAKES_COMMANDS, Verb};
use ardia_sync_protocol::tabs::{MAX_DEVICE_TABS, sendable_url};

use crate::adapters::schedules::linked_scope;
use crate::{APP_SCOPE, SyncEngine, now_ms, summary};
use ledger::Waiting;

pub fn new_key() -> String {
    format!("{COMMAND}{}", uuid::Uuid::new_v4().hyphenated())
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
        let most = if verb.closes() { MAX_DEVICE_TABS } else { 1 };
        if !(1..=most).contains(&pages.len())
            || !pages.iter().all(|page| sendable_url(page))
            || self.stopping()
            || self.status().state == SyncState::Locked
        {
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
                    let mut waiting = Waiting::of(&doc, &scope);
                    let is_new = !waiting.has_asked(&command);
                    if is_new {
                        waiting.ask(key, command);
                        waiting.store(&mut doc, &scope);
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
