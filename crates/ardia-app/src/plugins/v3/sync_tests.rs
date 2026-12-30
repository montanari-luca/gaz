use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ardia_state::{Action, TabId};
use ardia_sync::adapters::items::shelf::{Items, Open, records_by_plugin};
use ardia_ui::plugins::disclosure::AccessToggle;
use serde_json::{Value, json};

use super::env::{DevtoolsOp, Done, Guard, V3Env, Watcher};
use super::manager::{Manager, ManagerConfig};
use super::test_support::{NoBrowser, Quiet};

const WAIT: Duration = Duration::from_secs(30);
const ID: &str = "keeper";
const MAIN: &str = r#"
import { set } from "ardia/storage";
import { changed, get, list, put, remove } from "ardia/sync";
const said = (error) => String(error.message ?? error);
changed.on(async ({ keys }) => {
  const items = [];
  for (const key of keys) items.push(await get(key));
  await set("heard", items);
});
async function start() {
  const before = await list();
  const first = await put("one", { text: "Milk" });
  const second = await put("one", { text: "Milk and bread" }, { version: first.version });
  await put("gone", 1);
  const removed = [await remove("gone"), await remove("gone")];
  const refused = await put("Not A Key", 1).catch(said);
  const empty = await put("two", null).catch(said);
  await set("result", { before, second, removed, refused, empty, all: (await list()).map((item) => item.key) });
}
start().catch((error) => set("result", said(error)));
"#;

struct WithItems {
    items: Arc<Items>,
    edits: AtomicUsize,
}

impl V3Env for WithItems {
    fn state(&self) -> Option<Arc<ardia_state::BrowserState>> {
        NoBrowser.state()
    }

    fn watch(&self, changed: Watcher) -> Option<Guard> {
        NoBrowser.watch(changed)
    }

    fn dispatch(&self, action: Action) -> Result<Option<TabId>, String> {
        NoBrowser.dispatch(action)
    }

    fn control(&self, method: &str, params: Value, done: Done) {
        NoBrowser.control(method, params, done);
    }

    fn devtools(&self, op: DevtoolsOp, done: Done) {
        NoBrowser.devtools(op, done);
    }

    fn changed(&self) {}

    fn toast(&self, _title: &str, _message: &str) {}

    fn synced_items(&self) -> Option<Arc<Items>> {
        Some(Arc::clone(&self.items))
    }

    fn synced_items_edited(&self) {
        self.edits.fetch_add(1, Ordering::AcqRel);
    }
}

struct World {
    env: Arc<WithItems>,
    manager: Arc<Manager>,
    data: tempfile::TempDir,
    _config: tempfile::TempDir,
}

fn world(capabilities: &Value) -> World {
    let (data, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let env = Arc::new(WithItems {
        items: Arc::new(Items::new(&data.path().join("PluginStorage"), "Laptop")),
        edits: AtomicUsize::new(0),
    });
    let manager = Manager::new(
        ManagerConfig::isolated(data.path(), config.path(), false),
        env.clone(),
        Arc::new(Quiet),
    );
    let folder = data.path().join("Plugins").join(ID);
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = json!({
        "manifest": 3, "id": ID, "name": "Keeper", "main": "main.ts",
        "capabilities": capabilities,
    });
    std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("main.ts"), MAIN).unwrap();
    manager.discover();
    let enabled = manager.set_grant(ID, AccessToggle::Enabled, true);
    assert_eq!(enabled, Ok(true));
    manager.enable(ID).expect("the plugin starts");
    World {
        env,
        manager,
        data,
        _config: config,
    }
}

impl World {
    fn stored(&self, key: &str) -> Value {
        let file = self.data.path().join("PluginStorage/keeper/kv.json");
        let deadline = Instant::now() + WAIT;
        loop {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let saved: Value = serde_json::from_str(&text).unwrap_or_default();
            if !saved[key].is_null() {
                return saved[key].clone();
            }
            assert!(Instant::now() < deadline, "{key} was never stored");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn hears(&self, other: &Items) {
        let from = other.shelves().pop().expect("the other computer's items");
        let writer = from.writer();
        let sent: Vec<(String, Value)> = from
            .outgoing(&Default::default())
            .values
            .into_iter()
            .map(|(key, value)| (format!("item:{ID}/{key}/{writer}"), value))
            .collect();
        let records = records_by_plugin(sent.iter().map(|(key, value)| (key.as_str(), value)));
        let here = self.env.items.shelves().pop().expect("the plugin's items");
        here.hear(&records[ID]).unwrap();
    }
}

fn desk() -> (tempfile::TempDir, Items, Open) {
    let folder = tempfile::tempdir().unwrap();
    let items = Items::new(folder.path(), "Desk");
    let open = items.open(ID, |_| {}).unwrap();
    (folder, items, open)
}

#[test]
fn a_plugin_keeps_synced_items_and_hears_of_another_computers_edits() {
    let world = world(&json!({ "sync": true }));
    let result = world.stored("result");
    assert_eq!(result["before"], json!([]));
    assert_eq!(
        result["second"]["value"],
        json!({ "text": "Milk and bread" })
    );
    assert_eq!(result["second"]["from"], json!("Laptop"));
    assert_eq!(result["second"]["copyOf"], Value::Null);
    assert_eq!(result["second"]["stays"], Value::Null);
    assert_eq!(result["removed"], json!([true, false]));
    let refused = result["refused"].as_str().unwrap();
    assert!(refused.contains("lowercase letters"), "{refused}");
    let empty = result["empty"].as_str().unwrap();
    assert!(empty.contains("use remove"), "{empty}");
    assert_eq!(result["all"], json!(["one"]));
    let edits = world.env.edits.load(Ordering::Acquire);
    assert_eq!(
        edits, 5,
        "opening, three saves and one deletion ask for a sync"
    );

    let (_folder, items, desk) = desk();
    desk.put("two", json!({ "text": "From the desk" }), None, 5)
        .unwrap();
    world.hears(&items);
    let heard = world.stored("heard");
    assert_eq!(heard[0]["key"], json!("two"));
    assert_eq!(heard[0]["value"], json!({ "text": "From the desk" }));
    assert_eq!(heard[0]["from"], json!("Desk"));
}

#[test]
fn a_stopped_plugin_lets_go_of_its_items() {
    let world = world(&json!({ "sync": true }));
    world.stored("result");
    assert_eq!(world.env.items.shelves().len(), 1);
    world.manager.disable(ID);
    assert_eq!(world.env.items.shelves().len(), 0);
}

#[test]
fn a_plugin_that_never_asked_to_sync_is_told_how() {
    for capabilities in [json!({}), json!({ "fullAccess": true })] {
        let world = world(&capabilities);
        let said = world.stored("result");
        let said = said.as_str().unwrap();
        assert!(said.contains("\"sync\": true"), "{said}");
        assert_eq!(world.env.edits.load(Ordering::Acquire), 0);
    }
}
