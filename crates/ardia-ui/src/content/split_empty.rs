mod input;

use std::collections::{HashMap, HashSet};

use crate::HostCommand;
use crate::scale::px;
use ardia_state::omnibox::suggest::Suggestion;
use ardia_state::tabs::Tab;
use ardia_state::windows::CommandBarPlacementState;
use ardia_state::{Action, BrowserState, TabId};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, Subscription, Window,
    div, prelude::*,
};

use crate::content::toolbar::empty_pane_height;
use crate::host::UiHost;
use crate::msg::{Emit, Msg};
use crate::ntp::suggested;
use crate::omnibox::frame::Variant;
use crate::omnibox::view::{LIST_BELOW, field_style};
use crate::omnibox::{CommandPanel, PanelMsg, PanelRequest};
use crate::primitives::field_keys::HeldEscape;
use crate::primitives::suggestion;
use crate::window::browser_window::BrowserWindowView;
use crate::window::chrome::Chrome;
use crate::window::layout::Rect;

pub const PANE_PADDING: f32 = ardia_theme::tokens::space::XL;
pub const BAR_HEIGHT: f32 = ardia_theme::layout::command_bar::NTP_HEIGHT;
pub const LEAST_ROWS: usize = 5;
pub const SUGGESTED_TABS: usize = 5;

thread_local! {
    static ESCAPE: std::cell::Cell<HeldEscape> = const { std::cell::Cell::new(HeldEscape::RELEASED) };
}

pub fn escape_repeats(now: std::time::Instant, repeat: Option<bool>) -> bool {
    ESCAPE.with(|cell| {
        let mut escape = cell.get();
        let held = escape.key_down("escape", now, repeat);
        cell.set(escape);
        held
    })
}

pub fn note_key_down(key: &str, now: std::time::Instant) {
    ESCAPE.with(|cell| {
        let mut escape = cell.get();
        escape.key_down(key, now, None);
        cell.set(escape);
    });
}

pub fn note_key_up(key: &str) {
    ESCAPE.with(|cell| {
        let mut escape = cell.get();
        escape.key_up(key);
        cell.set(escape);
    });
}

#[derive(Clone, Debug, PartialEq)]
pub enum SplitEmptyMsg {
    StartTyping,
    HoverItem(String),
    Bar(PanelMsg),
}

pub struct SplitEmptyPane {
    pub panel: CommandPanel,
    pub typing: bool,
    pub picked: Option<String>,
    pub focused: bool,
    pub text: String,
    pub menu: Option<gpui::Point<gpui::Pixels>>,
    _input: Subscription,
    _index: Subscription,
}

impl SplitEmptyPane {
    pub fn typed(&self) -> String {
        self.text.trim().to_owned()
    }

    pub fn rows(
        &self,
        host: &dyn UiHost,
        state: &BrowserState,
        tab: &TabId,
        fits: usize,
    ) -> Vec<Suggestion> {
        let typed = self.typed();
        let mut rows = if typed.is_empty() {
            state.tab(tab.as_str()).map_or_else(Vec::new, |pane| {
                suggested::rows(host, state, &pane.window_id, Some(tab))
            })
        } else {
            let pane_ids = state
                .split_of(tab.as_str())
                .map(|split| split.tab_ids())
                .unwrap_or_default();
            ranked(&self.panel.result.items, &pane_ids, &typed)
        };
        rows.truncate(fits);
        rows
    }

    pub fn picked_row(&self, rows: &[Suggestion]) -> Option<usize> {
        let picked = self
            .picked
            .as_ref()
            .and_then(|key| rows.iter().position(|row| row.key() == *key));
        if self.typed().is_empty() || rows.is_empty() {
            picked
        } else {
            Some(picked.unwrap_or(0))
        }
    }
}

#[derive(Default)]
pub struct SplitEmptyPanes {
    pub panes: HashMap<TabId, SplitEmptyPane>,
}

pub fn split_suggestions(state: &BrowserState, tab: &TabId) -> Vec<TabId> {
    let Some(pane) = state.tab(tab.as_str()) else {
        return Vec::new();
    };
    let Some(window) = state.window(pane.window_id.as_str()) else {
        return Vec::new();
    };
    let in_split: HashSet<TabId> = state
        .split_of(tab.as_str())
        .map(|split| split.tab_ids().into_iter().collect())
        .unwrap_or_else(|| HashSet::from([tab.clone()]));
    let mut others: Vec<&std::sync::Arc<Tab>> = window
        .tab_ids
        .iter()
        .filter_map(|id| state.tab(id.as_str()))
        .filter(|t| {
            !t.url.is_empty() && t.profile_id == pane.profile_id && !in_split.contains(&t.id)
        })
        .collect();
    others.sort_by_key(|t| std::cmp::Reverse(t.last_active_at));
    others
        .into_iter()
        .take(SUGGESTED_TABS)
        .map(|t| t.id.clone())
        .collect()
}

fn pane_url_key(url: &str) -> (&str, &str) {
    let (path, suffix) = url.split_at(url.find(['?', '#']).unwrap_or(url.len()));
    (path.strip_suffix('/').unwrap_or(path), suffix)
}

pub fn ranked(items: &[Suggestion], pane_ids: &[TabId], typed: &str) -> Vec<Suggestion> {
    let typed_url = ardia_state::omnibox::url::fixup_url(typed.trim());
    let typed_key = typed_url.as_deref().map(pane_url_key);
    let mut seen = HashSet::new();
    items
        .iter()
        .filter_map(|s| {
            let row = match s {
                Suggestion::Page {
                    url,
                    tab_id: Some(id),
                    ..
                } if pane_ids.contains(id) => {
                    if typed_key == Some(pane_url_key(url)) {
                        let mut copy = s.clone();
                        if let Suggestion::Page { tab_id, .. } = &mut copy {
                            *tab_id = None;
                        }
                        copy
                    } else {
                        return None;
                    }
                }
                _ => s.clone(),
            };
            seen.insert(row.key()).then_some(row)
        })
        .collect()
}

fn rows_height(rows: usize) -> f32 {
    rows as f32 * suggestion::ROW_PITCH + LIST_BELOW
}

pub fn bar_top(pane_height: f32) -> f32 {
    let centred = crate::ntp::bar_top(pane_height, 0.0, 0.0);
    let with_rows = pane_height - PANE_PADDING - BAR_HEIGHT - rows_height(LEAST_ROWS);
    let least = PANE_PADDING.min(((pane_height - BAR_HEIGHT) / 2.0).max(0.0));
    centred.min(with_rows).max(least)
}

pub fn rows_that_fit(pane_height: f32) -> usize {
    let room = pane_height - bar_top(pane_height) - BAR_HEIGHT - LIST_BELOW - PANE_PADDING;
    (room / suggestion::ROW_PITCH).floor().max(0.0) as usize
}

pub fn page_name(tab: &Tab) -> String {
    let named = tab.custom_title.as_deref().unwrap_or(&tab.title);
    if named.trim().is_empty() {
        tab_label(tab)
    } else {
        named.to_owned()
    }
}

pub fn tab_label(tab: &Tab) -> String {
    if let Some(custom) = tab.custom_title.as_deref().filter(|t| !t.is_empty()) {
        return custom.to_owned();
    }
    if tab.url.is_empty() {
        return "New Tab".to_owned();
    }
    if tab.url.starts_with("file:") {
        return if tab.title.is_empty() {
            tab.url.rsplit('/').next().unwrap_or_default().to_owned()
        } else {
            tab.title.clone()
        };
    }
    let host = ardia_state::omnibox::url::breadcrumb_host(&tab.url);
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    if host.is_empty() {
        if tab.title.is_empty() {
            tab.url.clone()
        } else {
            tab.title.clone()
        }
    } else {
        host
    }
}

pub fn moves_into_pane(state: &BrowserState, pane: &TabId, tab: &TabId) -> bool {
    let (Some(split), Some(p), Some(t)) = (
        state.split_of(pane.as_str()),
        state.tab(pane.as_str()),
        state.tab(tab.as_str()),
    ) else {
        return false;
    };
    !split.contains(tab.as_str()) && t.window_id == p.window_id && t.profile_id == p.profile_id
}

pub fn shows_split_empty(state: &BrowserState, tab: &Tab) -> bool {
    ardia_state::tabs::is_new_tab_url(&tab.url) && state.split_of(tab.id.as_str()).is_some()
}

impl BrowserWindowView {
    pub(crate) fn sync_split_empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let style = field_style(&self.look, Variant::Hero);
        let state = std::sync::Arc::clone(&self.state);
        let wanted: Vec<TabId> = self
            .active_tab()
            .and_then(|tab| state.split_of(tab.id.as_str()))
            .map(|split| split.tab_ids())
            .unwrap_or_default()
            .into_iter()
            .filter(|id| {
                state
                    .tab(id.as_str())
                    .is_some_and(|t| shows_split_empty(&state, t))
            })
            .collect();
        self.retain_split_empty_panes(&wanted, window, cx);
        let active = self.active_tab().map(|t| t.id.clone());
        for id in wanted {
            let focused = active.as_ref() == Some(&id);
            if !self.split_empty.panes.contains_key(&id) {
                let before = window.focused(cx);
                let mut panel = CommandPanel::new(cx);
                panel.keyword_scopes = false;
                panel.incognito = state
                    .tab(id.as_str())
                    .is_some_and(|tab| tab.profile_id.is_incognito());
                panel.prepare(
                    &state,
                    PanelRequest {
                        text: "",
                        new_tab: None,
                        placement: CommandBarPlacementState::Field,
                        style,
                    },
                    window,
                    cx,
                );
                let tab = id.clone();
                let sub =
                    cx.subscribe_in(&panel.input, window, move |this, _, event, window, cx| {
                        this.on_split_empty_input(tab.clone(), event, window, cx)
                    });
                let index = Self::subscribe_split_index(id.clone(), &panel, window, cx);
                if !focused && let Some(before) = before {
                    window.focus(&before, cx);
                }
                self.split_empty.panes.insert(
                    id.clone(),
                    SplitEmptyPane {
                        panel,
                        typing: focused,
                        picked: None,
                        menu: None,
                        focused,
                        text: String::new(),
                        _input: sub,
                        _index: index,
                    },
                );
                continue;
            }
            let Some(pane) = self.split_empty.panes.get_mut(&id) else {
                continue;
            };
            let activated = focused && !pane.focused;
            pane.focused = focused;
            if activated {
                pane.typing = true;
                crate::primitives::text_input::focus_input(&pane.panel.input, window, cx);
                let tab = id.clone();
                cx.on_next_frame(window, move |this, window, cx| {
                    let still_shown = this.active_tab().is_some_and(|t| t.id == tab);
                    if still_shown && window.focused(cx).as_ref() == Some(&this.focus) {
                        this.focus_split_empty(&tab, window, cx);
                    }
                });
            }
        }
        self.sync_split_placeholder(cx);
    }

    pub(crate) fn split_empty_fits(&self, tab: &TabId) -> usize {
        self.layout.map_or(usize::MAX, |layout| {
            let page = layout.page();
            let mut pane = self.active_pane(page, tab);
            pane.y -= page.y;
            let tab = self.state.tab(tab.as_str()).map(AsRef::as_ref);
            rows_that_fit(empty_pane_height(&self.state, &layout, pane, tab))
        })
    }

    fn split_empty_go(&mut self, tab: &TabId, window: &mut Window, cx: &mut Context<Self>) {
        let state = std::sync::Arc::clone(&self.state);
        let fits = self.split_empty_fits(tab);
        let Some(pane) = self.split_empty.panes.get(tab) else {
            return;
        };
        let typed = pane.typed();
        let rows = pane.rows(self.host.as_ref(), &state, tab, usize::MAX);
        let shown = &rows[..rows.len().min(fits)];
        let pick = pane
            .picked_row(shown)
            .and_then(|at| shown.get(at))
            .or_else(|| rows.first().filter(|_| !typed.is_empty()))
            .cloned();
        match pick {
            Some(pick) => {
                if typed.is_empty() {
                    ardia_telemetry::counts::count("split_suggestion_key_picks");
                }
                self.split_empty_choose(tab, pick, window, cx);
            }
            None if typed.is_empty() => {}
            None => self.host.send(HostCommand::Navigate(
                self.window_id.clone(),
                tab.clone(),
                typed,
            )),
        }
    }

    fn split_empty_take(&mut self, tab: &TabId, target: TabId) {
        if moves_into_pane(&self.state, tab, &target) {
            self.host.dispatch(Action::ReplaceSplitPane {
                pane: tab.clone(),
                tab: target,
            });
        } else {
            crate::switch_tab::switch_to_tab(self.host.as_ref(), target);
        }
    }

    fn split_empty_choose(
        &mut self,
        tab: &TabId,
        pick: Suggestion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        ardia_telemetry::counts::count("split_pane_suggestion_picks");
        match pick {
            Suggestion::Page {
                tab_id: Some(target),
                url,
                ..
            } => {
                if self.state.tab(target.as_str()).is_some() {
                    self.split_empty_take(tab, target);
                } else {
                    self.host.send(HostCommand::Navigate(
                        self.window_id.clone(),
                        tab.clone(),
                        url,
                    ));
                }
            }
            Suggestion::Calc { value, .. } => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value.clone()));
                if let Some(pane) = self.split_empty.panes.get_mut(tab) {
                    pane.picked = None;
                    pane.text = value.clone();
                    pane.panel
                        .input
                        .update(cx, |input, cx| input.set_text(value, false, cx));
                }
            }
            Suggestion::Action { id, .. } => {
                if !self.run_suggested(&id, Some(tab), window, cx) {
                    self.handle(Msg::Command(SharedString::from(id)), window, cx);
                }
            }
            other => {
                if let Some(url) = other.url() {
                    self.host.send(HostCommand::Navigate(
                        self.window_id.clone(),
                        tab.clone(),
                        url.to_owned(),
                    ));
                }
            }
        }
        cx.notify();
    }

    fn split_empty_move(&mut self, tab: &TabId, step: i32) {
        let state = std::sync::Arc::clone(&self.state);
        let host = std::sync::Arc::clone(&self.host);
        let fits = self.split_empty_fits(tab);
        let Some(pane) = self.split_empty.panes.get_mut(tab) else {
            return;
        };
        let rows = pane.rows(host.as_ref(), &state, tab, fits);
        let unpicked = i32::from(pane.typed().is_empty());
        let stops = rows.len() as i32 + unpicked;
        if rows.is_empty() {
            pane.picked = None;
            return;
        }
        let at = pane.picked_row(&rows).map_or(-1, |at| at as i32);
        let next = (at + unpicked + step).rem_euclid(stops) - unpicked;
        pane.picked = usize::try_from(next)
            .ok()
            .and_then(|at| rows.get(at))
            .map(Suggestion::key);
    }

    pub(crate) fn focus_split_empty(
        &mut self,
        tab: &TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pane) = self.split_empty.panes.get_mut(tab) else {
            return false;
        };
        pane.typing = true;
        crate::primitives::text_input::focus_input(&pane.panel.input, window, cx);
        cx.notify();
        true
    }

    pub(crate) fn split_empty_escape(
        &mut self,
        tab: &TabId,
        repeat: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        if escape_repeats(cx.background_executor().now(), repeat) {
            return;
        }
        let has_text = self
            .split_empty
            .panes
            .get(tab)
            .is_some_and(|pane| !pane.typed().is_empty() || pane.picked.is_some());
        if has_text {
            if let Some(pane) = self.split_empty.panes.get_mut(tab) {
                pane.picked = None;
                pane.text.clear();
                pane.panel.reset_typed();
                pane.panel
                    .input
                    .update(cx, |input, cx| input.set_text("", false, cx));
            }
        } else if self.state.split_of(tab.as_str()).is_some() {
            ardia_telemetry::counts::count("split_empty_pane_escape_closes");
            self.host
                .dispatch(Action::RemoveEmptySplitPane { tab: tab.clone() });
        } else if let Some(pane) = self.split_empty.panes.get_mut(tab) {
            pane.typing = false;
        }
        cx.notify();
    }

    pub(crate) fn split_empty_msg(
        &mut self,
        tab: TabId,
        msg: SplitEmptyMsg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match msg {
            SplitEmptyMsg::StartTyping => {
                if let Some(pane) = self.split_empty.panes.get_mut(&tab) {
                    pane.typing = true;
                    crate::primitives::text_input::focus_input(&pane.panel.input, window, cx);
                }
            }
            SplitEmptyMsg::HoverItem(key) => {
                if let Some(pane) = self.split_empty.panes.get_mut(&tab) {
                    pane.picked = Some(key);
                }
            }
            SplitEmptyMsg::Bar(msg) => self.split_empty_bar(&tab, msg, window, cx),
        }
        cx.notify();
    }

    fn split_empty_bar(
        &mut self,
        tab: &TabId,
        msg: PanelMsg,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = std::sync::Arc::clone(&self.state);
        let row = |view: &Self, at: usize| {
            let pane = view.split_empty.panes.get(tab)?;
            pane.rows(view.host.as_ref(), &state, tab, usize::MAX)
                .into_iter()
                .nth(at)
        };
        if let Some(pane) = self.split_empty.panes.get_mut(tab) {
            pane.menu = None;
        }
        match msg {
            PanelMsg::Pick(at) => {
                if let Some(pick) = row(self, at) {
                    self.split_empty_choose(tab, pick, window, cx);
                }
            }
            PanelMsg::Remove(at) => {
                let row = row(self, at);
                if !self.retire_suggested(row.as_ref()) {
                    self.split_empty_forget(tab, row.as_ref(), cx);
                }
            }
            PanelMsg::Go => self.split_empty_go(tab, window, cx),
            PanelMsg::AddMenu(Some(at)) => self.split_empty_menu(tab, at, window, cx),
            PanelMsg::SwitchTo(target) => self.split_empty_take(tab, target),
            PanelMsg::OpenFile => self
                .host
                .send(HostCommand::OpenFile(self.window_id.clone())),
            PanelMsg::Dictate => {
                self.focus_split_empty(tab, window, cx);
                self.host.start_dictation();
            }
            _ => {}
        }
    }

    fn split_empty_menu(
        &mut self,
        tab: &TabId,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.native_menus() {
            let entries = crate::omnibox::view::add_menu_entries(&self.state, &self.window_id);
            let emit = to_pane(&self.emit, tab);
            crate::popovers::context_menu::show_native(
                &self.host, &emit, None, &entries, window, cx,
            );
        } else if let Some(pane) = self.split_empty.panes.get_mut(tab) {
            pane.menu = Some(at);
        }
    }

    fn split_empty_forget(
        &mut self,
        tab: &TabId,
        row: Option<&Suggestion>,
        cx: &mut Context<Self>,
    ) {
        let Some(url) = crate::omnibox::labels::removable_url(row) else {
            return;
        };
        let profile =
            crate::omnibox::provider_queries::window_profile(&self.state, &self.window_id);
        self.host.dispatch(Action::RemoveHistory {
            profile,
            url: url.to_owned(),
        });
        let state = self.host.store().snapshot();
        if let Some(pane) = self.split_empty.panes.get_mut(tab) {
            pane.panel
                .after_removal(&state, &self.window_id, ardia_state::store::now_ms(), cx);
        }
    }
}

fn to_pane(emit: &Emit, tab: &TabId) -> Emit {
    let tab = tab.clone();
    emit.mapped(move |msg| match msg {
        Msg::Panel(msg) => Msg::SplitEmpty {
            tab: tab.clone(),
            msg: SplitEmptyMsg::Bar(msg),
        },
        other => other,
    })
}

pub struct SplitEmptyView<'a> {
    pub pane: &'a SplitEmptyPane,
}

pub fn split_empty_state(
    c: &Chrome,
    tab: &Tab,
    rect: Rect,
    view: SplitEmptyView<'_>,
) -> AnyElement {
    let pane = view.pane;
    let height = empty_pane_height(c.state, c.layout, rect, Some(tab));
    let rows = pane.rows(c.host.as_ref(), c.state, &tab.id, rows_that_fit(height));
    let emit = to_pane(c.emit, &tab.id);
    let me = tab.id.clone();
    let tell = move |msg: SplitEmptyMsg| Msg::SplitEmpty {
        tab: me.clone(),
        msg,
    };
    let input = pane.typing.then(|| {
        div()
            .id("split-empty-field")
            .debug_selector(|| "split-empty-field".into())
            .on_key_down(|event, _, cx| {
                note_key_down(&event.keystroke.key, cx.background_executor().now())
            })
            .on_key_up(|event, _, _| note_key_up(&event.keystroke.key))
            .child(pane.panel.input.clone())
            .into_any_element()
    });
    let width = crate::ntp::bar_width(rect.w).max(0.0);
    let left = ((rect.w - width) / 2.0).max(0.0);
    let top = bar_top(height);
    let bar = crate::omnibox::view::pane_bar(
        &c.sending(&emit),
        width,
        crate::omnibox::view::PaneBar {
            input,
            selected: pane.picked_row(&rows),
            enabled: !pane.typed().is_empty() || pane.picked.is_some(),
            rows: &rows,
            menu: pane.menu,
        },
        |key| tell(SplitEmptyMsg::HoverItem(key)),
    );
    div()
        .id(SharedString::from(format!("split-empty:{}", tab.id)))
        .debug_selector(|| "split-empty".into())
        .relative()
        .size_full()
        .children(crate::ntp::background::layer(c, tab, rect))
        .when(top >= crate::ntp::MARK_ABOVE_BAR, |this| {
            this.child(crate::ntp::pane_mark(tab, rect.w, top))
        })
        .child(
            crate::window::page_overlays::takes_new_tab_drops(bar, c, &tab.id)
                .debug_selector(|| "split-empty-panel".into())
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .when(!pane.typing, |this| {
                    this.on_click(c.emit.click(tell(SplitEmptyMsg::StartTyping)))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_leaves_room_for_the_suggestions_and_the_rest_is_rows() {
        for height in [0.0, 120.0, 164.0, 260.0, 400.0, 700.0, 1200.0] {
            let top = bar_top(height);
            let rows = rows_that_fit(height);
            assert!(top >= 0.0, "{height}: {top}");
            assert!(top <= crate::ntp::bar_top(height, 0.0, 0.0), "{height}");
            if rows > 0 {
                let bottom = top + BAR_HEIGHT + rows_height(rows);
                assert!(bottom <= height - PANE_PADDING, "{height}: {bottom}");
            }
        }
        assert_eq!(rows_that_fit(164.0), 0);
        assert!(rows_that_fit(480.0) >= LEAST_ROWS);
        assert_eq!(bar_top(1200.0), crate::ntp::bar_top(1200.0, 0.0, 0.0));
    }

    fn page(url: &str, tab: Option<&str>) -> Suggestion {
        Suggestion::Page {
            url: url.into(),
            title: String::new(),
            favicon: None,
            tab_id: tab.map(TabId::new),
            bookmarked: false,
            visited: false,
        }
    }

    #[test]
    fn exact_pane_match_preserves_query_and_fragment_slashes() {
        let panes = [TabId::new("a")];
        for typed in ["https://a.example/x?q=", "https://a.example/x#section"] {
            let url = format!("{typed}/");
            let items = [page(&url, Some("a"))];
            assert!(ranked(&items, &panes, typed).is_empty(), "{typed}");
            assert_eq!(ranked(&items, &panes, &url), [page(&url, None)]);
        }
    }

    #[test]
    fn exact_pane_match_ignores_a_trailing_path_slash() {
        let panes = [TabId::new("a")];
        for suffix in ["", "?q=/", "#section"] {
            let url = format!("https://a.example/x/{suffix}");
            let typed = format!("https://a.example/x{suffix}");
            let items = [page(&url, Some("a"))];
            assert_eq!(ranked(&items, &panes, &typed), [page(&url, None)]);
        }
    }

    #[test]
    fn panes_already_split_drop_out_unless_typed_exactly() {
        let items = vec![
            page("https://a.test/", Some("a")),
            page("https://b.test/", Some("b")),
            page("https://b.test/", Some("b")),
        ];
        let panes = vec![TabId::new("a")];
        let shown = ranked(&items, &panes, "b");
        assert_eq!(shown.len(), 1);
        let exact = ranked(&items, &panes, "https://a.test");
        assert!(matches!(&exact[0], Suggestion::Page { tab_id: None, .. }));
    }
}
