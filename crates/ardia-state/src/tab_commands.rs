pub use ardia_sync_protocol::commands::{
    COMMAND, Command, PageAnswer, Stay, TAKES_COMMANDS, Verb, answers_from_value, answers_to_value,
};

use crate::ids::{ProfileId, TabId};
use crate::state::BrowserState;
use crate::tabs::Tab;
use crate::windows::WindowKind;

pub const ANSWERS_KEPT_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabCommand {
    pub key: String,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandNotice {
    pub key: String,
    pub device: Option<String>,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnsweredPage {
    pub tab: Option<TabId>,
    pub answer: PageAnswer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAnswer {
    pub key: String,
    pub profile: ProfileId,
    pub command: Command,
    pub pages: Vec<AnsweredPage>,
    pub now: i64,
}

fn is_listed(state: &BrowserState, tab: &Tab, profile: &ProfileId) -> bool {
    tab.profile_id == *profile
        && !tab.is_incognito()
        && !tab.live.peek
        && state
            .windows
            .get(&tab.window_id)
            .is_some_and(|w| w.kind != WindowKind::Incognito)
}

pub fn shows_page(state: &BrowserState, tab: &TabId, profile: &ProfileId, url: &str) -> bool {
    let tab = state.tabs.get(tab);
    tab.is_some_and(|tab| tab.url == url && is_listed(state, tab, profile))
}

pub fn tabs_showing(state: &BrowserState, profile: &ProfileId, url: &str) -> Vec<TabId> {
    let mut tabs: Vec<&std::sync::Arc<Tab>> = state
        .tabs
        .values()
        .filter(|tab| tab.url == url && is_listed(state, tab, profile))
        .collect();
    tabs.sort_by_key(|tab| {
        (
            state.in_pinned_container(tab.id.as_str()),
            std::cmp::Reverse(tab.last_active_at),
            tab.id.clone(),
        )
    });
    tabs.into_iter().map(|tab| tab.id.clone()).collect()
}
