use crate::commands::CLOCKS_DIFFER_MS;
use crate::tabs::sendable_url;

pub const OFFERED_FOR_MS: i64 = 15 * 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastUse<'a> {
    pub device_id: &'a str,
    pub used_at: Option<i64>,
    pub first_page: Option<&'a str>,
}

fn is_recent(used_at: i64, now: i64) -> bool {
    (-CLOCKS_DIFFER_MS..=OFFERED_FOR_MS).contains(&now.saturating_sub(used_at))
}

pub fn used_last<'a, D>(
    devices: &'a [D],
    last_use: impl Fn(&'a D) -> LastUse<'a>,
    now: i64,
    used_here_at: impl Fn(&str) -> Option<i64>,
) -> Option<&'a D> {
    let recent = devices.iter().filter_map(|device| {
        let seen = last_use(device);
        let used_at = seen.used_at.filter(|at| is_recent(*at, now))?;
        Some((used_at, seen, device))
    });
    let (used_at, seen, device) = recent.max_by_key(|(at, seen, _)| (*at, seen.device_id))?;
    let page = seen.first_page.filter(|page| sendable_url(page))?;
    let used_here_since = used_here_at(page).is_some_and(|here| here >= used_at);
    (!used_here_since).then_some(device)
}

#[cfg(test)]
#[path = "pick_up_tests.rs"]
mod tests;
