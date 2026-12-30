use super::cycle::{Mutation, ProfileKey, profile_scope};
use super::state::{Companion, CompanionError, CompanionState, Saved};
use super::view::live_profiles;
use crate::host::Host;
use ardia_sync_merge::{IndexMap, Millis};
use ardia_sync_protocol::schedule::{
    ANSWERS_KEPT, SCHEDULE, Scheduled, Turn, WallTime, listed, turn,
};
use ardia_sync_protocol::tabs::sendable_url;
use serde_json::Value;

pub type Edits = IndexMap<String, ardia_sync_protocol::schedule::Edits>;
pub type Answers = IndexMap<String, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub ms: Millis,
    pub utc_offset_seconds: i32,
}

impl LocalTime {
    fn wall(self) -> WallTime {
        WallTime::at(self.ms, self.utc_offset_seconds)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageToSchedule {
    pub key: String,
    pub is_new: bool,
    pub profile_sync_id: String,
    pub url: String,
    pub title: String,
    pub opens: String,
    pub to: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledPage {
    pub key: String,
    pub profile_sync_id: String,
    pub url: String,
    pub title: String,
    pub opens: String,
    pub to: Option<Vec<String>>,
    pub from_device_id: String,
    pub is_for_here: bool,
    pub is_due: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredPage {
    pub key: String,
    pub opens: String,
}

fn answered(c: &CompanionState, key: &str) -> Option<WallTime> {
    c.answered.get(key).and_then(|at| WallTime::parse(at))
}

fn answer(c: &mut CompanionState, key: &str, opens: WallTime, now: WallTime) -> bool {
    if answered(c, key).is_some_and(|at| at >= opens) {
        return false;
    }
    c.answered
        .retain(|_, at| WallTime::parse(at).is_some_and(|at| now.since(at) < ANSWERS_KEPT));
    c.answered.insert(key.to_owned(), opens.to_string());
    true
}

fn listed_in(c: &CompanionState, scope: &str) -> Vec<(String, Scheduled)> {
    let records = c.scopes.get(scope).map(|state| state.visible(SCHEDULE));
    let edits = c.schedules.get(scope).cloned().unwrap_or_default();
    listed(records.unwrap_or_default(), edits)
}

impl Companion {
    fn takes_part(&self, profile: &str) -> bool {
        self.state()
            .is_some_and(|c| live_profiles(c.scopes.get("app")).contains_key(profile))
    }

    fn lists(&self, profile: &str, key: &str) -> bool {
        self.state().is_some_and(|c| {
            listed_in(c, &profile_scope(profile))
                .iter()
                .any(|(listed, _)| listed == key)
        })
    }

    fn edit_schedule(
        &mut self,
        profile: &str,
        key: String,
        edit: Value,
        host: &dyn Host,
    ) -> Result<Mutation, CompanionError> {
        let c = self.state_mut()?;
        let edits = c.schedules.entry(profile_scope(profile)).or_default();
        let before = edits.insert(key.clone(), edit);
        let saved = self.save(true, host);
        if !saved && let Some(edits) = self.state_mut()?.schedules.get_mut(&profile_scope(profile))
        {
            match before {
                Some(before) => edits.insert(key, before),
                None => edits.shift_remove(&key),
            };
        }
        Ok(Mutation::saved(saved))
    }

    pub fn schedule(
        &mut self,
        page: &PageToSchedule,
        host: &dyn Host,
        now: Millis,
    ) -> Result<Mutation, CompanionError> {
        let from = self.state_mut()?.device.clone();
        let key = if page.is_new {
            format!("{SCHEDULE}{}", page.key)
        } else {
            page.key.clone()
        };
        let is_nowhere = page.to.as_ref().is_some_and(Vec::is_empty);
        let is_known = page.is_new || self.lists(&page.profile_sync_id, &key);
        let Some(opens) = WallTime::parse(&page.opens)
            .filter(|_| !is_nowhere && is_known && sendable_url(&page.url))
            .filter(|_| self.takes_part(&page.profile_sync_id))
        else {
            return Ok(Mutation::REFUSED);
        };
        let page_to_tell = Scheduled {
            url: page.url.clone(),
            title: page.title.clone(),
            opens,
            to: page.to.clone(),
            from,
            made_at: now,
        };
        self.edit_schedule(&page.profile_sync_id, key, page_to_tell.to_value(), host)
    }

    pub fn cancel_schedule(
        &mut self,
        page: &ProfileKey,
        host: &dyn Host,
    ) -> Result<Mutation, CompanionError> {
        self.state_mut()?;
        if !self.lists(&page.profile, &page.key) {
            return Ok(Mutation::REFUSED);
        }
        self.edit_schedule(&page.profile, page.key.clone(), Value::Null, host)
    }

    pub fn scheduled(
        &mut self,
        at: LocalTime,
        host: &dyn Host,
    ) -> Result<Vec<ScheduledPage>, CompanionError> {
        let now = at.wall();
        let c = self.state_mut()?;
        let mut is_changed = c.opens_since.is_none();
        let since = *c.opens_since.get_or_insert(at.ms);
        let joined = WallTime::at(since, at.utc_offset_seconds);
        let profiles = live_profiles(c.scopes.get("app"));
        let mut pages = Vec::new();
        for profile in profiles.keys() {
            for (key, page) in listed_in(c, &profile_scope(profile)) {
                let is_for_here = page.is_for(&c.device);
                let is_due = match turn(page.opens, now, answered(c, &key), Some(joined)) {
                    Turn::Waits(_) => false,
                    Turn::Opens if is_for_here => true,
                    Turn::Opens => continue,
                    Turn::Over => {
                        if is_for_here && (0..ANSWERS_KEPT).contains(&now.since(page.opens)) {
                            is_changed |= answer(c, &key, page.opens, now);
                        }
                        continue;
                    }
                };
                pages.push(ScheduledPage {
                    key,
                    profile_sync_id: profile.clone(),
                    url: page.url,
                    title: page.title,
                    opens: page.opens.to_string(),
                    to: page.to,
                    from_device_id: page.from,
                    is_for_here,
                    is_due,
                });
            }
        }
        pages.sort_by(|a, b| (&a.opens, &a.key).cmp(&(&b.opens, &b.key)));
        if is_changed {
            self.save(true, host);
        }
        Ok(pages)
    }

    pub fn answer_schedules(
        &mut self,
        pages: &[AnsweredPage],
        at: LocalTime,
        host: &dyn Host,
    ) -> Result<Saved, CompanionError> {
        let c = self.state_mut()?;
        for page in pages {
            if let Some(opens) = WallTime::parse(&page.opens) {
                answer(c, &page.key, opens, at.wall());
            }
        }
        Ok(Saved {
            saved: self.save(true, host),
        })
    }
}
