use ardia_mobile_sync::LocalTabRecord;
use ardia_mobile_sync::companion::view::{DeviceKind, ViewDeviceTabs};
use ardia_sync_protocol::pick_up::{LastUse, used_last};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PageToContinue {
    pub device_id: String,
    pub device_name: String,
    pub kind: DeviceKind,
    pub url: String,
    pub title: String,
}

#[uniffi::export]
#[must_use]
pub fn page_to_continue(
    devices: Vec<ViewDeviceTabs>,
    here: Vec<LocalTabRecord>,
    now_ms: i64,
) -> Option<PageToContinue> {
    let used_here_at = |url: &str| {
        let open = here.iter().filter(|tab| tab.url == url);
        open.map(|tab| tab.last_active_ms).max()
    };
    let last = used_last(
        &devices,
        |device| LastUse {
            device_id: &device.device_id,
            used_at: device.used_at,
            first_page: device.tabs.first().map(|page| page.url.as_str()),
        },
        now_ms,
        used_here_at,
    )?;
    let page = last.tabs.first()?;
    Some(PageToContinue {
        device_id: last.device_id.clone(),
        device_name: last.device_name.clone(),
        kind: last.kind,
        url: page.url.clone(),
        title: page.title.clone(),
    })
}
