use std::path::PathBuf;
use std::sync::Arc;

use ardia_authenticator::Desk;
use ardia_authenticator::marks::{MarkKey, MarkKeys};
use ardia_authenticator::model::Problem;
use ardia_otp::Cost;
use zeroize::Zeroizing;

use super::files::Files;
use super::{
    AuthenticatorCode, AuthenticatorDeviceLock, AuthenticatorMatch, AuthenticatorOffer,
    AuthenticatorProblem, AuthenticatorView, Outcome, desk_over, matches_on,
};
use crate::error::CoreResult;
use crate::paths::checked_dir;
use crate::worker::Lane;

struct NoMarks;

impl MarkKeys for NoMarks {
    fn read(&self, _: &str) -> Option<MarkKey> {
        None
    }

    fn make(&self, _: &str) -> Option<MarkKey> {
        None
    }

    fn forget(&self, _: &str) {}
}

#[derive(uniffi::Object)]
pub struct AutofillCodes {
    desk: Arc<Desk>,
    lane: Lane,
}

#[uniffi::export]
pub async fn open_autofill_codes(
    folder: String,
    device: Option<Arc<dyn AuthenticatorDeviceLock>>,
) -> CoreResult<Arc<AutofillCodes>> {
    let folder = checked_dir(&folder, "authenticator folder")?;
    AutofillCodes::start(folder, device).await
}

impl AutofillCodes {
    async fn start(
        folder: PathBuf,
        device: Option<Arc<dyn AuthenticatorDeviceLock>>,
    ) -> CoreResult<Arc<AutofillCodes>> {
        let lane = Lane::new("ardia-autofill")?;
        let desk = lane
            .run(move || {
                let files = Files::only_reading(&folder);
                let desk = desk_over(files, Box::new(NoMarks), device, Cost::default());
                Ok(Arc::new(desk))
            })
            .await?;
        Ok(Arc::new(AutofillCodes { desk, lane }))
    }

    async fn run<F>(&self, work: F) -> Outcome<()>
    where
        F: FnOnce(&Desk) -> Result<(), Problem> + Send + 'static,
    {
        let desk = Arc::clone(&self.desk);
        self.lane
            .run(move || {
                let done = work(&desk);
                desk.refresh_view();
                Ok(done)
            })
            .await
            .map_err(|_| AuthenticatorProblem::Stopped)?
            .map_err(AuthenticatorProblem::from)
    }
}

#[uniffi::export]
impl AutofillCodes {
    #[must_use]
    pub fn view(&self) -> AuthenticatorView {
        AuthenticatorView::from(&*self.desk.view())
    }

    #[must_use]
    pub fn matches(&self, origins: Vec<String>) -> Vec<AuthenticatorMatch> {
        let mut found: Vec<AuthenticatorMatch> = Vec::new();
        for origin in origins {
            let AuthenticatorOffer::Accounts { matches } = matches_on(&self.desk, &origin) else {
                continue;
            };
            for one in matches {
                if !found.iter().any(|known| known.entry.id == one.entry.id) {
                    found.push(one);
                }
            }
        }
        found
    }

    #[must_use]
    pub fn code(&self, id: String, unix_seconds: u64) -> Option<AuthenticatorCode> {
        self.desk
            .code(&id, unix_seconds)
            .map(AuthenticatorCode::from)
    }

    pub async fn unlock(&self, password: String) -> Outcome<()> {
        let password = Zeroizing::new(password);
        self.run(move |desk| desk.keeper.unlock(&password)).await
    }

    pub async fn unlock_with_device(&self) -> Outcome<()> {
        self.run(|desk| desk.keeper.unlock_with_device()).await
    }

    pub fn lock(&self) {
        if self.desk.keeper.lock() {
            self.desk.refresh_view();
        }
    }
}
