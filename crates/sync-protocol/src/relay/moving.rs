use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::relay_url;

pub const MOVED: &str = "moved";
const TO: &str = "to";
const MOST_PLACES: usize = 4;

#[must_use]
pub fn move_note(address: &str) -> String {
    json!({ TO: address }).to_string()
}

#[must_use]
pub fn moved_places<'a>(notes: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    notes
        .into_iter()
        .filter_map(|note| {
            let note = serde_json::from_str::<Value>(note).ok()?;
            let address = note.get(TO)?.as_str()?;
            relay_url(address).map(|_| address.to_owned())
        })
        .take(MOST_PLACES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_plain_hosts_are_read_from_the_notes() {
        let host = "gaz-relay.someone.workers.dev";
        let note = move_note(host);
        let odd = [
            "",
            "[]",
            r#"{"to":7}"#,
            r#"{"to":"https://a.dev"}"#,
            r#"{"to":"a.dev/path"}"#,
        ];
        let notes = odd.into_iter().chain([note.as_str(), note.as_str()]);
        assert_eq!(moved_places(notes), BTreeSet::from([host.to_owned()]));
        let many: Vec<_> = (0..9).map(|n| move_note(&format!("a{n}.dev"))).collect();
        assert_eq!(moved_places(many.iter().map(String::as_str)).len(), 4);
    }
}
