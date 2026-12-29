use ardia_state::sync::SyncDoc;
use serde_json::{Map, Value};

pub(crate) use ardia_sync_protocol::drops::ledger::{
    Card, Chain, Ledger, Recent, Records, Sending, Texts, text_id,
};

const DROPS: &str = "drops";

pub(crate) trait InDoc {
    fn of_doc(doc: &SyncDoc, scope: &str) -> Self;
    fn store_in(&self, doc: &mut SyncDoc, scope: &str);
    fn forget_scope(doc: &mut SyncDoc, scope: &str);
}

impl InDoc for Ledger {
    fn of_doc(doc: &SyncDoc, scope: &str) -> Self {
        let all = doc.extra.get(DROPS).and_then(Value::as_object);
        all.map(|all| Ledger::of(all, scope)).unwrap_or_default()
    }

    fn store_in(&self, doc: &mut SyncDoc, scope: &str) {
        let mut all = match doc.extra.get(DROPS) {
            Some(Value::Object(all)) => all.clone(),
            _ => Map::new(),
        };
        self.store(&mut all, scope);
        if all.is_empty() {
            doc.extra.shift_remove(DROPS);
        } else {
            doc.extra.insert(DROPS.into(), Value::Object(all));
        }
    }

    fn forget_scope(doc: &mut SyncDoc, scope: &str) {
        Ledger::default().store_in(doc, scope);
    }
}
