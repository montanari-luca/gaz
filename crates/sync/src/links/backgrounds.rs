use serde_json::Value;
use state::profiles::Profile;

use super::app_value;
use crate::adapters::PROFILE_BACKGROUND;
use crate::store::Scopes;

pub fn background_record(value: Option<&Value>) -> Option<Option<String>> {
    match value?.as_object()?.get("b")? {
        Value::Null => Some(None),
        Value::String(id) => Some(Some(id.clone())),
        _ => None,
    }
}

pub(super) fn shared(scopes: &Scopes, sync_id: &str) -> Option<Option<String>> {
    background_record(app_value(scopes, &format!("{PROFILE_BACKGROUND}{sync_id}")))
}

pub(super) fn newer(scopes: &Scopes, sync_id: &str, profile: &Profile) -> Option<Option<String>> {
    shared(scopes, sync_id).filter(|background| *background != profile.new_tab_background)
}

pub(super) fn arriving(details: &Value, profile: &Profile) -> Option<Option<String>> {
    let background = details.get("background")?.as_str()?;
    profile
        .new_tab_background
        .is_none()
        .then(|| Some(background.to_owned()))
}
