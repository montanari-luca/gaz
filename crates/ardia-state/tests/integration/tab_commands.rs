use crate::common::{World, reloaded};
use ardia_state::actions::{Action, PageUpdate};
use ardia_state::model::TabPin;
use ardia_state::tab_commands::{
    AnsweredPage, Command, CommandAnswer, PageAnswer, Stay, Verb, tabs_showing,
};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, ProfileId, TabId, WindowId};

const KEY: &str = "cmd:00000000-0000-4000-8000-000000000001";
const PAGE: &str = "https://page.example/";
const OTHER: &str = "https://other.example/";
const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

fn command(verb: Verb, pages: &[&str]) -> Command {
    Command {
        to: "here".into(),
        from: "there".into(),
        at: NOW,
        verb,
        pages: pages.iter().map(|page| (*page).to_owned()).collect(),
        answer: None,
    }
}

fn answer(
    profile: &ProfileId,
    verb: Verb,
    pages: &[(&str, Option<&TabId>, Option<Stay>)],
) -> CommandAnswer {
    let addresses: Vec<&str> = pages.iter().map(|(url, ..)| *url).collect();
    CommandAnswer {
        key: KEY.into(),
        profile: profile.clone(),
        command: command(verb, &addresses),
        pages: pages
            .iter()
            .map(|(_, tab, stay)| AnsweredPage {
                tab: tab.cloned(),
                answer: PageAnswer {
                    stay: *stay,
                    place: None,
                },
            })
            .collect(),
        now: NOW,
    }
}

fn world(pages: &[&str]) -> (World, Vec<TabId>) {
    let mut w = World::new();
    let window = w.open();
    let tabs = pages.iter().map(|url| w.open_tab(&window, url)).collect();
    (w, tabs)
}

fn in_recently_closed(state: &BrowserState, url: &str) -> usize {
    state
        .closed
        .snapshots()
        .filter(|tab| tab.url == url)
        .count()
}

fn open(state: &BrowserState, url: &str) -> usize {
    state.tabs.values().filter(|tab| tab.url == url).count()
}

fn stays(state: &BrowserState) -> Option<Vec<Option<Stay>>> {
    let answers = state.command_answer(KEY)?;
    Some(answers.into_iter().map(|page| page.stay).collect())
}

#[test]
fn a_closed_tab_goes_to_recently_closed_and_its_answer_is_saved_with_it() {
    let (mut w, tabs) = world(&[PAGE, OTHER]);
    let profile = w.default_profile();
    let asked = answer(&profile, Verb::Close, &[(PAGE, Some(&tabs[0]), None)]);
    let outcome = w.act(Action::AnswerCommand(asked));
    assert!(outcome.changes.persists_session());
    let back = reloaded(&w.state, NOW);
    for state in [&w.state, &back] {
        assert_eq!((open(state, PAGE), open(state, OTHER)), (0, 1));
        assert_eq!(in_recently_closed(state, PAGE), 1);
        assert_eq!(stays(state), Some(vec![None]));
    }
    let window = w.open();
    let again = w.open_tab(&window, PAGE);
    let repeated = answer(&profile, Verb::Close, &[(PAGE, Some(&again), None)]);
    w.act(Action::AnswerCommand(repeated));
    assert_eq!(open(&w.state, PAGE), 1, "a command closes once");
    w.act(Action::ReopenClosed { window: None });
    assert_eq!(open(&w.state, PAGE), 2, "the closed tab can be reopened");
}

#[test]
fn the_last_tab_of_a_window_can_be_closed_and_the_window_stays() {
    let (mut w, tabs) = world(&[PAGE]);
    let windows = w.state.windows.len();
    let profile = w.default_profile();
    let asked = answer(&profile, Verb::Bring, &[(PAGE, Some(&tabs[0]), None)]);
    w.act(Action::AnswerCommand(asked));
    assert_eq!(open(&w.state, PAGE), 0);
    assert_eq!(w.state.windows.len(), windows);
}

#[test]
fn a_private_profile_and_a_broken_answer_change_nothing() {
    let (mut w, tabs) = world(&[PAGE]);
    let private = ProfileId::new("incognito:default");
    let asked = answer(&private, Verb::Close, &[(PAGE, Some(&tabs[0]), None)]);
    assert!(w.try_act(Action::AnswerCommand(asked)).is_err());
    let mut short = answer(
        &w.default_profile(),
        Verb::Close,
        &[(PAGE, Some(&tabs[0]), None)],
    );
    short.pages.clear();
    assert!(w.try_act(Action::AnswerCommand(short)).is_err());
    assert_eq!((open(&w.state, PAGE), stays(&w.state)), (1, None));
}

#[test]
fn old_answers_are_forgotten() {
    let (mut w, _) = world(&[]);
    let profile = w.default_profile();
    let at = |key: &str, now: i64| {
        let asked = answer(&profile, Verb::Close, &[(PAGE, None, Some(Stay::Gone))]);
        Action::AnswerCommand(CommandAnswer {
            key: key.into(),
            now,
            ..asked
        })
    };
    w.act(at("cmd:old", NOW));
    w.act(at("cmd:kept", NOW + 2 * DAY));
    w.act(at("cmd:new", NOW + 31 * DAY));
    let is_kept = |key: &str| w.state.command_answer(key).is_some();
    assert!(!is_kept("cmd:old") && is_kept("cmd:kept") && is_kept("cmd:new"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Open,
    Pinned,
    Moved,
    Closed,
    Elsewhere,
    Private,
}

const SHAPES: [Shape; 6] = [
    Shape::Open,
    Shape::Pinned,
    Shape::Moved,
    Shape::Closed,
    Shape::Elsewhere,
    Shape::Private,
];

fn window_of(w: &mut World, kind: WindowKind, profile: Option<ProfileId>) -> WindowId {
    let opened = w.act(Action::OpenWindow {
        kind,
        profile,
        url: None,
        frame: None,
    });
    opened.window.expect("a window")
}

fn shaped(w: &mut World, shape: Shape, url: &str) -> TabId {
    let tab = match shape {
        Shape::Elsewhere => {
            let work = w.create_profile("Work");
            let window = window_of(w, WindowKind::Main, Some(work));
            w.open_tab(&window, url)
        }
        Shape::Private => {
            let window = window_of(w, WindowKind::Incognito, None);
            w.open_tab(&window, url)
        }
        _ => {
            let home = w.default_profile();
            let window = window_of(w, WindowKind::Main, Some(home));
            w.open_tab(&window, url)
        }
    };
    match shape {
        Shape::Pinned => {
            w.set_pin(&tab, Some(TabPin::Row));
        }
        Shape::Moved => {
            let update = PageUpdate {
                url: Some("https://moved.example/".into()),
                ..PageUpdate::default()
            };
            w.act(Action::UpdatePage {
                tab: tab.clone(),
                update,
            });
        }
        Shape::Closed => {
            w.act(Action::ForgetTabs {
                tabs: vec![tab.clone()],
            });
        }
        _ => {}
    }
    tab
}

#[test]
fn only_an_unpinned_tab_that_still_shows_the_page_here_is_ever_closed() {
    let mut closed = 0;
    let mut kept = 0;
    for first in SHAPES {
        for second in SHAPES {
            for verb in [Verb::Close, Verb::Bring, Verb::Place] {
                for told in [None, Some(Stay::Unsaved), Some(Stay::Gone)] {
                    let mut w = World::new();
                    w.open();
                    let tabs = [shaped(&mut w, first, PAGE), shaped(&mut w, second, OTHER)];
                    let profile = w.default_profile();
                    let before = w.state.clone();
                    let pages = [(PAGE, Some(&tabs[0]), told), (OTHER, Some(&tabs[1]), None)];
                    w.act(Action::AnswerCommand(answer(&profile, verb, &pages)));
                    let case = format!("{first:?} {second:?} {verb:?} {told:?}");
                    let answers = stays(&w.state).expect("an answer");
                    for (at, shape) in [first, second].into_iter().enumerate() {
                        let (url, tab, told) = pages[at];
                        let tab = tab.expect("a tab");
                        let expected = told.or(match shape {
                            Shape::Open => None,
                            Shape::Pinned => Some(Stay::Pinned),
                            _ => Some(Stay::Gone),
                        });
                        assert_eq!(answers[at], expected, "{case}");
                        let was_open = before.tabs.contains_key(tab);
                        let is_open = w.state.tabs.contains_key(tab);
                        let closes = expected.is_none() && verb.closes();
                        assert_eq!(is_open, was_open && !closes, "{case}");
                        let listed = in_recently_closed(&w.state, url);
                        assert_eq!(listed, usize::from(closes), "{case}");
                        if closes {
                            closed += 1;
                        } else {
                            kept += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(closed >= 48 && kept > 500, "{closed} {kept}");
}

#[test]
fn a_page_open_twice_is_named_twice_to_close_both_and_a_pinned_copy_comes_last() {
    let (mut w, tabs) = world(&[PAGE, PAGE, PAGE]);
    w.set_pin(&tabs[2], Some(TabPin::Row));
    let profile = w.default_profile();
    let showing = tabs_showing(&w.state, &profile, PAGE);
    assert_eq!((showing.len(), &showing[2]), (3, &tabs[2]));
    let twice = [(PAGE, Some(&tabs[0]), None), (PAGE, Some(&tabs[0]), None)];
    w.act(Action::AnswerCommand(answer(&profile, Verb::Close, &twice)));
    assert_eq!(stays(&w.state), Some(vec![None, Some(Stay::Gone)]));
    assert_eq!(open(&w.state, PAGE), 2);
}
