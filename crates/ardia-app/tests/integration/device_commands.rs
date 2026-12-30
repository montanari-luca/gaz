use std::time::Duration;

use ardia_app::sync_engine::ui_bridge;
use ardia_engine::mock::MockCall;
use ardia_engine::{
    BrowserEngine as _, EngineEvent, EngineTabId, PageMessage, TabCommand as PageCommand,
};
use ardia_state::actions::{Action, NewTab};
use ardia_state::downloads::Download;
use ardia_state::sync_api::RemoteTabs;
use ardia_state::tab_commands::{
    AnsweredPage, CommandAnswer, PageAnswer, Stay, TabCommand, Verb, tabs_showing,
};
use ardia_state::windows::WindowKind;
use ardia_state::{BrowserState, BrowserStore, ProfileId, TabId, WindowId};
use ardia_sync::adapters::tabs::Place;
use ardia_sync::commands::new_key;
use ardia_ui::sync_api::{SyncAction, SyncAnswer};
use serde_json::{Value, json};

use crate::control_areas::Rig;
use crate::control_sending::{Other, cycle, turn_on};

const PLAIN: &str = "https://plain.example/";
const FORM: &str = "https://form.example/";
const ASKS: &str = "https://asks.example/";
const PINNED: &str = "https://pinned.example/";
const SILENT: &str = "https://silent.example/";
const MOVED: &str = "https://moved.example/";

fn home() -> ProfileId {
    ProfileId::default_profile()
}

fn device_of(rig: &Rig) -> String {
    let engine = ui_bridge::running(&rig.app).expect("sync runs");
    engine.published().device_id.expect("a device id")
}

fn pump(rig: &Rig) {
    for _ in 0..12 {
        rig.app.pump();
        rig.app.poll_parked();
    }
}

fn state(rig: &Rig) -> std::sync::Arc<BrowserState> {
    rig.app.store().snapshot()
}

fn window(rig: &Rig) -> WindowId {
    let state = state(rig);
    state
        .main_window_for(Some(&home()))
        .cloned()
        .expect("a window")
}

fn open(rig: &Rig, url: &str) -> TabId {
    let window = window(rig);
    let tab = NewTab {
        url: Some(url.into()),
        ..NewTab::default()
    };
    let made = rig.app.dispatch_action(Action::NewTab { window, tab });
    pump(rig);
    made.expect("opened").tab.expect("a tab")
}

fn showing(state: &BrowserState, url: &str) -> usize {
    tabs_showing(state, &home(), url).len()
}

fn toasts(rig: &Rig) -> Vec<String> {
    let state = state(rig);
    let windows = state.windows.values();
    windows
        .flat_map(|w| w.chrome.toasts.iter().map(|toast| toast.message.clone()))
        .collect()
}

fn joined(rig: &mut Rig) -> (tempfile::TempDir, Other) {
    let (folder, path) = turn_on(rig);
    let other = Other::joining(rig, &path, "Studio");
    rig.until("the other device to be known", |rig| {
        other.engine.run_cycle_now(false, false);
        cycle(rig);
        let targets = other.engine.published().view.send_targets;
        (targets.get(&home()).map(Vec::len) == Some(1)).then_some(())
    });
    (folder, other)
}

fn ask(rig: &mut Rig, other: &Other, verb: Verb, pages: &[&str]) -> String {
    let key = new_key();
    let pages: Vec<String> = pages.iter().map(|page| (*page).to_owned()).collect();
    let device = device_of(rig);
    let is_asked = other
        .engine
        .send_command(&home(), &device, verb, &pages, key.clone());
    assert!(is_asked);
    other.engine.run_cycle_now(false, false);
    key
}

fn answered(rig: &mut Rig, key: &str) -> Vec<PageAnswer> {
    cycle(rig);
    rig.until("the command to be answered", |rig| {
        state(rig).command_answer(key)
    })
}

#[test]
fn another_device_closes_only_the_tabs_that_lose_nothing_and_hears_why_the_rest_stayed() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let plain = open(&rig, PLAIN);
    let form = open(&rig, FORM);
    let asks = open(&rig, ASKS);
    let pinned = open(&rig, PINNED);
    let silent = open(&rig, SILENT);
    rig.app
        .dispatch_action(Action::SetPin {
            tab: pinned.clone(),
            pin: Some(ardia_state::model::TabPin::Row),
        })
        .expect("pinned");
    let page_of = |tab: &TabId| rig.app.engine_tab(tab).expect("a page");
    rig.engine
        .set_asks_before_leaving(page_of(&asks), true)
        .expect("asks");
    let (form_page, silent_page) = (page_of(&form), page_of(&silent));
    rig.engine.set_evaluator(move |page, code| {
        let asks_for_work = code.contains("defaultValue");
        if page == silent_page && asks_for_work {
            return Ok(None);
        }
        Ok(asks_for_work.then(|| Value::Bool(page == form_page)))
    });
    let pages = [PLAIN, FORM, ASKS, PINNED, SILENT, MOVED];
    let key = ask(&mut rig, &other, Verb::Close, &pages);
    let answers = answered(&mut rig, &key);
    let stays: Vec<Option<Stay>> = answers.iter().map(|answer| answer.stay).collect();
    let unsaved = Some(Stay::Unsaved);
    let expected = [
        None,
        unsaved,
        unsaved,
        Some(Stay::Pinned),
        unsaved,
        Some(Stay::Gone),
    ];
    assert_eq!(stays, expected);
    let after = state(&rig);
    assert!(!after.tabs.contains_key(&plain));
    for tab in [&form, &asks, &pinned, &silent] {
        assert!(after.tabs.contains_key(tab), "{tab}");
    }
    assert_eq!(
        after.closed.snapshots().filter(|t| t.url == PLAIN).count(),
        1
    );
    let said = "Studio Closed a Tab Here\nFind them in Recently Closed";
    assert!(
        toasts(&rig).iter().any(|toast| toast == said),
        "{:?}",
        toasts(&rig)
    );

    let reopened = open(&rig, PLAIN);
    cycle(&mut rig);
    other.engine.run_cycle_now(false, false);
    cycle(&mut rig);
    pump(&rig);
    assert!(state(&rig).tabs.contains_key(&reopened), "it closes once");
}

fn frame_says(rig: &Rig, tab: EngineTabId, frame: &str, kind: &str, data: Value) {
    rig.engine.emit(EngineEvent::PageMessage {
        tab,
        message: PageMessage {
            kind: kind.into(),
            json: data.to_string(),
            frame_id: frame.into(),
            main_frame: kind == "hello",
            origin: None,
        },
    });
    pump(rig);
}

struct Typed {
    what: &'static str,
    says: Vec<(&'static str, &'static str, Value)>,
    removed: Option<&'static str>,
    kept_by: Vec<i32>,
    answers: Vec<(&'static str, bool)>,
    stays: bool,
}

fn typed(what: &'static str) -> Typed {
    Typed {
        what,
        says: Vec::new(),
        removed: None,
        kept_by: vec![7],
        answers: Vec::new(),
        stays: false,
    }
}

fn answer_for_frames(rig: &Rig, page: EngineTabId, answers: &[(&str, bool)]) {
    for call in rig.engine.take_calls() {
        let MockCall::Tab(asked, PageCommand::CallFrame { frame, kind, json }) = call else {
            continue;
        };
        assert_eq!((asked, kind.as_str()), (page, "work"));
        let question: Value = serde_json::from_str(&json).expect("a question");
        if let Some((_, holds)) = answers.iter().find(|(from, _)| *from == frame) {
            let answer = json!({ "ask": question["ask"], "holds": holds });
            frame_says(rig, page, &frame, "work", answer);
        }
    }
}

fn touched(frame: &'static str) -> (&'static str, &'static str, Value) {
    (frame, "work", json!({ "here": true }))
}

fn untouched(frame: &'static str) -> (&'static str, &'static str, Value) {
    (frame, "work", json!({ "here": false }))
}

#[test]
fn another_device_never_closes_a_tab_with_something_typed_in_any_of_its_frames() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    rig.engine.set_evaluator(|_, _| Ok(Some(false.into())));
    let cases = [
        typed("nothing was typed"),
        Typed {
            says: vec![touched("2:1")],
            kept_by: vec![7, 26],
            answers: vec![("2:1", true)],
            stays: true,
            ..typed("a frame still holds it")
        },
        Typed {
            says: vec![touched("2:1"), untouched("2:2")],
            kept_by: vec![7, 26],
            answers: vec![("2:1", false), ("2:2", false)],
            ..typed("everything typed was sent")
        },
        Typed {
            says: vec![touched("2:1"), untouched("2:2")],
            kept_by: vec![7, 26],
            answers: vec![("2:1", false), ("2:2", true)],
            stays: true,
            ..typed("a written frame holds something")
        },
        Typed {
            says: vec![touched("2:1"), touched("2:3")],
            kept_by: vec![7, 26],
            answers: vec![("2:1", false)],
            stays: true,
            ..typed("one frame never answers")
        },
        Typed {
            says: vec![touched("2:1"), ("2:1", "work", json!({ "gone": false }))],
            ..typed("the frame went away and said so")
        },
        Typed {
            says: vec![touched("2:9")],
            removed: Some("2:9"),
            ..typed("the frame went away without a word")
        },
        Typed {
            says: vec![touched("2:1"), ("1:1", "hello", json!({}))],
            ..typed("the page was left")
        },
        Typed {
            kept_by: vec![7, 26],
            stays: true,
            ..typed("typed where no script runs")
        },
        Typed {
            says: vec![untouched("2:2")],
            kept_by: vec![7, 27],
            answers: vec![("2:2", false)],
            stays: true,
            ..typed("typed in no frame that is known")
        },
    ];
    for (at, case) in cases.into_iter().enumerate() {
        let url = format!("https://typed{at}.example/");
        let tab = open(&rig, &url);
        let page = rig.app.engine_tab(&tab).expect("a page");
        open(&rig, FORM);
        rig.engine.set_soft_keeps(page, case.kept_by);
        for (frame, kind, data) in case.says {
            frame_says(&rig, page, frame, kind, data);
        }
        if let Some(frame) = case.removed {
            rig.engine.remove_frame(frame);
        }
        rig.engine.take_calls();
        let key = ask(&mut rig, &other, Verb::Close, &[&url]);
        cycle(&mut rig);
        let answers = rig.until("the command to be answered", |rig| {
            answer_for_frames(rig, page, &case.answers);
            state(rig).command_answer(&key)
        });
        let is_open = state(&rig).tabs.contains_key(&tab);
        let expected = (case.stays.then_some(Stay::Unsaved), case.stays);
        assert_eq!((answers[0].stay, is_open), expected, "{}", case.what);
    }
}

#[test]
fn a_call_a_download_and_a_tab_a_program_holds_stay_open() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let call = open(&rig, FORM);
    let download = open(&rig, ASKS);
    let program = open(&rig, SILENT);
    let page_of = |tab: &TabId| rig.app.engine_tab(tab).expect("a page");
    let from = rig.engine.tab_info(page_of(&download)).expect("its page");
    rig.engine
        .simulate_capture(page_of(&call), true)
        .expect("a call");
    let row = json!({ "id": "one", "state": "downloading" });
    let mut row: Box<Download> = Box::new(serde_json::from_value(row).expect("a download"));
    row.tab = Some(from.tab_id);
    rig.app
        .dispatch_action(Action::UpsertDownload { download: row })
        .expect("listed");
    pump(&rig);
    rig.engine.set_evaluator(|_, _| Ok(Some(false.into())));
    let held = json!({ "session": "agent", "tabs": [program.as_str()], "seconds": 60 });
    rig.result("tabs.hold", held);
    let key = ask(&mut rig, &other, Verb::Close, &[FORM, ASKS, SILENT]);
    let answers = answered(&mut rig, &key);
    let stays = [Stay::Call, Stay::Download, Stay::Program].map(PageAnswer::stays);
    assert_eq!(answers, stays);
    let after = state(&rig);
    for tab in [&call, &download, &program] {
        assert!(after.tabs.contains_key(tab), "{tab}");
    }
}

#[test]
fn a_profile_that_syncs_all_its_tabs_closes_none_of_them_for_a_command() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let tab = open(&rig, PLAIN);
    rig.engine.set_evaluator(|_, _| Ok(Some(false.into())));
    let patch = ardia_state::actions::ProfilePatch {
        sync_tabs: Some(true),
        ..Default::default()
    };
    let profile = home();
    rig.app
        .dispatch_action(Action::UpdateProfile { profile, patch })
        .expect("the switch");
    let key = ask(&mut rig, &other, Verb::Close, &[PLAIN]);
    let answers = answered(&mut rig, &key);
    assert_eq!(answers, [PageAnswer::stays(Stay::Shared)]);
    assert!(state(&rig).tabs.contains_key(&tab));
}

#[test]
fn a_private_window_is_never_reached_from_another_device() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let private = rig
        .app
        .dispatch_action(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: Some(PLAIN.into()),
            frame: None,
        })
        .expect("a private window");
    pump(&rig);
    for verb in [Verb::Close, Verb::Place] {
        let key = ask(&mut rig, &other, verb, &[PLAIN]);
        let answers = answered(&mut rig, &key);
        assert_eq!(answers, [PageAnswer::stays(Stay::Gone)], "{verb:?}");
    }
    let window = private.window.expect("a window");
    assert_eq!(state(&rig).windows[&window].tab_ids.len(), 1);
}

fn studio_shows(rig: &mut Rig, other: &Other, pages: &[&str]) -> (WindowId, String) {
    let opened = other
        .store()
        .dispatch(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: Some(home()),
            url: Some(pages[0].into()),
            frame: None,
        })
        .expect("a window");
    let window = opened.window.expect("its id");
    for page in &pages[1..] {
        let tab = NewTab {
            url: Some((*page).into()),
            ..NewTab::default()
        };
        let window = window.clone();
        other
            .store()
            .dispatch(Action::NewTab { window, tab })
            .expect("a tab");
    }
    let device = rig.until("the other device's tabs to be listed", |rig| {
        other.engine.run_cycle_now(false, false);
        cycle(rig);
        let engine = ui_bridge::running(&rig.app)?;
        let lists = engine.published().view.remote_tabs;
        let RemoteTabs {
            device_id, tabs, ..
        } = lists.get(&home())?.first()?.clone();
        (tabs.len() == pages.len()).then_some(device_id)
    });
    (window, device)
}

fn bring(rig: &mut Rig, device: &str) -> bool {
    let window = window(rig);
    let asked = SyncAction::BringTabs {
        window,
        profile: home(),
        device: device.to_owned(),
    };
    let mut answer = ui_bridge::action(&rig.app, asked);
    let answer = rig.until("the tabs to be brought", |_| {
        answer.try_recv().ok().flatten()
    });
    pump(rig);
    match answer {
        SyncAnswer::Flag(is_asked) => is_asked,
        other => panic!("{other:?}"),
    }
}

fn to_do(other: &Other) -> Vec<TabCommand> {
    let commands = other.engine.published().view.commands;
    commands.get(&home()).cloned().unwrap_or_default()
}

fn is_waiting(rig: &mut Rig, other: &Other) -> Vec<TabCommand> {
    cycle(rig);
    other.engine.run_cycle_now(false, false);
    to_do(other)
}

#[test]
fn bringing_tabs_opens_them_here_first_and_keeps_the_place_the_other_device_tells() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    open(&rig, PLAIN);
    let (_, device) = studio_shows(&mut rig, &other, &[PLAIN, FORM, ASKS, ASKS]);
    assert!(bring(&mut rig, &device));
    let here = state(&rig);
    let counts = [PLAIN, FORM, ASKS].map(|url| showing(&here, url));
    assert_eq!(counts, [1, 1, 2], "a tab already here isn't opened twice");
    let brought = tabs_showing(&here, &home(), FORM)[0].clone();
    let is_loaded = rig.app.engine_tab(&brought).is_some();
    assert!(!is_loaded, "it loads when it's shown");
    assert!(!bring(&mut rig, &device), "one request at a time");
    assert_eq!(state(&rig).tabs.len(), here.tabs.len());

    let [TabCommand { key, command }] = is_waiting(&mut rig, &other)
        .try_into()
        .expect("one command");
    assert_eq!((command.verb, command.pages.len()), (Verb::Bring, 4));
    let place = Place {
        scrolled: 640,
        room: 5_000,
        line: "The best of times".into(),
        seconds: 0,
    };
    let there = other.store().snapshot();
    let mut taken: Vec<TabId> = Vec::new();
    let pages = command.pages.iter().map(|url| {
        let mut tabs = tabs_showing(&there, &home(), url).into_iter();
        let tab = tabs.find(|tab| !taken.contains(tab));
        taken.extend(tab.clone());
        let is_kept =
            url == ASKS && taken.iter().filter(|t| there.tabs[*t].url == ASKS).count() == 2;
        AnsweredPage {
            tab: tab.filter(|_| !is_kept),
            answer: PageAnswer {
                stay: is_kept.then_some(Stay::Unsaved),
                place: (url == FORM).then(|| place.clone()),
            },
        }
    });
    let pages = pages.collect();
    let answer = CommandAnswer {
        key,
        profile: home(),
        command,
        pages,
        now: ardia_state::store::now_ms(),
    };
    other
        .store()
        .dispatch(Action::AnswerCommand(answer))
        .expect("answered");
    let there = other.store().snapshot();
    assert_eq!(
        [PLAIN, FORM, ASKS].map(|url| showing(&there, url)),
        [0, 0, 1]
    );
    other.engine.run_cycle_now(false, false);
    cycle(&mut rig);
    let said = "Studio Kept a Tab Open\nMay have unsaved changes".to_owned();
    rig.until("the kept tab to be named", |rig| {
        toasts(rig).contains(&said).then_some(())
    });
    rig.engine.set_evaluator(|_, _| Ok(Some(true.into())));
    rig.app
        .dispatch_action(Action::ActivateTab {
            tab: brought.clone(),
        })
        .expect("shown");
    pump(&rig);
    let page = rig.until("the brought tab to load", |rig| {
        rig.app.engine_tab(&brought)
    });
    rig.until("the place to be restored", |rig| {
        rig.app
            .store()
            .dispatch(Action::UpdatePage {
                tab: brought.clone(),
                update: ardia_state::actions::PageUpdate {
                    loading: Some(false),
                    ..Default::default()
                },
            })
            .expect("loaded");
        let calls = rig.engine.calls();
        let restored = calls.iter().any(|call| {
            matches!(call, ardia_engine::mock::MockCall::Evaluate(at, code)
                if *at == page && code.contains("The best of times"))
        });
        restored.then_some(())
    });
}

#[test]
fn nothing_closes_there_when_the_tabs_could_not_be_saved_here() {
    let dir = tempfile::tempdir().expect("a folder");
    let (store, _) = BrowserStore::open(
        ardia_state::persistence::DataDir::new(dir.path()),
        ardia_state::persistence::session::LoadOptions::default(),
    )
    .expect("a store");
    let mut rig = Rig::saving_in(store);
    let (_folder, other) = joined(&mut rig);
    open(&rig, PLAIN);
    let (_, device) = studio_shows(&mut rig, &other, &[FORM]);
    rig.app.store().hold_saves();
    assert!(!bring(&mut rig, &device));
    assert_eq!(showing(&state(&rig), FORM), 1);
    assert!(is_waiting(&mut rig, &other).is_empty());
    let said = "Brought a Tab from Studio\nThey stay open there too".to_owned();
    assert!(toasts(&rig).contains(&said), "{:?}", toasts(&rig));
    rig.app.store().release_saves();
    assert!(rig.app.store().flush(Duration::from_secs(20)));
    assert!(bring(&mut rig, &device), "asking again works");
    assert_eq!(showing(&state(&rig), FORM), 1, "and opens nothing twice");
    let saved = std::fs::read_dir(dir.path()).expect("the folder").count();
    assert!(saved > 0);
    assert_eq!(is_waiting(&mut rig, &other).len(), 1);
}

#[test]
fn a_page_the_other_device_does_not_list_is_never_asked_for() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let (_, device) = studio_shows(&mut rig, &other, &[PLAIN]);
    let mut asked = |url: &str| {
        let action = SyncAction::CloseRemoteTab {
            profile: home(),
            device: device.clone(),
            url: url.to_owned(),
        };
        let mut answer = ui_bridge::action(&rig.app, action);
        let answer = rig.until("an answer", |_| answer.try_recv().ok().flatten());
        matches!(answer, SyncAnswer::Flag(true))
    };
    assert!(!asked(FORM));
    assert!(asked(PLAIN));
    let [only] = is_waiting(&mut rig, &other)
        .try_into()
        .expect("one command");
    assert_eq!(only.command.pages, [PLAIN]);
    assert_eq!(json!(only.command.verb.name()), "close");
}

fn used_at(rig: &Rig) -> Option<i64> {
    let engine = ui_bridge::running(&rig.app)?;
    let lists = engine.published().view.remote_tabs;
    lists.get(&home())?.first()?.used_at
}

fn until_told(rig: &mut Rig, other: &Other, is_told: bool) {
    rig.until("the time of last use to follow the switch", |rig| {
        other.engine.run_cycle_now(false, false);
        cycle(rig);
        (used_at(rig).is_some() == is_told).then_some(())
    });
}

fn let_devices_continue(store: &BrowserStore, on: bool) {
    let patch = ardia_state::settings::SettingsPatch::new().set("continueFromDevices", on);
    let from_sync = false;
    store
        .dispatch(Action::UpdateSettings { patch, from_sync })
        .expect("the switch");
}

#[test]
fn the_page_used_on_another_device_is_offered_and_continues_at_its_place() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    let before = ardia_state::store::now_ms();
    let (_, device) = studio_shows(&mut rig, &other, &[FORM]);
    until_told(&mut rig, &other, true);
    let told = used_at(&rig).expect("a time of last use");
    assert!(told > before - 60_000 && told <= ardia_state::store::now_ms());
    let (here, window) = (state(&rig), window(&rig));
    let engine = ui_bridge::running(&rig.app).expect("sync runs");
    let devices = engine.published().view.remote_tabs[&home()].clone();
    let now = ardia_state::store::now_ms();
    let offer = ardia_state::pick_up::pick_up(&here, &window, &devices, now).expect("an offer");
    assert_eq!((offer.url.as_str(), &offer.device_id), (FORM, &device));

    let tab = open(&rig, FORM);
    let action = SyncAction::AskPlace {
        profile: home(),
        device,
        url: FORM.into(),
    };
    let mut asked = ui_bridge::action(&rig.app, action);
    let asked = rig.until("an answer", |_| asked.try_recv().ok().flatten());
    assert!(matches!(asked, SyncAnswer::Flag(true)));
    let [TabCommand { key, command }] = is_waiting(&mut rig, &other)
        .try_into()
        .expect("one command");
    assert_eq!((command.verb, command.pages.len()), (Verb::Place, 1));
    let there = other.store().snapshot();
    let place = Place {
        scrolled: 640,
        room: 5_000,
        line: "It was a bright cold day".into(),
        seconds: 0,
    };
    let answer = CommandAnswer {
        key,
        profile: home(),
        command,
        pages: vec![AnsweredPage {
            tab: tabs_showing(&there, &home(), FORM).into_iter().next(),
            answer: PageAnswer {
                stay: None,
                place: Some(place),
            },
        }],
        now: ardia_state::store::now_ms(),
    };
    other
        .store()
        .dispatch(Action::AnswerCommand(answer))
        .expect("answered");
    let kept = showing(&other.store().snapshot(), FORM);
    assert_eq!(kept, 1, "the page stays open there");
    other.engine.run_cycle_now(false, false);
    let page = rig.app.engine_tab(&tab).expect("a page");
    cycle(&mut rig);
    rig.engine.set_evaluator(|_, _| Ok(Some(true.into())));
    rig.until("the place to be restored", |rig| {
        pump(rig);
        rig.engine
            .calls()
            .iter()
            .any(|call| {
                matches!(call, ardia_engine::mock::MockCall::Evaluate(at, code)
                if *at == page && code.contains("It was a bright cold day"))
            })
            .then_some(())
    });
}

#[test]
fn the_switch_turned_off_takes_back_the_time_of_last_use() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    studio_shows(&mut rig, &other, &[PLAIN]);
    until_told(&mut rig, &other, true);
    for on in [false, true, false] {
        let_devices_continue(other.store(), on);
        until_told(&mut rig, &other, on);
    }
}

#[test]
fn a_device_tells_no_place_while_its_switch_is_off() {
    let mut rig = Rig::new();
    let (_folder, other) = joined(&mut rig);
    open(&rig, PLAIN);
    let place = json!({ "x": 0, "y": 640, "h": 5_000, "s": "The best of times", "m": 0 });
    rig.engine
        .set_evaluator(move |_, _| Ok(Some(place.clone())));
    for (on, expected) in [(true, Some(640)), (false, None)] {
        let_devices_continue(rig.app.store(), on);
        let key = ask(&mut rig, &other, Verb::Place, &[PLAIN]);
        let answers = answered(&mut rig, &key);
        let told = answers[0].place.as_ref().map(|place| place.scrolled);
        assert_eq!(told, expected, "{on}: {answers:?}");
        rig.until("the answer to be heard", |rig| {
            cycle(rig);
            other.engine.run_cycle_now(false, false);
            to_do(&other).is_empty().then_some(())
        });
    }
}
