use std::collections::BTreeMap;

use ardia_state::sync_api::{SyncState, relay_location};
use ardia_state::sync_engine::Transport as _;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::cloudflare::Problem;
use super::setup::{Existing, RelaySetup};
use super::setup_tests::Account;
use crate::tests::{Mac, mac, open_win, tmp};

const NOTE: &str = "moved";

struct Pair {
    folder: TempDir,
    one: Mac,
    two: Mac,
}

impl Pair {
    fn on_a_folder() -> Self {
        let (folder, one, two) = (tmp(), mac("One"), mac("Two"));
        let path = one.turn_on_dir(folder.path());
        two.engine.enter_phrase(&path, &one.words()).unwrap();
        let pair = Self { folder, one, two };
        pair.settle();
        pair
    }

    fn path(&self) -> String {
        self.folder.path().to_str().unwrap().to_owned()
    }

    fn settle(&self) {
        for _ in 0..3 {
            self.one.cycles(1);
            self.two.cycles(1);
        }
    }

    fn move_to(&self, account: &Account) -> Result<RelaySetup, String> {
        let engine = &self.one.engine;
        engine.move_onto(&account.open(), Existing::Keep, |_| Ok(account.relay()))
    }

    fn assert_together_at(&self, location: &str, when: &str) {
        for device in [&self.one, &self.two] {
            let published = device.engine.published();
            assert_eq!(published.folder.as_deref(), Some(location), "{when}");
            assert_eq!(published.status.state, SyncState::Updated, "{when}");
            assert_eq!(published.view.devices.len(), 2, "{when}");
        }
        assert_eq!(held(&self.one), held(&self.two), "{when}");
    }
}

fn held(device: &Mac) -> BTreeMap<String, Value> {
    let inner = device.engine.inner.lock();
    let records = inner.scopes.iter().flat_map(|(scope, state)| {
        let records = state.records.iter();
        records.map(move |(key, record)| {
            (
                format!("{scope} {key}"),
                serde_json::to_value(record).unwrap(),
            )
        })
    });
    records.collect()
}

fn visit(device: &Mac, url: &str) {
    open_win(
        &device.store,
        &ardia_state::ProfileId::new("default"),
        Some(url),
    );
}

fn holds(device: &Mac, url: &str) -> bool {
    held(device)
        .values()
        .any(|record| record.to_string().contains(url))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    OneEdits,
    TwoEdits,
    OneMoves,
    TwoSyncs,
}

fn every_order(left: &[Act]) -> Vec<Vec<Act>> {
    if left.is_empty() {
        return vec![Vec::new()];
    }
    let picks = left.iter().enumerate().flat_map(|(at, first)| {
        let mut rest = left.to_vec();
        rest.remove(at);
        every_order(&rest).into_iter().map(move |mut order| {
            order.insert(0, *first);
            order
        })
    });
    picks.collect()
}

#[test]
fn both_computers_move_and_keep_every_edit_in_any_order() {
    let orders = every_order(&[Act::OneEdits, Act::TwoEdits, Act::OneMoves, Act::TwoSyncs]);
    assert_eq!(orders.len(), 24);
    std::thread::scope(|threads| {
        for some in orders.chunks(6) {
            threads.spawn(move || some.iter().for_each(|order| moves_in(order)));
        }
    });
}

fn moves_in(order: &[Act]) {
    let account = Account::new("named");
    let pair = Pair::on_a_folder();
    for act in order {
        match act {
            Act::OneEdits => visit(&pair.one, "https://one.example/"),
            Act::TwoEdits => visit(&pair.two, "https://two.example/"),
            Act::TwoSyncs => pair.two.cycles(1),
            Act::OneMoves => assert_eq!(pair.move_to(&account), Ok(RelaySetup::Ready)),
        }
    }
    pair.settle();
    let when = format!("{order:?}");
    pair.assert_together_at(&relay_location(&account.relay()), &when);
    for device in [&pair.one, &pair.two] {
        for url in ["https://one.example/", "https://two.example/"] {
            assert!(holds(device, url), "{when} lost {url}");
        }
    }
}

#[test]
fn a_note_that_was_written_is_followed_even_if_the_mover_stopped_there() {
    let account = Account::new("named");
    let pair = Pair::on_a_folder();
    let keys = pair.one.engine.keys.keys().unwrap();
    account
        .open()
        .publish(&super::token_hash(&keys))
        .unwrap_or_else(|problem| panic!("{problem}"));
    let place = relay_location(&account.relay());
    pair.one
        .engine
        .relayed(&place, &keys)
        .unwrap()
        .create_chain()
        .unwrap();
    let old = pair.one.engine.vault(&pair.path()).unwrap();
    old.write(NOTE, &json!({ "to": account.relay() }).to_string())
        .unwrap();
    pair.settle();
    pair.assert_together_at(&place, "after a stop");
}

#[test]
fn a_note_nobody_can_follow_leaves_sync_on_its_folder() {
    let pair = Pair::on_a_folder();
    let old = pair.one.engine.vault(&pair.path()).unwrap();
    for note in [
        json!({ "to": "127.0.0.1:1" }).to_string(),
        json!({ "to": "https://example.com/" }).to_string(),
        json!({ "to": 5 }).to_string(),
        json!([]).to_string(),
        "not json".to_owned(),
    ] {
        old.write(NOTE, &note).unwrap();
    }
    pair.settle();
    pair.assert_together_at(&pair.path(), "with useless notes");
}

#[test]
fn a_move_that_fails_leaves_sync_on_its_folder_and_no_relay_behind() {
    let account = Account::new("named");
    let pair = Pair::on_a_folder();
    let failed = pair
        .one
        .engine
        .move_onto(&account.open(), Existing::Keep, |_| Err(Problem::NotReady));
    assert_eq!(failed, Err(Problem::NotReady.to_string()));
    assert_eq!(account.seen()["port"], Value::Null);
    pair.settle();
    pair.assert_together_at(&pair.path(), "after a failed move");
    assert_eq!(pair.move_to(&account), Ok(RelaySetup::Ready));
}

#[test]
fn a_relay_that_holds_another_sync_is_never_replaced_unasked() {
    let account = Account::new("named");
    let other = mac("Other");
    account.set_up(&other, Existing::Keep).unwrap();
    let before = account.relay();
    let pair = Pair::on_a_folder();
    assert!(matches!(pair.move_to(&account), Ok(RelaySetup::Found(_))));
    assert_eq!(account.relay(), before);
    pair.settle();
    pair.assert_together_at(&pair.path(), "beside another relay");
}
