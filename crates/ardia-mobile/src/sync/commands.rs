use std::sync::Arc;

use ardia_mobile_store::{Asked, BroughtPage, Store, TabHere, now_ms};
use ardia_mobile_sync::companion::{CommandAnswers, DeviceCommand, PagesToAsk};
use ardia_omnibox::safety::{UrlKind, UrlSource, validate_external_url};
use ardia_sync_protocol::commands::{
    Command, PageAnswer, Stay, TYPED_WORK, TYPED_WORK_HANDLER, Verb, new_key,
};

use super::{SyncSession, checked_text};
use crate::core::{Tabs, TabsChange};
use crate::error::{CoreError, CoreResult, SyncCode};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AskedHere {
    pub key: String,
    pub profile_sync_id: String,
    pub from_device_id: String,
    pub asked_at_ms: i64,
    pub verb: Verb,
    pub pages: Vec<String>,
    pub tab_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FoundTab {
    pub id: String,
    pub stay: Option<Stay>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AnsweredHere {
    pub change: TabsChange,
    pub closed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HeardBack {
    pub key: String,
    pub profile_sync_id: String,
    pub device_id: String,
    pub verb: Verb,
    pub pages: Vec<String>,
    pub answered: bool,
    pub stays: Vec<Stay>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TabsBrought {
    pub count: u64,
    pub opened: u64,
    pub is_asked: bool,
}

impl From<DeviceCommand> for HeardBack {
    fn from(one: DeviceCommand) -> Self {
        let DeviceCommand { profile, asked } = one;
        let answers = asked.command.answer;
        Self {
            key: asked.key,
            profile_sync_id: profile,
            device_id: asked.command.to,
            verb: asked.command.verb,
            pages: asked.command.pages,
            answered: answers.is_some(),
            stays: answers.iter().flatten().filter_map(|a| a.stay).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UnsavedWorkScripts {
    pub handler: String,
    pub watch: String,
    pub ask: String,
}

#[uniffi::export]
#[must_use]
pub fn unsaved_work_scripts() -> UnsavedWorkScripts {
    UnsavedWorkScripts {
        handler: TYPED_WORK_HANDLER.to_owned(),
        watch: format!(
            "{TYPED_WORK}.watch((kind, id) => window.webkit.messageHandlers.{TYPED_WORK_HANDLER}.postMessage({{ [kind]: id }}))"
        ),
        ask: format!("return {TYPED_WORK}.ask()"),
    }
}

pub(super) struct StoredAnswers(pub(super) Arc<Store>);

impl CommandAnswers for StoredAnswers {
    fn command_answer(&self, key: &str) -> Option<Vec<PageAnswer>> {
        self.0.command_answer(key).ok().flatten()
    }
}

#[uniffi::export]
impl Tabs {
    pub fn answer_command(
        &self,
        asked: AskedHere,
        found: Vec<FoundTab>,
        now_ms: i64,
    ) -> CoreResult<Option<AnsweredHere>> {
        let command = Command {
            to: String::new(),
            from: asked.from_device_id,
            at: asked.asked_at_ms,
            verb: asked.verb,
            pages: asked.pages,
            answer: None,
        };
        if !command.is_due(now_ms) {
            return Ok(None);
        }
        let found: Vec<TabHere> = found
            .into_iter()
            .map(|tab| TabHere {
                id: tab.id,
                stay: tab.stay,
                place: None,
            })
            .collect();
        let asked = Asked {
            key: asked.key,
            space_id: asked.profile_sync_id,
            verb: command.verb,
            pages: command.pages,
        };
        let done = self.inner.store.answer_command(&asked, &found, now_ms)?;
        Ok(done.map(|done| AnsweredHere {
            change: done.outcome.into(),
            closed: done.closed as u64,
        }))
    }
}

#[uniffi::export]
impl SyncSession {
    pub async fn commands_to_do(&self) -> CoreResult<Vec<AskedHere>> {
        let store = Arc::clone(&self.inner.store);
        self.with_engine(move |engine| {
            let asked = engine.commands_to_do()?.into_iter();
            Ok(asked
                .map(|one| {
                    let DeviceCommand { profile, asked } = one;
                    let command = asked.command;
                    AskedHere {
                        key: asked.key,
                        tab_ids: store.tabs_showing(&profile, &command.pages),
                        profile_sync_id: profile,
                        from_device_id: command.from,
                        asked_at_ms: command.at,
                        verb: command.verb,
                        pages: command.pages,
                    }
                })
                .collect())
        })
        .await
    }

    pub async fn close_tab_there(
        &self,
        url: String,
        device_id: String,
        profile_sync_id: String,
    ) -> CoreResult<String> {
        self.ask(device_id, profile_sync_id, Verb::Close, vec![url])
            .await
    }

    pub async fn bring_tabs(
        &self,
        device_id: String,
        profile_sync_id: String,
    ) -> CoreResult<TabsBrought> {
        checked_text(&device_id, "device")?;
        checked_text(&profile_sync_id, "profile")?;
        let (device, profile) = (device_id.clone(), profile_sync_id.clone());
        let listed = self
            .with_engine(move |engine| Ok(engine.listed(&profile, &device)?))
            .await?;
        let mut pages = Vec::new();
        let mut asked = Vec::new();
        for tab in listed {
            let checked = validate_external_url(&tab.url, UrlSource::Sync);
            if let Some(valid) = checked.ok().filter(|valid| valid.kind == UrlKind::Web) {
                pages.push(BroughtPage {
                    url: valid.url,
                    title: tab.title,
                });
                asked.push(tab.url);
            }
        }
        if pages.is_empty() {
            return Err(CoreError::Sync {
                code: SyncCode::Refused,
            });
        }
        let store = Arc::clone(&self.inner.store);
        let space = profile_sync_id.clone();
        let (opened, is_saved) = self
            .inner
            .worker
            .run(move || {
                let brought = store.bring_tabs(&pages, &space, now_ms())?;
                let saved = store.flush().and_then(|()| store.database().persist());
                Ok((brought.opened.len(), saved.is_ok()))
            })
            .await?;
        let count = asked.len() as u64;
        let is_asked = is_saved
            && self
                .ask(device_id, profile_sync_id, Verb::Bring, asked)
                .await
                .is_ok();
        Ok(TabsBrought {
            count,
            opened: opened as u64,
            is_asked,
        })
    }
}

impl SyncSession {
    async fn ask(
        &self,
        to: String,
        profile_sync_id: String,
        verb: Verb,
        pages: Vec<String>,
    ) -> CoreResult<String> {
        let texts = [(&to, "device"), (&profile_sync_id, "profile")];
        for (text, field) in texts
            .into_iter()
            .chain(pages.iter().map(|url| (url, "url")))
        {
            checked_text(text, field)?;
        }
        let ask = PagesToAsk {
            key: new_key(),
            profile_sync_id,
            to,
            verb,
            pages,
        };
        self.with_engine(move |engine| {
            engine.ask_device(&ask)?;
            Ok(ask.key)
        })
        .await
    }
}
