pub use ardia_sync_protocol::pick_up::OFFERED_FOR_MS;
use ardia_sync_protocol::pick_up::{LastUse, used_last};
pub use ardia_sync_protocol::tabs::sendable_url;

use crate::ids::WindowId;
use crate::model::Millis;
use crate::state::BrowserState;
use crate::sync_api::{DeviceKind, RemoteTabs};
use crate::windows::WindowKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickUp {
    pub device_id: String,
    pub device: String,
    pub kind: DeviceKind,
    pub os: Option<String>,
    pub url: String,
    pub title: String,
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
    let used_here_at = |url: &str| {
        let here = state
            .tabs
            .values()
            .filter(|tab| tab.profile_id == window.profile_id && !tab.live.peek && tab.url == url);
        here.map(|tab| tab.last_active_at).max()
    };
    let last = used_last(
        devices,
        |device| LastUse {
            device_id: &device.device_id,
            used_at: device.used_at,
            first_page: device.tabs.first().map(|page| page.url.as_str()),
        },
        now,
        used_here_at,
    )?;
    let page = last.tabs.first()?;
    Some(PickUp {
        device_id: last.device_id.clone(),
        device: last.name.clone(),
        kind: last.kind,
        os: last.os.clone(),
        url: page.url.clone(),
        title: page.title.clone(),
    })
}
