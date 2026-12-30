use std::sync::atomic::Ordering;

use ardia_otp::vault::Added;
use ardia_otp::{Vault, synced};
use ardia_sync::adapters::authenticator::SavedVault;
use ardia_ui::authenticator::{AuthenticatorProblem as Problem, OtherAuthenticator};

use super::{Keeper, State, Stored};
use crate::authenticator::told;

pub(super) fn other_shown(state: &State) -> Option<OtherAuthenticator> {
    let (Stored::Ready(ours), Some(other)) = (&state.stored, &state.other) else {
        return None;
    };
    Some(OtherAuthenticator {
        accounts: other.accounts.len(),
        its_password_stays: synced::stays(ours, other).id == other.id,
    })
}

impl Keeper {
    pub fn take_edited(&self) -> bool {
        self.edited.swap(false, Ordering::AcqRel)
    }

    pub fn saved_for_sync(&self) -> SavedVault {
        self.load();
        let state = self.state.lock();
        match &state.stored {
            _ if state.leaving_sync => SavedVault::Unreadable,
            Stored::Ready(vault) => SavedVault::Vault(vault.clone()),
            Stored::Missing => SavedVault::Nothing,
            Stored::Unread | Stored::Damaged | Stored::TooNew => SavedVault::Unreadable,
        }
    }

    pub fn take_synced(&self, before: Option<&Vault>, after: Vault) -> bool {
        let _turn = self.writing.lock();
        let same = {
            let state = self.state.lock();
            match (&state.stored, before) {
                _ if state.leaving_sync => false,
                (Stored::Ready(now), Some(before)) => **now == *before,
                (Stored::Missing, None) => true,
                _ => false,
            }
        };
        let same_keys = before.is_some_and(|before| before.keys == after.keys);
        let saved = same
            && match same_keys {
                true => self.files.write_vault(&after),
                false => self.files.write_vault_over_its_backup(&after),
            };
        if !saved {
            return false;
        }
        self.state.lock().stored = Stored::Ready(Box::new(after));
        if self.refresh_accounts().is_err() {
            self.lock();
        }
        self.refresh_marks();
        true
    }

    pub fn note_other(&self, other: Option<&Vault>) -> bool {
        let mut state = self.state.lock();
        if state.other.as_deref() == other {
            return false;
        }
        state.other = other.cloned().map(Box::new);
        true
    }

    pub fn combine(&self, password: &str, now: i64) -> Result<Added, Problem> {
        self.opened_vault()?;
        let other = self.state.lock().other.clone().ok_or(Problem::Stopped)?;
        let other_key = self.checked_try(|| other.unlock(password))?;
        let (gone, stays, added) = {
            let _turn = self.writing.lock();
            let (ours, key) = self.opened_vault()?;
            let (vault, key, added) =
                synced::combine((&ours, &key), (&other, &other_key), now).map_err(told)?;
            if !self.files.write_vault_over_its_backup(&vault) {
                return Err(Problem::CouldNotSave);
            }
            let stays = vault.id.clone();
            let mut state = self.state.lock();
            state.stored = Stored::Ready(Box::new(vault));
            state.other = None;
            if let Some(opened) = &mut state.opened {
                opened.key = key;
            }
            (ours.id, stays, added)
        };
        self.edited.store(true, Ordering::Release);
        if gone != stays {
            self.move_to_vault(&gone, &stays);
        }
        self.refresh_accounts()?;
        self.refresh_marks();
        self.touch();
        Ok(added)
    }

    fn move_to_vault(&self, gone: &str, stays: &str) {
        self.state.lock().mark_key = None;
        self.marks.forget(gone);
        if self.state.lock().device.unlock.is_none() {
            return;
        }
        let sealed = self
            .opened_vault()
            .and_then(|(_, key)| self.seal_for_device(&key, stays));
        if sealed.is_err() {
            let forgotten = self.change_device(|doc| {
                doc.unlock = None;
                doc.unlock_changed = true;
            });
            if forgotten.is_err() {
                log::warn!("[authenticator] this device's old unlock is still saved");
            }
        }
        if let Some(device) = &self.device {
            device.forget(gone);
        }
    }

    pub fn leave_other_out(&self) -> Result<(), Problem> {
        let other = self.state.lock().other.clone().ok_or(Problem::Stopped)?;
        self.change(|vault, _| {
            synced::drop_from_sync(vault, &other);
            Ok(())
        })?;
        self.note_other(None);
        Ok(())
    }

    pub fn is_leaving_sync(&self) -> bool {
        self.state.lock().leaving_sync
    }

    pub fn left_sync(&self) {
        self.state.lock().leaving_sync = false;
    }
}
