use ardia_state::BrowserState;
use ardia_state::WindowId;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::omnibox::url::display_url;
use ardia_state::pick_up::{PickUp, pick_up, sendable_url};
use ardia_state::store::now_ms;
use ardia_state::tab_commands::tabs_showing;
use gpui::{Context, SharedString, Window};

use crate::host::UiHost;
use crate::omnibox::{Disposition, Outcome};
use crate::sync_api::{SyncAction, device_symbol_for};
use crate::window::browser_window::BrowserWindowView;

const COMMAND: &str = "pickUp:";

pub fn offered(host: &dyn UiHost, state: &BrowserState, window: &WindowId) -> Option<PickUp> {
    let profile = state.windows.get(window)?.profile_id.clone();
    if !state.settings.continue_from_devices || profile.is_incognito() {
        return None;
    }
    let status = host.sync_status();
    let devices = status.engine.remote_tabs.get(&profile)?;
    pick_up(state, window, devices, now_ms())
}

pub fn command(offer: &PickUp) -> SharedString {
    format!("{COMMAND}{}|{}", offer.device_id, offer.url).into()
}

pub fn symbol(offer: &PickUp) -> &'static str {
    device_symbol_for(offer.kind, &offer.device, offer.os.as_deref())
}

pub fn page_title(offer: &PickUp) -> String {
    if offer.title.trim().is_empty() {
        display_url(&offer.url)
    } else {
        offer.title.clone()
    }
}

pub fn from(offer: &PickUp) -> String {
    crate::i18n::tf("Continue from {device}", &[("device", &offer.device)])
}

pub fn row(offer: &PickUp) -> Suggestion {
    Suggestion::Action {
        id: command(offer).to_string(),
        title: page_title(offer),
        hint: Some(from(offer)),
        icon: Some(symbol(offer).to_owned()),
    }
}

pub fn is_row(row: &Suggestion) -> bool {
    matches!(row, Suggestion::Action { id, .. } if id.starts_with(COMMAND))
}

impl BrowserWindowView {
    pub(crate) fn run_pick_up(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(asked) = id.strip_prefix(COMMAND) else {
            return false;
        };
        let state = self.host.store().snapshot();
        let shown = state.window(self.window_id.as_str());
        let profile = shown.map(|shown| shown.profile_id.clone());
        let profile = profile.filter(|profile| !profile.is_incognito());
        let asked = asked.split_once('|').filter(|(_, url)| sendable_url(url));
        let (Some(profile), Some((device, url))) = (profile, asked) else {
            return true;
        };
        let (device, url) = (device.to_owned(), url.to_owned());
        let disposition = Disposition::Current;
        let outcome = match tabs_showing(&state, &profile, &url).into_iter().next() {
            Some(tab) => Outcome::Switch {
                tab,
                url: url.clone(),
                disposition,
            },
            None => Outcome::Go {
                url: url.clone(),
                disposition,
            },
        };
        self.run_outcome(outcome, window, cx);
        drop(self.host.sync_action(SyncAction::AskPlace {
            profile,
            device,
            url,
        }));
        true
    }
}
