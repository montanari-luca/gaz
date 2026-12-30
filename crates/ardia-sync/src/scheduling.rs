use std::time::Duration;

use ardia_state::ProfileId;
use ardia_state::schedule::{PageToOpen, SCHEDULE, Scheduled};
use ardia_state::sync::SyncDoc;
use ardia_state::sync_api::SyncState;
use ardia_sync_protocol::tabs::sendable_url;

use super::adapters::schedules::{edit, linked_scope, listed};
use super::{Inner, SyncEngine, now_ms};

impl SyncEngine {
    pub fn schedule_page(&self, profile: &ProfileId, key: Option<&str>, page: PageToOpen) -> bool {
        let is_nowhere = page.to.as_ref().is_some_and(Vec::is_empty);
        if is_nowhere || !sendable_url(&page.url) {
            return false;
        }
        self.edit_schedule(profile, |doc, scope, inner| {
            let page = Scheduled {
                url: page.url,
                title: page.title,
                opens: page.opens,
                to: page.to,
                from: doc.device_id.clone()?,
                made_at: now_ms(),
            };
            let key = match key {
                Some(key) => is_listed(doc, scope, inner, key).then(|| key.to_owned())?,
                None => format!("{SCHEDULE}{}", uuid::Uuid::new_v4().hyphenated()),
            };
            Some((key, Some(page)))
        })
    }

    pub fn cancel_schedule(&self, profile: &ProfileId, key: &str) -> bool {
        self.edit_schedule(profile, |doc, scope, inner| {
            is_listed(doc, scope, inner, key).then(|| (key.to_owned(), None))
        })
    }

    fn edit_schedule(
        &self,
        profile: &ProfileId,
        change: impl FnOnce(&SyncDoc, &str, &Inner) -> Option<(String, Option<Scheduled>)>,
    ) -> bool {
        if self.stopping() || self.status().state == SyncState::Locked {
            return false;
        }
        let is_changed = {
            let inner = self.inner.lock();
            let mut doc = inner.doc.lock();
            linked_scope(&doc, profile)
                .filter(|scope| inner.scopes.contains_key(scope))
                .and_then(|scope| {
                    let (key, page) = change(&doc, &scope, &inner)?;
                    edit(&mut doc, &scope, key, page.as_ref());
                    Some(())
                })
                .is_some()
        };
        if is_changed {
            self.save();
            self.publish(None);
            self.schedule(Duration::ZERO);
        }
        is_changed
    }
}

fn is_listed(doc: &SyncDoc, name: &str, inner: &Inner, key: &str) -> bool {
    inner.scopes.get(name).is_some_and(|scope| {
        let pages = listed(doc, name, scope);
        pages.iter().any(|page| page.key == key)
    })
}
