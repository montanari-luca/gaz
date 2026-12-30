use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ardia_authenticator::device_lock::DeviceLock;
use ardia_authenticator::marks::MarkKeys;
use ardia_authenticator::model::{NewAccount, Problem, Secret};
use ardia_authenticator::sync::{SyncedVault, VaultToSync};
use ardia_authenticator::{Desk, Keeper, Offer, SystemTimes};
use ardia_mobile_store::{SettingKey, SettingValue, now_ms};
use ardia_otp::{Cost, Vault};
use zeroize::Zeroizing;

use crate::core::{Core, Inner};
use crate::error::CoreResult;
use crate::events::{CoreEvent, EventHub};
use crate::paths::checked_dir;
use crate::worker::Lane;

mod bridge;
mod elsewhere;
mod files;
mod records;
#[cfg(test)]
mod tests;
mod transfer;

pub use bridge::{
    AuthenticatorDeviceError, AuthenticatorDeviceLock, AuthenticatorDeviceReadiness,
    AuthenticatorSiteKeys,
};
pub use records::{
    AuthenticatorAdded, AuthenticatorCode, AuthenticatorDeviceUnlock, AuthenticatorEntry,
    AuthenticatorExport, AuthenticatorFile, AuthenticatorFound, AuthenticatorLinks,
    AuthenticatorLockAfter, AuthenticatorMatch, AuthenticatorNewAccount, AuthenticatorOffer,
    AuthenticatorOther, AuthenticatorPhase, AuthenticatorPreview, AuthenticatorProblem,
    AuthenticatorRead, AuthenticatorSkipped, AuthenticatorView,
};

use bridge::{LockBridge, SiteKeysBridge};
use files::Files;
use records::{count, is_sure, skipped};

type Outcome<T> = Result<T, AuthenticatorProblem>;

pub(crate) struct Codes {
    desk: Desk,
    hub: Arc<EventHub>,
}

fn desk_over(
    files: Files,
    marks: Box<dyn MarkKeys>,
    device: Option<Arc<dyn AuthenticatorDeviceLock>>,
    cost: Cost,
) -> Desk {
    let device: Option<Arc<dyn DeviceLock>> = match device {
        Some(device) => Some(Arc::new(LockBridge(device))),
        None => None,
    };
    let keeper = Keeper::new(Box::new(files), marks, device, Box::new(SystemTimes), cost);
    keeper.load();
    keeper.check_device();
    let desk = Desk::new(keeper, cost);
    desk.refresh_view();
    desk
}

fn matches_on(desk: &Desk, origin: &str) -> AuthenticatorOffer {
    let view = desk.view();
    match desk.keeper.offer(origin) {
        Offer::Nothing => AuthenticatorOffer::Nothing,
        Offer::Locked => AuthenticatorOffer::Locked,
        Offer::Accounts(found) => AuthenticatorOffer::Accounts {
            matches: found
                .into_iter()
                .filter_map(|found| {
                    Some(AuthenticatorMatch {
                        entry: view.entry(&found.id)?.into(),
                        sure: is_sure(found.fit),
                    })
                })
                .collect(),
        },
    }
}

impl Codes {
    fn announce(&self) {
        if self.desk.refresh_view() {
            self.hub.send(CoreEvent::AuthenticatorChanged);
        }
    }
}

impl SyncedVault for Codes {
    fn saved(&self) -> VaultToSync {
        self.desk.keeper.saved_for_sync()
    }

    fn replace(&self, before: Option<&Vault>, after: Vault) -> bool {
        let taken = self.desk.keeper.take_synced(before, after);
        if taken {
            self.announce();
        }
        taken
    }

    fn found(&self, other: Option<&Vault>) {
        if self.desk.keeper.note_other(other) {
            self.announce();
        }
    }
}

impl Inner {
    pub(crate) fn lock_codes(&self) {
        if let Some(codes) = self.codes.lock().take() {
            codes.desk.keeper.lock();
        }
    }

    pub(crate) fn codes_to_sync(&self) -> Option<Arc<dyn SyncedVault>> {
        if self.store.setting(SettingKey::AuthenticatorSync) != SettingValue::Bool(true) {
            return None;
        }
        let codes = self.codes.lock().clone()?;
        Some(codes)
    }

    fn codes_left_sync(&self, codes: &Codes) {
        if !codes.desk.keeper.is_leaving_sync() {
            return;
        }
        let off = SettingValue::Bool(false);
        match self.store.set_setting(SettingKey::AuthenticatorSync, &off) {
            Ok(()) => codes.desk.keeper.left_sync(),
            Err(_) => crate::logging::log(
                crate::logging::LogLevel::Error,
                "authenticator.leave_sync",
                None,
            ),
        }
    }
}

#[derive(uniffi::Object)]
pub struct Authenticator {
    inner: Arc<Inner>,
    codes: Arc<Codes>,
    lane: Lane,
}

#[uniffi::export]
impl Core {
    pub async fn open_authenticator(
        &self,
        folder: Option<String>,
        device: Option<Arc<dyn AuthenticatorDeviceLock>>,
        site_keys: Arc<dyn AuthenticatorSiteKeys>,
    ) -> CoreResult<Arc<Authenticator>> {
        let folder = match folder {
            Some(folder) => checked_dir(&folder, "authenticator folder")?,
            None => self.inner.store.data_dir().to_owned(),
        };
        self.start_authenticator(folder, device, site_keys, Cost::default())
            .await
    }
}

impl Core {
    pub(crate) async fn start_authenticator(
        &self,
        data_dir: PathBuf,
        device: Option<Arc<dyn AuthenticatorDeviceLock>>,
        site_keys: Arc<dyn AuthenticatorSiteKeys>,
        cost: Cost,
    ) -> CoreResult<Arc<Authenticator>> {
        let lane = Lane::new("ardia-codes")?;
        let hub = Arc::clone(&self.inner.hub);
        let codes = lane
            .run(move || {
                let marks = Box::new(SiteKeysBridge(site_keys));
                let desk = desk_over(Files::inside(&data_dir), marks, device, cost);
                Ok(Arc::new(Codes { desk, hub }))
            })
            .await?;
        *self.inner.codes.lock() = Some(Arc::clone(&codes));
        self.inner.hub.send(CoreEvent::AuthenticatorChanged);
        Ok(Arc::new(Authenticator {
            inner: Arc::clone(&self.inner),
            codes,
            lane,
        }))
    }
}

impl Authenticator {
    async fn run<T, F>(&self, work: F) -> Outcome<T>
    where
        T: Send + 'static,
        F: FnOnce(&Desk) -> Result<T, Problem> + Send + 'static,
    {
        let (inner, codes) = (Arc::clone(&self.inner), Arc::clone(&self.codes));
        self.lane
            .run(move || {
                let done = work(&codes.desk);
                inner.codes_left_sync(&codes);
                codes.announce();
                if codes.desk.keeper.take_edited() {
                    codes.hub.send(CoreEvent::AuthenticatorEdited);
                }
                Ok(done)
            })
            .await
            .map_err(|_| AuthenticatorProblem::Stopped)?
            .map_err(AuthenticatorProblem::from)
    }
}

#[uniffi::export]
impl Authenticator {
    #[must_use]
    pub fn view(&self) -> AuthenticatorView {
        AuthenticatorView::from(&*self.codes.desk.view())
    }

    #[must_use]
    pub fn code(&self, id: String, unix_seconds: u64) -> Option<AuthenticatorCode> {
        self.codes
            .desk
            .code(&id, unix_seconds)
            .map(AuthenticatorCode::from)
    }

    #[must_use]
    pub fn offer(&self, origin: String) -> AuthenticatorOffer {
        let desk = &self.codes.desk;
        if !desk.view().offers {
            return AuthenticatorOffer::Nothing;
        }
        matches_on(desk, &origin)
    }

    pub fn lock(&self) {
        if self.codes.desk.keeper.lock() {
            self.codes.announce();
        }
    }

    pub fn touch(&self) {
        self.codes.desk.keeper.touch();
    }

    #[must_use]
    pub fn lock_if_idle(&self) -> bool {
        let locked = self.codes.desk.keeper.lock_if_idle();
        if locked {
            self.codes.announce();
        }
        locked
    }

    #[must_use]
    pub fn locks_in_ms(&self) -> Option<u64> {
        let at = self.codes.desk.keeper.locks_at()?;
        let left = at.saturating_duration_since(Instant::now());
        Some(u64::try_from(left.as_millis()).unwrap_or(u64::MAX))
    }

    pub async fn check_device(&self) -> Outcome<()> {
        self.run(|desk| {
            desk.keeper.load();
            desk.keeper.check_device();
            Ok(())
        })
        .await
    }

    pub async fn create(&self, password: String) -> Outcome<String> {
        let password = Zeroizing::new(password);
        self.run(move |desk| Ok(desk.keeper.create(&password, now_ms())?.as_str().to_owned()))
            .await
    }

    pub async fn unlock(&self, password: String) -> Outcome<()> {
        let password = Zeroizing::new(password);
        self.run(move |desk| desk.keeper.unlock(&password)).await
    }

    pub async fn unlock_with_device(&self) -> Outcome<()> {
        self.run(|desk| desk.keeper.unlock_with_device()).await
    }

    pub async fn use_device(&self, on: bool) -> Outcome<()> {
        self.run(move |desk| desk.keeper.use_device(on)).await
    }

    pub async fn recover(&self, recovery: String, password: String) -> Outcome<()> {
        let (recovery, password) = (Zeroizing::new(recovery), Zeroizing::new(password));
        self.run(move |desk| desk.keeper.recover(&recovery, &password, now_ms()))
            .await
    }

    pub async fn change_password(&self, current: String, password: String) -> Outcome<()> {
        let (current, password) = (Zeroizing::new(current), Zeroizing::new(password));
        self.run(move |desk| desk.keeper.change_password(&current, &password, now_ms()))
            .await
    }

    pub async fn new_recovery_key(&self, password: String) -> Outcome<String> {
        let password = Zeroizing::new(password);
        self.run(move |desk| {
            let recovery = desk.keeper.new_recovery_key(&password, now_ms())?;
            Ok(recovery.as_str().to_owned())
        })
        .await
    }

    pub async fn set_lock_after(&self, after: AuthenticatorLockAfter) -> Outcome<()> {
        self.run(move |desk| desk.keeper.set_lock_after(after.into()))
            .await
    }

    pub async fn set_offers(&self, on: bool) -> Outcome<()> {
        self.run(move |desk| desk.keeper.set_offers(on)).await
    }

    pub async fn add(&self, account: AuthenticatorNewAccount) -> Outcome<AuthenticatorAdded> {
        let account = NewAccount::from(account);
        self.run(move |desk| {
            let added = desk.add(&account, now_ms())?;
            Ok(AuthenticatorAdded {
                ids: added.ids,
                already: count(added.already),
            })
        })
        .await
    }

    pub async fn rename(
        &self,
        id: String,
        issuer: String,
        name: String,
        sites: Vec<String>,
    ) -> Outcome<()> {
        self.run(move |desk| desk.rename(&id, (&issuer, &name), &sites, now_ms()))
            .await
    }

    pub async fn remove(&self, id: String) -> Outcome<()> {
        self.run(move |desk| desk.keeper.remove(&id)).await
    }

    pub async fn remember_site(&self, id: String, origin: String) -> Outcome<()> {
        self.run(move |desk| desk.remember_site(&id, &origin, now_ms()))
            .await
    }

    pub async fn read_text(&self, text: String) -> Outcome<AuthenticatorRead> {
        let text = Zeroizing::new(text);
        self.run(move |desk| Ok(desk.take_text(&text)?.into()))
            .await
    }

    pub async fn read_file(&self, bytes: Vec<u8>, name: String) -> Outcome<AuthenticatorRead> {
        let bytes = Zeroizing::new(bytes);
        self.run(move |desk| Ok(desk.take_file(&bytes, PathBuf::from(name))?.into()))
            .await
    }

    pub async fn read_picture(
        &self,
        links: Vec<String>,
        name: Option<String>,
    ) -> Outcome<AuthenticatorRead> {
        let links = Zeroizing::new(links);
        self.run(move |desk| {
            let taken = desk.take(|intake, known| match name {
                Some(name) => intake.take_picture(&links, PathBuf::from(name), known),
                None => intake.take_links(&links, known),
            });
            Ok(taken?.into())
        })
        .await
    }

    pub async fn open_backup(&self, password: String) -> Outcome<AuthenticatorPreview> {
        let password = Zeroizing::new(password);
        self.run(move |desk| Ok(desk.open_backup(&password)?.into()))
            .await
    }

    pub async fn import(&self, chosen: Vec<u32>) -> Outcome<AuthenticatorAdded> {
        self.run(move |desk| {
            let chosen: Vec<usize> = chosen
                .into_iter()
                .filter_map(|at| usize::try_from(at).ok())
                .collect();
            let added = desk.import(&chosen, now_ms())?;
            Ok(AuthenticatorAdded {
                ids: added.ids,
                already: count(added.already),
            })
        })
        .await
    }

    pub async fn export(
        &self,
        kind: AuthenticatorExport,
        password: String,
        backup_password: String,
    ) -> Outcome<AuthenticatorFile> {
        let (password, backup) = (Secret::new(password), Secret::new(backup_password));
        self.run(move |desk| {
            let kind = kind.into();
            let bytes = desk.export(kind, &password, &backup, now_ms())?;
            Ok(AuthenticatorFile {
                name: kind.file_name().to_owned(),
                bytes: bytes.to_vec(),
            })
        })
        .await
    }

    pub async fn google_links(&self, password: String) -> Outcome<AuthenticatorLinks> {
        let password = Secret::new(password);
        self.run(move |desk| {
            let written = desk.google_links(&password)?;
            Ok(AuthenticatorLinks {
                links: written
                    .links
                    .iter()
                    .map(|link| link.as_str().to_owned())
                    .collect(),
                skipped: skipped(written.skipped),
            })
        })
        .await
    }

    pub async fn combine(&self, password: String) -> Outcome<AuthenticatorAdded> {
        let password = Zeroizing::new(password);
        self.run(move |desk| {
            let added = desk.keeper.combine(&password, now_ms())?;
            Ok(AuthenticatorAdded {
                ids: added.ids,
                already: count(added.already),
            })
        })
        .await
    }

    pub async fn leave_other_out(&self) -> Outcome<()> {
        self.run(|desk| desk.keeper.leave_other_out()).await
    }

    pub async fn erase(&self, password: String) -> Outcome<()> {
        let password = Zeroizing::new(password);
        self.run(move |desk| desk.keeper.erase(&password)).await
    }

    pub async fn start_over(&self) -> Outcome<()> {
        self.run(|desk| desk.keeper.start_over()).await
    }
}

#[uniffi::export]
#[must_use]
pub fn authenticator_field_script() -> String {
    ardia_authenticator::CODE_FIELD_SCRIPT.to_owned()
}

#[uniffi::export]
#[must_use]
pub fn is_authenticator_setup_link(text: String) -> bool {
    ardia_otp::uri::is_setup_link(&text) || ardia_otp::google::is_export_link(&text)
}
