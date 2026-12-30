use super::state::{Companion, CompanionState};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Default)]
pub struct OnDisk {
    pub drops: Map<String, Value>,
    pub commands: Map<String, Value>,
}

impl OnDisk {
    pub(super) fn of(state: &CompanionState) -> OnDisk {
        OnDisk {
            drops: state.drops.clone(),
            commands: state.commands.clone(),
        }
    }
}

impl Companion {
    pub(super) fn on_disk(&self) -> OnDisk {
        self.on_disk.clone()
    }

    pub(super) fn holds_unsaved_drops(&self) -> bool {
        let held = self.state().map(|c| &c.drops);
        held.is_some_and(|drops| *drops != self.on_disk.drops)
    }
}
