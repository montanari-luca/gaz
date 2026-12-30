use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use ardia_omnibox::safety::clean_title;
use ardia_sync_protocol::commands::{
    OTHERS_KEPT_MS, PageAnswer, Stay, Verb, answers_from_value, answers_to_value,
};
use ardia_sync_protocol::place::Place;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::{
    Delta, OpenRequest, Store, StoreResult, Tab, TabOrigin, TabsData, TabsOutcome, check_id,
    check_url, ids,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub key: String,
    pub space_id: String,
    pub verb: Verb,
    pub pages: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabHere {
    pub id: String,
    pub stay: Option<Stay>,
    pub place: Option<Place>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub outcome: TabsOutcome,
    pub answers: Vec<PageAnswer>,
    pub closed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroughtPage {
    pub url: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub outcome: TabsOutcome,
    pub opened: Vec<String>,
}

pub(crate) fn answered_keys(conn: &Connection) -> StoreResult<HashSet<String>> {
    let mut statement = conn.prepare("SELECT key FROM answered_commands")?;
    let keys = statement.query_map([], |row| row.get(0))?;
    Ok(keys.collect::<Result<_, _>>()?)
}

fn keep_answer(tx: &Transaction<'_>, key: &str, answers: &str, now: i64) -> StoreResult<()> {
    tx.execute(
        "DELETE FROM answered_commands WHERE answered_ms < ?1",
        [now.saturating_sub(OTHERS_KEPT_MS)],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO answered_commands (key, answers, answered_ms) VALUES (?1, ?2, ?3)",
        params![key, answers, now],
    )?;
    Ok(())
}

fn showing<'a>(data: &'a TabsData, space: &str, url: &str) -> Vec<&'a Tab> {
    let mut tabs: Vec<&Tab> = data
        .open
        .iter()
        .filter(|tab| tab.url == url)
        .filter(|tab| {
            let of = data.spaces.space_of(tab.space_id.as_ref());
            of.is_some_and(|of| of == space)
        })
        .collect();
    tabs.sort_by_key(|tab| {
        (
            tab.pinned_key.is_some(),
            Reverse(tab.last_active_ms),
            tab.id.clone(),
        )
    });
    tabs
}

fn answer_of(verb: Verb, tabs: &[&Tab], found: &[TabHere]) -> (Option<String>, PageAnswer) {
    let mut kept = Stay::Gone;
    for tab in tabs {
        let here = found.iter().find(|here| here.id == tab.id);
        let stay = match here {
            _ if !verb.closes() => None,
            _ if tab.pinned_key.is_some() => Some(Stay::Pinned),
            Some(here) => here.stay,
            None => Some(Stay::Unsaved),
        };
        match stay {
            None => {
                let place = here.and_then(|here| here.place.clone());
                return (Some(tab.id.clone()), PageAnswer { stay: None, place });
            }
            Some(why) if kept == Stay::Gone => kept = why,
            Some(_) => {}
        }
    }
    (None, PageAnswer::stays(kept))
}

impl Store {
    #[must_use]
    pub fn tabs_showing(&self, space_id: &str, pages: &[String]) -> Vec<String> {
        let data = self.tabs.read();
        let mut seen = HashSet::new();
        pages
            .iter()
            .filter(|url| seen.insert(url.as_str()))
            .flat_map(|url| showing(&data, space_id, url))
            .map(|tab| tab.id.clone())
            .collect()
    }

    pub fn answer_command(
        &self,
        asked: &Asked,
        found: &[TabHere],
        now: i64,
    ) -> StoreResult<Option<Done>> {
        check_id(&asked.key)?;
        let (outcome, changed, answers, closed) = {
            let mut data = self.tabs.write();
            if !self.answered.lock().insert(asked.key.clone()) {
                return Ok(None);
            }
            let mut taken: Vec<String> = Vec::new();
            let mut answers = Vec::new();
            for url in &asked.pages {
                let mut tabs = showing(&data, &asked.space_id, url);
                tabs.retain(|tab| !taken.contains(&tab.id));
                let (tab, answer) = answer_of(asked.verb, &tabs, found);
                taken.extend(tab);
                answers.push(answer);
            }
            let closing = if asked.verb.closes() {
                taken
            } else {
                Vec::new()
            };
            let before = data.clone();
            let mut delta = Delta::default();
            if !closing.is_empty() {
                data.archive_tabs(&closing, true, now, &mut delta);
            }
            let (key, text) = (asked.key.clone(), answers_to_value(&answers).to_string());
            let kept = self.persist_with(&delta, move |tx| keep_answer(tx, &key, &text, now));
            if let Err(problem) = kept {
                *data = before;
                self.answered.lock().remove(&asked.key);
                return Err(problem);
            }
            let changed = !delta.is_empty();
            let outcome = self.outcome_of(&data, delta, None, Vec::new(), changed, None);
            (outcome, changed, answers, closing.len())
        };
        Ok(Some(Done {
            outcome: self.emit_if_changed(outcome, changed),
            answers,
            closed,
        }))
    }

    pub fn command_answer(&self, key: &str) -> StoreResult<Option<Vec<PageAnswer>>> {
        if !self.answered.lock().contains(key) {
            return Ok(None);
        }
        self.db.writer().flush()?;
        let text: Option<String> = self.db.read(|conn| {
            let mut statement =
                conn.prepare_cached("SELECT answers FROM answered_commands WHERE key = ?1")?;
            Ok(statement.query_row([key], |row| row.get(0)).optional()?)
        })?;
        Ok(text
            .and_then(|text| serde_json::from_str(&text).ok())
            .and_then(|value| answers_from_value(&value)))
    }

    pub fn bring_tabs(
        &self,
        pages: &[BroughtPage],
        space_id: &str,
        now: i64,
    ) -> StoreResult<Brought> {
        check_id(space_id)?;
        for page in pages {
            check_url(&page.url)?;
        }
        let (outcome, changed, opened) = {
            let mut data = self.tabs.write();
            let mut here: HashMap<&str, usize> = HashMap::new();
            let mut delta = Delta::default();
            let mut opened = Vec::new();
            for page in pages {
                let open = here
                    .entry(page.url.as_str())
                    .or_insert_with(|| showing(&data, space_id, &page.url).len());
                if *open > 0 {
                    *open = open.saturating_sub(1);
                    continue;
                }
                let request = OpenRequest {
                    title: Some(clean_title(&page.title)),
                    selecting: false,
                    space_id: Some(space_id.to_owned()),
                    ..OpenRequest::new(page.url.clone(), TabOrigin::Sync)
                };
                let tab = data.open_tab(&request, now, ids::new_tab_id(), &mut delta);
                opened.push(tab.id);
            }
            let (outcome, changed) =
                self.commit_delta(&data, delta, None, opened.clone(), false, None)?;
            (outcome, changed, opened)
        };
        Ok(Brought {
            outcome: self.emit_if_changed(outcome, changed),
            opened,
        })
    }
}
