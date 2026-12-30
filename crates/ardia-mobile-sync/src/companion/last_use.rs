use super::adapters::LocalTab;
use ardia_sync_merge::Millis;
use ardia_sync_merge::last_use::used_at;
use serde_json::Value;
use std::cmp::Reverse;

pub fn put_used_first(
    recent: &mut [&LocalTab],
    told: Option<&Value>,
    now: Millis,
) -> Option<Millis> {
    let told_page = told.and_then(|told| told.pointer("/tabs/0/u")?.as_str());
    let told_at = told.and_then(used_at).filter(|at| *at <= now);
    let used = |tab: &LocalTab| {
        let told_at = told_at.filter(|_| told_page == Some(tab.u.as_str()));
        tab.used.filter(|at| *at <= now).max(told_at)
    };
    let known = recent.iter().enumerate();
    let (at, Reverse(place)) = known
        .filter_map(|(place, tab)| Some((used(tab)?, Reverse(place))))
        .max()?;
    recent.get_mut(..=place)?.rotate_right(1);
    Some(at)
}

#[cfg(test)]
#[path = "last_use_tests.rs"]
mod tests;
