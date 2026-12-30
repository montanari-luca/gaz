use ardia_ui::authenticator::AuthenticatorProblem as Problem;

use super::{Keeper, Stored};
use crate::authenticator::files::DeviceDoc;
use crate::authenticator::tries::Tries;

impl Keeper {
    pub fn erase(&self, password: &str) -> Result<(), Problem> {
        self.check_password(password)?;
        self.erase_files()
    }

    fn erase_files(&self) -> Result<(), Problem> {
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
        state.other = None;
        state.leaving_sync = true;
        state.device = DeviceDoc::default();
        state.mark_key = None;
        state.tries = Tries::default();
    }

    pub fn start_over(&self) -> Result<(), Problem> {
        let forgotten = {
            let state = self.state.lock();
            matches!(state.stored, Stored::Ready(_)) && state.opened.is_none()
        };
        if forgotten {
            return self.erase_files();
        }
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
