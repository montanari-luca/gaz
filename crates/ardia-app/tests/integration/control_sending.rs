use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_app::sync_engine::keys::FileKeyStore;
use ardia_app::sync_engine::vault::PlainFolders;
use ardia_app::sync_engine::{SyncEngine, ui_bridge};
use ardia_state::actions::Action;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserStore, ProfileId};
use ardia_ui::sync_api::{SyncAction, SyncAnswer};
use serde_json::{Value, json};

use crate::common::fresh_store;
use crate::control_areas::Rig;

const STORY: &str = "https://story.example/chapter";

pub(crate) struct Other {
    pub(crate) engine: Arc<SyncEngine>,
    store: Arc<BrowserStore>,
    _data: tempfile::TempDir,
}

impl Other {
    pub(crate) fn joining(rig: &Rig, folder: &str, name: &str) -> Other {
        let data = tempfile::tempdir().expect("data");
        let store = Arc::new(fresh_store(name));
        let engine = SyncEngine::with_parts(
            data.path(),
            true,
            store.clone(),
            None,
            Box::new(FileKeyStore::new(data.path())),
            Arc::new(PlainFolders),
            name.into(),
            Default::default(),
        );
        engine.prepare();
        let running = ui_bridge::running(&rig.app).expect("sync runs");
        let words = running.recovery_words().expect("words").join(" ");
        engine.enter_phrase(folder, &words).expect("joined");
        engine.run_cycle_now(false, false);
        Other {
            engine,
            store,
            _data: data,
        }
    }

    pub(crate) fn store(&self) -> &BrowserStore {
        &self.store
    }

    fn shows(&self, url: &str) -> bool {
        self.store.snapshot().tabs.values().any(|t| t.url == url)
    }
}

pub(crate) fn turn_on(rig: &mut Rig) -> (tempfile::TempDir, String) {
    let folder = tempfile::tempdir().expect("folder");
    let path = folder.path().join("Gaz Sync").display().to_string();
    let turn_on = SyncAction::TurnOn {
        folder: path.clone(),
        data_shown: false,
    };
    let mut turned = ui_bridge::action(&rig.app, turn_on);
    let answer = rig.until("sync to turn on", |_| turned.try_recv().ok().flatten());
    assert!(matches!(answer, SyncAnswer::Done), "{answer:?}");
    rig.until("sync to be running", |rig| {
        let status = rig.result("sync.status", json!({}));
        (status["status"] == "updated").then_some(())
    });
    (folder, path)
}

pub(crate) fn cycle(rig: &mut Rig) {
    let before = rig.result("sync.status", json!({}))["lastSyncedAt"].as_f64();
    let mut ran = ui_bridge::action(&rig.app, SyncAction::SyncNow);
    rig.until("a cycle to be asked for", |_| ran.try_recv().ok().flatten());
    rig.until("the cycle to end", |rig| {
        let after = rig.result("sync.status", json!({}))["lastSyncedAt"].as_f64();
        (after > before).then_some(())
    });
}

fn places_of(rig: &mut Rig, url: &str) -> Vec<Value> {
    let sends = rig.until("a cycle to let go of the sends", |rig| {
        ui_bridge::running(&rig.app)?.sends_seen()
    });
    sends
        .into_iter()
        .filter(|send| send["u"] == url)
        .map(|send| send["pl"].clone())
        .collect()
}

pub(crate) fn open(rig: &mut Rig, kind: WindowKind, url: &str) -> String {
    let window = rig
        .app
        .dispatch_action(Action::OpenWindow {
            kind,
            profile: (kind == WindowKind::Main).then(ProfileId::default_profile),
            url: Some(url.into()),
            frame: None,
        })
        .expect("a window")
        .window
        .expect("its id");
    for _ in 0..8 {
        rig.app.pump();
    }
    rig.app.store().snapshot().windows[&window].tab_ids[0].to_string()
}

#[test]
fn a_tab_goes_to_all_devices_with_its_place_and_as_a_plain_link_when_the_page_does_not_answer() {
    let mut rig = Rig::new();
    let (_folder, path) = turn_on(&mut rig);
    let others = ["Studio", "ThinkPad"].map(|name| Other::joining(&rig, &path, name));
    let listed = rig.until("both devices to be listed", |rig| {
        for other in &others {
            other.engine.run_cycle_now(false, false);
        }
        cycle(rig);
        let devices = rig.result("sync.devices", json!({}));
        (devices.as_array().map(Vec::len) == Some(2)).then_some(devices)
    });
    let answers = Arc::new(AtomicBool::new(true));
    let reads = Arc::clone(&answers);
    rig.engine.set_evaluator(move |_, code| {
        let read = code.contains("caretRangeFromPoint") && reads.load(Ordering::Acquire);
        Ok(read.then(|| json!({ "x": 0, "y": 640, "h": 5200, "s": "The best of times" })))
    });

    let tab = open(&mut rig, WindowKind::Main, STORY);
    let sent = rig.result("sync.sendTab", json!({ "tab": tab, "device": "all" }));
    assert_eq!(sent["ok"], true);
    assert_eq!(sent["devices"].as_array().map(Vec::len), Some(2), "{sent}");
    assert!(sent.get("device").is_none(), "{sent}");
    let place = json!({ "y": 640, "h": 5200, "s": "The best of times" });
    let places = places_of(&mut rig, STORY);
    assert!(places.len() >= 2, "{places:?}");
    assert!(places.iter().all(|at| *at == place), "{places:?}");

    answers.store(false, Ordering::Release);
    let silent = format!("{STORY}/silent");
    let tab = open(&mut rig, WindowKind::Main, &silent);
    let one = &listed[0];
    let sent = rig.result("sync.sendTab", json!({ "tab": tab, "device": one["id"] }));
    assert_eq!(sent, json!({ "ok": true, "device": one }));
    let places = places_of(&mut rig, &silent);
    assert!(!places.is_empty() && places.iter().all(Value::is_null));

    let private = open(&mut rig, WindowKind::Incognito, "https://private.example/");
    let (code, _) = rig.error("sync.sendTab", json!({ "tab": private, "device": "all" }));
    assert_eq!(code, "no_window");

    rig.until("both devices to open it", |rig| {
        cycle(rig);
        for other in &others {
            other.engine.run_cycle_now(false, false);
        }
        others.iter().all(|other| other.shows(STORY)).then_some(())
    });
    assert_eq!(
        others.iter().filter(|other| other.shows(&silent)).count(),
        1
    );
}
