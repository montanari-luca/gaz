use std::collections::BTreeMap;

use ardia_omnibox::open_later::Day;
pub use ardia_sync_protocol::schedule::{
    ANSWERS_KEPT, DAY, Edits, LATE, OPENS_SCHEDULES, SCHEDULE, Scheduled, Turn, WallTime, turn,
};

use crate::actions::Action;
use crate::ids::ProfileId;
use crate::state::BrowserState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageToOpen {
    pub url: String,
    pub title: String,
    pub opens: WallTime,
    pub to: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledPage {
    pub key: String,
    pub page: Scheduled,
}

#[derive(Clone, Copy, Debug)]
pub struct Moment<'a> {
    pub device: &'a str,
    pub now: WallTime,
    pub joined: Option<WallTime>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleAnswer {
    pub key: String,
    pub opens: WallTime,
    pub now: WallTime,
    pub page: Option<(ProfileId, String)>,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub answers: Vec<Action>,
    pub minutes_to_next: Option<i64>,
}

pub fn plan(
    state: &BrowserState,
    pages: &BTreeMap<ProfileId, Vec<ScheduledPage>>,
    at: Moment,
) -> Plan {
    let mut plan = Plan::default();
    let mut due = Vec::new();
    let all = pages.iter().flat_map(|(profile, pages)| {
        let here = pages.iter().filter(|page| page.page.is_for(at.device));
        here.map(move |page| (profile, page))
    });
    for (profile, ScheduledPage { key, page }) in all {
        let answered = state.schedule_answered(key);
        let open = match turn(page.opens, at.now, answered, at.joined) {
            Turn::Waits(minutes) => {
                let next = plan.minutes_to_next.get_or_insert(minutes);
                *next = minutes.min(*next);
                continue;
            }
            Turn::Opens => Some((profile.clone(), page.url.clone())),
            Turn::Over => {
                let is_known = answered.is_some_and(|answered| answered >= page.opens);
                if is_known || !(0..ANSWERS_KEPT).contains(&at.now.since(page.opens)) {
                    continue;
                }
                None
            }
        };
        due.push((page.opens, key, open));
    }
    due.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    plan.answers = due
        .into_iter()
        .map(|(opens, key, page)| {
            Action::AnswerSchedule(ScheduleAnswer {
                key: key.clone(),
                opens,
                now: at.now,
                page,
            })
        })
        .collect();
    plan
}

pub fn next_time(day: Day, minute: i64, now: WallTime) -> Option<WallTime> {
    let on = |days: i64| WallTime::on(now.day() + days, minute);
    let is_ahead = |at: &WallTime| at.since(now) > 0;
    match day {
        Day::Today => Some(on(0)).filter(is_ahead),
        Day::Tomorrow => Some(on(1)),
        Day::Soonest => [on(0), on(1)].into_iter().find(is_ahead),
        Day::Weekday(day) => {
            let days = (day - now.weekday()).rem_euclid(7);
            [on(days), on(days + 7)].into_iter().find(is_ahead)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_and_a_time_name_the_next_such_moment() {
        let now = WallTime::parse("2026-12-28T06:00").expect("a Monday morning");
        for (day, minute, expected) in [
            (Day::Today, 361, Some("2026-12-28T06:01")),
            (Day::Today, 360, None),
            (Day::Tomorrow, 360, Some("2026-12-29T06:00")),
            (Day::Soonest, 361, Some("2026-12-28T06:01")),
            (Day::Soonest, 360, Some("2026-12-29T06:00")),
            (Day::Weekday(0), 361, Some("2026-12-28T06:01")),
            (Day::Weekday(0), 360, Some("2027-01-04T06:00")),
            (Day::Weekday(6), 0, Some("2027-01-03T00:00")),
        ] {
            let at = next_time(day, minute, now).map(|at| at.to_string());
            assert_eq!(at.as_deref(), expected, "{day:?} {minute}");
        }
    }
}
