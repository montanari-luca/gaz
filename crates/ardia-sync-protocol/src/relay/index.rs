use std::collections::{BTreeMap, HashMap};

use ardia_sync_core::is_tag;
use serde_json::Value;

use super::{MEDIA_LIMIT, Problem};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub size: u64,
    pub made: i64,
    pub damaged: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    scope: String,
    id: String,
    stored: Option<(u64, i64)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    seq: u64,
    epoch: String,
    floor: u64,
    more: bool,
    reset: bool,
    rows: Vec<Row>,
}

impl Page {
    pub fn parse(body: &[u8]) -> Result<Self, Problem> {
        Self::checked(&serde_json::from_slice(body).map_err(|_| Problem::Invalid)?)
            .ok_or(Problem::Invalid)
    }

    fn checked(page: &Value) -> Option<Self> {
        let epoch = page.get("epoch")?.as_str()?;
        if epoch.is_empty() || epoch.len() > 64 {
            return None;
        }
        Some(Self {
            seq: page.get("seq")?.as_u64()?,
            epoch: epoch.to_owned(),
            floor: page.get("floor")?.as_u64()?,
            more: page.get("more")?.as_bool()?,
            reset: page.get("reset")?.as_bool()?,
            rows: page
                .get("files")?
                .as_array()?
                .iter()
                .map(Row::checked)
                .collect::<Option<_>>()?,
        })
    }
}

impl Row {
    fn checked(row: &Value) -> Option<Self> {
        let fields = row.as_array()?;
        let tag = |at: usize| fields.get(at)?.as_str().filter(|tag| is_tag(tag));
        let stored = match fields.as_slice() {
            [_, _] => None,
            [_, _, size, age] => Some((
                size.as_u64()
                    .filter(|size| (1..=MEDIA_LIMIT as u64).contains(size))?,
                age.as_i64().filter(|age| *age >= 0)?,
            )),
            _ => return None,
        };
        Some(Self {
            scope: tag(0)?.to_owned(),
            id: tag(1)?.to_owned(),
            stored,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    chain: String,
    seq: u64,
    epoch: String,
    floor: u64,
    whole: bool,
    scopes: HashMap<String, BTreeMap<String, Entry>>,
}

impl Index {
    pub fn follow(&mut self, chain: &str) {
        if self.chain != chain {
            *self = Self {
                chain: chain.to_owned(),
                ..Self::default()
            };
        }
    }

    pub fn start_over(&mut self) {
        *self = Self {
            chain: std::mem::take(&mut self.chain),
            ..Self::default()
        };
    }

    #[must_use]
    pub fn question(&self) -> Vec<(&'static str, String)> {
        let mut question = vec![("after", self.seq.to_string())];
        if !self.epoch.is_empty() {
            question.push(("epoch", self.epoch.clone()));
        }
        if !self.whole {
            question.push(("listing", self.floor.to_string()));
        }
        question
    }

    pub fn take(&mut self, page: Page, now: i64) -> Result<bool, Problem> {
        let rebuilt = !self.epoch.is_empty() && page.epoch != self.epoch;
        if page.reset || rebuilt && self.seq == 0 {
            self.start_over();
        } else if rebuilt || page.seq < self.seq {
            return Err(Problem::Invalid);
        }
        if page.more && page.seq <= self.seq {
            return Err(Problem::Invalid);
        }
        for row in page.rows {
            let scope = self.scopes.entry(row.scope).or_default();
            match row.stored {
                Some((size, age)) => {
                    let known = scope.get(&row.id).is_some_and(|entry| entry.damaged);
                    scope.insert(
                        row.id,
                        Entry {
                            size,
                            made: now.saturating_sub(age),
                            damaged: known,
                        },
                    );
                }
                None => {
                    scope.remove(&row.id);
                }
            }
        }
        self.seq = page.seq;
        self.epoch = page.epoch;
        self.floor = page.floor;
        self.whole |= !page.more;
        Ok(!page.more)
    }

    pub fn wrote(&mut self, chain: &str, scope: &str, id: &str, size: u64, now: i64) {
        if self.chain == chain && self.whole {
            let entry = Entry {
                size,
                made: now,
                damaged: false,
            };
            self.scopes
                .entry(scope.to_owned())
                .or_default()
                .insert(id.to_owned(), entry);
        }
    }

    pub fn removed(&mut self, chain: &str, scope: &str, ids: &[String]) {
        if self.chain == chain
            && let Some(files) = self.scopes.get_mut(scope)
        {
            for id in ids {
                files.remove(id);
            }
        }
    }

    pub fn reject(&mut self, chain: &str, scope: &str, id: &str) {
        if self.chain == chain
            && let Some(entry) = self
                .scopes
                .get_mut(scope)
                .and_then(|files| files.get_mut(id))
        {
            entry.damaged = true;
        }
    }

    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.whole
    }

    #[must_use]
    pub fn scope(&self, scope: &str) -> Option<Vec<(String, Entry)>> {
        let files = self.scopes.get(scope).into_iter().flatten();
        self.whole
            .then(|| files.map(|(id, entry)| (id.clone(), *entry)).collect())
    }

    #[must_use]
    pub fn seq(&self) -> u64 {
        self.seq
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const PAGE: usize = 1;

    fn tag(n: u64) -> String {
        format!("{:a>26}", char::from(b"bcdef"[usize::try_from(n).unwrap()]))
    }

    #[derive(Clone, Default)]
    struct Store {
        epoch: u64,
        seq: u64,
        floor: u64,
        rows: Vec<(u64, u64, bool)>,
        made: u64,
    }

    impl Store {
        fn answer(&self, question: &[(&str, String)]) -> Page {
            let asked = |name| question.iter().find(|(key, _)| *key == name);
            let after: u64 = asked("after").unwrap().1.parse().unwrap();
            let epoch = format!("e{}", self.epoch);
            let reset = after > self.seq
                || after > 0 && asked("epoch").is_none_or(|(_, known)| *known != epoch)
                || after > 0
                    && asked("listing").map_or(after < self.floor, |(_, seen)| {
                        *seen != self.floor.to_string()
                    });
            let from = if reset { 0 } else { after };
            let mut rows: Vec<_> = self.rows.iter().filter(|row| row.0 > from).collect();
            rows.sort();
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            Page {
                seq: if more { rows[PAGE - 1].0 } else { self.seq },
                epoch,
                floor: self.floor,
                more,
                reset,
                rows: rows
                    .into_iter()
                    .map(|(_, id, gone)| Row {
                        scope: tag(0),
                        id: tag(*id),
                        stored: (!gone).then_some((1, 0)),
                    })
                    .collect(),
            }
        }

        fn moves(&self) -> Vec<Store> {
            let mut next = Vec::new();
            if self.made < 3 {
                let mut stored = self.clone();
                stored.seq += 1;
                stored.rows.push((stored.seq, stored.made, false));
                stored.made += 1;
                next.push(stored);
            }
            for at in 0..self.rows.len() {
                if !self.rows[at].2 {
                    let mut removed = self.clone();
                    removed.seq += 1;
                    removed.rows[at] = (removed.seq, removed.rows[at].1, true);
                    next.push(removed);
                }
            }
            if self.rows.iter().any(|row| row.2) {
                let mut forgetful = self.clone();
                forgetful.rows.retain(|row| !row.2);
                forgetful.floor = forgetful.seq;
                next.push(forgetful);
            }
            if self.epoch == 0 {
                next.push(Store {
                    epoch: 1,
                    ..Store::default()
                });
            }
            next
        }

        fn held(&self) -> BTreeSet<String> {
            let stored = self.rows.iter().filter(|row| !row.2);
            stored.map(|row| tag(row.1)).collect()
        }
    }

    fn known(index: &Index) -> BTreeSet<String> {
        let files = index.scope(&tag(0)).unwrap();
        files.into_iter().map(|(id, _)| id).collect()
    }

    fn settle(mut index: Index, store: &Store) -> Index {
        for _ in 0..12 {
            if index.take(store.answer(&index.question()), 0).unwrap() {
                return index;
            }
        }
        panic!("the listing never ends");
    }

    #[test]
    fn a_device_ends_with_what_the_relay_holds_whatever_happened_between_its_looks() {
        let mut fresh = Index::default();
        fresh.follow("chain");
        let mut seen = BTreeSet::new();
        let mut waiting = vec![(Store::default(), fresh)];
        while let Some((store, index)) = waiting.pop() {
            let key = format!(
                "{:?}",
                (store.epoch, store.seq, store.floor, &store.rows, &index)
            );
            if !seen.insert(key) {
                continue;
            }
            let settled = settle(index.clone(), &store);
            assert_eq!(known(&settled), store.held());
            let mut half = index.clone();
            half.take(store.answer(&half.question()), 0).unwrap();
            for next in store.moves() {
                waiting.push((next.clone(), index.clone()));
                waiting.push((next.clone(), settled.clone()));
                waiting.push((next, half.clone()));
            }
        }
        assert!(seen.len() > 1_000, "{} states", seen.len());
    }

    #[test]
    fn a_page_that_breaks_the_rules_changes_nothing() {
        let good = |files: &str| {
            format!(
                r#"{{"seq":5,"epoch":"e","floor":0,"more":false,"reset":false,"files":[{files}]}}"#
            )
        };
        let (scope, id) = (tag(0), tag(1));
        let mut index = Index::default();
        index.follow("chain");
        let page = Page::parse(good(&format!(r#"["{scope}","{id}",7,30]"#)).as_bytes()).unwrap();
        assert!(index.take(page, 100).unwrap());
        assert_eq!(index.scope(&scope).unwrap()[0].1.made, 70);
        let before = index.clone();
        for body in [
            String::new(),
            "[]".to_owned(),
            good(&format!(r#"["{scope}"]"#)),
            good(&format!(r#"["{scope}","../{id}",7,30]"#)),
            good(&format!(r#"["{scope}","{id}",0,30]"#)),
            good(&format!(r#"["{scope}","{id}",4000001,30]"#)),
            good(&format!(r#"["{scope}","{id}",7,-1]"#)),
            good("").replace("false,\"reset\"", "1,\"reset\""),
            good("").replace("\"e\"", "\"\""),
        ] {
            assert_eq!(
                Page::parse(body.as_bytes()),
                Err(Problem::Invalid),
                "{body}"
            );
        }
        for body in [
            good("").replace('5', "4"),
            good("").replace("\"e\"", "\"other\""),
            good("").replace("false,\"reset\"", "true,\"reset\""),
        ] {
            let page = Page::parse(body.as_bytes()).unwrap();
            assert_eq!(index.take(page, 100), Err(Problem::Invalid), "{body}");
            assert_eq!(index, before);
        }
    }
}
