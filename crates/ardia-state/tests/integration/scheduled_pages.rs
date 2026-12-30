use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::common::{World, reloaded};
use ardia_state::actions::Action;
use ardia_state::schedule::{DAY, LATE, Moment, ScheduleAnswer, ScheduledPage, WallTime, plan};
use ardia_state::{BrowserState, ProfileId};

const KEY: &str = "sched:one";
const HERE: &str = "here";
const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 60;

fn page(opens: WallTime, url: &str) -> ScheduledPage {
    ScheduledPage {
        key: KEY.into(),
        page: ardia_state::schedule::Scheduled {
            url: url.into(),
            title: String::new(),
            opens,
            to: None,
            from: "there".into(),
            made_at: 0,
        },
    }
}

fn url_of(opens: WallTime) -> String {
    format!("https://story.example/{opens}")
}

fn at(now: WallTime) -> Moment<'static> {
    Moment {
        device: HERE,
        now,
        joined: None,
    }
}

fn only(profile: &ProfileId, page: ScheduledPage) -> BTreeMap<ProfileId, Vec<ScheduledPage>> {
    BTreeMap::from([(profile.clone(), vec![page])])
}

fn shown(state: &BrowserState, url: &str) -> usize {
    state.tabs.values().filter(|t| t.url == url).count()
}

fn world() -> World {
    let mut w = World::new();
    w.open();
    w
}

#[test]
fn the_page_opens_behind_the_active_tab_and_its_mark_is_saved_with_it() {
    let mut w = world();
    let window = w.open();
    let active = w.active(&window);
    let opens = WallTime::on(1, 6 * HOUR);
    let url = url_of(opens);
    let pages = only(&w.default_profile(), page(opens, &url));
    let early = plan(&w.state, &pages, at(WallTime::on(1, 5 * HOUR)));
    assert!(early.answers.is_empty());
    assert_eq!(early.minutes_to_next, Some(HOUR));
    let due = plan(&w.state, &pages, at(opens));
    let [answer] = due.answers.as_slice() else {
        panic!("one answer: {due:?}");
    };
    let outcome = w.act(answer.clone());
    assert_eq!(outcome.window.as_ref(), Some(&window));
    assert!(outcome.changes.persists_session());
    assert_eq!(w.active(&window), active);
    assert_eq!(shown(&w.state, &url), 1);
    assert_eq!(w.state.schedule_answered(KEY), Some(opens));
    let again = w.act(answer.clone());
    assert_eq!((again.tab, shown(&w.state, &url)), (None, 1));
    let back = reloaded(&w.state, NOW);
    assert_eq!(back.schedule_answered(KEY), Some(opens));
    assert_eq!(shown(&back, &url), 1);
    assert!(plan(&back, &pages, at(opens)).answers.is_empty());
}

#[test]
fn a_profile_no_window_shows_gets_its_own_window() {
    let mut w = world();
    let profile = w.create_profile("Work");
    let opens = WallTime::on(1, 0);
    let pages = only(&profile, page(opens, "https://work.example/"));
    let answer = plan(&w.state, &pages, at(opens)).answers.remove(0);
    let window = w.act(answer).window.expect("a window");
    assert_eq!(w.state.windows[&window].profile_id, profile);
    assert_eq!(w.active_url(&window), "https://work.example/");
}

#[test]
fn a_private_or_missing_profile_opens_nothing_and_is_not_marked() {
    let mut w = world();
    for profile in ["incognito:default", "gone"] {
        let opens = WallTime::on(1, 0);
        let answer = Action::AnswerSchedule(ScheduleAnswer {
            key: KEY.into(),
            opens,
            now: opens,
            page: Some((ProfileId::new(profile), "https://a.example/".into())),
        });
        assert!(w.try_act(answer).is_err(), "{profile}");
        assert_eq!(w.state.schedule_answered(KEY), None);
    }
}

#[test]
fn a_page_for_another_device_and_one_from_before_this_device_joined_stay_closed() {
    let w = world();
    let opens = WallTime::on(1, 0);
    let mut elsewhere = page(opens, "https://a.example/");
    elsewhere.page.to = Some(vec!["there".into()]);
    let pages = only(&w.default_profile(), elsewhere);
    let ignored = plan(&w.state, &pages, at(opens));
    assert!(ignored.answers.is_empty() && ignored.minutes_to_next.is_none());
    let pages = only(&w.default_profile(), page(opens, "https://a.example/"));
    let joined = Moment {
        joined: Some(WallTime::on(1, 1)),
        ..at(WallTime::on(1, 2))
    };
    let answers = plan(&w.state, &pages, joined).answers;
    let passed = |answer: &Action| {
        matches!(
            answer,
            Action::AnswerSchedule(ScheduleAnswer { page: None, .. })
        )
    };
    assert!(answers.len() == 1 && passed(&answers[0]), "{answers:?}");
}

#[test]
fn old_marks_are_forgotten_and_an_ancient_page_asks_for_no_new_one() {
    let mut w = world();
    let mark = |key: &str, day: i64| {
        Action::AnswerSchedule(ScheduleAnswer {
            key: key.into(),
            opens: WallTime::on(day, 0),
            now: WallTime::on(day, 0),
            page: None,
        })
    };
    w.act(mark("sched:old", 1));
    w.act(mark("sched:kept", 50));
    w.act(mark("sched:new", 95));
    let is_marked = |key: &str| w.state.schedule_answered(key).is_some();
    assert!(!is_marked("sched:old") && is_marked("sched:kept") && is_marked("sched:new"));
    let pages = only(
        &w.default_profile(),
        page(WallTime::on(1, 0), "https://a.example/"),
    );
    let ancient = plan(&w.state, &pages, at(WallTime::on(200, 0)));
    assert!(ancient.answers.is_empty());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Answer {
    Opened(WallTime),
    Passed(WallTime),
}

impl Answer {
    fn time(self) -> WallTime {
        match self {
            Answer::Opened(at) | Answer::Passed(at) => at,
        }
    }
}

type History = Vec<Answer>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Power {
    Awake,
    Asleep,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Machine {
    clock: i64,
    record: Option<WallTime>,
    power: Power,
    live: History,
    saved: History,
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Clock(i64),
    Redelivered,
    Edited(WallTime),
    Canceled,
    Saved,
    Slept,
    Woke,
    Quit,
    Crashed,
    Launched,
}

struct Sessions {
    profile: ProfileId,
    states: HashMap<History, BrowserState>,
}

impl Sessions {
    fn new() -> Self {
        let w = world();
        Sessions {
            profile: w.default_profile(),
            states: HashMap::from([(History::new(), w.state)]),
        }
    }

    fn check(&mut self, history: &History, record: WallTime, now: WallTime) -> History {
        let url = url_of(record);
        let pages = only(&self.profile, page(record, &url));
        let mut w = World::new();
        w.state = self.states[history].clone();
        let answers = plan(&w.state, &pages, at(now)).answers;
        let mut next = history.clone();
        for answer in answers {
            let before = shown(&w.state, &url);
            w.act(answer.clone());
            w.act(answer);
            next.push(if shown(&w.state, &url) > before {
                Answer::Opened(record)
            } else {
                Answer::Passed(record)
            });
        }
        assert!(
            plan(&w.state, &pages, at(now)).answers.is_empty(),
            "a second check at the same moment asks for nothing"
        );
        if next != *history && !self.states.contains_key(&next) {
            let state = reloaded(&w.state, NOW);
            assert_eq!(state.schedule_answered(KEY), w.state.schedule_answered(KEY));
            self.states.insert(next.clone(), state);
        }
        next
    }
}

fn judge(machine: &Machine, before: &History, now: WallTime, trail: &str) {
    let live = &machine.live;
    assert!(
        live.windows(2).all(|pair| pair[0].time() < pair[1].time()),
        "each time is answered once and never after a later one: {live:?} {trail}"
    );
    for answer in live.iter().skip(before.len()) {
        let late = now.since(answer.time());
        match answer {
            Answer::Opened(_) => assert!((0..LATE).contains(&late), "{late} {trail}"),
            Answer::Passed(_) => assert!(late >= LATE, "{late} {trail}"),
        }
    }
    if let Some(record) = machine.record
        && now >= record
    {
        assert!(
            live.last().is_some_and(|answer| answer.time() >= record),
            "an awake device opens a page that's due and gives up on a late one: {live:?} {trail}"
        );
    }
}

fn steps(times: &[WallTime]) -> Vec<Step> {
    let mut steps = vec![
        Step::Clock(HOUR),
        Step::Clock(5 * HOUR),
        Step::Clock(23 * HOUR),
        Step::Clock(-HOUR),
        Step::Clock(-9 * HOUR),
        Step::Clock(-DAY),
        Step::Redelivered,
        Step::Canceled,
        Step::Saved,
        Step::Slept,
        Step::Woke,
        Step::Quit,
        Step::Crashed,
        Step::Launched,
    ];
    steps.extend(times.iter().map(|at| Step::Edited(*at)));
    steps
}

fn moved(machine: &Machine, step: Step) -> Option<Machine> {
    let mut next = machine.clone();
    let is_running = machine.power != Power::Quit;
    match step {
        Step::Clock(minutes) => {
            next.clock += minutes;
            if !(0..=4 * DAY).contains(&next.clock) {
                return None;
            }
        }
        Step::Redelivered => machine.record.map(|_| ())?,
        Step::Edited(at) if machine.record != Some(at) => next.record = Some(at),
        Step::Canceled if machine.record.is_some() => next.record = None,
        Step::Saved if is_running && machine.live != machine.saved => {
            next.saved = machine.live.clone();
        }
        Step::Slept if machine.power == Power::Awake => next.power = Power::Asleep,
        Step::Woke if machine.power == Power::Asleep => next.power = Power::Awake,
        Step::Quit if machine.power == Power::Awake => {
            next.saved = machine.live.clone();
            next.power = Power::Quit;
        }
        Step::Crashed if is_running => {
            next.live = machine.saved.clone();
            next.power = Power::Quit;
        }
        Step::Launched if !is_running => next.power = Power::Awake,
        _ => return None,
    }
    Some(next)
}

#[test]
fn every_order_of_sleeps_crashes_edits_and_clock_changes_opens_a_page_at_most_once_in_time() {
    let times = [
        WallTime::on(1, 6 * HOUR),
        WallTime::on(1, 8 * HOUR),
        WallTime::on(2, 6 * HOUR),
    ];
    let steps = steps(&times);
    let mut sessions = Sessions::new();
    let first = Machine {
        clock: DAY + 5 * HOUR,
        record: Some(times[0]),
        power: Power::Awake,
        live: History::new(),
        saved: History::new(),
    };
    let mut seen = HashSet::from([first.clone()]);
    let mut queue = VecDeque::from([first]);
    let mut opened = 0;
    let mut passed = 0;
    while let Some(machine) = queue.pop_front() {
        for step in &steps {
            let Some(mut next) = moved(&machine, *step) else {
                continue;
            };
            let now = WallTime::on(0, next.clock);
            if next.power == Power::Awake {
                let before = next.live.clone();
                if let Some(record) = next.record {
                    next.live = sessions.check(&before, record, now);
                }
                judge(&next, &before, now, &format!("{machine:?} {step:?}"));
                let answered = next.live.iter().skip(before.len());
                for answer in answered {
                    match answer {
                        Answer::Opened(_) => opened += 1,
                        Answer::Passed(_) => passed += 1,
                    }
                }
            }
            if seen.insert(next.clone()) {
                queue.push_back(next);
            }
        }
    }
    assert!(seen.len() > 10_000, "{} states", seen.len());
    assert!(opened > 100 && passed > 100, "{opened} {passed}");
}
