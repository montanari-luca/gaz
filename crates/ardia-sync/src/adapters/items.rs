use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_sync_protocol::items::pile::Records;
pub use ardia_sync_protocol::items::shelf;
use ardia_sync_protocol::items::{PLUGIN_ITEM, parse_record_key, record_key};
use serde_json::Value;

use self::shelf::{Items, Shelf, records_by_plugin};
use super::CycleContext;
use crate::SyncEngine;

#[cfg(test)]
mod engine_tests;

const AFTER_ITEM_EDIT: Duration = Duration::from_secs(10);

impl SyncEngine {
    pub fn share_items(&self, items: Arc<Items>) {
        self.host.share_items(items);
    }

    pub fn note_item_edit(&self) {
        if self.enabled() {
            self.schedule(AFTER_ITEM_EDIT);
        }
    }
}

pub struct ItemsAdapter {
    items: Arc<Items>,
}

pub fn adapter(cx: &CycleContext) -> Option<Box<dyn Adapter>> {
    let items = cx.host.items()?;
    Some(Box::new(ItemsAdapter { items }))
}

fn by_plugin(visible: &IndexMap<String, Value>) -> BTreeMap<String, Records> {
    records_by_plugin(visible.iter().map(|(key, value)| (key.as_str(), value)))
}

fn take_in(shelf: &Shelf, records: &Records) -> bool {
    shelf
        .hear(records)
        .inspect_err(|error| {
            log::warn!(
                "[sync] couldn't save an item for {}: {error}",
                shelf.plugin()
            );
        })
        .is_ok()
}

impl Adapter for ItemsAdapter {
    fn prefix(&self) -> &str {
        PLUGIN_ITEM
    }

    fn extracts_only_from(&self) -> Option<u64> {
        Some(self.items.changes())
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let shelves = self.items.shelves();
        let mut values = IndexMap::new();
        let mut withdrawn = Vec::new();
        if !shelves.is_empty() {
            let mut plugins = by_plugin(&cx.state().visible(PLUGIN_ITEM));
            for shelf in shelves {
                let records = plugins.remove(shelf.plugin()).unwrap_or_default();
                take_in(&shelf, &records);
                let outgoing = shelf.outgoing(&records);
                let writer = shelf.writer();
                let place = |key: &str| record_key(shelf.plugin(), key, &writer);
                values.extend(outgoing.values.iter().map(|(k, v)| (place(k), v.clone())));
                withdrawn.extend(outgoing.withdrawn.iter().map(|key| place(key)));
            }
        }
        Some(Extraction::of(values).only_removing(withdrawn))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let plugin_of = |key: &str| parse_record_key(key).map(|(plugin, ..)| plugin.to_owned());
        let touched: HashSet<String> = changed.iter().filter_map(|key| plugin_of(key)).collect();
        let mut plugins = by_plugin(visible);
        for shelf in self.items.shelves() {
            let plugin = shelf.plugin();
            if !touched.contains(plugin) {
                continue;
            }
            let news = plugins.remove(plugin).unwrap_or_default();
            if !take_in(&shelf, &news) {
                let unsaved = changed
                    .iter()
                    .filter(|key| plugin_of(key).as_deref() == Some(plugin));
                unsaved.for_each(|key| records.defer(key));
            }
        }
        true
    }
}
