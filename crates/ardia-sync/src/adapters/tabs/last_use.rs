use std::collections::HashMap;
use std::sync::Arc;

use ardia_state::sync_engine::last_use::{tell_use, used_at};
use ardia_state::tabs::Tab;
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, ProfileId, TabId};
use serde_json::Value;

use super::listed_tabs;
use crate::adapters::CycleContext;
use crate::host::InFront;

#[derive(Default)]
struct Seen(HashMap<TabId, i64>);

fn page_in_front(state: &BrowserState, profile: &ProfileId, front: &InFront) -> Option<TabId> {
    let window = state.windows.get(&front.window)?;
    let shows = window.kind != WindowKind::Incognito && window.profile_id == *profile;
    let active = window.active_tab_ids.get(profile);
    active.filter(|_| shows).cloned()
}

fn last_use(first: &Tab, seen: Option<i64>, told: Option<&Value>, now: i64) -> i64 {
    let told_first = told.and_then(|told| told["tabs"][0]["u"].as_str());
    let same_page = told.filter(|_| told_first == Some(first.url.as_str()));
    let told_at = same_page.and_then(used_at).filter(|at| *at <= now);
    let known = [Some(first.last_active_at), seen, told_at];
    known.into_iter().flatten().max().unwrap_or_default()
}

pub(super) fn is_in_front(cx: &CycleContext, state: &BrowserState, profile: &ProfileId) -> bool {
    state.settings.continue_from_devices
        && cx
            .host
            .in_front()
            .is_some_and(|front| page_in_front(state, profile, &front).is_some())
}

pub(super) fn tell(
    cx: &CycleContext,
    state: &BrowserState,
    profile: &ProfileId,
    list: &mut Value,
    told: Option<&Value>,
    now: i64,
) {
    let listed = listed_tabs(state, profile);
    let first: Option<&&Arc<Tab>> = listed.first();
    let Some(first) = first.filter(|_| state.settings.continue_from_devices) else {
        return tell_use(list, told, None);
    };
    let used_now = cx.host.in_front().and_then(|front| {
        let idle = i64::try_from(front.idle.as_millis()).unwrap_or(i64::MAX);
        let tab = page_in_front(state, profile, &front)?;
        Some((tab, now.saturating_sub(idle)))
    });
    let slot = format!("last-use:{}", profile.as_str());
    let seen = {
        let mut memory = cx.memory.lock();
        let Seen(seen) = memory.slot::<Seen>(&slot);
        seen.retain(|tab, _| listed.iter().any(|open| open.id == *tab));
        if let Some((tab, at)) = used_now {
            let known = seen.entry(tab).or_insert(at);
            *known = at.max(*known);
        }
        seen.get(&first.id).copied()
    };
    tell_use(list, told, Some(last_use(first, seen, told, now)));
}

#[cfg(test)]
#[path = "last_use_tests.rs"]
mod tests;
