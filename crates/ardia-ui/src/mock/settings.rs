use super::{HostCall, MockUiHost};

impl MockUiHost {
    pub fn set_settings_value(
        &self,
        query: crate::settings::data::SettingsQuery,
        value: serde_json::Value,
    ) {
        let mut recorded = self.recorded.lock();
        recorded.settings_revision += 1;
        let revision = recorded.settings_revision;
        recorded.settings_revisions.insert(query.clone(), revision);
        recorded.settings_values.insert(query, value);
    }

    pub fn reply_to_settings(&self, variant: &str, value: serde_json::Value) {
        self.recorded
            .lock()
            .settings_replies
            .push((variant.to_owned(), Ok(value)));
    }

    pub fn refuse_settings(&self, variant: &str, problem: &str) {
        self.recorded
            .lock()
            .settings_replies
            .push((variant.to_owned(), Err(problem.to_owned())));
    }

    pub fn hold_settings(&self) {
        self.recorded.lock().settings_held = Some(Vec::new());
    }

    pub fn answer_held_settings(&self, at: usize, answer: Result<serde_json::Value, String>) {
        if let Some(held) = &mut self.recorded.lock().settings_held {
            let _ = held.remove(at).send(answer);
        }
    }

    pub fn settings_calls(&self) -> Vec<crate::settings::data::SettingsCall> {
        self.recorded
            .lock()
            .calls
            .iter()
            .filter_map(|call| match call {
                HostCall::Settings(call) => Some(call.clone()),
                _ => None,
            })
            .collect()
    }
}
