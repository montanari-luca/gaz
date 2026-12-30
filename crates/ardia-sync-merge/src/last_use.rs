use crate::Millis;
use serde_json::Value;

pub const USED_AT: &str = "a";
pub const USE_REST_MS: Millis = 5 * 60_000;
const MINUTE_MS: Millis = 60_000;

pub fn used_at(list: &Value) -> Option<Millis> {
    list.get(USED_AT)?.as_i64()
}

pub fn tell_use(list: &mut Value, told: Option<&Value>, used: Option<Millis>) {
    let Some(fields) = list.as_object_mut() else {
        return;
    };
    fields.shift_remove(USED_AT);
    let Some(used) = used else {
        return;
    };
    let used = used - used.rem_euclid(MINUTE_MS);
    let told_at = told.and_then(|told| {
        let mut others = told.as_object()?.clone();
        let at = others.shift_remove(USED_AT)?.as_i64()?;
        let rests = (used.saturating_sub(at)).saturating_abs() < USE_REST_MS;
        (others == *fields && rests).then_some(at)
    });
    fields.insert(USED_AT.into(), Value::from(told_at.unwrap_or(used)));
}

#[cfg(test)]
#[path = "last_use_tests.rs"]
mod tests;
