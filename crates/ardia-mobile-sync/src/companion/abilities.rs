use crate::js;
use ardia_sync_protocol::commands::TAKES_COMMANDS;
use ardia_sync_protocol::drops::TAKES_DROPS;
use ardia_sync_protocol::schedule::OPENS_SCHEDULES;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const TAKES_SENT_TABS: &str = "send";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Abilities {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub opens_schedules: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub takes_drops: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub takes_commands: bool,
}

pub fn has_feature(device: &Value, feature: &str) -> bool {
    js::field(device, "f")
        .and_then(Value::as_array)
        .is_some_and(|f| f.iter().any(|x| x == feature))
}

impl Abilities {
    #[must_use]
    pub fn of(device: &Value) -> Abilities {
        Abilities {
            opens_schedules: has_feature(device, OPENS_SCHEDULES),
            takes_drops: has_feature(device, TAKES_DROPS),
            takes_commands: has_feature(device, TAKES_COMMANDS),
        }
    }

    pub(crate) fn features(self) -> Vec<&'static str> {
        let mut features = vec![TAKES_SENT_TABS];
        features.extend(self.opens_schedules.then_some(OPENS_SCHEDULES));
        features.extend(self.takes_drops.then_some(TAKES_DROPS));
        features.extend(self.takes_commands.then_some(TAKES_COMMANDS));
        features
    }
}
