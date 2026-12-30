use super::{HistoryRemoval, ReceivedTab, SyncEngine, float};
use crate::companion::view::ViewTab;
use crate::companion::{
    AnsweredPage, BookmarkInput, CompanionError, DeviceCommand, LocalTime, LoginInput, Mutation,
    PageToSchedule, PagesToAsk, ProfileKey, RemovalsDone, Saved, ScheduledPage, SendInput,
    SendState,
};
use crate::error::SyncError;
use crate::keys::SyncKeys;
use ardia_sync_merge::Millis;
use zeroize::Zeroizing;

fn mutated(result: Result<Mutation, CompanionError>) -> Result<Mutation, SyncError> {
    let mutation = result.map_err(|e| SyncError::Sync(e.to_string()))?;
    if mutation.refused == Some(true) {
        return Err(SyncError::Refused);
    }
    if !mutation.saved {
        return Err(SyncError::CouldNotSave);
    }
    Ok(mutation)
}

pub(super) fn saved(result: Result<Saved, CompanionError>) -> Result<(), SyncError> {
    if result.map_err(|e| SyncError::Sync(e.to_string()))?.saved {
        Ok(())
    } else {
        Err(SyncError::CouldNotSave)
    }
}

impl SyncEngine {
    pub fn send(
        &mut self,
        url: &str,
        title: &str,
        to_device: &str,
        profile_sync_id: &str,
        key: &str,
        created_at: Option<Millis>,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = SendInput {
            profile: profile_sync_id.to_owned(),
            key: key.to_owned(),
            u: url.to_owned(),
            t: title.to_owned(),
            to: to_device.to_owned(),
            at: float(created_at.unwrap_or_else(|| self.now())),
        };
        let (result, _) = self.with_host(|companion, host, _| companion.send(&input, host));
        mutated(result).map(|_| ())
    }

    pub fn send_state(
        &mut self,
        key: &str,
        profile_sync_id: Option<&str>,
    ) -> Result<SendState, SyncError> {
        self.check_live()?;
        self.load()?;
        self.companion
            .send_published(key, profile_sync_id)
            .map(|s| s.state)
            .map_err(|e| SyncError::Sync(e.to_string()))
    }

    pub fn send_submitted(&mut self, key: &str) -> Result<bool, SyncError> {
        self.check_live()?;
        self.load()?;
        self.companion
            .send_submitted(key)
            .map_err(|e| SyncError::Sync(e.to_string()))
    }

    pub fn schedule(&mut self, page: &PageToSchedule) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let (result, _) =
            self.with_host(|companion, host, now| companion.schedule(page, host, now));
        mutated(result).map(|_| ())
    }

    pub fn cancel_schedule(&mut self, key: &str, profile_sync_id: &str) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let page = ProfileKey {
            profile: profile_sync_id.to_owned(),
            key: key.to_owned(),
        };
        let (result, _) =
            self.with_host(|companion, host, _| companion.cancel_schedule(&page, host));
        mutated(result).map(|_| ())
    }

    pub fn scheduled(&mut self, at: LocalTime) -> Result<Vec<ScheduledPage>, SyncError> {
        self.check_live()?;
        self.load()?;
        let (result, _) = self.with_host(|companion, host, _| companion.scheduled(at, host));
        result.map_err(|e| SyncError::Sync(e.to_string()))
    }

    pub fn answer_schedules(
        &mut self,
        pages: &[AnsweredPage],
        at: LocalTime,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        if pages.is_empty() {
            return Ok(());
        }
        self.load()?;
        let (result, _) =
            self.with_host(|companion, host, _| companion.answer_schedules(pages, at, host));
        saved(result)
    }

    pub fn listed(&mut self, profile: &str, device: &str) -> Result<Vec<ViewTab>, SyncError> {
        self.check_live()?;
        self.load()?;
        Ok(self.companion.listed(profile, device))
    }

    pub fn ask_device(&mut self, ask: &PagesToAsk) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let (result, _) =
            self.with_host(|companion, host, now| companion.ask_device(ask, host, now));
        mutated(result).map(|_| ())
    }

    pub fn commands_to_do(&mut self) -> Result<Vec<DeviceCommand>, SyncError> {
        self.check_live()?;
        self.load()?;
        let answers = self.options.answers.as_deref();
        Ok(answers.map_or_default(|answers| self.companion.commands_to_do(answers, self.now())))
    }

    pub fn acknowledge(&mut self, tabs: &[ReceivedTab]) -> Result<(), SyncError> {
        self.check_live()?;
        if tabs.is_empty() {
            return Ok(());
        }
        self.load()?;
        let items: Vec<ProfileKey> = tabs
            .iter()
            .map(|t| ProfileKey {
                profile: t.profile_sync_id.clone(),
                key: t.key.clone(),
            })
            .collect();
        let (result, _) = self.with_host(|companion, host, _| companion.acknowledge(&items, host));
        saved(result)
    }

    pub fn acknowledge_removals(&mut self, removals: &[HistoryRemoval]) -> Result<(), SyncError> {
        self.check_live()?;
        if removals.is_empty() {
            return Ok(());
        }
        self.load()?;
        let items: Vec<RemovalsDone> = removals
            .iter()
            .filter_map(|r| {
                let mut urls = r.urls.clone();
                urls.sort();
                r.profile_sync_id
                    .clone()
                    .map(|profile| RemovalsDone { profile, urls })
            })
            .collect();
        let (result, _) =
            self.with_host(|companion, host, _| companion.removals_done(&items, host));
        saved(result)
    }

    pub fn add_bookmark(
        &mut self,
        url: &str,
        title: &str,
        profile_sync_id: &str,
    ) -> Result<bool, SyncError> {
        self.check_live()?;
        self.load()?;
        let key = (self.options.file_ids)()?;
        let input = BookmarkInput {
            profile: profile_sync_id.to_owned(),
            key,
            u: url.to_owned(),
            t: title.to_owned(),
            at: float(self.now()),
        };
        let (result, _) = self.with_host(|companion, host, _| companion.add_bookmark(&input, host));
        mutated(result).map(|m| m.existing != Some(true))
    }

    pub fn remove_bookmark(&mut self, key: &str, profile_sync_id: &str) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = ProfileKey {
            profile: profile_sync_id.to_owned(),
            key: key.to_owned(),
        };
        let (result, _) =
            self.with_host(|companion, host, _| companion.remove_bookmark(&input, host));
        mutated(result).map(|_| ())
    }

    pub fn save_login(
        &mut self,
        owner: &str,
        origin: &str,
        username: &str,
        sealed: &str,
        profile_sync_id: &str,
    ) -> Result<(), SyncError> {
        self.check_live()?;
        self.load()?;
        let input = LoginInput {
            profile: profile_sync_id.to_owned(),
            owner: owner.to_owned(),
            origin: origin.to_owned(),
            username: username.to_owned(),
            sealed: sealed.to_owned(),
            at: Some(float(self.now())),
        };
        let (result, _) =
            self.with_host(|companion, host, now| companion.save_login(&input, host, now));
        mutated(result).map(|_| ())
    }

    pub fn seal_password(
        &self,
        password: &str,
        origin: &str,
        username: &str,
        entropy: &[u8],
    ) -> Result<String, SyncError> {
        self.check_live()?;
        self.password_keys(entropy)?
            .seal_password(password, origin, username)
    }

    pub fn open_password(
        &self,
        sealed: &str,
        origin: &str,
        username: &str,
        entropy: &[u8],
    ) -> Result<Zeroizing<String>, SyncError> {
        self.check_live()?;
        self.password_keys(entropy)?
            .open_password(sealed, origin, username)
    }

    fn password_keys(&self, entropy: &[u8]) -> Result<SyncKeys, SyncError> {
        let keys = SyncKeys::from_entropy(entropy)?;
        if keys.chain_tag() == self.keys.chain_tag() {
            Ok(keys)
        } else {
            Err(SyncError::Keys)
        }
    }
}
