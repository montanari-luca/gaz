use super::cycle::{Mutation, profile_scope};
use super::state::{Companion, CompanionError, CompanionState};
use super::view::{ViewDevice, ViewTab, build_view, live_profiles};
use crate::host::Host;
use crate::js;
use ardia_sync_merge::Millis;
use ardia_sync_protocol::commands::ledger::{Waiting, to_do};
use ardia_sync_protocol::commands::{Command, PageAnswer, TabCommand, Verb};
use ardia_sync_protocol::tabs::{MAX_DEVICE_TABS, sendable_url};
use serde_json::Value;

pub trait CommandAnswers: Send + Sync {
    fn command_answer(&self, key: &str) -> Option<Vec<PageAnswer>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCommand {
    pub profile: String,
    pub asked: TabCommand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesToAsk {
    pub key: String,
    pub profile_sync_id: String,
    pub to: String,
    pub verb: Verb,
    pub pages: Vec<String>,
}

fn taker<'a>(devices: &'a [ViewDevice], id: &str) -> Option<&'a ViewDevice> {
    let mut takers = devices
        .iter()
        .filter(|device| !device.is_current && device.can.takes_commands);
    takers.find(|device| device.id == id)
}

fn listed_in(c: &CompanionState, profile: &str, device: &str) -> Vec<ViewTab> {
    let takes = taker(&build_view(&c.scopes, &c.device).devices, device).is_some();
    let scope = c.scopes.get(&profile_scope(profile)).filter(|_| takes);
    let list = scope.and_then(|scope| {
        let mut lists = scope.visible("tabs:").into_iter();
        lists.find(|(key, _)| key.strip_prefix("tabs:") == Some(device))
    });
    let tabs = list
        .as_ref()
        .and_then(|(_, list)| js::field(list, "tabs"))
        .and_then(Value::as_array);
    let text = |tab: &Value, name| js::str_or(js::field(tab, name), "").to_owned();
    tabs.into_iter()
        .flatten()
        .map(|tab| ViewTab {
            url: text(tab, "u"),
            title: text(tab, "t"),
        })
        .filter(|tab| sendable_url(&tab.url))
        .take(MAX_DEVICE_TABS)
        .collect()
}

impl Companion {
    #[must_use]
    pub fn listed(&self, profile: &str, device: &str) -> Vec<ViewTab> {
        self.state()
            .map_or_default(|c| listed_in(c, profile, device))
    }

    pub fn ask_device(
        &mut self,
        ask: &PagesToAsk,
        host: &dyn Host,
        now: Millis,
    ) -> Result<Mutation, CompanionError> {
        let c = self.state_mut()?;
        let scope = profile_scope(&ask.profile_sync_id);
        let takes_part = live_profiles(c.scopes.get("app")).contains_key(&ask.profile_sync_id);
        let takes = taker(&build_view(&c.scopes, &c.device).devices, &ask.to).is_some();
        let is_listed = ask.verb == Verb::Bring || {
            let listed = listed_in(c, &ask.profile_sync_id, &ask.to);
            let mut pages = ask.pages.iter();
            pages.all(|page| listed.iter().any(|tab| tab.url == *page))
        };
        if !(takes_part && takes && is_listed && ask.verb.can_ask_for(&ask.pages)) {
            return Ok(Mutation::REFUSED);
        }
        let command = Command {
            to: ask.to.clone(),
            from: c.device.clone(),
            at: now,
            verb: ask.verb,
            pages: ask.pages.clone(),
            answer: None,
        };
        let mut waiting = Waiting::of(&c.commands, &scope);
        if waiting.has_asked(&command) {
            return Ok(Mutation::REFUSED);
        }
        let before = c.commands.clone();
        waiting.ask(ask.key.clone(), command);
        waiting.store(&mut c.commands, &scope);
        let saved = self.save(true, host);
        if !saved {
            self.state_mut()?.commands = before;
        }
        Ok(Mutation::saved(saved))
    }

    #[must_use]
    pub fn commands_to_do(&self, answers: &dyn CommandAnswers, now: Millis) -> Vec<DeviceCommand> {
        let Some(c) = self.state() else {
            return Vec::new();
        };
        let devices = build_view(&c.scopes, &c.device).devices;
        let is_known = |from: &str| devices.iter().any(|device| device.id == from);
        let profiles = live_profiles(c.scopes.get("app"));
        let asked = profiles.keys().filter_map(|profile| {
            let scope = c.scopes.get(&profile_scope(profile))?;
            Some((profile, to_do(scope, Some(&c.device), is_known)))
        });
        asked
            .flat_map(|(profile, asked)| {
                asked.into_iter().map(|asked| DeviceCommand {
                    profile: profile.clone(),
                    asked,
                })
            })
            .filter(|one| one.asked.command.is_due(now))
            .filter(|one| answers.command_answer(&one.asked.key).is_none())
            .collect()
    }
}
