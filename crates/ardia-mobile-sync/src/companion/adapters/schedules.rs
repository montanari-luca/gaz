use super::Shared;
use ardia_sync_merge::scope::ApplyRecords;
use ardia_sync_merge::{Adapter, ExtractContext, Extraction, IndexMap, IndexSet};
use ardia_sync_protocol::schedule::{SCHEDULE, forget_told, to_tell};
use serde_json::Value;
use std::sync::Arc;

pub struct SchedulesAdapter {
    pub device: String,
    pub scope: String,
    pub work: Shared,
}

impl Adapter for SchedulesAdapter {
    fn prefix(&self) -> &'static str {
        SCHEDULE
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let (telling, sent) = {
            let mut work = self.work.lock();
            let edits = work.schedules.entry(self.scope.clone()).or_default();
            (to_tell(edits, &self.device, cx), edits.clone())
        };
        let deleted = telling.deleted;
        let (work, scope) = (Arc::clone(&self.work), self.scope.clone());
        Some(
            Extraction::of(telling.values)
                .ignoring(move |key| !deleted.contains(key))
                .on_published(move |keys| {
                    if let Some(waiting) = work.lock().schedules.get_mut(&scope) {
                        forget_told(waiting, &sent, keys);
                    }
                }),
        )
    }

    fn apply(
        &mut self,
        _: &IndexMap<String, Value>,
        _: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        true
    }
}
