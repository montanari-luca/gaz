use std::sync::{Arc, Weak};
use std::time::Duration;

use ardia_otp::Vault;
use ardia_sync::adapters::authenticator::{SyncedVault, VaultToSync};

use crate::authenticator::desk::Desk;
use crate::coordinator::AppCoordinator;
use crate::sync_engine::ui_bridge::{ChoiceAck, running};

pub const SYNC_TYPE: &str = "authenticator";
const AFTER_EDIT: Duration = Duration::from_millis(ardia_sync::AFTER_EDIT_MS);

struct Shared {
    desk: Arc<Desk>,
    app: Weak<AppCoordinator>,
}

impl Shared {
    fn show(&self) {
        if let Some(app) = self.app.upgrade() {
            let desk = self.desk.clone();
            app.post(move |app| app.publish_authenticator(&desk));
        }
    }
}

impl SyncedVault for Shared {
    fn saved(&self) -> VaultToSync {
        self.desk.keeper.saved_for_sync()
    }

    fn replace(&self, before: Option<&Vault>, after: Vault) -> bool {
        let taken = self.desk.keeper.take_synced(before, after);
        if taken {
            self.show();
        }
        taken
    }

    fn found(&self, other: Option<&Vault>) {
        if self.desk.keeper.note_other(other) {
            self.show();
        }
    }
}

impl AppCoordinator {
    pub(crate) fn authenticator_for_sync(&self) -> Option<Arc<dyn SyncedVault>> {
        Some(Arc::new(Shared {
            desk: self.authenticator()?,
            app: self.weak(),
        }))
    }

    pub(super) fn sync_authenticator(&self, desk: &Arc<Desk>) {
        let edited = desk.keeper.take_edited();
        let engine = running(self);
        if desk.keeper.is_leaving_sync() {
            let known = match &engine {
                Some(engine) => Some(engine.enabled()),
                None => {
                    let status = &self.bridge.lock().sync_status;
                    status.loaded.then_some(status.enabled)
                }
            };
            match known {
                Some(true) => {
                    let desk = desk.clone();
                    let ack = ChoiceAck::new(move |_| desk.keeper.left_sync());
                    self.write_sync_type_then(SYNC_TYPE, false, Some(ack));
                }
                Some(false) => desk.keeper.left_sync(),
                None => self.refresh_sync(),
            }
        } else if edited && let Some(engine) = engine.filter(|engine| engine.enabled()) {
            engine.schedule(AFTER_EDIT);
        }
    }

    pub(crate) fn sync_was_read(&self) {
        let desk = self.authenticator.get().cloned();
        if let Some(desk) = desk.filter(|desk| desk.keeper.is_leaving_sync()) {
            self.sync_authenticator(&desk);
        }
    }
}
