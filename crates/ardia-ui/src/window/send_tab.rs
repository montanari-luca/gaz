use ardia_state::TabId;

use super::browser_window::BrowserWindowView;
use crate::popovers::menu_items::{SEND_TAB, SEND_TAB_EVERYWHERE};
use crate::sync_api::{SendTo, SyncAction};

fn asked(id: &str) -> Option<(&str, SendTo)> {
    if let Some(tab) = id.strip_prefix(SEND_TAB_EVERYWHERE) {
        return Some((tab, SendTo::AllDevices));
    }
    let (tab, device) = id.strip_prefix(SEND_TAB)?.split_once(':')?;
    Some((tab, SendTo::Device(device.to_owned())))
}

impl BrowserWindowView {
    pub(super) fn run_send_tab(&self, id: &str) -> bool {
        let Some((tab, to)) = asked(id) else {
            return false;
        };
        let tab = TabId::new(tab);
        drop(self.host.sync_action(SyncAction::SendTab { tab, to }));
        true
    }
}
