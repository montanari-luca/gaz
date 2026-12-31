use ardia_state::actions::{Action, PageUpdate};
use ardia_state::{TabId, WindowId};

use super::{AppCoordinator, action_name};

pub(super) fn dispatch_from_ui(app: &AppCoordinator, action: Action) {
    app.note_find_closed(&action);
    app.show_held_windows_clicked_into(&action);
    dispatch(app, action);
}

pub(super) fn dispatch_batch(app: &AppCoordinator, actions: Vec<Action>) {
    let before = app.shown_state();
    let has_restore = actions
        .iter()
        .any(|action| matches!(action, Action::RestoreClosed { .. }));
    if app.store.dispatch_batch(actions).is_ok() && has_restore {
        let after = app.shown_state();
        let mut profiles = std::collections::HashSet::new();
        for (id, tab) in after.tabs.iter() {
            if !before.tabs.contains_key(id) {
                profiles.insert(tab.page_profile().clone());
            }
        }
        for profile in &profiles {
            app.clear_profile_failures(profile);
        }
        if !profiles.is_empty() && app.side.is_owner() && app.is_started() {
            app.reconcile();
        }
    }
}

pub(super) fn dispatch(app: &AppCoordinator, action: Action) {
    if let Action::ActivateTab { tab } = &action {
        crate::launch_journey::note_switch_asked(&app.store.snapshot(), tab);
    }
    let asked_at = ardia_telemetry::ids::now_ms();
    let blank_tab = matches!(&action, Action::NewTab { tab, .. } if tab.url.is_none());
    let name = action_name(&action);
    match app.dispatch_action(action) {
        Ok(outcome) if blank_tab => {
            if let Some(tab) = outcome.tab {
                ardia_telemetry::journeys::begin_new_tab(
                    tab.as_str(),
                    asked_at,
                    ardia_telemetry::ids::now_ms(),
                );
            }
        }
        Ok(_) => {}
        Err(problem) => log::debug!("{name} changed nothing: {problem}"),
    }
}

pub(super) fn dispatch_new_tab(
    app: &AppCoordinator,
    window: WindowId,
    tab: ardia_state::NewTab,
) -> Option<ardia_ui::host::DispatchedNewTab> {
    let asked_at = ardia_telemetry::ids::now_ms();
    let blank_tab = tab.url.is_none();
    match app.dispatch_action(Action::NewTab { window, tab }) {
        Ok(outcome) => {
            if blank_tab && let Some(tab) = &outcome.tab {
                ardia_telemetry::journeys::begin_new_tab(
                    tab.as_str(),
                    asked_at,
                    ardia_telemetry::ids::now_ms(),
                );
            }
            outcome.tab.map(|tab| {
                let pending = app
                    .bridge
                    .lock()
                    .pending_new_tab_openings
                    .remove(&tab)
                    .and_then(|flag| flag.upgrade());
                ardia_ui::host::DispatchedNewTab::new(tab, pending)
            })
        }
        Err(problem) => {
            log::debug!("NewTab changed nothing: {problem}");
            None
        }
    }
}

impl AppCoordinator {
    pub(super) fn note_leaving_new_tab(&self, tab: &TabId) {
        let from_new_tab = self
            .store
            .snapshot()
            .tab(tab.as_str())
            .is_some_and(|t| t.url.is_empty());
        let mut bridge = self.bridge.lock();
        let runtime = bridge.runtime_mut(tab);
        let shown = runtime.new_tab_shown.take().is_some();
        runtime.back_to_new_tab |= from_new_tab || shown;
    }

    pub(super) fn show_new_tab_behind(&self, tab: &TabId) -> bool {
        let state = self.store.snapshot();
        let Some(listed) = state.tab(tab.as_str()) else {
            return false;
        };
        let mut bridge = self.bridge.lock();
        let Some(runtime) = bridge.tab_runtime.get_mut(tab) else {
            return false;
        };
        if listed.live.can_go_back
            || listed.url.is_empty()
            || runtime.new_tab_shown.is_some()
            || !runtime.back_to_new_tab
        {
            return false;
        }
        runtime.new_tab_shown = Some((
            listed.url.clone(),
            listed.title.clone(),
            listed.favicon.clone(),
        ));
        drop(bridge);
        self.dispatch_quietly(Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                url: Some(String::new()),
                title: Some(String::new()),
                favicon: Some(None),
                opened_by_page: Some(false),
                ..PageUpdate::default()
            },
        });
        true
    }

    pub(super) fn hide_new_tab(&self, tab: &TabId) -> bool {
        let Some((url, title, favicon)) = self
            .bridge
            .lock()
            .tab_runtime
            .get_mut(tab)
            .and_then(|runtime| runtime.new_tab_shown.take())
        else {
            return false;
        };
        self.dispatch_quietly(Action::UpdatePage {
            tab: tab.clone(),
            update: PageUpdate {
                url: Some(url),
                title: Some(title),
                favicon: Some(favicon),
                ..PageUpdate::default()
            },
        });
        true
    }
}
