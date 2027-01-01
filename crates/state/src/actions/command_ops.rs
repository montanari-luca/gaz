use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::changes::Topics;
use super::{ActionError, Tx};
use crate::ids::TabId;
use crate::state::BrowserState;
use crate::tab_commands::{
    ANSWERS_KEPT_MS, AnsweredPage, CommandAnswer, PageAnswer, Stay, answers_from_value,
    answers_to_value, shows_page,
};

const ANSWERED: &str = "answeredCommands";

impl BrowserState {
    pub fn command_answer(&self, key: &str) -> Option<Vec<PageAnswer>> {
        let answered = self.persisted.extra.get(ANSWERED)?;
        answers_from_value(answered.get(key)?.get("a")?)
    }
}

impl Tx<'_> {
    fn stays_open(&self, answer: &CommandAnswer, url: &str, tab: Option<&TabId>) -> Option<Stay> {
        match tab {
            Some(tab) if shows_page(self.s, tab, &answer.profile, url) => self
                .s
                .in_pinned_container(tab.as_str())
                .then_some(Stay::Pinned),
            _ => Some(Stay::Gone),
        }
    }

    pub(super) fn answer_command(&mut self, answer: CommandAnswer) -> Result<(), ActionError> {
        if self.s.command_answer(&answer.key).is_some() {
            return Ok(());
        }
        if answer.profile.is_incognito() || answer.pages.len() != answer.command.pages.len() {
            return Err(ActionError::Invalid("no such command to answer"));
        }
        let mut closing: Vec<TabId> = Vec::new();
        let mut taken = HashSet::new();
        let mut answers = Vec::new();
        for (url, AnsweredPage { tab, answer: page }) in
            answer.command.pages.iter().zip(&answer.pages)
        {
            let stay = page.stay.or_else(|| {
                let tab = tab.as_ref().filter(|tab| !taken.contains(*tab));
                self.stays_open(&answer, url, tab)
            });
            if let (None, Some(tab)) = (stay, tab) {
                taken.insert(tab.clone());
                if answer.command.verb.closes() {
                    closing.push(tab.clone());
                }
            }
            answers.push(PageAnswer {
                stay,
                place: page.place.clone().filter(|_| stay.is_none()),
            });
        }
        self.close_tabs_closed_elsewhere(&closing);
        self.keep_answer(answer.key, &answers, answer.now);
        Ok(())
    }

    fn keep_answer(&mut self, key: String, answers: &[PageAnswer], now: i64) {
        let extra = &mut Arc::make_mut(&mut self.s.persisted).extra;
        let mut answered = match extra.shift_remove(ANSWERED) {
            Some(Value::Object(answered)) => answered,
            _ => Map::new(),
        };
        answered.retain(|_, answer| {
            answer
                .get("at")
                .and_then(Value::as_i64)
                .is_some_and(|at| now.abs_diff(at) < ANSWERS_KEPT_MS.unsigned_abs())
        });
        answered.insert(key, json!({ "at": now, "a": answers_to_value(answers) }));
        extra.insert(ANSWERED.to_owned(), Value::Object(answered));
        self.out.changes.note(Topics::BOOKKEEPING, false);
    }
}
