use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Map, Value, json};
use sha2::{Digest as _, Sha256};

#[cfg(test)]
mod every_order_tests;
pub mod pile;
pub mod shelf;

pub const PLUGIN_ITEM: &str = "item:";
pub const MOST_ITEM_BYTES: usize = 500_000;
pub const MOST_TOTAL_BYTES: usize = 2_000_000;
const MOST_KEY_BYTES: usize = 64;
const MOST_WRITERS: usize = 256;
const LAST_MOMENT: i64 = 9_007_199_254_740_991;

pub type Known = BTreeMap<String, i64>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edit {
    pub at: i64,
    pub writer: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub edit: Edit,
    pub knows: Known,
    pub value: Option<Value>,
    pub from: Option<String>,
    pub copy_of: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    pub item: Item,
    pub copies: Vec<(String, Item)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Write,
    Keep,
    Withdraw,
    Nothing,
}

#[must_use]
pub fn valid_key(key: &str) -> bool {
    (1..=MOST_KEY_BYTES).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[must_use]
pub fn record_key(plugin: &str, key: &str, writer: &str) -> String {
    format!("{PLUGIN_ITEM}{plugin}/{key}/{writer}")
}

#[must_use]
pub fn parse_record_key(record: &str) -> Option<(&str, &str, &str)> {
    let mut parts = record.strip_prefix(PLUGIN_ITEM)?.split('/');
    let (plugin, key, writer) = (parts.next()?, parts.next()?, parts.next()?);
    (parts.next().is_none() && !plugin.is_empty() && valid_key(key) && valid_key(writer))
        .then_some((plugin, key, writer))
}

fn copy_key(key: &str, edit: &Edit) -> String {
    let digest = Sha256::digest(format!("{key}\n{}\n{}", edit.writer, edit.at));
    digest
        .iter()
        .take(16)
        .fold(String::with_capacity(32), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

impl Item {
    #[must_use]
    pub fn version(&self) -> String {
        format!("{}.{}", self.edit.writer, self.edit.at)
    }

    #[must_use]
    pub fn knows_edit(&self, edit: &Edit) -> bool {
        self.knows
            .get(&edit.writer)
            .is_some_and(|seen| *seen >= edit.at)
    }

    #[must_use]
    pub fn knows_all_of(&self, other: &Self) -> bool {
        other
            .knows
            .iter()
            .all(|(writer, at)| self.knows.get(writer).is_some_and(|seen| seen >= at))
    }

    fn rank(&self) -> (bool, &Edit) {
        (self.value.is_some(), &self.edit)
    }

    fn next_moment(&self, now: i64) -> i64 {
        let last = self.knows.values().copied().max().unwrap_or(0);
        now.max(last.max(self.edit.at).saturating_add(1))
            .clamp(1, LAST_MOMENT)
    }

    fn as_copy_of(&self, key: &str) -> (String, Self) {
        let copy = Self {
            edit: self.edit.clone(),
            knows: Known::from([(self.edit.writer.clone(), self.edit.at)]),
            value: self.value.clone(),
            from: self.from.clone(),
            copy_of: Some(key.to_owned()),
        };
        (copy_key(key, &self.edit), copy)
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        out.insert("e".into(), json!([self.edit.writer, self.edit.at]));
        out.insert("k".into(), json!(self.knows));
        if let Some(value) = &self.value {
            out.insert("v".into(), value.clone());
        }
        if let Some(from) = &self.from {
            out.insert("n".into(), json!(from));
        }
        if let Some(of) = &self.copy_of {
            out.insert("c".into(), json!(of));
        }
        Value::Object(out)
    }

    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let moment = |at: &Value| at.as_i64().filter(|at| (1..=LAST_MOMENT).contains(at));
        let edit = value.get("e")?.as_array()?;
        let edit = match edit.as_slice() {
            [writer, at] => Edit {
                at: moment(at)?,
                writer: writer.as_str().filter(|w| valid_key(w))?.to_owned(),
            },
            _ => return None,
        };
        let seen = value.get("k")?.as_object()?;
        if seen.len() > MOST_WRITERS || !seen.keys().all(|writer| valid_key(writer)) {
            return None;
        }
        let knows = seen
            .iter()
            .map(|(writer, at)| Some((writer.clone(), moment(at)?)))
            .collect::<Option<Known>>()?;
        let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
        let item = Self {
            edit,
            knows,
            value: value.get("v").filter(|v| !v.is_null()).cloned(),
            from: text("n"),
            copy_of: text("c").filter(|of| valid_key(of)),
        };
        item.knows_edit(&item.edit).then_some(item)
    }
}

#[must_use]
pub fn edited(
    key: &str,
    current: Option<&Item>,
    seen: Option<&str>,
    value: Option<Value>,
    writer: &str,
    from: Option<&str>,
    now: i64,
) -> Settled {
    let at = current.map_or(now.clamp(1, LAST_MOMENT), |item| item.next_moment(now));
    let mut knows = current.map_or_else(Known::new, |item| item.knows.clone());
    knows.insert(writer.to_owned(), at);
    let unseen = current.filter(|item| {
        value.is_some()
            && item.value.is_some()
            && item.value != value
            && seen != Some(item.version().as_str())
    });
    Settled {
        copies: unseen
            .map(|item| item.as_copy_of(key))
            .into_iter()
            .collect(),
        item: Item {
            edit: Edit {
                at,
                writer: writer.to_owned(),
            },
            knows,
            value,
            from: from.map(str::to_owned),
            copy_of: None,
        },
    }
}

fn meet(a: Item, b: Item) -> (Item, Option<Item>) {
    match (a.knows_all_of(&b), b.knows_all_of(&a)) {
        (true, false) => return (a, None),
        (false, true) => return (b, None),
        (true, true) if a.edit == b.edit => return (a, None),
        _ => {}
    }
    let clash = a.knows_edit(&b.edit) == b.knows_edit(&a.edit);
    let first_wins = if clash {
        a.rank() >= b.rank()
    } else {
        a.knows_edit(&b.edit)
    };
    let (mut winner, loser) = if first_wins { (a, b) } else { (b, a) };
    for (writer, at) in &loser.knows {
        let seen = winner.knows.entry(writer.clone()).or_insert(*at);
        *seen = (*seen).max(*at);
    }
    if winner.copy_of.is_none() {
        winner.copy_of.clone_from(&loser.copy_of);
    }
    let lost =
        clash && winner.edit != loser.edit && loser.value.is_some() && loser.value != winner.value;
    (winner, lost.then_some(loser))
}

#[must_use]
pub fn settle(key: &str, versions: impl IntoIterator<Item = Item>) -> Option<Settled> {
    let mut versions = versions.into_iter();
    let mut item = versions.next()?;
    let mut copies = Vec::new();
    for other in versions {
        let (kept, lost) = meet(item, other);
        item = kept;
        copies.extend(lost.map(|lost| lost.as_copy_of(key)));
    }
    Some(Settled { item, copies })
}

#[must_use]
pub fn own_record<'a>(
    item: &Item,
    mine: Option<&Item>,
    me: &str,
    others: impl IntoIterator<Item = (&'a str, &'a Item)>,
) -> Own {
    let carrier = others
        .into_iter()
        .filter(|(_, other)| other.edit == item.edit && other.knows_all_of(item))
        .map(|(writer, _)| writer)
        .min();
    match (carrier, mine) {
        (None, Some(mine)) if mine == item => Own::Keep,
        (None, _) => Own::Write,
        (Some(_), None) => Own::Nothing,
        (Some(other), Some(mine)) if mine == item && me < other => Own::Keep,
        (Some(_), Some(_)) => Own::Withdraw,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn item(writer: &str, at: i64, knows: &[(&str, i64)], value: Option<&str>) -> Item {
        let mut all: Known = knows.iter().map(|(w, a)| ((*w).to_owned(), *a)).collect();
        all.insert(writer.to_owned(), at);
        Item {
            edit: Edit {
                at,
                writer: writer.to_owned(),
            },
            knows: all,
            value: value.map(|text| json!(text)),
            from: Some(format!("{writer}'s computer")),
            copy_of: None,
        }
    }

    #[test]
    fn a_later_edit_that_saw_the_first_one_replaces_it() {
        let first = item("a", 10, &[], Some("one"));
        let next = item("b", 11, &[("a", 10)], Some("two"));
        for versions in [[first.clone(), next.clone()], [next.clone(), first]] {
            let settled = settle("k", versions).unwrap();
            assert_eq!(settled.item, next);
            assert_eq!(settled.copies, []);
        }
    }

    #[test]
    fn two_edits_that_did_not_see_each_other_are_both_kept() {
        let base = [("a", 5)];
        let one = item("a", 10, &base, Some("one"));
        let two = item("b", 20, &base, Some("two"));
        let settled = settle("k", [one.clone(), two.clone()]).unwrap();
        assert_eq!(settled, settle("k", [two, one.clone()]).unwrap());
        assert_eq!(settled.item.value, Some(json!("two")));
        assert!(settled.item.knows_all_of(&one));
        let [(key, copy)] = settled.copies.as_slice() else {
            panic!("one copy: {settled:?}");
        };
        assert!(valid_key(key) && key != "k");
        assert_eq!(copy.value, Some(json!("one")));
        assert_eq!(copy.from.as_deref(), Some("a's computer"));
        assert_eq!(copy.copy_of.as_deref(), Some("k"));
    }

    #[test]
    fn the_same_text_typed_twice_makes_no_copy() {
        let settled = settle(
            "k",
            [
                item("a", 10, &[], Some("same")),
                item("b", 20, &[], Some("same")),
            ],
        );
        assert_eq!(settled.unwrap().copies, []);
    }

    #[test]
    fn an_edit_outlives_a_deletion_that_never_saw_it() {
        let gone = item("a", 30, &[("a", 5)], None);
        let edit = item("b", 20, &[("a", 5)], Some("kept"));
        let settled = settle("k", [gone, edit.clone()]).unwrap();
        assert_eq!(settled.item.value, edit.value);
        assert_eq!(settled.copies, []);
        let knowing = item("a", 30, &[("a", 5), ("b", 20)], None);
        assert_eq!(settle("k", [edit, knowing]).unwrap().item.value, None);
    }

    #[test]
    fn saving_over_a_version_nobody_saw_here_keeps_that_version() {
        let current = item("b", 20, &[("a", 10)], Some("theirs"));
        let edit = |seen: Option<&str>| {
            edited(
                "k",
                Some(&current),
                seen,
                Some(json!("mine")),
                "a",
                None,
                15,
            )
        };
        let knowing = edit(Some(&current.version()));
        assert_eq!(knowing.copies, []);
        assert_eq!(knowing.item.edit.at, 21);
        assert!(knowing.item.knows_all_of(&current));
        for seen in [None, Some("a.10")] {
            let blind = edit(seen);
            assert_eq!(blind.item, knowing.item);
            assert_eq!(blind.copies[0].1.value, Some(json!("theirs")));
        }
    }

    #[test]
    fn only_one_computer_goes_on_carrying_a_version() {
        let version = item("b", 20, &[("a", 10)], Some("text"));
        let older = item("a", 10, &[], Some("old"));
        let own = |mine: Option<&Item>, me: &str, others: &[(&str, &Item)]| {
            own_record(&version, mine, me, others.iter().copied())
        };
        assert_eq!(own(None, "b", &[("a", &older)]), Own::Write);
        assert_eq!(own(Some(&version), "b", &[("a", &older)]), Own::Keep);
        assert_eq!(own(Some(&older), "a", &[("b", &version)]), Own::Withdraw);
        assert_eq!(own(None, "c", &[("b", &version)]), Own::Nothing);
        assert_eq!(own(Some(&version), "a", &[("b", &version)]), Own::Keep);
        assert_eq!(own(Some(&version), "b", &[("a", &version)]), Own::Withdraw);
    }

    #[test]
    fn items_survive_the_trip_and_nonsense_is_refused() {
        let kept = Item {
            copy_of: Some("k".into()),
            ..item("a", 10, &[("b", 3)], Some("text"))
        };
        assert_eq!(Item::from_value(&kept.to_value()), Some(kept));
        let gone = item("a", 10, &[], None);
        assert_eq!(Item::from_value(&gone.to_value()), Some(gone));
        for bad in [
            json!(null),
            json!({}),
            json!({"e": ["a", 1]}),
            json!({"e": ["a", 0], "k": {"a": 0}}),
            json!({"e": ["a", 5], "k": {"a": 4}}),
            json!({"e": ["a", 5], "k": {"b": 9}}),
            json!({"e": ["../a", 5], "k": {"../a": 5}}),
            json!({"e": ["a", 5, 6], "k": {"a": 5}}),
            json!({"e": ["a", 1e300], "k": {"a": 1e300}}),
        ] {
            assert_eq!(Item::from_value(&bad), None, "{bad}");
        }
    }

    #[test]
    fn record_keys_name_one_plugin_item_and_writer() {
        let key = record_key("notes-chat", "note-7", "w1");
        assert_eq!(parse_record_key(&key), Some(("notes-chat", "note-7", "w1")));
        for bad in [
            "item:notes-chat/note-7",
            "item:notes-chat/note-7/w1/x",
            "item:/note-7/w1",
            "item:notes-chat/Note/w1",
            "item:notes-chat/../w1",
            "send:notes-chat/note-7/w1",
        ] {
            assert_eq!(parse_record_key(bad), None, "{bad}");
        }
    }
}
