use super::Shared;
use crate::companion::{CommandAnswers, DeviceCommand};
use ardia_sync_merge::scope::ApplyRecords;
use ardia_sync_merge::{Adapter, ExtractContext, Extraction, IndexMap, IndexSet};
use ardia_sync_protocol::commands::ledger::Waiting;
use ardia_sync_protocol::commands::{COMMAND, TabCommand};
use ardia_sync_protocol::drops::ledger::Chain;
use serde_json::Value;

pub struct CommandsAdapter<'a> {
    pub device: String,
    pub profile: String,
    pub scope: String,
    pub work: Shared,
    pub answers: &'a dyn CommandAnswers,
    pub has_looked: bool,
}

impl CommandsAdapter<'_> {
    fn change<R>(&self, change: impl FnOnce(&mut Waiting) -> R) -> R {
        let mut work = self.work.lock();
        let mut waiting = Waiting::of(&work.commands, &self.scope);
        let result = change(&mut waiting);
        waiting.store(&mut work.commands, &self.scope);
        result
    }

    fn tell(&self, told: Vec<TabCommand>) {
        let told = told.into_iter().map(|asked| DeviceCommand {
            profile: self.profile.clone(),
            asked,
        });
        self.work.lock().told.extend(told);
    }
}

impl Adapter for CommandsAdapter<'_> {
    fn prefix(&self) -> &'static str {
        COMMAND
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let records = Chain {
            cx,
            prefix: COMMAND,
        };
        let (me, answers) = (self.device.as_str(), self.answers);
        let answers = |key: &str| answers.command_answer(key);
        let has_looked = std::mem::replace(&mut self.has_looked, true);
        let settled =
            self.change(|waiting| waiting.settle(me, cx.now, &records, &answers, has_looked));
        self.tell(settled.told);
        let ignored = settled.ignored;
        let unheard = Waiting::of(&self.work.lock().on_disk.commands, &self.scope);
        Some(
            Extraction::of(settled.values)
                .ignoring(move |key| ignored.contains(key) || unheard.awaits(key)),
        )
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        _: &ApplyRecords,
    ) -> bool {
        let news = changed
            .iter()
            .filter_map(|key| Some((key.as_str(), visible.get(key)?)));
        let settled = self.change(|waiting| waiting.hear(news));
        self.tell(settled.told);
        true
    }
}
