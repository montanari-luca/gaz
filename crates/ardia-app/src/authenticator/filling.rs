use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_engine::EngineTabId;
use ardia_otp::sites::{self, Fit, Match};
use ardia_state::TabId;
use ardia_ui::authenticator::offer::{CodeOffer, OfferedAccount, OfferedCodes};
use ardia_ui::authenticator::{
    AuthenticatorAnswer as Answer, AuthenticatorProblem as Problem, Phase, ShownCode,
};
use ardia_ui::host_data::HostTopics;
use serde_json::{Value, json};

use crate::authenticator::code_pages::{Heard, heard};
use crate::authenticator::desk::Desk;
use crate::authenticator::keeper::Offer;
use crate::coordinator::AppCoordinator;
use crate::file_arms::Document;
use crate::page_world::{PageWorld, evaluate_in_world, evaluate_waiting};

const DETECTOR: &str = ardia_authenticator::CODE_FIELD_SCRIPT;
const WORLD: PageWorld = PageWorld {
    name: "ardia-codes",
    deadline: Duration::from_secs(10),
};
const LONGEST_WAIT: Duration = Duration::from_secs(300);
const TRIES: u32 = 3;
const TRY_AGAIN: Duration = Duration::from_secs(2);
const FRESH_ENOUGH: u32 = 2;

const FORGET: &str = "__ardiaCodes.forget()";
const WAIT: &str = "__ardiaCodes.wait()";

enum Page {
    Chromium {
        engine_tab: EngineTabId,
        context: Option<i64>,
    },
    WebKit,
}

struct Listening {
    page: Page,
    ready: bool,
}

fn posted(call: &str) -> String {
    format!("Promise.resolve({call}).then((answer) => post(\"result\", JSON.stringify(answer)));")
}

fn fill_call(code: &str, origin: &str) -> String {
    let (code, origin) = (json!(code), json!(origin));
    format!("globalThis.__ardiaCodes ? __ardiaCodes.fill({code}, {origin}) : \"gone\"")
}

impl AppCoordinator {
    fn wants_codes(desk: &Desk, origin: &str) -> bool {
        desk.view().offers && !matches!(desk.keeper.offer(origin), Offer::Nothing)
    }

    pub(crate) fn watch_page_for_codes(&self, tab: &TabId) {
        let Some(view) = self.authenticator_view() else {
            return;
        };
        let Some(desk) = self.authenticator.get().cloned() else {
            return;
        };
        let page = (view.offers && matches!(view.phase, Phase::Locked | Phase::Open))
            .then(|| self.tab_document(tab))
            .flatten()
            .filter(|page| Self::wants_codes(&desk, &page.origin));
        let Some(page) = page else {
            if desk.pages.forget(tab) {
                self.signal.emit(HostTopics::SITE);
            }
            return;
        };
        let Some(turn) = desk.pages.begin(tab, page.clone()) else {
            return;
        };
        self.signal.emit(HostTopics::SITE);
        let (me, tab) = (self.weak(), tab.clone());
        self.spawn(async move {
            Self::listen_for_codes(&me, &desk, &tab, turn, &page).await;
            let shown = desk.pages.end(&tab, turn);
            let Some(me) = me.upgrade() else {
                return;
            };
            if shown {
                me.signal.emit(HostTopics::SITE);
            }
            if me.tab_document(&tab).is_some_and(|now| now != page) {
                me.watch_page_for_codes(&tab);
            }
        });
    }

    pub(crate) fn watch_pages_for_codes(&self) {
        let state = self.shown_state();
        for tab in state.tabs.values() {
            if self.has_loaded_page(&tab.id) {
                self.watch_page_for_codes(&tab.id);
            }
        }
    }

    async fn listen_for_codes(
        me: &Weak<AppCoordinator>,
        desk: &Arc<Desk>,
        tab: &TabId,
        turn: u64,
        page: &Document,
    ) {
        let Some(mut listening) = me.upgrade().and_then(|me| me.listen_to(tab)) else {
            return;
        };
        let there = |app: &AppCoordinator| {
            app.tab_document(tab).as_ref() == Some(page) && desk.pages.listening(tab, turn)
        };
        let mut failed = 0;
        while failed < TRIES {
            let answer = Self::next_code_field(me, tab, &mut listening).await;
            let Some(app) = me.upgrade() else {
                return;
            };
            if !there(&app) {
                return;
            }
            let Some(heard) = answer.as_ref().and_then(heard) else {
                failed += 1;
                listening.ready = false;
                let pause = app.clock().sleep("ardia-codes-again", TRY_AGAIN);
                drop(app);
                if pause.await.is_err() || !me.upgrade().is_some_and(|app| there(&app)) {
                    return;
                }
                continue;
            };
            failed = 0;
            match desk.pages.note(tab, turn, heard) {
                None => return,
                Some(true) => app.signal.emit(HostTopics::SITE),
                Some(false) => {}
            }
            if heard == Heard::Idle && !Self::wants_codes(desk, &page.origin) {
                return;
            }
        }
    }

    fn listen_to(&self, tab: &TabId) -> Option<Listening> {
        let page = match self.is_webkit_page(tab) {
            true => Page::WebKit,
            false => Page::Chromium {
                engine_tab: self.engine_tab(tab)?,
                context: None,
            },
        };
        Some(Listening { page, ready: false })
    }

    async fn next_code_field(
        me: &Weak<AppCoordinator>,
        tab: &TabId,
        listening: &mut Listening,
    ) -> Option<Value> {
        let app = me.upgrade()?;
        let start = match std::mem::replace(&mut listening.ready, true) {
            true => format!("{DETECTOR};"),
            false => format!("{DETECTOR};\n{FORGET};"),
        };
        match &mut listening.page {
            Page::WebKit => {
                let body = format!("{start}\n{}", posted(WAIT));
                let answer = app.evaluate_webkit_waiting(tab, &body, LONGEST_WAIT);
                drop(app);
                answer.await
            }
            Page::Chromium {
                engine_tab,
                context,
            } => {
                let engine = app.engine()?;
                drop(app);
                let (_, opened) =
                    evaluate_in_world(engine.as_ref(), *engine_tab, *context, WORLD, &start).await;
                *context = opened;
                let world = (*engine_tab, opened?);
                evaluate_waiting(engine.as_ref(), world, LONGEST_WAIT, WAIT).await
            }
        }
    }

    pub(crate) fn code_offer_on(&self, tab: &TabId) -> Option<CodeOffer> {
        let desk = self.authenticator.get()?;
        let page = self.tab_document(tab)?;
        let rect = desk.pages.offered(tab, &page)?;
        self.authenticator_in_use();
        let view = desk.view();
        if !view.offers {
            return None;
        }
        let codes = match desk.keeper.offer(&page.origin) {
            Offer::Nothing => return None,
            Offer::Locked => OfferedCodes::Locked,
            Offer::Accounts(found) => {
                let account = |found: Match| {
                    Some(OfferedAccount {
                        entry: view.entry(&found.id)?.clone(),
                        sure: found.fit == Fit::Saved,
                    })
                };
                OfferedCodes::Accounts(found.into_iter().filter_map(account).collect())
            }
        };
        Some(CodeOffer {
            rect,
            site: sites::site_of_address(&page.origin)?,
            remembers: !self.keeps_no_sites(tab),
            codes,
        })
    }

    pub(crate) fn put_code_offer_aside(&self, tab: &TabId) {
        if self
            .authenticator
            .get()
            .is_some_and(|desk| desk.pages.put_aside(tab))
        {
            self.signal.emit(HostTopics::SITE);
        }
    }

    pub(crate) async fn fill_code_on(
        me: &Weak<AppCoordinator>,
        desk: &Arc<Desk>,
        tab: &TabId,
        id: &str,
    ) -> Result<Answer, Problem> {
        let app = me.upgrade().ok_or(Problem::Stopped)?;
        let page = app.tab_document(tab).ok_or(Problem::PageChanged)?;
        desk.pages.offered(tab, &page).ok_or(Problem::PageChanged)?;
        let mut code = Self::code_for_page(&app, desk, &page, id)?;
        if code.0.remaining <= FRESH_ENOUGH {
            let left = Duration::from_secs(u64::from(code.0.remaining));
            let next = app.clock().sleep("ardia-next-code", left);
            drop(app);
            next.await.map_err(|_| Problem::Stopped)?;
            let app = me.upgrade().ok_or(Problem::Stopped)?;
            if app.tab_document(tab).as_ref() != Some(&page) {
                return Err(Problem::PageChanged);
            }
            code = Self::code_for_page(&app, desk, &page, id)?;
        }
        let (shown, fit) = code;
        let call = fill_call(shown.text.expose(), &page.origin);
        let answer = Self::run_in_code_world(me, tab, &call).await;
        let app = me.upgrade().ok_or(Problem::Stopped)?;
        desk.keeper.touch();
        let changed = app.tab_document(tab).as_ref() != Some(&page);
        match answer.as_ref().and_then(Value::as_str) {
            Some("filled") => {}
            None if changed => {}
            Some("moved") => return Err(Problem::PageChanged),
            _ if changed => return Err(Problem::PageChanged),
            _ => {
                app.copy_authenticator_secret(shown.text);
                return Err(Problem::CouldNotFill);
            }
        }
        if fit == Fit::Saved || app.keeps_no_sites(tab) {
            return Ok(Answer::Done);
        }
        let (working, id) = (desk.clone(), id.to_owned());
        let origin = page.origin;
        let _ =
            crate::counted::prepare_in_background(None, "ardia-authenticator-site", move || {
                working.remember_site(&id, &origin, ardia_state::store::now_ms())
            })
            .await;
        Ok(Answer::Done)
    }

    fn keeps_no_sites(&self, tab: &TabId) -> bool {
        let state = self.store().snapshot();
        state
            .tab(tab.as_str())
            .is_none_or(|tab| Self::is_private_tab(&state, tab))
    }

    fn code_for_page(
        app: &AppCoordinator,
        desk: &Desk,
        page: &Document,
        id: &str,
    ) -> Result<(ShownCode, Fit), Problem> {
        let found = match desk.keeper.offer(&page.origin) {
            Offer::Accounts(found) => found.into_iter().find(|found| found.id == id),
            Offer::Locked => return Err(Problem::Locked),
            Offer::Nothing => None,
        };
        let fit = found.ok_or(Problem::PageChanged)?.fit;
        let code = app.authenticator_code(id).ok_or(Problem::Locked)?;
        Ok((code, fit))
    }

    async fn run_in_code_world(
        me: &Weak<AppCoordinator>,
        tab: &TabId,
        call: &str,
    ) -> Option<Value> {
        let app = me.upgrade()?;
        if app.is_webkit_page(tab) {
            let answer = app.evaluate_webkit_waiting(tab, &posted(call), WORLD.deadline);
            drop(app);
            return answer.await;
        }
        let (engine, engine_tab) = app.engine().zip(app.engine_tab(tab))?;
        drop(app);
        let (_, context) =
            evaluate_in_world(engine.as_ref(), engine_tab, None, WORLD, "true").await;
        let world = (engine_tab, context?);
        evaluate_waiting(engine.as_ref(), world, WORLD.deadline, call).await
    }
}
