use ardia_state::ntp_extras::NtpExtrasChange;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, TabId, WindowId};
use gpui::{Context, Window};

use crate::host::{CompanionPage, Filling, HostCommand, UiHost, UtilityWindowKind};
use crate::msg::Msg;
use crate::window::browser_window::BrowserWindowView;

const COMMAND: &str = "suggested:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suggested {
    Summary,
    Chat,
    LatestNote,
    Import,
    DefaultBrowser,
}

impl Suggested {
    const ALL: [Suggested; 5] = [
        Suggested::Summary,
        Suggested::Chat,
        Suggested::LatestNote,
        Suggested::Import,
        Suggested::DefaultBrowser,
    ];

    fn name(self) -> &'static str {
        match self {
            Suggested::Summary => "summary",
            Suggested::Chat => "chat",
            Suggested::LatestNote => "latest-note",
            Suggested::Import => "import",
            Suggested::DefaultBrowser => "default-browser",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Suggested::Summary => crate::i18n::t("Summarize page"),
            Suggested::Chat => crate::i18n::t("Chat about page"),
            Suggested::LatestNote => crate::i18n::t("Open latest note"),
            Suggested::Import => crate::i18n::t("Import from another browser"),
            Suggested::DefaultBrowser => crate::i18n::t("Set Gaz as default"),
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Suggested::Summary => "doc.text",
            Suggested::Chat => "bubble.left",
            Suggested::LatestNote => "pencil",
            Suggested::Import => "square.and.arrow.down",
            Suggested::DefaultBrowser => "safari",
        }
    }

    fn row(self, detail: String) -> Suggestion {
        Suggestion::Action {
            id: format!("{COMMAND}{}", self.name()),
            title: self.title().to_owned(),
            hint: Some(detail),
            icon: Some(self.symbol().to_owned()),
        }
    }

    fn named(id: &str) -> Option<Self> {
        let name = id.strip_prefix(COMMAND)?;
        Self::ALL.into_iter().find(|each| each.name() == name)
    }

    pub fn of(row: &Suggestion) -> Option<Self> {
        match row {
            Suggestion::Action { id, .. } => Self::named(id),
            _ => None,
        }
    }

    pub fn retires(self) -> Option<NtpExtrasChange> {
        match self {
            Suggested::Import => Some(NtpExtrasChange::ImportRowDone),
            Suggested::DefaultBrowser => Some(NtpExtrasChange::DefaultBrowserRowDone),
            Suggested::Summary | Suggested::Chat | Suggested::LatestNote => None,
        }
    }
}

fn page_beside<'a>(state: &'a BrowserState, pane: &TabId) -> Option<&'a Tab> {
    state
        .split_of(pane.as_str())?
        .tab_ids()
        .iter()
        .filter(|id| *id != pane)
        .filter_map(|id| state.tab(id.as_str()))
        .filter(|tab| tab.url.starts_with("https://") || tab.url.starts_with("http://"))
        .max_by_key(|tab| tab.last_active_at)
        .map(AsRef::as_ref)
}

pub fn rows(
    host: &dyn UiHost,
    state: &BrowserState,
    window: &WindowId,
    pane: Option<&TabId>,
) -> Vec<Suggestion> {
    let private = state
        .window(window.as_str())
        .is_none_or(|shown| shown.profile_id.is_incognito());
    if private {
        return Vec::new();
    }
    let mut rows = Vec::new();
    if let Some(pane) = pane {
        if let Some(page) = page_beside(state, pane) {
            let name = crate::content::split_empty::page_name(page);
            rows.push(Suggested::Summary.row(name.clone()));
            rows.push(Suggested::Chat.row(name));
        }
        if host.companion_started() {
            let detail = crate::i18n::t("Pick up where you left off");
            rows.push(Suggested::LatestNote.row(detail.to_owned()));
        }
    }
    let setup = host.ntp_extras().setup;
    if setup.import {
        let detail = crate::i18n::t("Bring over your passwords, history and more");
        rows.push(Suggested::Import.row(detail.to_owned()));
    }
    if setup.default_browser && host.default_browser() == Some(false) {
        let detail = crate::i18n::t("Links from other apps open here");
        rows.push(Suggested::DefaultBrowser.row(detail.to_owned()));
    }
    rows
}

impl BrowserWindowView {
    pub(crate) fn refresh_suggested(&mut self) {
        if self.panel.suggesting() {
            let rows = rows(self.host.as_ref(), &self.state, &self.window_id, None);
            self.panel.suggest_rows(rows);
        }
    }

    pub(crate) fn run_suggested(
        &mut self,
        id: &str,
        pane: Option<&TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picked) = Suggested::named(id) else {
            return false;
        };
        let filling = match picked {
            Suggested::Import => {
                self.handle(Msg::Utility(UtilityWindowKind::Import), window, cx);
                return true;
            }
            Suggested::DefaultBrowser => {
                self.host.make_default_browser();
                return true;
            }
            Suggested::Summary => Filling::Summary,
            Suggested::Chat => Filling::Chat,
            Suggested::LatestNote => Filling::LatestNote,
        };
        if let Some(pane) = pane {
            self.host.send(HostCommand::OpenCompanion(
                self.window_id.clone(),
                CompanionPage::Fill(pane.clone(), filling),
            ));
        }
        true
    }

    pub(crate) fn retire_suggested(&mut self, row: Option<&Suggestion>) -> bool {
        let change = row.and_then(Suggested::of).and_then(Suggested::retires);
        if let Some(change) = change {
            self.host.change_ntp_extras(change);
        }
        change.is_some()
    }
}
