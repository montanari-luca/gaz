use super::Shared;
use crate::companion::ArrivedDrop;
use ardia_sync_merge::scope::ApplyRecords;
use ardia_sync_merge::{Adapter, ExtractContext, Extraction, IndexMap, IndexSet};
use ardia_sync_protocol::drops::DROP;
use ardia_sync_protocol::drops::ledger::{Chain, Ledger, Recent, Texts};
use serde_json::Value;
use std::sync::Arc;

pub struct DropsAdapter<'a> {
    pub device: String,
    pub scope: String,
    pub work: Shared,
    pub texts: &'a dyn Texts,
}

impl DropsAdapter<'_> {
    fn change<R>(&self, change: impl FnOnce(&mut Ledger) -> R) -> R {
        let mut work = self.work.lock();
        let mut ledger = Ledger::of(&work.drops, &self.scope);
        let result = change(&mut ledger);
        ledger.store(&mut work.drops, &self.scope);
        result
    }

    fn only_in_memory(&self) -> Vec<String> {
        let work = self.work.lock();
        let on_disk = Ledger::of(&work.on_disk.drops, &self.scope);
        let received = Ledger::of(&work.drops, &self.scope).received.into_keys();
        received
            .filter(|key| !on_disk.received.contains_key(key))
            .collect()
    }

    fn tell(&self, arrived: Vec<Recent>) {
        let arrived = arrived.into_iter().map(|recent| ArrivedDrop {
            key: recent.key,
            from: recent.from,
        });
        self.work.lock().arrived.extend(arrived);
    }
}

impl Adapter for DropsAdapter<'_> {
    fn prefix(&self) -> &'static str {
        DROP
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let records = Chain { cx, prefix: DROP };
        let (me, texts) = (self.device.as_str(), self.texts);
        let settled = self.change(|ledger| ledger.settle(me, cx.now, &records, texts));
        self.tell(settled.arrived);
        self.work.lock().unsent.extend(settled.unsent);
        let mut ignored = settled.ignored;
        ignored.extend(self.only_in_memory());
        let (work, scope) = (Arc::clone(&self.work), self.scope.clone());
        Some(
            Extraction::of(settled.values)
                .ignoring(move |key| ignored.contains(key))
                .on_published(move |keys| {
                    let mut work = work.lock();
                    let mut ledger = Ledger::of(&work.drops, &scope);
                    for key in keys {
                        ledger.outgoing.shift_remove(key);
                    }
                    ledger.store(&mut work.drops, &scope);
                }),
        )
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let news = changed
            .iter()
            .filter_map(|key| Some((key.as_str(), visible.get(key)?)));
        let (me, texts) = (self.device.as_str(), self.texts);
        let settled = self.change(|ledger| ledger.hear(me, records.now, news, texts));
        self.tell(settled.arrived);
        settled.unkept.iter().for_each(|key| records.defer(key));
        true
    }
}
