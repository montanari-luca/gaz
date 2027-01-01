use std::collections::BTreeMap;

use serde_json::Value;

use super::{Item, MOST_ITEM_BYTES, MOST_TOTAL_BYTES, Own, own_record, settle};

pub type Records = BTreeMap<String, BTreeMap<String, Item>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaysHere {
    TooLong,
    NoRoom,
}

impl StaysHere {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TooLong => "tooLong",
            Self::NoRoom => "noRoom",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outgoing {
    pub values: Vec<(String, Value)>,
    pub withdrawn: Vec<String>,
    pub stays: BTreeMap<String, StaysHere>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pile {
    pub writer: String,
    pub items: BTreeMap<String, Item>,
}

fn size_of(value: &Value) -> usize {
    serde_json::to_string(value).map_or(usize::MAX, |text| text.len())
}

impl Pile {
    #[must_use]
    pub fn news(&self, records: &Records) -> Vec<(String, Item)> {
        let mut news = BTreeMap::new();
        let mut order = Vec::new();
        for key in records.keys() {
            self.take_in(key, None, records, &mut news, &mut order);
        }
        order
            .into_iter()
            .filter_map(|key| Some((key.clone(), news.remove(&key)?)))
            .collect()
    }

    fn take_in(
        &self,
        key: &str,
        copy: Option<Item>,
        records: &Records,
        news: &mut BTreeMap<String, Item>,
        order: &mut Vec<String>,
    ) {
        let here = news.get(key).or_else(|| self.items.get(key)).cloned();
        let versions = here
            .iter()
            .cloned()
            .chain(
                records
                    .get(key)
                    .into_iter()
                    .flat_map(|r| r.values().cloned()),
            )
            .chain(copy);
        let Some(settled) = settle(key, versions) else {
            return;
        };
        for (key, copy) in settled.copies {
            self.take_in(&key, Some(copy), records, news, order);
        }
        if here.as_ref() != Some(&settled.item) {
            news.insert(key.to_owned(), settled.item);
            order.push(key.to_owned());
        }
    }

    #[must_use]
    pub fn is_shared(&self, records: &Records) -> bool {
        records.iter().any(|(key, versions)| {
            let used = |item: &Item| item.knows.get(&self.writer).copied().unwrap_or(0);
            versions
                .values()
                .any(|item| used(item) > self.items.get(key).map_or(0, used))
        })
    }

    #[must_use]
    pub fn under_a_new_name(&self, writer: &str, records: &Records) -> Vec<(String, Item)> {
        let unsent = |key: &str, item: &Item| {
            item.edit.writer == self.writer
                && !records
                    .get(key)
                    .is_some_and(|versions| versions.values().any(|v| v.edit == item.edit))
        };
        self.items
            .iter()
            .filter(|(key, item)| unsent(key, item))
            .map(|(key, item)| {
                let mut item = item.clone();
                writer.clone_into(&mut item.edit.writer);
                item.knows.insert(writer.to_owned(), item.edit.at);
                (key.clone(), item)
            })
            .collect()
    }

    #[must_use]
    pub fn outgoing(&self, records: &Records) -> Outgoing {
        let mut out = Outgoing::default();
        let mut room = MOST_TOTAL_BYTES;
        let mut waiting = Vec::new();
        for (key, versions) in records {
            for (writer, version) in versions {
                if *writer != self.writer || !self.items.contains_key(key) {
                    room = room.saturating_sub(size_of(&version.to_value()));
                }
            }
        }
        for (key, item) in &self.items {
            let versions = records.get(key);
            let mine = versions.and_then(|versions| versions.get(&self.writer));
            let others = versions
                .into_iter()
                .flatten()
                .filter(|(writer, _)| **writer != self.writer)
                .map(|(writer, item)| (writer.as_str(), item));
            match own_record(item, mine, &self.writer, others) {
                Own::Nothing => {}
                Own::Withdraw => out.withdrawn.push(key.clone()),
                Own::Keep | Own::Write => waiting.push((key, item, mine)),
            }
        }
        waiting.sort_by_key(|(_, item, mine)| {
            (item.copy_of.is_none(), mine.is_none(), item.edit.clone())
        });
        for (key, item, mine) in waiting {
            let value = item.to_value();
            let size = size_of(&value);
            let must_go = item.copy_of.is_some() || item.value.is_none();
            let stays = if size > MOST_ITEM_BYTES {
                Some(StaysHere::TooLong)
            } else {
                (size > room && !must_go).then_some(StaysHere::NoRoom)
            };
            if let Some(why) = stays {
                out.stays.insert(key.clone(), why);
                if let Some(mine) = mine {
                    let value = mine.to_value();
                    room = room.saturating_sub(size_of(&value));
                    out.values.push((key.clone(), value));
                }
                continue;
            }
            room = room.saturating_sub(size);
            out.values.push((key.clone(), value));
        }
        out
    }
}
