use std::sync::Arc;

use serde_json::Value;

use super::changes::Topics;
use super::{ActionError, NewTab, Tx};
use crate::ids::ProfileId;
use crate::schedule::{ANSWERS_KEPT, ScheduleAnswer, WallTime};
use crate::state::BrowserState;
use crate::windows::WindowKind;

const ANSWERED: &str = "answeredSchedules";

impl BrowserState {
    pub fn schedule_answered(&self, key: &str) -> Option<WallTime> {
        let answers = self.persisted.extra.get(ANSWERED)?;
        WallTime::parse(answers.get(key)?.as_str()?)
    }
}

impl Tx<'_> {
    pub(super) fn answer_schedule(&mut self, answer: ScheduleAnswer) -> Result<(), ActionError> {
        let ScheduleAnswer {
            key,
            opens,
            now,
            page,
        } = answer;
        if self.s.schedule_answered(&key).is_some_and(|at| at >= opens) {
            return Ok(());
        }
        if let Some((profile, url)) = page {
            self.open_scheduled(profile, url)?;
        }
        let extra = &mut Arc::make_mut(&mut self.s.persisted).extra;
        let mut answers = match extra.shift_remove(ANSWERED) {
            Some(Value::Object(answers)) => answers,
            _ => serde_json::Map::new(),
        };
        answers.retain(|_, at| {
            at.as_str()
                .and_then(WallTime::parse)
                .is_some_and(|at| now.since(at) < ANSWERS_KEPT)
        });
        answers.insert(key, Value::String(opens.to_string()));
        extra.insert(ANSWERED.to_owned(), Value::Object(answers));
        self.out.changes.note(Topics::BOOKKEEPING, false);
        Ok(())
    }

    fn open_scheduled(&mut self, profile: ProfileId, url: String) -> Result<(), ActionError> {
        if profile.is_incognito() || !self.s.profiles.contains_key(&profile) {
            return Err(ActionError::Invalid("no profile to open the page in"));
        }
        let shows = |w: &&crate::ids::WindowId| {
            let window = self.s.windows.get(*w);
            window.is_some_and(|w| w.profile_id == profile)
        };
        let window = self
            .s
            .main_window_for(Some(&profile))
            .filter(shows)
            .cloned();
        let Some(window) = window else {
            let window = self.open_window(WindowKind::Main, Some(profile), Some(url), None)?;
            self.out.tab = self.s.active_tab(window.as_str()).map(|t| t.id.clone());
            return Ok(());
        };
        let tab = NewTab {
            url: Some(url),
            profile: Some(profile),
            background: true,
            ..NewTab::default()
        };
        self.out.tab = Some(self.new_tab(&window, tab)?);
        self.out.window = Some(window);
        Ok(())
    }
}
