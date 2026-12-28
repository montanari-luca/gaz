use std::time::{Duration, Instant};

use ardia_state::sync_api::{relay_address, relay_location, relay_sign_in_offered};
use zeroize::Zeroizing;

use super::cloudflare::{Cloudflare, Published, wait_until_ready};
use super::cloudflare_login as login;
use crate::{SyncEngine, TurnOnError};

const LOGIN_KEPT: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelaySetup {
    Ready,
    Found(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Existing {
    Keep,
    Replace,
}

#[derive(Default)]
pub(crate) struct Desk {
    login: Option<(Zeroizing<String>, Instant)>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.sign_out();
    }
}

impl Desk {
    fn login(&mut self, open: impl FnOnce(&str)) -> Result<Zeroizing<String>, String> {
        if let Some((token, at)) = &self.login
            && at.elapsed() < LOGIN_KEPT
        {
            return Ok(token.clone());
        }
        self.sign_out();
        let token = login::sign_in(open)?;
        self.login = Some((token.clone(), Instant::now()));
        Ok(token)
    }

    fn sign_out(&mut self) {
        if let Some((token, _)) = self.login.take() {
            login::sign_out(&token);
        }
    }
}

pub fn relay_token_page() -> String {
    super::cloudflare::token_page()
}

impl SyncEngine {
    pub fn set_up_relay(
        &self,
        token: Option<&str>,
        existing: Existing,
        open: impl FnOnce(&str),
    ) -> Result<RelaySetup, String> {
        let Some(mut desk) = self.relay.desk.try_lock() else {
            return Err("Your relay is already being set up.".into());
        };
        if self.uses_relay() {
            return Err("This device already syncs through a relay.".into());
        }
        let token = match token {
            Some(token) => Zeroizing::new(token.trim().to_owned()),
            None if relay_sign_in_offered() => desk.login(open)?,
            None => return Err("Paste the token from Cloudflare first.".into()),
        };
        let done = self.set_up_with_token(&token, existing);
        if !matches!(done, Ok(RelaySetup::Found(_))) {
            desk.sign_out();
        }
        done
    }

    pub fn forget_relay_login(&self) {
        if let Some(mut desk) = self.relay.desk.try_lock() {
            desk.sign_out();
        }
    }

    fn set_up_with_token(&self, token: &str, existing: Existing) -> Result<RelaySetup, String> {
        let cloudflare = Cloudflare::open(token).map_err(|problem| problem.to_string())?;
        let settle = |published: Published| {
            wait_until_ready(&published)?;
            Ok(published.address)
        };
        if self.enabled() {
            self.move_onto(&cloudflare, existing, settle)
        } else {
            self.set_up_on(&cloudflare, existing, settle)
        }
    }

    fn uses_relay(&self) -> bool {
        let folder = self.published().folder;
        self.enabled() && folder.is_some_and(|folder| relay_address(&folder).is_some())
    }

    pub(super) fn set_up_on(
        &self,
        cloudflare: &Cloudflare,
        existing: Existing,
        settle: impl FnOnce(Published) -> Result<String, super::cloudflare::Problem>,
    ) -> Result<RelaySetup, String> {
        let text = |problem: super::cloudflare::Problem| problem.to_string();
        if let Some(address) = cloudflare.find().map_err(text)? {
            if existing == Existing::Keep {
                return Ok(RelaySetup::Found(relay_location(&address)));
            }
            cloudflare.remove().map_err(text)?;
        }
        let mut is_published = false;
        let turned_on = self.turn_on_relay(|token_hash| {
            let published = cloudflare.publish(token_hash).map_err(text)?;
            is_published = true;
            settle(published).map_err(text)
        });
        if let Err(problem) = turned_on {
            if is_published && let Err(left) = cloudflare.remove() {
                log::warn!("[sync] the unused relay couldn't be removed: {left}");
            }
            return Err(match problem {
                TurnOnError::Folder(reason) => reason,
                problem => problem.text(),
            });
        }
        Ok(RelaySetup::Ready)
    }
}
