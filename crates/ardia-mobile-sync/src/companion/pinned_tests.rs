use ardia_sync_merge::{ScopeState, SyncRecord};
use serde_json::{Value, json};

use super::pinned_area;

fn scope(records: &[(&str, Value)]) -> ScopeState {
    let mut scope = ScopeState::default();
    for (key, value) in records {
        let record = SyncRecord {
            h: "1".into(),
            v: value.clone(),
            o: ("mac".into(), 1),
        };
        scope.records.insert((*key).to_owned(), record);
    }
    scope
}

#[test]
fn whose_account_a_shared_tile_uses_changes_nothing_a_phone_shows() {
    let pin = |url: &str, pos: &str| json!({ "g": null, "u": url, "ti": "Page", "pos": pos });
    let pins = [
        ("pin:t:mail", pin("https://mail.example/", "V")),
        ("pin:t:chat", pin("https://chat.example/", "l")),
    ];
    let mut with_owner = pins.to_vec();
    with_owner.push(("pown:mail", json!({ "p": "work" })));
    let shown = pinned_area(Some(&scope(&pins)));
    assert_eq!(shown.tiles.len(), 2);
    assert_eq!(pinned_area(Some(&scope(&with_owner))), shown);
}
