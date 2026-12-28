use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_state::actions::Action;
use ardia_state::schedule::{Moment, WallTime, plan};
use ardia_state::windows::{TOAST_ACTION_MS, Toast, ToastKind, next_toast_id};
use ardia_state::{TabId, WindowId};
use ardia_sync::adapters::tabs::SHOW_TAB_ACTION;
use jiff::tz::TimeZone;
use parking_lot::RwLock;

use crate::coordinator::AppCoordinator;

const MINUTE_MS: i64 = 60_000;
const LONGEST_NAP: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub struct Reading {
    pub unix_ms: i64,
    pub zone: TimeZone,
}

impl Reading {
    fn system() -> Self {
        jiff::tz::reset_system_time_zone_cache();
        Reading {
            unix_ms: ardia_state::store::now_ms(),
            zone: TimeZone::system(),
        }
    }

    fn wall(&self, unix_ms: i64) -> WallTime {
        let offset = jiff::Timestamp::from_millisecond(unix_ms)
            .map_or(0, |at| self.zone.to_offset(at).seconds());
        WallTime::at(unix_ms, offset)
    }

    fn nap(&self, minutes: i64) -> Duration {
        let into_the_minute = self.unix_ms.rem_euclid(MINUTE_MS);
        let left = minutes.saturating_mul(MINUTE_MS) - into_the_minute;
        Duration::from_millis(left.max(1).unsigned_abs()).min(LONGEST_NAP)
    }
}

type Clock = Arc<dyn Fn() -> Reading + Send + Sync>;

#[derive(Default)]
pub(crate) struct ScheduledPages {
    clock: RwLock<Option<Clock>>,
    timer: AtomicU64,
}

impl ScheduledPages {
    fn reading(&self) -> Reading {
        let clock = self.clock.read().clone();
        clock.map_or_else(Reading::system, |read| read())
    }
}

impl AppCoordinator {
    pub fn set_wall_clock(&self, reading: impl Fn() -> Reading + Send + Sync + 'static) {
        *self.scheduled_pages.clock.write() = Some(Arc::new(reading));
        self.post_schedule_check();
    }

    pub(crate) fn post_schedule_check(&self) {
        self.post(AppCoordinator::open_due_pages);
    }

    pub(crate) fn open_due_pages(&self) {
        let timer = self.scheduled_pages.timer.fetch_add(1, Ordering::Relaxed) + 1;
        if self.is_shutting_down() || self.holds_windows() {
            return;
        }
        let Some(engine) = crate::sync_engine::ui_bridge::running(self) else {
            return;
        };
        let published = engine.published();
        let Some(device) = published.device_id.filter(|_| published.enabled) else {
            return;
        };
        let reading = self.scheduled_pages.reading();
        let at = Moment {
            device: &device,
            now: reading.wall(reading.unix_ms),
            joined: published.setup_at.map(|at| reading.wall(at)),
        };
        let plan = plan(&self.store().snapshot(), &published.view.scheduled, at);
        let mut opened: BTreeMap<WindowId, Vec<TabId>> = BTreeMap::new();
        for answer in plan.answers {
            match self.dispatch_from_sync(answer) {
                Ok(outcome) => {
                    if let (Some(window), Some(tab)) = (outcome.window, outcome.tab) {
                        opened.entry(window).or_default().push(tab);
                    }
                }
                Err(problem) => log::warn!("a scheduled page couldn't open: {problem}"),
            }
        }
        for (window, tabs) in opened {
            self.say_opened(window, &tabs);
        }
        if let Some(minutes) = plan.minutes_to_next {
            self.check_again_in(reading.nap(minutes), timer);
        }
    }

    fn check_again_in(&self, nap: Duration, timer: u64) {
        let wait = self.clock().sleep("ardia-scheduled-pages", nap);
        let me: Weak<Self> = self.weak();
        self.spawn(async move {
            let _ = wait.await;
            if let Some(app) = me.upgrade()
                && app.scheduled_pages.timer.load(Ordering::Relaxed) == timer
            {
                app.open_due_pages();
            }
        });
    }

    fn say_opened(&self, window: WindowId, tabs: &[TabId]) {
        let Some(last) = tabs.last() else {
            return;
        };
        let title = match tabs.len() {
            1 => ardia_ui::i18n::t("Opened a Scheduled Page").to_owned(),
            count => ardia_ui::i18n::tf(
                "Opened {count} Scheduled Pages",
                &[("count", &count.to_string())],
            ),
        };
        let state = self.store().snapshot();
        let message = match state.tab(last.as_str()) {
            Some(tab) if tabs.len() == 1 => {
                let host = ardia_state::omnibox::url::host_of(&tab.url);
                format!(
                    "{title}\n{}",
                    ardia_state::omnibox::url::display_host(&host)
                )
            }
            _ => title,
        };
        let now = ardia_state::store::now_ms();
        let toast = Toast {
            id: next_toast_id(),
            kind: ToastKind::Info,
            message,
            action: Some(format!("{SHOW_TAB_ACTION}{last}")),
            icon: Some("clock".into()),
            created_at: now,
            expires_at: Some(now + TOAST_ACTION_MS),
        };
        self.dispatch_quietly(Action::PushToast { window, toast });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, zone: &str) -> Reading {
        let zone = TimeZone::get(zone).expect("a zone");
        let unix_ms = text
            .parse::<jiff::Timestamp>()
            .expect("a time")
            .as_millisecond();
        Reading { unix_ms, zone }
    }

    fn wall(reading: &Reading) -> String {
        reading.wall(reading.unix_ms).to_string()
    }

    #[test]
    fn the_wall_time_follows_the_zone_and_its_daylight_saving() {
        for (utc, zone, expected) in [
            ("2026-06-01T04:00:00Z", "Europe/Rome", "2026-06-01T06:00"),
            ("2026-12-01T05:00:00Z", "Europe/Rome", "2026-12-01T06:00"),
            ("2026-03-29T00:59:59Z", "Europe/Rome", "2026-03-29T01:59"),
            ("2026-03-29T01:00:00Z", "Europe/Rome", "2026-03-29T03:00"),
            (
                "2026-06-01T04:00:00Z",
                "America/New_York",
                "2026-06-01T00:00",
            ),
            ("2026-06-01T00:30:00Z", "Asia/Kolkata", "2026-06-01T06:00"),
        ] {
            assert_eq!(wall(&at(utc, zone)), expected, "{utc} in {zone}");
        }
    }

    #[test]
    fn it_naps_to_the_minute_and_never_for_longer_than_one() {
        let reading = |utc| at(utc, "Europe/Rome");
        let nap = |utc, minutes| reading(utc).nap(minutes);
        assert_eq!(nap("2026-06-01T04:00:20Z", 1), Duration::from_secs(40));
        assert_eq!(nap("2026-06-01T04:00:00Z", 1), Duration::from_secs(60));
        assert_eq!(nap("2026-06-01T04:00:20Z", 600), LONGEST_NAP);
        let last = nap("2026-06-01T04:00:59.999Z", 1);
        assert_eq!(last, Duration::from_millis(1));
    }
}
