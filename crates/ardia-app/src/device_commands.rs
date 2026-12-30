use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ardia_state::actions::{Action, NewTab};
use ardia_state::downloads::Download;
use ardia_state::sync_api::RemoteTab;
use ardia_state::tab_commands::{
    AnsweredPage, CommandAnswer, CommandNotice, PageAnswer, Stay, TabCommand, Verb, tabs_showing,
};
use ardia_state::tabs::{Tab, TabSnapshot};
use ardia_state::{BrowserState, ProfileId, TabId, WindowId};
use ardia_sync::adapters::tabs::Place;
use ardia_sync::commands::new_key;
use futures::future::{join, join_all};
use parking_lot::Mutex;

use crate::coordinator::{AppCoordinator, LeaveState};
use crate::download_watch::names_a_tab;
use crate::sync_engine::SyncEngine;
use crate::sync_engine::actions::ActionContext;

mod notices;
pub(crate) mod page_work;
#[cfg(test)]
mod tests;

const SAVED_WITHIN: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(crate) struct DeviceCommands {
    doing: Mutex<HashSet<String>>,
    opened: Mutex<HashMap<String, Vec<(usize, TabId)>>>,
    work: Mutex<page_work::PageWork>,
}

struct Checked {
    has_unsaved_work: bool,
    place: Option<Place>,
}

type Checks = HashMap<TabId, Checked>;

fn new_tabs(state: &BrowserState, profile: &ProfileId, tabs: &[RemoteTab]) -> Vec<usize> {
    let mut here: HashMap<&str, usize> = HashMap::new();
    let mut new = Vec::new();
    for (at, tab) in tabs.iter().enumerate() {
        let open = here
            .entry(tab.url.as_str())
            .or_insert_with(|| tabs_showing(state, profile, &tab.url).len());
        if *open > 0 {
            *open -= 1;
        } else {
            new.push(at);
        }
    }
    new
}

fn unloaded(
    state: &BrowserState,
    window: &WindowId,
    profile: &ProfileId,
    page: &RemoteTab,
) -> TabSnapshot {
    let now = ardia_state::store::now_ms();
    let mut tab = Tab::new(
        TabId::new("brought"),
        window.clone(),
        profile.clone(),
        &page.url,
        now,
    );
    tab.title = page.title.clone();
    tab.zoom = state.settings.page_zoom();
    TabSnapshot {
        last_active_at: None,
        ..tab.snapshot()
    }
}

impl AppCoordinator {
    pub(crate) fn post_device_commands(&self) {
        self.post(AppCoordinator::do_device_commands);
    }

    pub(crate) fn do_device_commands(&self) {
        if self.is_shutting_down() || self.holds_windows() {
            return;
        }
        let Some(engine) = crate::sync_engine::ui_bridge::running(self) else {
            return;
        };
        let published = engine.published();
        let now = ardia_state::store::now_ms();
        let state = self.store().snapshot();
        for (profile, commands) in &published.view.commands {
            for asked in commands {
                let is_due =
                    asked.command.is_due(now) && state.command_answer(&asked.key).is_none();
                if is_due && self.device_commands.doing.lock().insert(asked.key.clone()) {
                    self.do_device_command(&state, profile.clone(), asked.clone());
                }
            }
        }
    }

    fn do_device_command(&self, state: &BrowserState, profile: ProfileId, asked: TabCommand) {
        let verb = asked.command.verb;
        let mut tabs: Vec<TabId> = asked
            .command
            .pages
            .iter()
            .flat_map(|url| tabs_showing(state, &profile, url))
            .collect();
        if verb == Verb::Place && !state.settings.continue_from_devices {
            tabs.clear();
        }
        tabs.sort();
        tabs.dedup();
        let checks = tabs.into_iter().map(|tab| {
            let loses_work = verb
                .closes()
                .then(|| join(self.may_lose_work(&tab), self.may_lose_typing(&tab)));
            let place = (verb != Verb::Close).then(|| self.read_place(&tab));
            async move {
                let (has_unsaved_work, place) = join(
                    async {
                        match loses_work {
                            Some(answers) => {
                                let (changed, typed) = answers.await;
                                changed || typed
                            }
                            None => false,
                        }
                    },
                    async {
                        match place {
                            Some(place) => place.await,
                            None => None,
                        }
                    },
                )
                .await;
                let checked = Checked {
                    has_unsaved_work,
                    place,
                };
                (tab, checked)
            }
        });
        let checks = join_all(checks);
        let me = self.weak();
        self.spawn(async move {
            let checks: Checks = checks.await.into_iter().collect();
            if let Some(app) = me.upgrade() {
                app.answer_device_command(&profile, &asked, &checks);
                app.device_commands.doing.lock().remove(&asked.key);
            }
        });
    }

    fn reason_to_stay(&self, state: &BrowserState, tab: &TabId) -> Option<Stay> {
        let listed = state.tab(tab.as_str())?;
        if state.in_pinned_container(tab.as_str()) {
            return Some(Stay::Pinned);
        }
        let shares_all = state.profiles.get(&listed.profile_id);
        if shares_all.is_some_and(|profile| profile.sync_tabs) {
            return Some(Stay::Shared);
        }
        if crate::control_tabs::held_by_cli(tab) {
            return Some(Stay::Program);
        }
        let engine_tab = self.engine_tab(tab);
        let (is_calling, is_asking) = {
            let bridge = self.bridge.lock();
            let left = engine_tab.and_then(|page| bridge.leave_states.get(&page).copied());
            (
                bridge.runtime(tab).capturing(),
                matches!(left, Some(LeaveState::Asking | LeaveState::Prompting)),
            )
        };
        if is_calling {
            return Some(Stay::Call);
        }
        let info = engine_tab
            .zip(self.engine())
            .and_then(|(page, engine)| engine.tab_info(page).ok());
        let is_from = |download: &Download| {
            let page = info.as_ref().map(|info| info.tab_id);
            download.is_active() && names_a_tab(download) && download.tab == page
        };
        if state.downloads.items().iter().any(is_from) {
            return Some(Stay::Download);
        }
        let asks = info.is_some_and(|info| info.asks_before_leaving);
        (is_asking || asks).then_some(Stay::Unsaved)
    }

    fn answer_of(
        &self,
        state: &BrowserState,
        verb: Verb,
        candidates: Vec<TabId>,
        checks: &Checks,
    ) -> AnsweredPage {
        let mut kept = Stay::Gone;
        for tab in candidates {
            let checked = checks.get(&tab);
            let stay = if verb.closes() {
                self.reason_to_stay(state, &tab).or_else(|| {
                    checked
                        .is_none_or(|checked| checked.has_unsaved_work)
                        .then_some(Stay::Unsaved)
                })
            } else {
                None
            };
            match stay {
                None => {
                    let place = checked.and_then(|checked| checked.place.clone());
                    return AnsweredPage {
                        tab: Some(tab),
                        answer: PageAnswer { stay: None, place },
                    };
                }
                Some(why) if kept == Stay::Gone => kept = why,
                Some(_) => {}
            }
        }
        AnsweredPage {
            tab: None,
            answer: PageAnswer::stays(kept),
        }
    }

    fn answer_device_command(&self, profile: &ProfileId, asked: &TabCommand, checks: &Checks) {
        let now = ardia_state::store::now_ms();
        if self.is_shutting_down() || !asked.command.is_due(now) {
            return;
        }
        let state = self.store().snapshot();
        let mut taken: HashSet<TabId> = HashSet::new();
        let mut pages = Vec::new();
        for url in &asked.command.pages {
            let mut candidates = tabs_showing(&state, profile, url);
            candidates.retain(|tab| !taken.contains(tab));
            let page = self.answer_of(&state, asked.command.verb, candidates, checks);
            taken.extend(page.tab.clone());
            pages.push(page);
        }
        let closed: Vec<TabId> = taken.into_iter().collect();
        let window = closed
            .first()
            .and_then(|tab| state.tab(tab.as_str()))
            .map(|tab| tab.window_id.clone());
        let answer = CommandAnswer {
            key: asked.key.clone(),
            profile: profile.clone(),
            command: asked.command.clone(),
            pages,
            now,
        };
        if let Err(problem) = self.dispatch_from_sync(Action::AnswerCommand(answer)) {
            log::warn!("a command from another device couldn't be answered: {problem}");
            return;
        }
        if let Some(window) = window.filter(|_| asked.command.verb.closes()) {
            self.say_closed_from_afar(window, &asked.command.from, closed.len());
        }
        if let Some(engine) = crate::sync_engine::ui_bridge::running(self) {
            engine.schedule(Duration::ZERO);
        }
    }

    fn open_tabs_from(
        &self,
        window: &WindowId,
        profile: &ProfileId,
        tabs: &[RemoteTab],
    ) -> Option<Vec<(usize, TabId)>> {
        let state = self.store().snapshot();
        let holds = |id: &WindowId| {
            state.window(id.as_str()).is_some_and(|w| {
                w.profile_id == *profile && !w.profile_id.is_incognito() && w.kind.has_tabs()
            })
        };
        if !holds(window) {
            return None;
        }
        let mut opened: Vec<(usize, TabId)> = Vec::new();
        for at in new_tabs(&state, profile, tabs) {
            let tab = NewTab {
                background: true,
                after: opened.last().map(|(_, tab)| tab.clone()),
                require_profile: Some(profile.clone()),
                snapshot: Some(Box::new(unloaded(&state, window, profile, &tabs[at]))),
                ..NewTab::default()
            };
            let outcome = self.dispatch_action(Action::NewTab {
                window: window.clone(),
                tab,
            });
            opened.push((at, outcome.ok()?.tab?));
        }
        Some(opened)
    }

    pub(crate) fn hear_of_command(&self, profile: &ProfileId, notice: &CommandNotice) {
        let opened = self.device_commands.opened.lock().remove(&notice.key);
        let state = self.store().snapshot();
        for (at, tab) in opened.into_iter().flatten() {
            let answers = notice.command.answer.as_ref();
            let place = answers
                .and_then(|answers| answers.get(at))
                .and_then(|answer| answer.place.as_ref());
            let page = notice.command.pages.get(at);
            let is_there = |url: &&String| {
                state
                    .tab(tab.as_str())
                    .is_some_and(|listed| listed.url == **url)
            };
            if let (Some(place), Some(url)) = (place, page.filter(is_there)) {
                self.keep_place_in(&tab, url, place);
            }
        }
        if notice.command.verb == Verb::Place {
            self.keep_place_told(&state, profile, notice);
        }
        self.say_of_command(profile, notice);
    }

    fn keep_place_told(&self, state: &BrowserState, profile: &ProfileId, notice: &CommandNotice) {
        let answers = notice.command.answer.iter().flatten();
        for (url, answer) in notice.command.pages.iter().zip(answers) {
            let shown = tabs_showing(state, profile, url).into_iter().next();
            if let (Some(place), Some(tab)) = (&answer.place, shown) {
                self.keep_place_in(&tab, url, place);
            }
        }
    }
}

fn listed(engine: &SyncEngine, profile: &ProfileId, device: &str) -> Vec<RemoteTab> {
    let lists = engine.published().view.remote_tabs;
    lists
        .get(profile)
        .and_then(|list| list.iter().find(|d| d.device_id == device))
        .filter(|list| list.takes_commands)
        .map(|list| {
            let can_be_named =
                |tab: &&RemoteTab| ardia_sync::adapters::tabs::sendable_url(&tab.url);
            let named = &list.tabs;
            named.iter().filter(can_be_named).cloned().collect()
        })
        .unwrap_or_default()
}

pub(crate) fn close_remote_tab(
    context: &ActionContext,
    profile: ProfileId,
    device: String,
    url: String,
) -> bool {
    let engine = context.engine();
    let is_listed = listed(engine, &profile, &device)
        .iter()
        .any(|tab| tab.url == url);
    let pages = [url];
    let is_asked =
        is_listed && engine.send_command(&profile, &device, Verb::Close, &pages, new_key());
    if is_asked {
        let [url] = pages;
        context.on_main(move |app| app.say_closing(&profile, &device, &url));
    }
    is_asked
}

pub(crate) fn ask_place(
    context: &ActionContext,
    profile: ProfileId,
    device: String,
    url: String,
) -> bool {
    let engine = context.engine();
    let is_listed = listed(engine, &profile, &device)
        .iter()
        .any(|tab| tab.url == url);
    is_listed && engine.send_command(&profile, &device, Verb::Place, &[url], new_key())
}

pub(crate) fn bring_tabs(
    context: &ActionContext,
    window: WindowId,
    profile: ProfileId,
    device: String,
) -> bool {
    let engine = context.engine();
    let tabs = listed(engine, &profile, &device);
    if tabs.is_empty() {
        return false;
    }
    let pages: Vec<String> = tabs.iter().map(|tab| tab.url.clone()).collect();
    let (from, count) = (profile.clone(), tabs.len());
    let opened = context
        .on_main(move |app| app.open_tabs_from(&window, &from, &tabs))
        .flatten();
    let Some(opened) = opened else {
        return false;
    };
    let has_opened = !opened.is_empty();
    let is_saved = engine.host().store().flush(SAVED_WITHIN);
    let key = new_key();
    let (named, places) = (key.clone(), opened);
    context.on_main(move |app| app.device_commands.opened.lock().insert(named, places));
    let is_asked =
        is_saved && engine.send_command(&profile, &device, Verb::Bring, &pages, key.clone());
    context.on_main(move |app| {
        if !is_asked {
            app.device_commands.opened.lock().remove(&key);
        }
        if is_asked || has_opened {
            app.say_brought(&profile, &device, count, is_asked);
        }
    });
    is_asked
}
