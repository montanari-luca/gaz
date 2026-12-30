use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ardia_engine::MockBrowserEngine;
use ardia_engine::mock::MockCall;
use ardia_state::actions::PageUpdate;
use ardia_state::windows::WindowKind;
use ardia_state::{Action, NewTab, ProfileId, WindowId};

use super::*;

const STORY: &str = "https://story.example/chapter?page=2";

fn started(launch: &str) -> (Arc<AppCoordinator>, Arc<MockBrowserEngine>) {
    let engine = Arc::new(MockBrowserEngine::started());
    let store = Arc::new(crate::test_fixtures::fresh_store(
        ardia_state::ids::IdGen::with_launch(launch),
    ));
    let config = crate::CoordinatorConfig {
        scratch: true,
        ..Default::default()
    };
    let app = AppCoordinator::new(store, engine.clone(), config);
    app.set_waker(|| {});
    app.start();
    settle(&app);
    (app, engine)
}

fn settle(app: &AppCoordinator) {
    for _ in 0..12 {
        if app.pump().rounds == 0 {
            break;
        }
    }
}

fn window_of(app: &AppCoordinator, profile: &ProfileId) -> WindowId {
    app.dispatch_action(Action::OpenWindow {
        kind: WindowKind::Main,
        profile: Some(profile.clone()),
        url: None,
        frame: None,
    })
    .expect("a window")
    .window
    .expect("its id")
}

fn opened(app: &AppCoordinator, profile: &ProfileId, url: &str) -> TabId {
    let window = window_of(app, profile);
    let tab = NewTab {
        url: Some(url.into()),
        profile: Some(profile.clone()),
        ..NewTab::default()
    };
    let tab = app
        .dispatch_action(Action::NewTab { window, tab })
        .expect("a tab")
        .tab
        .expect("its id");
    settle(app);
    tab
}

fn private_tab(app: &AppCoordinator) -> TabId {
    let window = app
        .dispatch_action(Action::OpenWindow {
            kind: WindowKind::Incognito,
            profile: None,
            url: Some(STORY.into()),
            frame: None,
        })
        .expect("a private window")
        .window
        .expect("its id");
    settle(app);
    app.store().snapshot().windows[&window].tab_ids[0].clone()
}

fn page(app: &AppCoordinator, tab: &TabId, update: PageUpdate) {
    let tab = tab.clone();
    app.dispatch_action(Action::UpdatePage { tab, update })
        .expect("the page moved");
    settle(app);
}

fn loading(on: bool) -> PageUpdate {
    PageUpdate {
        loading: Some(on),
        ..PageUpdate::default()
    }
}

fn a_place() -> Place {
    Place {
        scrolled: 1_200,
        room: 6_000,
        line: "\"Quoted\" </script> \u{2028} line of the story".into(),
        seconds: 95,
    }
}

fn scripts(engine: &MockBrowserEngine, with: &str) -> Vec<String> {
    let evaluated = engine.calls().into_iter().filter_map(|call| match call {
        MockCall::Evaluate(_, code) => Some(code),
        _ => None,
    });
    evaluated.filter(|code| code.contains(with)).collect()
}

const READS: &str = "caretRangeFromPoint";
const RESTORES: &str = "createTreeWalker";

#[test]
fn a_place_is_read_from_a_web_page_and_never_from_a_private_window() {
    let (app, engine) = started("place-read");
    engine.set_evaluator(|_, _| {
        Ok(Some(
            json!({ "x": 0, "y": 640.4, "h": 5000, "s": "A line", "m": 95 }),
        ))
    });
    let shown = opened(&app, &ProfileId::default_profile(), STORY);
    let read = app.read_place(&shown).now_or_never().flatten();
    assert_eq!(
        read,
        Some(Place {
            scrolled: 640,
            room: 5_000,
            line: "A line".into(),
            seconds: 95,
        })
    );
    assert_eq!(scripts(&engine, READS).len(), 1);

    let hidden = private_tab(&app);
    let listed = app.store().snapshot().tab(hidden.as_str()).cloned();
    assert!(listed.is_some_and(|tab| tab.is_incognito()));
    let settings = opened(&app, &ProfileId::default_profile(), "ardia://settings");
    for tab in [hidden, settings, TabId::new("gone")] {
        assert_eq!(app.read_place(&tab).now_or_never(), Some(None), "{tab}");
    }
    assert_eq!(scripts(&engine, READS).len(), 1, "no other page was asked");
}

#[test]
fn a_kept_place_waits_for_the_page_and_is_restored_once() {
    let (app, engine) = started("place-restore");
    let ready = Arc::new(AtomicBool::new(false));
    let answers = Arc::clone(&ready);
    engine.set_evaluator(move |_, _| Ok(Some(answers.load(Ordering::Acquire).into())));
    let tab = opened(&app, &ProfileId::default_profile(), STORY);
    page(&app, &tab, loading(true));
    app.keep_place_in(&tab, STORY, &a_place());
    settle(&app);
    assert!(scripts(&engine, RESTORES).is_empty(), "still loading");
    page(&app, &tab, loading(false));
    assert_eq!(scripts(&engine, RESTORES).len(), 1);
    assert_eq!(app.kept_places.lock().len(), 1, "the page wasn't ready");
    ready.store(true, Ordering::Release);
    page(&app, &tab, loading(true));
    page(&app, &tab, loading(false));
    let restored = scripts(&engine, RESTORES);
    assert_eq!(restored.len(), 2);
    assert!(restored[1].contains(r#""o":"https://story.example""#));
    assert!(restored[1].contains(r#""s":"\"Quoted\" </script>"#));
    assert!(app.kept_places.lock().is_empty());
    page(&app, &tab, loading(true));
    page(&app, &tab, loading(false));
    assert_eq!(scripts(&engine, RESTORES).len(), 2, "only one load gets it");
}

#[test]
fn another_site_never_sees_the_line_and_a_closed_tab_forgets_it() {
    let (app, engine) = started("place-origin");
    engine.set_evaluator(|_, _| Ok(Some(true.into())));
    let tab = opened(&app, &ProfileId::default_profile(), STORY);
    page(&app, &tab, loading(true));
    app.keep_place_in(&tab, STORY, &a_place());
    page(
        &app,
        &tab,
        PageUpdate {
            url: Some("https://login.example/".into()),
            loading: Some(false),
            ..PageUpdate::default()
        },
    );
    assert!(scripts(&engine, RESTORES).is_empty());
    assert!(app.kept_places.lock().is_empty());
    let closed = opened(&app, &ProfileId::default_profile(), STORY);
    page(&app, &closed, loading(true));
    app.keep_place_in(&closed, STORY, &a_place());
    assert_eq!(app.kept_places.lock().len(), 1);
    app.dispatch_action(Action::CloseTabs {
        tabs: vec![closed],
        last_closes_window: false,
    })
    .expect("closed");
    settle(&app);
    assert!(app.kept_places.lock().is_empty());
}
