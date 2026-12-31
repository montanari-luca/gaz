use super::*;

pub(in crate::actions) fn open_at_home(tab: &mut Tab, home: String, src: &Tab) {
    tab.url = home;
    tab.title = src.title.clone();
    tab.favicon = src.favicon.clone();
    if matches!(
        tab.page.kind,
        PageKind::Idle | PageKind::Asleep | PageKind::Frozen { .. }
    ) {
        tab.page.wake = None;
    }
}

impl Tx<'_> {
    pub(in crate::actions) fn page_at_new_home(
        &self,
        copy: &Tab,
        src: &Tab,
        tile: bool,
        pinned_url: Option<&str>,
    ) -> Option<String> {
        let wants = if tile {
            pinned_url
        } else {
            src.pinned_url.as_deref()
        };
        let is_blank = tile && crate::tabs::is_blank_address(&copy.url);
        let home = wants
            .filter(|home| is_blank || is_new_home(copy, home))
            .filter(|home| !crate::tabs::is_blank_address(home))?;
        let mut choosing = copy.clone();
        choosing.reopen_at_pinned_url = src.reopen_at_pinned_url;
        let moves = !copy.page.has_page()
            && !same_address(&copy.url, home)
            && !keeps_last_page(&self.s.settings, &choosing);
        moves.then(|| home.to_owned())
    }

    pub(in crate::actions) fn share_homes_with_little_windows(&mut self, prev: &BrowserState) {
        if Arc::ptr_eq(&self.s.tabs, &prev.tabs) && Arc::ptr_eq(&self.s.groups, &prev.groups) {
            return;
        }
        let windows = self.s.windows.values();
        let little: Vec<TabId> = windows
            .filter(|w| w.kind == WindowKind::LittleArdia)
            .flat_map(|w| &w.tab_ids)
            .filter(|id| self.s.in_pinned_container(id.as_str()))
            .cloned()
            .collect();
        for id in little {
            self.share_home_of(&id, prev);
        }
    }

    fn share_home_of(&mut self, id: &TabId, prev: &BrowserState) {
        let Some(pin) = self.s.tabs.get(id) else {
            return;
        };
        let is_main = |t: &Tab| crate::pin_share::is_regular(self.s.windows.get(&t.window_id));
        let is_same_pin = |t: &&Arc<Tab>| {
            t.pin_key() == pin.pin_key()
                && (t.profile_id == pin.profile_id
                    || crate::pin_share::same_top_app(self.s, t, pin))
                && self.s.in_pinned_container(t.id.as_str())
        };
        let copies: Vec<Arc<Tab>> = self.s.tabs.values().filter(is_same_pin).cloned().collect();
        let newest = |t: &&Arc<Tab>| {
            let was = prev.tabs.get(&t.id);
            let edited = was.is_some_and(|was| was.pinned_url != t.pinned_url);
            (edited, was.is_some(), is_main(t))
        };
        let homed = copies.iter().filter(|t| t.pinned_url.is_some());
        let Some(source) = homed.max_by_key(newest).cloned() else {
            return;
        };
        let (mains, little): (Vec<_>, Vec<_>) = copies
            .into_iter()
            .filter(|t| t.pinned_url != source.pinned_url)
            .partition(|t| is_main(t));
        let main = mains.into_iter().next().filter(|_| !is_main(&source));
        for copy in main.into_iter().chain(little) {
            self.take_home_of(&copy, &source);
        }
    }

    fn take_home_of(&mut self, copy: &Arc<Tab>, source: &Tab) {
        let Some(home) = source.pinned_url.as_deref() else {
            return;
        };
        self.update_pane_origin_url(&copy.id, home);
        let tile = copy.pin.is_some();
        let moves_to = self.page_at_new_home(copy, source, tile, Some(home));
        let moves = moves_to.is_some();
        let _ = self.edit_tab(&copy.id, Topics::TABS, false, |t| {
            t.pinned_url = source.pinned_url.clone();
            t.pinned_favicon = source.pinned_favicon.clone();
            if let Some(home) = moves_to {
                open_at_home(t, home, source);
            }
        });
        if moves {
            self.record_replaced_page(Arc::clone(copy));
        }
    }
}
