use std::sync::Arc;

use ardia_state::ProfileId;
use ardia_state::drops::{DROP, DropNotice};
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use serde_json::Value;

use super::CycleContext;
use crate::drops::SealedTexts;
use crate::drops::ledger::{Chain, InDoc as _, Ledger, Recent, Texts as _, Unsent, text_id};
use crate::profile_scope;

pub struct DropsAdapter {
    cx: CycleContext,
    profile: ProfileId,
    scope: String,
}

impl DropsAdapter {
    pub fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        let link = cx.doc.lock().profiles.get(profile.as_str()).cloned();
        Self {
            cx: cx.clone(),
            profile: profile.clone(),
            scope: link
                .map(|link| profile_scope(&link.sync_id))
                .unwrap_or_default(),
        }
    }

    fn change<R>(&self, change: impl FnOnce(&mut Ledger, &str) -> R) -> R {
        let mut doc = self.cx.doc.lock();
        let mut ledger = Ledger::of_doc(&doc, &self.scope);
        let result = change(&mut ledger, &self.cx.device_id);
        ledger.store_in(&mut doc, &self.scope);
        result
    }

    fn post(&self, notice: DropNotice) {
        let profile = self.profile.clone();
        self.cx
            .host
            .post(move |app| app.tell_of_drop(&profile, &notice));
    }

    fn tell(&self, arrived: &[Recent], texts: &SealedTexts<'_>) {
        for recent in arrived {
            let Ok(text) = texts.text(text_id(&recent.key)) else {
                continue;
            };
            self.post(DropNotice::Text {
                key: recent.key.clone(),
                from: self.cx.name_of(&recent.from),
                text: Arc::from(text),
            });
        }
    }

    fn tell_unsent(&self, unsent: Vec<Unsent>) {
        for Unsent { name, problem } in unsent {
            self.post(match name {
                Some(name) => DropNotice::NotSent { name, problem },
                None => DropNotice::TextNotSent { problem },
            });
        }
    }
}

impl Adapter for DropsAdapter {
    fn prefix(&self) -> &str {
        DROP
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let (keys, drops) = (self.cx.keys.clone()?, self.cx.drops.clone()?);
        let texts = drops.shelf.texts(&keys);
        let records = Chain { cx, prefix: DROP };
        let settled = self.change(|ledger, me| ledger.settle(me, cx.now, &records, &texts));
        self.tell(&settled.arrived, &texts);
        self.tell_unsent(settled.unsent);
        let ignored = settled.ignored;
        let (doc, scope) = (self.cx.doc.clone(), self.scope.clone());
        Some(
            Extraction::of(settled.values)
                .ignoring(move |key| ignored.contains(key))
                .on_published(move |keys| {
                    let mut doc = doc.lock();
                    let mut ledger = Ledger::of_doc(&doc, &scope);
                    for key in keys {
                        ledger.outgoing.shift_remove(key);
                    }
                    ledger.store_in(&mut doc, &scope);
                }),
        )
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let (Some(keys), Some(drops)) = (self.cx.keys.clone(), self.cx.drops.clone()) else {
            return false;
        };
        let texts = drops.shelf.texts(&keys);
        let news = changed
            .iter()
            .filter_map(|key| Some((key.as_str(), visible.get(key)?)));
        let settled = self.change(|ledger, me| ledger.hear(me, records.now, news, &texts));
        self.tell(&settled.arrived, &texts);
        settled.unkept.iter().for_each(|key| records.defer(key));
        true
    }
}
