use ardia_state::ProfileId;

use super::browser_window::BrowserWindowView;
use crate::sync_api::SyncAction;

pub(crate) const CLOSE_SYNCED_TAB: &str = "syncCloseTab:";
pub(crate) const BRING_SYNCED_TABS: &str = "syncBringTabs:";

impl BrowserWindowView {
    pub(super) fn run_device_command(&self, id: &str) -> bool {
        let asked = if let Some(rest) = id.strip_prefix(CLOSE_SYNCED_TAB) {
            let mut parts = rest.splitn(3, ':');
            let (Some(profile), Some(device), Some(url)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return true;
            };
            SyncAction::CloseRemoteTab {
                profile: ProfileId::new(profile),
                device: device.to_owned(),
                url: url.to_owned(),
            }
        } else if let Some(rest) = id.strip_prefix(BRING_SYNCED_TABS) {
            let Some((profile, device)) = rest.split_once(':') else {
                return true;
            };
            SyncAction::BringTabs {
                window: self.window_id.clone(),
                profile: ProfileId::new(profile),
                device: device.to_owned(),
            }
        } else {
            return false;
        };
        drop(self.host.sync_action(asked));
        true
    }
}
