use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ardia_state::sync_api::{FolderInfo, PhraseProblem, SyncState, relay_address};
use ardia_state::sync_engine::sync_core::SyncKeys;

use super::live::{Live, News, Target};
use super::{Problem, Session};
use crate::SyncEngine;
use crate::vault::Vault;

#[derive(Default)]
pub(crate) struct Link {
    session: parking_lot::Mutex<Option<Arc<Session>>>,
    live: Live,
    pub(super) desk: parking_lot::Mutex<super::setup::Desk>,
    pub(super) pairing: parking_lot::Mutex<super::pairing::Pairing>,
}

impl Link {
    pub(crate) fn session(&self, address: &str) -> Arc<Session> {
        let mut session = self.session.lock();
        match &*session {
            Some(known) if known.address() == address => Arc::clone(known),
            _ => Arc::clone(session.insert(Session::new(address))),
        }
    }

    pub(crate) fn hang_up(&self) {
        self.live.stop();
    }
}

impl SyncEngine {
    pub(crate) fn relayed(&self, folder: &str, keys: &Arc<SyncKeys>) -> Option<Vault> {
        let session = self.relay.session(relay_address(folder)?);
        Some(Vault::relayed(Arc::clone(keys), session))
    }

    pub(crate) fn relay_problem(&self, folder: &str) -> Option<Problem> {
        let session = self.relay.session(relay_address(folder)?);
        Some(session.problem().unwrap_or(Problem::Unavailable))
    }

    pub(crate) fn relay_info(&self, folder: &str) -> Option<FolderInfo> {
        relay_address(folder)?;
        let held = self
            .keys
            .keys()
            .and_then(|keys| self.relayed(folder, &keys)?.relay_chain_exists());
        let reached = held.is_none_or(|held| held.is_ok());
        Some(FolderInfo {
            path: folder.to_owned(),
            default_path: self.default_folder_path().unwrap_or_default(),
            icloud_available: self.icloud_available(),
            exists: reached,
            writable: reached,
            has_sync_data: held.is_none_or(|held| held == Ok(true)),
            ..FolderInfo::default()
        })
    }

    pub(crate) fn relay_accepts(vault: &Vault) -> Option<Result<(), PhraseProblem>> {
        Some(match vault.relay_chain_exists()? {
            Ok(true) => Ok(()),
            Ok(false) => Err(PhraseProblem::NoData),
            Err(Problem::Denied) => Err(PhraseProblem::Mismatch),
            Err(_) => Err(PhraseProblem::Unavailable),
        })
    }

    pub(crate) fn follow_relay(self: &Arc<Self>) {
        let session = self.relay_to_follow();
        let target = session.as_ref().and_then(|session| {
            let keys = self.keys.keys()?;
            Some(Target {
                address: session.address().to_owned(),
                chain: keys.chain_tag().to_owned(),
                token: keys.relay_token(),
                device: session.device().to_owned(),
            })
        });
        let (Some(session), Some(_)) = (session, &target) else {
            self.relay.hang_up();
            return;
        };
        if session.problem().is_some() {
            return;
        }
        let engine = Arc::downgrade(self);
        self.relay.live.follow(target, || {
            Box::new(move |news| {
                if let Some(engine) = engine.upgrade() {
                    engine.hear_relay(news);
                }
            })
        });
    }

    fn relay_to_follow(&self) -> Option<Arc<Session>> {
        if self.quitting.load(Ordering::Acquire)
            || self.stopping.load(Ordering::Acquire)
            || self.status().state == SyncState::Locked
        {
            return None;
        }
        let folder = {
            let doc = self.doc.lock();
            doc.enabled.then(|| doc.folder.clone()).flatten()?
        };
        Some(self.relay.session(relay_address(&folder)?))
    }

    fn hear_relay(&self, news: News) {
        match news {
            News::Connected(connected) => {
                self.schedule.lock().hear_from_relay(connected);
                self.wake.notify_all();
            }
            News::Changed(seq) => {
                let behind = self
                    .relay_to_follow()
                    .is_some_and(|session| session.seq() < seq);
                if behind {
                    self.schedule(Duration::ZERO);
                }
            }
            News::Asked(_) => {}
        }
    }
}
