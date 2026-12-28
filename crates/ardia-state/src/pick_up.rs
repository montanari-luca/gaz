use ardia_sync_protocol::commands::CLOCKS_DIFFER_MS;
pub use ardia_sync_protocol::tabs::sendable_url;

use crate::ids::WindowId;
use crate::model::Millis;
use crate::state::BrowserState;
use crate::sync_api::{DeviceKind, RemoteTabs};
use crate::windows::WindowKind;

pub const OFFERED_FOR_MS: Millis = 15 * 60_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickUp {
    pub device_id: String,
    pub device: String,
    pub kind: DeviceKind,
    pub os: Option<String>,
    pub url: String,
    pub title: String,
}

fn is_recent(used_at: Millis, now: Millis) -> bool {
    (-CLOCKS_DIFFER_MS..=OFFERED_FOR_MS).contains(&now.saturating_sub(used_at))
}

pub fn pick_up(
    state: &BrowserState,
    window: &WindowId,
    devices: &[RemoteTabs],
    now: Millis,
) -> Option<PickUp> {
    let window = state.windows.get(window)?;
    let may_offer = state.settings.continue_from_devices
        && window.kind == WindowKind::Main
        && !window.profile_id.is_incognito();
    if !may_offer {
        return None;
    }
    let recent = devices
        .iter()
        .filter_map(|device| Some((device.used_at?, device)))
        .filter(|(used_at, _)| is_recent(*used_at, now));
    let (used_at, last) = recent.max_by_key(|(used_at, device)| (*used_at, &device.device_id))?;
    let page = last.tabs.first().filter(|page| sendable_url(&page.url))?;
    let mut here = state
        .tabs
        .values()
        .filter(|tab| tab.profile_id == window.profile_id && !tab.live.peek && tab.url == page.url);
    if here.any(|tab| tab.last_active_at >= used_at) {
        return None;
    }
    Some(PickUp {
        device_id: last.device_id.clone(),
        device: last.name.clone(),
        kind: last.kind,
        os: last.os.clone(),
        url: page.url.clone(),
        title: page.title.clone(),
    })
}
