use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Map, Value, json};

use super::super::PluginCtx;
use super::call_refusal;

const KINDS: [&str; 4] = ["dialogs", "fileChooser", "downloads", "permissions"];
const SET: &str = "tabs.setInterceptors";

pub(super) fn callable_methods() -> Value {
    let mut catalog = crate::control_protocol::catalog();
    if let Some(rows) = catalog.as_array_mut() {
        rows.retain(|row| {
            row["name"]
                .as_str()
                .is_some_and(|name| call_refusal(name).is_none())
        });
    }
    catalog
}

#[derive(Default)]
pub(super) struct HeldPages(Mutex<BTreeMap<String, BTreeSet<&'static str>>>);

impl HeldPages {
    pub(super) fn released_with(ctx: &Arc<PluginCtx>) -> Arc<Self> {
        let held = Arc::new(Self::default());
        let (weak, pages) = (Arc::downgrade(ctx), Arc::clone(&held));
        ctx.teardown.on_close(Box::new(move || {
            let Some(ctx) = weak.upgrade() else {
                return;
            };
            for params in pages.take() {
                ctx.env.control(SET, params, Box::new(|_| {}));
            }
        }));
        held
    }

    pub(super) fn note(&self, method: &str, params: &Value) {
        let Some(tab) = params.get("tab").and_then(Value::as_str) else {
            return;
        };
        if method != SET {
            return;
        }
        let mut pages = self.0.lock();
        let kinds = pages.entry(tab.to_owned()).or_default();
        for kind in KINDS {
            match params.get(kind).map(|asked| &asked["mode"]) {
                Some(Value::String(mode)) if mode == "off" => kinds.remove(kind),
                Some(_) => kinds.insert(kind),
                None => false,
            };
        }
        if kinds.is_empty() {
            pages.remove(tab);
        }
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock())
            .into_iter()
            .map(|(tab, kinds)| {
                let mut params = Map::from_iter([("tab".to_owned(), json!(tab))]);
                params.extend(
                    kinds
                        .into_iter()
                        .map(|kind| (kind.to_owned(), json!({ "mode": "off" }))),
                );
                Value::Object(params)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_a_plugin_changed_and_left_is_given_back_whole() {
        let held = HeldPages::default();
        held.note(SET, &json!({ "tab": "t1", "dialogs": { "mode": "queue" } }));
        held.note(
            SET,
            &json!({ "tab": "t1", "fileChooser": { "mode": "files", "files": ["/a"] } }),
        );
        held.note(SET, &json!({ "tab": "t2", "dialogs": { "mode": "auto" } }));
        held.note(SET, &json!({ "tab": "t2", "dialogs": { "mode": "off" } }));
        held.note(SET, &json!({ "tab": "t3", "downloads": {} }));
        held.note(
            "tabs.act",
            &json!({ "tab": "t4", "dialogs": { "mode": "queue" } }),
        );
        let off = json!({ "mode": "off" });
        assert_eq!(
            held.take(),
            [
                json!({ "tab": "t1", "dialogs": off, "fileChooser": off }),
                json!({ "tab": "t3", "downloads": off }),
            ]
        );
        assert!(held.take().is_empty());
    }
}
