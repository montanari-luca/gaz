use ardia_state::WindowId;
use ardia_ui::host::{CompanionPage, Filling};

use super::AppCoordinator;

impl AppCoordinator {
    pub(super) fn open_companion(&self, window: &WindowId, page: CompanionPage) {
        ardia_telemetry::counts::count(match &page {
            CompanionPage::Note | CompanionPage::Fill(_, Filling::LatestNote) => {
                "companion_notes_opened"
            }
            CompanionPage::Chat | CompanionPage::Fill(_, Filling::Chat | Filling::Summary) => {
                "companion_chats_opened"
            }
            CompanionPage::Reader(_) => "companion_readers_opened",
        });
        match self.plugins_v3() {
            Some(manager) => manager.open_companion(window, page),
            None => log::warn!("Notes & Chat needs plugins, which haven't started"),
        }
    }
}
