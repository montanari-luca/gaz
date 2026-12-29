use ardia_state::ProfileId;
use ardia_state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use ardia_state::sync_engine::{IndexMap, IndexSet};
use ardia_state::tab_commands::{COMMAND, CommandNotice, TabCommand};
use ardia_sync_protocol::commands::ledger::Waiting;
use serde_json::Value;

use super::CycleContext;
use crate::commands;
use crate::drops::ledger::Chain;
use crate::profile_scope;

pub struct CommandsAdapter {
    cx: CycleContext,
    profile: ProfileId,
    scope: String,
    has_looked: bool,
}

impl CommandsAdapter {
    pub fn new(cx: &CycleContext, profile: &ProfileId) -> Self {
        let link = cx.doc.lock().profiles.get(profile.as_str()).cloned();
        Self {
            cx: cx.clone(),
            profile: profile.clone(),
            scope: link
                .map(|link| profile_scope(&link.sync_id))
                .unwrap_or_default(),
            has_looked: false,
        }
    }

    fn change<R>(&self, change: impl FnOnce(&mut Waiting) -> R) -> R {
        let mut doc = self.cx.doc.lock();
        let mut waiting = commands::waiting(&doc, &self.scope);
        let result = change(&mut waiting);
        commands::keep(&waiting, &mut doc, &self.scope);
        result
    }

    fn tell(&self, told: Vec<TabCommand>) {
        for TabCommand { key, command } in told {
            let notice = CommandNotice {
                key,
                device: self.cx.name_of(&command.to),
                command,
            };
            let profile = self.profile.clone();
            self.cx
                .host
                .post(move |app| app.tell_of_command(&profile, &notice));
        }
    }
}

impl Adapter for CommandsAdapter {
    fn prefix(&self) -> &str {
        COMMAND
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.profile_view(&self.profile)?;
        let me = self.cx.device_id.clone();
        let records = Chain {
            cx,
            prefix: COMMAND,
        };
        let has_looked = !cx.has_overrides() && std::mem::replace(&mut self.has_looked, true);
        let answers = |key: &str| state.command_answer(key);
        let settled =
            self.change(|waiting| waiting.settle(&me, cx.now, &records, &answers, has_looked));
        self.tell(settled.told);
        let ignored = settled.ignored;
        Some(Extraction::of(settled.values).ignoring(move |key| ignored.contains(key)))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _records: &ApplyRecords,
    ) -> bool {
        let news = changed
            .iter()
            .filter_map(|key| Some((key.as_str(), visible.get(key)?)));
        let settled = self.change(|waiting| waiting.hear(news));
        self.tell(settled.told);
        true
    }
}
