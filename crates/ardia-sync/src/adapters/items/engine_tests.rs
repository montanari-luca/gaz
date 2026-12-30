use std::collections::BTreeSet;
use std::sync::Arc;

use ardia_sync_protocol::items::shelf::{Items, Open};
use ardia_sync_protocol::items::{PLUGIN_ITEM, parse_record_key};
use serde_json::{Value, json};

use crate::tests::{Mac, cycle, mac, open_engine, paired, pstr};
use crate::{APP_SCOPE, now_ms};

const NOTES: &str = "notes-chat";

struct Notes {
    items: Arc<Items>,
    open: Option<Open>,
}

impl Notes {
    fn on(mac: &Mac) -> Self {
        let root = mac.data.path().join("PluginStorage");
        let items = Arc::new(Items::new(&root, &mac.name));
        mac.engine.share_items(items.clone());
        let mut notes = Self { items, open: None };
        notes.start();
        notes
    }

    fn start(&mut self) {
        self.open = Some(self.items.open(NOTES, |_| {}).unwrap());
    }

    fn plugin(&self) -> &Open {
        self.open.as_ref().unwrap()
    }

    fn write(&self, key: &str, text: &str) {
        let seen = self.plugin().get(key).map(|note| note.version);
        self.plugin()
            .put(key, json!(text), seen.as_deref(), now_ms())
            .unwrap();
    }

    fn texts(&self) -> Vec<String> {
        let texts = self.plugin().list().into_iter();
        let texts: BTreeSet<String> = texts
            .map(|note| note.value.as_str().unwrap().to_owned())
            .collect();
        texts.into_iter().collect()
    }
}

fn records(mac: &Mac) -> Vec<(String, Value)> {
    let inner = mac.engine.inner.lock();
    let app = inner.scopes.get(APP_SCOPE).unwrap();
    app.visible(PLUGIN_ITEM).into_iter().collect()
}

#[test]
fn a_note_and_its_deletion_reach_the_other_computer() {
    let (_folder, a, b) = paired();
    let (on_a, on_b) = (Notes::on(&a), Notes::on(&b));
    on_a.write("one", "Milk");
    cycle(&[&a, &b]);
    assert_eq!(on_b.texts(), ["Milk"]);
    let from = on_b.plugin().get("one").unwrap().from;
    assert_eq!(from.as_deref(), Some(a.name.as_str()));
    on_b.write("one", "Milk and bread");
    cycle(&[&b, &a, &a, &b]);
    assert_eq!(on_a.texts(), ["Milk and bread"]);
    let [(key, _)] = records(&a).try_into().expect("one computer carries it");
    let (plugin, item, _) = parse_record_key(&key).unwrap();
    assert_eq!((plugin, item), (NOTES, "one"));
    assert_eq!(records(&b).len(), 1);
    assert!(on_a.plugin().remove("one", now_ms()).unwrap());
    cycle(&[&a, &b, &a, &b]);
    assert_eq!(on_b.texts(), [""; 0]);
    assert_eq!(on_a.texts(), [""; 0]);
}

#[test]
fn a_note_edited_on_both_computers_offline_keeps_both_texts() {
    let (_folder, a, b) = paired();
    let (on_a, on_b) = (Notes::on(&a), Notes::on(&b));
    on_a.write("one", "Plan");
    cycle(&[&a, &b]);
    on_a.write("one", "Plan from the laptop");
    on_b.write("one", "Plan from the desk");
    cycle(&[&a, &b, &a, &b, &a]);
    for notes in [&on_a, &on_b] {
        assert_eq!(
            notes.texts(),
            ["Plan from the desk", "Plan from the laptop"]
        );
        assert_eq!(notes.plugin().list().len(), 2);
    }
    cycle(&[&b, &a, &b, &a]);
    let settled = records(&a);
    assert_eq!(settled.len(), 2, "one computer carries each text");
    cycle(&[&a, &b, &a, &b]);
    assert_eq!(records(&a), settled, "nothing is sent again");
}

#[test]
fn notes_wait_while_the_plugin_is_off_or_the_switch_is() {
    let (_folder, a, b) = paired();
    let (on_a, mut on_b) = (Notes::on(&a), Notes::on(&b));
    on_b.open = None;
    on_a.write("one", "While off");
    cycle(&[&a, &b, &a, &b]);
    on_b.start();
    assert_eq!(on_b.texts(), [""; 0]);
    cycle(&[&b]);
    assert_eq!(on_b.texts(), ["While off"]);

    assert!(b.engine.set_type_synced("pluginData", false));
    on_a.write("two", "Not yet");
    on_b.write("three", "Stays here");
    cycle(&[&a, &b, &a, &b]);
    assert_eq!(on_b.texts(), ["Stays here", "While off"]);
    assert_eq!(on_a.texts(), ["Not yet", "While off"]);
    assert!(b.engine.set_type_synced("pluginData", true));
    cycle(&[&b, &a, &b]);
    let all = ["Not yet", "Stays here", "While off"];
    assert_eq!(
        (on_a.texts(), on_b.texts()),
        (
            all.map(String::from).to_vec(),
            all.map(String::from).to_vec()
        )
    );
}

#[test]
fn notes_survive_sync_being_turned_off_and_joined_again() {
    let (folder, a, b) = paired();
    let (on_a, on_b) = (Notes::on(&a), Notes::on(&b));
    on_a.write("one", "Kept");
    cycle(&[&a, &b]);
    b.engine.stop(false);
    on_a.write("one", "Kept and changed");
    on_b.write("two", "Written alone");
    cycle(&[&a]);
    assert_eq!(on_b.texts(), ["Kept", "Written alone"]);
    let path = pstr(folder.path());
    b.engine.enter_phrase(&path, &a.words()).unwrap();
    cycle(&[&b, &a, &b, &a]);
    let all = ["Kept and changed", "Written alone"];
    assert_eq!(on_a.texts(), all);
    assert_eq!(on_b.texts(), all);
}

#[test]
fn a_restart_and_a_third_computer_find_the_same_notes() {
    let (folder, a, b) = paired();
    let (on_a, on_b) = (Notes::on(&a), Notes::on(&b));
    on_a.write("one", "First");
    on_b.write("one", "Second");
    cycle(&[&a, &b, &a, &b]);
    drop((on_b.open, on_b.items));
    let engine = open_engine(b.data.path(), b.store.clone(), &b.name);
    b.engine.stop_checked(false).ok();
    let again = Arc::new(Items::new(&b.data.path().join("PluginStorage"), &b.name));
    engine.share_items(again.clone());
    let open = again.open(NOTES, |_| {}).unwrap();
    assert_eq!(open.list().len(), 2);

    let c = mac("Third");
    let on_c = Notes::on(&c);
    c.engine
        .enter_phrase(&pstr(folder.path()), &a.words())
        .unwrap();
    cycle(&[&c, &a, &c]);
    assert_eq!(on_c.texts(), ["First", "Second"]);
    assert_eq!(on_a.texts(), ["First", "Second"]);
}
