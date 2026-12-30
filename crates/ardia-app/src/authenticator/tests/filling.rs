use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use ardia_engine::{BrowserEngine, EngineError, OpenTab};
use ardia_state::windows::WindowKind;
use ardia_state::{Action, ProfileId, TabId};
use ardia_ui::authenticator::offer::{CodeOffer, OfferedCodes};
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorCall as Call, AuthenticatorHost,
    AuthenticatorProblem as Problem, Phase,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::app::App;
use crate::coordinator::ShellEffect;

const LOGIN: &str = "https://github.com/sessions/two-factor";

type Told = Box<dyn FnOnce(&str) -> Option<Value> + Send>;

#[derive(Default)]
struct Script {
    heard: Mutex<VecDeque<Value>>,
    filled: Mutex<Vec<String>>,
    on_fill: Mutex<Option<Told>>,
    started: Mutex<usize>,
}

struct Site {
    app: App,
    id: String,
    tab: TabId,
    page: Arc<Script>,
}

fn field(filled: bool) -> Value {
    json!({ "field": { "x": 40, "y": 300, "w": 200, "h": 40, "filled": filled } })
}

fn value(value: Value) -> Value {
    json!({ "result": { "value": value } })
}

impl Site {
    fn on(url: &str) -> Site {
        Site::in_window(url, false)
    }

    fn in_window(url: &str, private: bool) -> Site {
        let (app, id) = App::with_a_code();
        let page = Arc::new(Script::default());
        let script = page.clone();
        app.mock
            .set_devtools_handler("Runtime.evaluate", move |_, params| {
                let expression = params["expression"].as_str().unwrap_or_default();
                if expression == "__ardiaCodes.wait()" {
                    let heard = script.heard.lock().pop_front();
                    return heard
                        .map(value)
                        .ok_or_else(|| EngineError::failed("still waiting"));
                }
                if expression.contains("__ardiaCodes.fill(") {
                    script.filled.lock().push(expression.to_owned());
                    let told = script.on_fill.lock().take();
                    return told
                        .map_or(Some(json!("filled")), |told| told(expression))
                        .map(value)
                        .ok_or_else(|| EngineError::failed("the page left"));
                }
                if expression.contains("globalThis.__ardiaCodes = {") {
                    *script.started.lock() += 1;
                }
                Ok(value(json!(true)))
            });
        let window = match private {
            false => app.app.window_of(&app.app.active_tab().unwrap()).unwrap(),
            true => {
                let opened = app.app.dispatch_action(Action::OpenWindow {
                    kind: WindowKind::Incognito,
                    profile: None,
                    url: Some(url.to_owned()),
                    frame: None,
                });
                opened.unwrap().window.unwrap()
            }
        };
        app.app.pump();
        let state = app.app.store().snapshot();
        let tab = state.window(window.as_str()).unwrap().active_tab().unwrap();
        let site = Site {
            app,
            id,
            tab: tab.clone(),
            page,
        };
        site.go(url);
        site
    }

    fn go(&self, url: &str) {
        let app = &self.app.app;
        let window = app.window_of(&self.tab).unwrap();
        let profile = app.engine_profile(&ProfileId::default_profile()).unwrap();
        let request = OpenTab {
            url: url.into(),
            profile,
            foreground: false,
            container: None,
        };
        let engine_window = app.engine_window(&window).unwrap();
        let fresh = self.app.mock.open_tab(engine_window, request).unwrap();
        app.bind_tab_in(&self.tab, fresh, &window, Some(profile));
        app.pump();
    }

    fn says(&self, answers: impl IntoIterator<Item = Value>) {
        self.page.heard.lock().extend(answers);
        self.app.app.watch_page_for_codes(&self.tab);
        self.app.app.pump();
        self.app.app.poll_parked();
    }

    fn offer(&self) -> Option<CodeOffer> {
        self.app.app.code_offer(&self.tab)
    }

    fn fill(&self) -> Result<(), Problem> {
        let answer = self.app.ask(Call::Fill {
            tab: self.tab.clone(),
            id: self.id.clone(),
        })?;
        assert!(matches!(answer, Answer::Done));
        Ok(())
    }

    fn sure(&self) -> Option<bool> {
        match self.offer()?.codes {
            OfferedCodes::Accounts(accounts) => accounts.first().map(|account| account.sure),
            OfferedCodes::Locked => None,
        }
    }

    fn filled(&self) -> usize {
        self.page.filled.lock().len()
    }

    fn copied(&self) -> usize {
        self.app
            .app
            .take_effects()
            .iter()
            .filter(|effect| matches!(effect, ShellEffect::CopySecret(_)))
            .count()
    }
}

#[test]
fn a_code_box_gets_an_offer_and_a_click_fills_it_and_remembers_the_site() {
    let site = Site::on(LOGIN);
    assert_eq!(site.offer(), None);
    site.says([field(false)]);
    let offer = site.offer().expect("an offer");
    assert_eq!((offer.site.as_str(), offer.remembers), ("github.com", true));
    assert_eq!(site.sure(), Some(false));

    assert_eq!(site.fill(), Ok(()));
    let shown = site.app.app.authenticator_code(&site.id).unwrap();
    let asked = site.page.filled.lock().clone();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("\"https://github.com\""));
    assert!(asked[0].contains(shown.text.expose()));
    assert_eq!(site.copied(), 0);
    assert_eq!(site.sure(), Some(true));
}

#[test]
fn nothing_is_run_on_a_site_no_code_belongs_to() {
    for url in [
        "https://example.com/two-factor",
        "https://github.com.example.com/",
        "https://githubb.com/",
        "http://github.com/",
    ] {
        let site = Site::on(url);
        site.says([field(false)]);
        assert_eq!(site.offer(), None, "{url}");
        assert_eq!(*site.page.started.lock(), 0, "{url}");
        assert_eq!(site.fill(), Err(Problem::PageChanged), "{url}");
        assert_eq!(site.filled(), 0, "{url}");
    }
}

#[test]
fn a_box_with_text_a_missing_box_and_a_dismissed_offer_show_nothing() {
    let site = Site::on(LOGIN);
    site.says([field(true)]);
    assert_eq!(site.offer(), None);
    let site = Site::on(LOGIN);
    site.says([field(false), json!({ "field": null })]);
    assert_eq!(site.offer(), None);
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.app.app.put_code_offer_aside(&site.tab);
    assert_eq!(site.offer(), None);
    assert_eq!(site.fill(), Err(Problem::PageChanged));
    site.go(LOGIN);
    site.says([field(false)]);
    assert!(site.offer().is_some(), "the next page asks again");
}

#[test]
fn a_page_that_left_gets_nothing() {
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.go("https://example.com/");
    assert_eq!(site.offer(), None);
    assert_eq!(site.fill(), Err(Problem::PageChanged));
    assert_eq!(site.filled(), 0);
}

#[test]
fn a_page_that_refuses_the_code_leaves_it_on_the_clipboard() {
    for said in [Some(json!("refused")), Some(json!("length")), None] {
        let site = Site::on(LOGIN);
        site.says([field(false)]);
        site.copied();
        *site.page.on_fill.lock() = Some(Box::new(move |_| said));
        assert_eq!(site.fill(), Err(Problem::CouldNotFill));
        assert_eq!(site.copied(), 1);
        assert_eq!(site.sure(), Some(false), "a failed fill confirms nothing");
    }
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.copied();
    *site.page.on_fill.lock() = Some(Box::new(|_| Some(json!("moved"))));
    assert_eq!(site.fill(), Err(Problem::PageChanged));
    assert_eq!(site.copied(), 0);
}

#[test]
fn a_locked_authenticator_says_so_and_fills_nothing_until_it_opens() {
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.app.app.lock_authenticator();
    site.app.until("locking", |_| {
        (site.app.phase() == Phase::Locked).then_some(())
    });
    assert_eq!(site.offer().unwrap().codes, OfferedCodes::Locked);
    assert_eq!(site.fill(), Err(Problem::Locked));
    assert_eq!(site.filled(), 0);
}

#[test]
fn turning_offers_off_stops_them_at_once() {
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.app.ask(Call::Offers(false)).unwrap();
    assert_eq!(site.offer(), None);
    let started = *site.page.started.lock();
    site.go(LOGIN);
    site.says([field(false)]);
    assert_eq!(site.offer(), None);
    assert_eq!(*site.page.started.lock(), started);
}

#[test]
fn a_private_window_fills_but_remembers_nothing() {
    let site = Site::in_window(LOGIN, true);
    site.says([field(false)]);
    assert!(!site.offer().expect("an offer").remembers);
    assert_eq!(site.fill(), Ok(()));
    assert_eq!(site.filled(), 1);
    assert_eq!(site.sure(), Some(false));
}

#[test]
fn a_page_that_never_answers_is_left_alone_after_three_tries() {
    let site = Site::on(LOGIN);
    site.says([]);
    for _ in 0..6 {
        site.app.pass(Duration::from_secs(3));
        site.app.app.pump();
        site.app.app.poll_parked();
    }
    assert_eq!(*site.page.started.lock(), 3);
}

#[test]
fn a_listener_left_over_from_the_last_page_never_speaks_to_the_next_one() {
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.go(LOGIN);
    site.says([field(false)]);
    let started = *site.page.started.lock();
    site.app.pass(Duration::from_secs(3));
    site.app.app.pump();
    site.app.app.poll_parked();
    assert_eq!(*site.page.started.lock(), started + 1);
}

#[test]
fn a_listener_that_was_interrupted_listens_again_at_once() {
    let site = Site::on(LOGIN);
    site.says([json!({ "replaced": true }), field(false)]);
    assert!(site.offer().is_some());
}

#[test]
fn a_code_about_to_expire_waits_for_the_next_one() {
    for (left, waits) in [(3, false), (2, true), (1, true)] {
        let site = Site::on(LOGIN);
        site.says([field(false)]);
        site.app.pass(Duration::from_secs(30 - left));
        let old = site.app.app.authenticator_code(&site.id).unwrap();
        assert_eq!(u64::from(old.remaining), left);
        let _reply = site.app.app.authenticator_call(Call::Fill {
            tab: site.tab.clone(),
            id: site.id.clone(),
        });
        for _ in 0..20 {
            site.app.app.pump();
            site.app.app.poll_parked();
        }
        assert_eq!(site.filled(), usize::from(!waits));
        site.app.pass(Duration::from_secs(left));
        site.app
            .until("filling", |_| (site.filled() == 1).then_some(()));
        let new = site.app.app.authenticator_code(&site.id).unwrap();
        assert_ne!(old.text.expose(), new.text.expose());
        let sent = site.page.filled.lock()[0].clone();
        assert_eq!(sent.contains(new.text.expose()), waits);
        assert_eq!(sent.contains(old.text.expose()), !waits);
    }
}

#[test]
fn a_page_that_leaves_while_gaz_waits_for_the_next_code_gets_nothing() {
    let site = Site::on(LOGIN);
    site.says([field(false)]);
    site.app.pass(Duration::from_secs(29));
    let mut reply = site.app.app.authenticator_call(Call::Fill {
        tab: site.tab.clone(),
        id: site.id.clone(),
    });
    site.app.app.poll_parked();
    site.go("https://example.com/");
    site.app.pass(Duration::from_secs(1));
    let answer = site
        .app
        .until("an answer", |_| reply.try_recv().ok().flatten());
    assert!(matches!(answer, Err(Problem::PageChanged)));
    assert_eq!(site.filled(), 0);
}
