use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ardia_app::scheduled_pages::Reading;
use ardia_app::sync_engine::ui_bridge;
use ardia_state::ProfileId;
use ardia_state::schedule::{PageToOpen, WallTime};
use ardia_ui::sync_api::{SyncAction, SyncAnswer};
use jiff::tz::TimeZone;

use crate::control_areas::Rig;
use crate::control_sending::{cycle, turn_on};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;

struct Desk {
    rig: Rig,
    wall: Arc<AtomicI64>,
    passed: Arc<AtomicU64>,
    started: Instant,
    midnight: i64,
    _folder: tempfile::TempDir,
}

impl Desk {
    fn open(zone: &str) -> Desk {
        let mut rig = Rig::new();
        let (folder, _) = turn_on(&mut rig);
        let zone = TimeZone::get(zone).expect("a zone");
        let today = jiff::Timestamp::now().to_zoned_datetime(zone.clone());
        let midnight = today
            .tomorrow()
            .and_then(|day| day.start_of_day())
            .expect("a day")
            .timestamp()
            .as_millisecond();
        let wall = Arc::new(AtomicI64::new(midnight));
        let reading = wall.clone();
        rig.app.set_wall_clock(move || Reading {
            unix_ms: reading.load(Ordering::Relaxed),
            zone: zone.clone(),
        });
        let mut desk = Desk {
            rig,
            wall,
            passed: Arc::default(),
            started: Instant::now(),
            midnight,
            _folder: folder,
        };
        desk.let_time_pass(Duration::ZERO);
        desk
    }

    fn let_time_pass(&mut self, by: Duration) {
        let by = u64::try_from(by.as_millis()).expect("a short time");
        self.passed.fetch_add(by, Ordering::Relaxed);
        let (started, passed) = (self.started, self.passed.clone());
        let since = move || Duration::from_millis(passed.load(Ordering::Relaxed));
        self.rig.app.set_clock(move || started + since());
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..12 {
            self.rig.app.pump();
            self.rig.app.poll_parked();
        }
    }

    fn set_wall(&mut self, after_midnight: i64) {
        let at = self.midnight + after_midnight;
        self.wall.store(at, Ordering::Relaxed);
    }

    fn wake_at(&mut self, after_midnight: i64) {
        self.set_wall(after_midnight);
        self.rig.app.on_system_wake();
        self.settle();
    }

    fn schedule(&mut self, url: &str, offset_seconds: i32, after_midnight: i64) {
        let at = self.midnight + after_midnight;
        let page = PageToOpen {
            url: url.into(),
            title: String::new(),
            opens: WallTime::at(at, offset_seconds),
            to: None,
        };
        let action = SyncAction::OpenLater {
            profile: ProfileId::default_profile(),
            key: None,
            page,
        };
        let mut asked = ui_bridge::action(&self.rig.app, action);
        let answer = self.rig.until("the page to be scheduled", |_| {
            asked.try_recv().ok().flatten()
        });
        assert!(matches!(answer, SyncAnswer::Flag(true)), "{answer:?}");
        self.settle();
    }

    fn tabs(&self, url: &str) -> usize {
        let state = self.rig.app.store().snapshot();
        state.tabs.values().filter(|tab| tab.url == url).count()
    }
}

#[test]
fn a_scheduled_page_opens_once_when_its_minute_comes_and_says_so() {
    let mut desk = Desk::open("Asia/Kolkata");
    let url = "https://morning.example/";
    desk.schedule(url, 19_800, 6 * HOUR);
    desk.wake_at(6 * HOUR - 30_000);
    assert_eq!(desk.tabs(url), 0, "half a minute early");
    desk.set_wall(6 * HOUR);
    desk.let_time_pass(Duration::from_secs(29));
    assert_eq!(desk.tabs(url), 0, "the timer isn't due yet");
    desk.let_time_pass(Duration::from_secs(1));
    assert_eq!(desk.tabs(url), 1, "the timer opened it");
    let state = desk.rig.app.store().snapshot();
    let toasts = state.windows.values().flat_map(|w| &w.chrome.toasts);
    let said: Vec<&str> = toasts.map(|toast| toast.message.as_str()).collect();
    assert_eq!(said, ["Opened a Scheduled Page\nmorning.example"]);

    cycle(&mut desk.rig);
    for hour in [7, 5, 6, 23, 0] {
        desk.wake_at(hour * HOUR);
        assert_eq!(desk.tabs(url), 1, "again at {hour}");
    }
}

#[test]
fn a_device_that_was_away_opens_the_page_within_a_day_and_never_later() {
    let mut desk = Desk::open("Asia/Kolkata");
    let (soon, late) = ("https://soon.example/", "https://late.example/");
    desk.schedule(soon, 19_800, 6 * HOUR);
    desk.wake_at(29 * HOUR + 59 * MINUTE);
    assert_eq!(desk.tabs(soon), 1, "a minute before a day has passed");

    desk.schedule(late, 19_800, 31 * HOUR);
    desk.wake_at(55 * HOUR);
    assert_eq!(desk.tabs(late), 0, "a day has passed");
    desk.wake_at(31 * HOUR);
    assert_eq!(desk.tabs(late), 0, "a clock set back doesn't bring it back");
}
