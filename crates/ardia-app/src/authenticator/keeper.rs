use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ardia_otp::sites::{self, Match};
use ardia_otp::vault::Added;
use ardia_otp::{Account, Code, Cost, Draft, Error, Vault, VaultKey, kdf};
use ardia_ui::authenticator::{
    AuthenticatorProblem as Problem, DeviceUnlock, DeviceUnlockState, LockAfter, Phase,
};
use parking_lot::Mutex;
use zeroize::Zeroizing;

use crate::authenticator::device_lock::{DeviceLock, DeviceRefusal, Readiness};
use crate::authenticator::files::{DeviceDoc, DeviceKey, Files, SavedVault};
use crate::authenticator::marks::{MarkKey, MarkKeys};
use crate::authenticator::told;
use crate::authenticator::tries::Tries;
use crate::clock::Clock;

enum Stored {
    Unread,
    Missing,
    Damaged,
    TooNew,
    Ready(Box<Vault>),
}

struct Opened {
    key: VaultKey,
    accounts: Vec<Account>,
    unreadable: usize,
    used: Used,
}

#[derive(Clone, Copy)]
struct Used {
    at: Instant,
    wall: SystemTime,
}

struct State {
    stored: Stored,
    opened: Option<Opened>,
    device: DeviceDoc,
    mark_key: Option<MarkKey>,
    readiness: Readiness,
    locks: u64,
    tries: Tries,
}

pub struct Shown {
    pub phase: Phase,
    pub device: Option<DeviceUnlock>,
    pub accounts: Vec<Account>,
    pub unreadable: usize,
    pub lock_after: LockAfter,
    pub offers: bool,
}

pub enum Offer {
    Nothing,
    Locked,
    Accounts(Vec<Match>),
}

pub struct Keeper {
    files: Files,
    marks: Box<dyn MarkKeys>,
    device: Option<Arc<dyn DeviceLock>>,
    clock: Clock,
    wall: fn() -> SystemTime,
    cost: Cost,
    writing: Mutex<()>,
    writing_device: Mutex<()>,
    state: Mutex<State>,
}

fn refused(refusal: DeviceRefusal, name: &'static str) -> Problem {
    match refusal {
        DeviceRefusal::Cancelled => Problem::Cancelled,
        DeviceRefusal::Changed => Problem::DeviceChanged(name),
        DeviceRefusal::NotNow => Problem::DeviceNotNow(name),
        DeviceRefusal::Failed => Problem::DeviceRefused(name),
    }
}

impl Keeper {
    pub fn new(
        files: Files,
        marks: Box<dyn MarkKeys>,
        device: Option<Arc<dyn DeviceLock>>,
        clock: Clock,
        cost: Cost,
    ) -> Keeper {
        Keeper {
            files,
            marks,
            device,
            clock,
            wall: SystemTime::now,
            cost,
            writing: Mutex::new(()),
            writing_device: Mutex::new(()),
            state: Mutex::new(State {
                stored: Stored::Unread,
                opened: None,
                device: DeviceDoc::default(),
                mark_key: None,
                readiness: Readiness::Absent,
                locks: 0,
                tries: Tries::default(),
            }),
        }
    }

    pub fn load(&self) {
        let _turn = self.writing.lock();
        if !matches!(self.state.lock().stored, Stored::Unread) {
            return;
        }
        let stored = match self.files.read_vault() {
            SavedVault::Missing => Stored::Missing,
            SavedVault::Damaged => Stored::Damaged,
            SavedVault::TooNew => Stored::TooNew,
            SavedVault::Good(vault) => Stored::Ready(vault),
        };
        let device = self.files.read_device();
        let mark_key = match &stored {
            Stored::Ready(vault) => self.marks.read(&vault.id),
            _ => None,
        };
        let mut state = self.state.lock();
        state.stored = stored;
        state.device = device;
        state.mark_key = mark_key;
    }

    pub fn shown(&self) -> Shown {
        let name = self.device.as_ref().map(|device| device.name());
        let state = self.state.lock();
        let phase = match (&state.stored, &state.opened) {
            (Stored::Unread, _) => Phase::Loading,
            (Stored::Missing, _) => Phase::Missing,
            (Stored::Damaged, _) => Phase::Damaged,
            (Stored::TooNew, _) => Phase::TooNew,
            (Stored::Ready(_), None) => Phase::Locked,
            (Stored::Ready(_), Some(_)) => Phase::Open,
        };
        let has_key = state.device.unlock.is_some();
        let device = name.and_then(|name| {
            let state = match state.readiness {
                Readiness::Absent => return None,
                _ if state.device.unlock_changed => DeviceUnlockState::Changed,
                Readiness::NotNow if has_key => DeviceUnlockState::NotNow,
                Readiness::Ready if has_key => DeviceUnlockState::On,
                Readiness::NotNow | Readiness::Ready => DeviceUnlockState::Off,
            };
            Some(DeviceUnlock { name, state })
        });
        Shown {
            phase,
            device,
            accounts: state
                .opened
                .as_ref()
                .map(|opened| opened.accounts.clone())
                .unwrap_or_default(),
            unreadable: state.opened.as_ref().map_or(0, |opened| opened.unreadable),
            lock_after: LockAfter::of_seconds(state.device.lock_after),
            offers: state.device.offers,
        }
    }

    pub fn check_device(&self) -> bool {
        let Some(device) = &self.device else {
            return false;
        };
        let readiness = device.readiness();
        std::mem::replace(&mut self.state.lock().readiness, readiness) != readiness
    }

    fn ready(&self) -> Result<(Vault, u64), Problem> {
        let state = self.state.lock();
        match &state.stored {
            Stored::Ready(vault) => Ok(((**vault).clone(), state.locks)),
            _ => Err(Problem::Locked),
        }
    }

    fn checked_try<T>(&self, attempt: impl FnOnce() -> Result<T, Error>) -> Result<T, Problem> {
        let now = self.clock.now();
        {
            let mut state = self.state.lock();
            state.tries.begin(now)?;
        }
        let result = attempt();
        let mut state = self.state.lock();
        match &result {
            Ok(_) => state.tries = Tries::default(),
            Err(Error::Authentication) => {}
            Err(_) => state.tries.forgive(),
        }
        result.map_err(told)
    }

    fn opened_with(&self, key: VaultKey, vault: &Vault, locks: u64) -> Result<(), Problem> {
        let listing = vault.list(&key).map_err(told)?;
        let used = self.moment();
        {
            let mut state = self.state.lock();
            let same = matches!(&state.stored, Stored::Ready(now) if now.id == vault.id);
            if !same || state.locks != locks {
                return Err(Problem::Locked);
            }
            state.opened = Some(Opened {
                key,
                accounts: listing.accounts,
                unreadable: listing.unreadable.len(),
                used,
            });
        }
        self.refresh_accounts()?;
        self.refresh_marks();
        Ok(())
    }

    fn refresh_marks(&self) {
        let (vault, accounts, known) = {
            let state = self.state.lock();
            let (Stored::Ready(vault), Some(opened)) = (&state.stored, &state.opened) else {
                return;
            };
            if !state.device.offers {
                return;
            }
            (
                vault.id.clone(),
                opened.accounts.clone(),
                state.mark_key.clone(),
            )
        };
        let Some(key) = known.or_else(|| self.marks.make(&vault)) else {
            return;
        };
        let marks = sites::marks(&accounts, key.bytes());
        self.state.lock().mark_key = Some(key);
        if self.change_device(|doc| doc.marks = marks).is_err() {
            log::warn!("[authenticator] couldn't save which sites to offer on while locked");
        }
    }

    fn refresh_accounts(&self) -> Result<(), Problem> {
        let mut state = self.state.lock();
        let State { stored, opened, .. } = &mut *state;
        let (Stored::Ready(vault), Some(opened)) = (stored, opened) else {
            return Ok(());
        };
        let listing = vault.list(&opened.key).map_err(told)?;
        opened.accounts = listing.accounts;
        opened.unreadable = listing.unreadable.len();
        Ok(())
    }

    pub fn create(&self, password: &str, now: i64) -> Result<Zeroizing<String>, Problem> {
        if !kdf::acceptable(password) {
            return Err(Problem::WeakPassword);
        }
        let _turn = self.writing.lock();
        let locks = {
            let state = self.state.lock();
            if !matches!(state.stored, Stored::Missing) {
                return Err(Problem::Stopped);
            }
            state.locks
        };
        let made = Vault::create(password, self.cost, now).map_err(told)?;
        let device = DeviceDoc::default();
        if !self.files.write_device(&device) || !self.files.write_vault(&made.vault) {
            return Err(Problem::CouldNotSave);
        }
        let recovery = made.recovery.text();
        {
            let mut state = self.state.lock();
            state.stored = Stored::Ready(Box::new(made.vault.clone()));
            state.device = device;
            state.mark_key = None;
        }
        if self.opened_with(made.key, &made.vault, locks).is_err() {
            log::info!("[authenticator] it locked while it was being made");
        }
        Ok(recovery)
    }

    pub fn unlock(&self, password: &str) -> Result<(), Problem> {
        let (vault, locks) = self.ready()?;
        let key = self.checked_try(|| vault.unlock(password))?;
        self.opened_with(key.clone(), &vault, locks)?;
        self.renew_changed_device(&key, &vault.id);
        Ok(())
    }

    fn renew_changed_device(&self, key: &VaultKey, vault: &str) {
        if self.state.lock().device.unlock_changed && self.seal_for_device(key, vault).is_err() {
            log::info!("[authenticator] this device's unlock stays off");
        }
    }

    fn seal_for_device(&self, key: &VaultKey, vault: &str) -> Result<(), Problem> {
        let device = self.device.as_ref().ok_or(Problem::Stopped)?;
        let sealed = device
            .seal(key.bytes(), vault)
            .map_err(|refusal| refused(refusal, device.name()))?;
        self.change_device(|doc| {
            doc.unlock = Some(DeviceKey {
                vault: vault.to_owned(),
                sealed,
            });
            doc.unlock_changed = false;
        })
    }

    pub fn unlock_with_device(&self) -> Result<(), Problem> {
        let device = self.device.as_ref().ok_or(Problem::Stopped)?;
        let (vault, locks) = self.ready()?;
        let sealed = self
            .state
            .lock()
            .device
            .unlock
            .clone()
            .filter(|unlock| unlock.vault == vault.id)
            .ok_or(Problem::DeviceRefused(device.name()))?;
        let opened = device.open(&sealed.sealed, &vault.id).and_then(|bytes| {
            VaultKey::from_bytes(&bytes)
                .and_then(|key| vault.check(key))
                .map_err(|_| DeviceRefusal::Changed)
        });
        match opened {
            Ok(key) => self.opened_with(key, &vault, locks),
            Err(refusal) => {
                if refusal == DeviceRefusal::Changed {
                    let _ = self.change_device(|doc| {
                        doc.unlock = None;
                        doc.unlock_changed = true;
                    });
                }
                Err(refused(refusal, device.name()))
            }
        }
    }

    pub fn use_device(&self, on: bool) -> Result<(), Problem> {
        let device = self.device.as_ref().ok_or(Problem::Stopped)?;
        let (vault, key) = self.opened_vault()?;
        if on {
            return self.seal_for_device(&key, &vault.id);
        }
        self.change_device(|doc| {
            doc.unlock = None;
            doc.unlock_changed = false;
        })?;
        device.forget(&vault.id);
        Ok(())
    }

    pub fn recover(&self, recovery: &str, password: &str, now: i64) -> Result<(), Problem> {
        if !kdf::acceptable(password) {
            return Err(Problem::WeakPassword);
        }
        let (vault, locks) = self.ready()?;
        let key = match self.checked_try(|| vault.unlock_with_recovery(recovery)) {
            Err(Problem::WrongPassword | Problem::CouldNotRead) => {
                return Err(Problem::WrongRecoveryKey);
            }
            other => other?,
        };
        self.save_keys(&key, |vault, key, cost| {
            vault.set_password(key, password, cost, now)
        })?;
        let (vault, _) = self.ready()?;
        self.opened_with(key, &vault, locks)
    }

    fn check_password(&self, password: &str) -> Result<VaultKey, Problem> {
        let (vault, _) = self.ready()?;
        self.checked_try(|| vault.unlock(password))
    }

    fn save_keys<T>(
        &self,
        key: &VaultKey,
        work: impl FnOnce(&mut Vault, &VaultKey, Cost) -> Result<T, Error>,
    ) -> Result<T, Problem> {
        let _turn = self.writing.lock();
        let (mut vault, _) = self.ready()?;
        let made = work(&mut vault, key, self.cost).map_err(told)?;
        if !self.files.write_vault_over_its_backup(&vault) {
            return Err(Problem::CouldNotSave);
        }
        self.state.lock().stored = Stored::Ready(Box::new(vault));
        Ok(made)
    }

    pub fn change_password(&self, current: &str, password: &str, now: i64) -> Result<(), Problem> {
        if !kdf::acceptable(password) {
            return Err(Problem::WeakPassword);
        }
        let key = self.check_password(current)?;
        self.save_keys(&key, |vault, key, cost| {
            vault.set_password(key, password, cost, now)
        })
    }

    pub fn new_recovery_key(&self, password: &str, now: i64) -> Result<Zeroizing<String>, Problem> {
        let key = self.check_password(password)?;
        self.save_keys(&key, |vault, key, _| {
            Ok(vault.new_recovery_key(key, now)?.text())
        })
    }

    pub fn lock(&self) -> bool {
        let mut state = self.state.lock();
        state.locks += 1;
        state.opened.take().is_some()
    }

    pub fn touch(&self) {
        let now = self.moment();
        let mut state = self.state.lock();
        if let Some(opened) = &mut state.opened {
            opened.used = now;
        }
    }

    fn moment(&self) -> Used {
        Used {
            at: self.clock.now(),
            wall: (self.wall)(),
        }
    }

    fn idle_limit(&self) -> Option<(Used, Duration)> {
        let state = self.state.lock();
        let after = LockAfter::of_seconds(state.device.lock_after).seconds();
        Some((state.opened.as_ref()?.used, Duration::from_secs(after)))
    }

    pub fn locks_at(&self) -> Option<Instant> {
        self.idle_limit().map(|(used, limit)| used.at + limit)
    }

    pub fn lock_if_idle(&self) -> bool {
        let Some((used, limit)) = self.idle_limit() else {
            return false;
        };
        let now = self.moment();
        let awake = now.at.saturating_duration_since(used.at);
        let slept_too = now.wall.duration_since(used.wall).unwrap_or_default();
        awake.max(slept_too) >= limit && self.lock()
    }

    #[cfg(test)]
    pub fn with_wall_clock(self, wall: fn() -> SystemTime) -> Keeper {
        Keeper { wall, ..self }
    }

    fn opened_vault(&self) -> Result<(Vault, VaultKey), Problem> {
        let state = self.state.lock();
        match (&state.stored, &state.opened) {
            (Stored::Ready(vault), Some(opened)) => Ok(((**vault).clone(), opened.key.clone())),
            _ => Err(Problem::Locked),
        }
    }

    fn change<T>(
        &self,
        work: impl FnOnce(&mut Vault, &VaultKey) -> Result<T, Error>,
    ) -> Result<T, Problem> {
        let _turn = self.writing.lock();
        let (mut vault, key) = self.opened_vault()?;
        let made = work(&mut vault, &key).map_err(told)?;
        if !self.files.write_vault(&vault) {
            return Err(Problem::CouldNotSave);
        }
        self.state.lock().stored = Stored::Ready(Box::new(vault));
        self.refresh_accounts()?;
        self.refresh_marks();
        self.touch();
        Ok(made)
    }

    fn change_device(&self, work: impl FnOnce(&mut DeviceDoc)) -> Result<(), Problem> {
        let _turn = self.writing_device.lock();
        let before = self.state.lock().device.clone();
        let mut doc = before.clone();
        work(&mut doc);
        if doc == before {
            return Ok(());
        }
        if !self.files.write_device(&doc) {
            return Err(Problem::CouldNotSave);
        }
        self.state.lock().device = doc;
        Ok(())
    }

    pub fn set_lock_after(&self, after: LockAfter) -> Result<(), Problem> {
        self.opened_vault()?;
        self.change_device(|doc| doc.lock_after = after.seconds())?;
        self.touch();
        Ok(())
    }

    pub fn set_offers(&self, on: bool) -> Result<(), Problem> {
        self.change_device(|doc| {
            doc.offers = on;
            if !on {
                doc.marks.clear();
            }
        })?;
        if on {
            self.refresh_marks();
        } else {
            self.forget_marks();
        }
        Ok(())
    }

    fn forget_marks(&self) {
        let vault = {
            let mut state = self.state.lock();
            state.mark_key = None;
            match &state.stored {
                Stored::Ready(vault) => vault.id.clone(),
                _ => return,
            }
        };
        self.marks.forget(&vault);
    }

    pub fn add(&self, drafts: Vec<Draft>, now: i64) -> Result<Added, Problem> {
        self.change(|vault, key| vault.add(key, drafts, now))
    }

    pub fn edit(&self, id: &str, now: i64, work: impl FnOnce(&mut Account)) -> Result<(), Problem> {
        self.change(|vault, key| {
            let mut account = vault.open(key, id)?;
            work(&mut account);
            vault.put(key, &account, now)
        })
    }

    pub fn remove(&self, id: &str) -> Result<(), Problem> {
        self.change(|vault, _| match vault.remove(id) {
            true => Ok(()),
            false => Err(Error::Format),
        })
    }

    pub fn accounts(&self) -> Result<Vec<Account>, Problem> {
        let state = self.state.lock();
        let opened = state.opened.as_ref().ok_or(Problem::Locked)?;
        Ok(opened.accounts.clone())
    }

    pub fn accounts_after_password(&self, password: &str) -> Result<Vec<Account>, Problem> {
        self.check_password(password)?;
        self.touch();
        self.accounts()
    }

    pub fn code(&self, id: &str, unix_seconds: u64) -> Option<Code> {
        let state = self.state.lock();
        let account = state
            .opened
            .as_ref()?
            .accounts
            .iter()
            .find(|a| a.id == id)?;
        Some(account.generator.code_at(unix_seconds))
    }

    pub fn offer(&self, origin: &str) -> Offer {
        let state = self.state.lock();
        if let Some(opened) = &state.opened {
            return match sites::matches(&opened.accounts, origin) {
                found if found.is_empty() => Offer::Nothing,
                found => Offer::Accounts(found),
            };
        }
        let marked = matches!(state.stored, Stored::Ready(_))
            && state
                .mark_key
                .as_ref()
                .is_some_and(|key| sites::is_marked(&state.device.marks, key.bytes(), origin));
        match marked {
            true => Offer::Locked,
            false => Offer::Nothing,
        }
    }

    pub fn erase(&self, password: &str) -> Result<(), Problem> {
        self.check_password(password)?;
        let _turn = self.writing.lock();
        let vault = self.ready()?.0.id;
        if !self.files.erase() {
            return Err(Problem::CouldNotSave);
        }
        self.forget_everything(&vault);
        Ok(())
    }

    fn forget_everything(&self, vault: &str) {
        self.marks.forget(vault);
        if let Some(device) = &self.device {
            device.forget(vault);
        }
        let mut state = self.state.lock();
        state.locks += 1;
        state.opened = None;
        state.stored = Stored::Missing;
        state.device = DeviceDoc::default();
        state.mark_key = None;
        state.tries = Tries::default();
    }

    pub fn start_over(&self) -> Result<(), Problem> {
        let _turn = self.writing.lock();
        if !matches!(self.state.lock().stored, Stored::Damaged) {
            return Err(Problem::Stopped);
        }
        if !self.files.keep_damaged_vault_aside() {
            return Err(Problem::CouldNotSave);
        }
        self.state.lock().stored = Stored::Missing;
        Ok(())
    }
}
