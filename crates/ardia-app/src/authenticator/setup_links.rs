use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use ardia_engine::{EngineEvent, EngineTabId, TabCommand};
use ardia_state::TabId;
use ardia_state::actions::Action;
use ardia_state::omnibox::url::is_setup_link;
use ardia_ui::authenticator::Secret;
use ardia_ui::i18n::{t, tf};
use ardia_ui::settings::SettingsDestination;
use serde_json::{Value, json};

use crate::coordinator::{AppCoordinator, ShellEffect};

const ASK: &str = "authenticator-link-";

static LAST_ASK: AtomicU64 = AtomicU64::new(0);

fn opened_by(action: &Action) -> Option<&str> {
    match action {
        Action::Navigate { input, .. } => Some(input),
        Action::NewTab { tab, .. } if tab.snapshot.is_none() && tab.opener.is_none() => {
            tab.url.as_deref()
        }
        Action::OpenWindow { url, .. } | Action::OpenInContainer { url, .. } => url.as_deref(),
        _ => None,
    }
}

fn is_this_app(path: &str) -> bool {
    let running = std::env::current_exe().and_then(std::fs::canonicalize);
    let asked = std::fs::canonicalize(Path::new(path));
    matches!((running, asked), (Ok(running), Ok(asked)) if running.starts_with(&asked))
}

pub(crate) fn ask_in_gaz(request: &Value) -> Option<Value> {
    let text = |key: &str| request.get(key).and_then(Value::as_str);
    let url = text("url").filter(|url| is_setup_link(url))?;
    let other_app = text("app").is_some() && !text("appPath").is_some_and(is_this_app);
    if other_app {
        return None;
    }
    let message = match text("origin") {
        Some(origin) => tf(
            "{site} wants to add a two-factor code to Gaz.",
            &[("site", origin)],
        ),
        None => t("This page wants to add a two-factor code to Gaz.").to_owned(),
    };
    Some(json!({
        "id": format!("{ASK}{}", LAST_ASK.fetch_add(1, Ordering::Relaxed) + 1),
        "url": url,
        "scheme": text("scheme"),
        "origin": text("origin"),
        "app": "Gaz",
        "appPath": text("appPath"),
        "icon": text("icon"),
        "title": t("Open Authenticator?"),
        "message": message,
        "remember": Value::Null,
    }))
}

impl AppCoordinator {
    pub(crate) fn open_setup_link(&self, url: &str, activate: bool) -> bool {
        if !is_setup_link(url) || !crate::links::is_openable(url) {
            return false;
        }
        let Some(desk) = self.authenticator() else {
            return false;
        };
        desk.hold_link(Secret::new(url.trim()));
        ardia_telemetry::counts::count("incoming_links_authenticator");
        self.effect(ShellEffect::OpenSettings {
            destination: Some(SettingsDestination::authenticator()),
            activate,
        });
        true
    }

    pub(crate) fn open_setup_links_in(&self, urls: Vec<String>, activate: bool) -> Vec<String> {
        urls.into_iter()
            .filter(|url| !self.open_setup_link(url, activate))
            .collect()
    }

    pub(crate) fn opened_as_setup_link(&self, action: &Action) -> bool {
        opened_by(action).is_some_and(|url| self.open_setup_link(url, true))
    }

    pub(crate) fn ask_to_open_the_authenticator(&self, page: EngineTabId, request: &Value) -> bool {
        let Some(ours) = ask_in_gaz(request) else {
            return false;
        };
        let Some(tab) = self.state_tab(page) else {
            self.bridge
                .lock()
                .prompts
                .hold(EngineEvent::ExternalAppRequest {
                    tab: page,
                    request: request.clone(),
                });
            return true;
        };
        if let Some(id) = request.get("id").and_then(Value::as_str)
            && let Some(engine) = self.engine()
            && let Err(problem) = engine.resolve_external_app(id, false, false)
        {
            log::debug!("the page's own app question was already gone: {problem}");
        }
        if self.bridge.lock().prompts.external_app(&tab, &ours) {
            self.publish_prompts(&tab);
        }
        true
    }

    pub(crate) fn answer_setup_link_ask(&self, request_id: &str, open: bool) -> bool {
        if !request_id.starts_with(ASK) {
            return false;
        }
        let url = self
            .bridge
            .lock()
            .prompts
            .external_app_url(request_id)
            .map(str::to_owned);
        if let Some(url) = url.filter(|_| open) {
            self.open_setup_link(&url, true);
        }
        let tab = self.bridge.lock().prompts.settle_request(request_id);
        if let Some(tab) = tab {
            self.publish_prompts(&tab);
            if open {
                self.close_if_opened_for_a_link(&tab);
            }
        }
        true
    }

    fn close_if_opened_for_a_link(&self, tab: &TabId) {
        let state = self.store.snapshot();
        let empty = state.tab(tab.as_str()).is_some_and(|listed| {
            listed.link_opener_id.is_some() && matches!(listed.url.as_str(), "" | "about:blank")
        });
        if let (true, Some(page), Some(engine)) = (empty, self.engine_tab(tab), self.engine())
            && let Err(problem) = engine.tab_command(page, TabCommand::CloseNow)
        {
            log::debug!("the tab a setup link opened was already gone: {problem}");
        }
    }
}
