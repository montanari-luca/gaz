use ardia_state::{Action, BrowserState, TabId, WindowId};
use gpui::{Context, Window};

use crate::window::browser_window::BrowserWindowView;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshTab {
    pub tab: TabId,
    pub previous: TabId,
}

impl FreshTab {
    pub fn opened(
        state: &BrowserState,
        window: &WindowId,
        previous: Option<TabId>,
    ) -> Option<Self> {
        let tab = state.active_tab(window.as_str())?.id.clone();
        let previous = previous.filter(|previous| *previous != tab)?;
        Some(FreshTab { tab, previous }).filter(|fresh| fresh.untouched(state, window))
    }

    pub fn untouched(&self, state: &BrowserState, window: &WindowId) -> bool {
        state
            .tab(self.tab.as_str())
            .is_some_and(|tab| tab.window_id == *window)
            && state.fresh_tab_untouched(self.tab.as_str())
    }

    pub fn returns_to(&self, state: &BrowserState, window: &WindowId) -> Option<TabId> {
        (self.untouched(state, window)
            && state.fresh_tab_returns_to(self.tab.as_str(), self.previous.as_str()))
        .then(|| self.previous.clone())
    }

    pub fn cancel_landed(&self, state: &BrowserState, window: &WindowId) -> bool {
        state.tab(self.tab.as_str()).is_none()
            && state
                .active_tab(window.as_str())
                .is_some_and(|active| active.id == self.previous)
    }
}

impl BrowserWindowView {
    pub(crate) fn note_fresh_tab(&mut self, previous: Option<TabId>) {
        self.fresh_tab = FreshTab::opened(&self.host.store().snapshot(), &self.window_id, previous);
    }

    fn fresh_tab_returns_to(&self) -> Option<TabId> {
        self.fresh_tab
            .as_ref()
            .and_then(|fresh| fresh.returns_to(&self.state, &self.window_id))
    }

    fn new_tab_page_to_close(&self) -> Option<TabId> {
        self.panel
            .hero_tab
            .clone()
            .filter(|tab| self.panel.is_hero() && self.state.new_tab_page_closes(tab.as_str()))
    }

    pub(crate) fn key_closes_new_tab(&self) -> bool {
        self.fresh_tab_returns_to().is_some() || self.new_tab_page_to_close().is_some()
    }

    pub(crate) fn close_new_tab_by_key(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if window.last_key_down_held() == Some(true) {
            return self.key_closes_new_tab();
        }
        self.cancel_fresh_tab(window, cx) || self.close_new_tab_page(window, cx)
    }

    fn cancel_fresh_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(previous) = self.fresh_tab_returns_to() else {
            return false;
        };
        let Some(fresh) = self.fresh_tab.take() else {
            return false;
        };
        self.dispatch(
            Action::CancelFreshTab {
                tab: fresh.tab.clone(),
                previous: Some(previous),
            },
            window,
            cx,
        );
        let cancelled = fresh.cancel_landed(&self.state, &self.window_id);
        if !cancelled {
            ardia_telemetry::counts::count("fresh_new_tab_escape_cancels_refused");
            return false;
        }
        ardia_telemetry::counts::count("fresh_new_tab_escape_cancels");
        self.refocus_page(window, cx);
        true
    }

    fn close_new_tab_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.new_tab_page_to_close() else {
            return false;
        };
        self.dispatch(
            Action::CancelFreshTab {
                tab: tab.clone(),
                previous: None,
            },
            window,
            cx,
        );
        if self.state.tab(tab.as_str()).is_some() {
            return false;
        }
        self.refocus_page(window, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ardia_state::{BrowserStore, NewTab};

    fn store_with_page() -> (BrowserStore, WindowId, TabId) {
        let store = BrowserStore::in_memory(
            crate::mock::fresh_state(),
            ardia_state::ids::IdGen::with_launch("fresh"),
        );
        let outcome = store
            .dispatch(Action::OpenWindow {
                kind: ardia_state::windows::WindowKind::Main,
                profile: None,
                url: Some("https://example.com".to_owned()),
                frame: None,
            })
            .expect("a window");
        let window = outcome.window.expect("a window id");
        let page = store
            .snapshot()
            .active_tab(window.as_str())
            .map(|tab| tab.id.clone())
            .expect("a page");
        (store, window, page)
    }

    fn open_blank(store: &BrowserStore, window: &WindowId) -> TabId {
        store
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab::default(),
            })
            .expect("a new tab")
            .tab
            .expect("a tab id")
    }

    #[test]
    fn a_blank_tab_opened_over_a_page_returns_to_that_page() {
        let (store, window, page) = store_with_page();
        let blank = open_blank(&store, &window);
        let fresh = FreshTab::opened(&store.snapshot(), &window, Some(page.clone()))
            .expect("the blank tab is fresh");
        assert_eq!(fresh.tab, blank);
        assert_eq!(fresh.returns_to(&store.snapshot(), &window), Some(page));
    }

    #[test]
    fn a_tab_with_nothing_before_it_is_never_fresh() {
        let (store, window, _) = store_with_page();
        open_blank(&store, &window);
        assert_eq!(FreshTab::opened(&store.snapshot(), &window, None), None);
    }

    #[test]
    fn a_fresh_tab_stops_being_fresh_once_it_has_somewhere_to_go_back_to() {
        let (store, window, page) = store_with_page();
        let blank = open_blank(&store, &window);
        let fresh = FreshTab::opened(&store.snapshot(), &window, Some(page.clone()))
            .expect("the blank tab is fresh");
        store
            .dispatch(Action::ActivateTab { tab: page.clone() })
            .expect("switch away");
        assert_eq!(fresh.returns_to(&store.snapshot(), &window), None);
        store
            .dispatch(Action::ActivateTab { tab: blank })
            .expect("switch back");
        store
            .dispatch(Action::ForgetTabs { tabs: vec![page] })
            .expect("close the page");
        assert_eq!(fresh.returns_to(&store.snapshot(), &window), None);
    }

    #[test]
    fn a_cancel_lands_only_when_the_blank_tab_is_gone_and_the_previous_one_is_in_front() {
        let (store, window, page) = store_with_page();
        let other = store
            .dispatch(Action::NewTab {
                window: window.clone(),
                tab: NewTab {
                    url: Some("https://other.example".to_owned()),
                    ..NewTab::default()
                },
            })
            .expect("another page")
            .tab
            .expect("a tab id");
        store
            .dispatch(Action::ActivateTab { tab: page.clone() })
            .expect("back to the page");
        let blank = open_blank(&store, &window);
        let fresh = FreshTab::opened(&store.snapshot(), &window, Some(page.clone()))
            .expect("the blank tab is fresh");
        assert!(!fresh.cancel_landed(&store.snapshot(), &window));
        store
            .dispatch(Action::ForgetTabs { tabs: vec![blank] })
            .expect("the blank tab goes");
        store
            .dispatch(Action::ActivateTab { tab: other })
            .expect("another tab in front");
        assert!(!fresh.cancel_landed(&store.snapshot(), &window));
        store
            .dispatch(Action::ActivateTab { tab: page })
            .expect("the previous tab in front");
        assert!(fresh.cancel_landed(&store.snapshot(), &window));
    }
}
