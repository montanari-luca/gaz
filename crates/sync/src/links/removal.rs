use serde_json::{Map, Value};
use state::sync_engine::scope::ScopeState;

use super::theme_angle_key;
use crate::adapters::{
    PROFILE, PROFILE_BACKGROUND, PROFILE_OPEN_TABS, PROFILE_THEME, PROFILE_TOP_APPS, SHARE,
};

fn removal_keys(sync_id: &str) -> Vec<String> {
    let mut keys: Vec<String> = [
        PROFILE,
        SHARE,
        PROFILE_THEME,
        PROFILE_BACKGROUND,
        PROFILE_TOP_APPS,
        PROFILE_OPEN_TABS,
    ]
    .iter()
    .map(|p| format!("{p}{sync_id}"))
    .collect();
    keys.push(theme_angle_key(sync_id));
    keys
}

pub(super) fn live_keys(app: Option<&ScopeState>, sync_id: &str) -> Map<String, Value> {
    removal_keys(sync_id)
        .into_iter()
        .filter_map(|key| {
            let record = app?.records.get(&key)?;
            (!record.v.is_null()).then(|| (key, Value::String(record.h.clone())))
        })
        .collect()
}
