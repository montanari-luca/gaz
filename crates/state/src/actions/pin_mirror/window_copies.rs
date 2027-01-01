use super::*;
use indexmap::IndexSet;

pub(super) type LeftOrigins = Vec<(WindowId, TabId, PaneOrigin)>;

impl Tx<'_> {
    pub(super) fn merge_copies(
        &mut self,
        window: &WindowId,
        profile: &ProfileId,
        left: &mut LeftOrigins,
    ) {
        let Some(w) = self.s.windows.get(window).cloned() else {
            return;
        };
        let x = pinned_section(self.s, &w, profile);
        if !has_duplicates(&x) {
            return;
        }
        if !is_regular(Some(&w)) {
            self.show_page_holder(window, profile, &x);
        }
        let spec = union(std::slice::from_ref(&x), Some(self.s));
        let origins = self.conform(window, profile, &spec);
        left.extend(origins.into_iter().map(|(t, o)| (window.clone(), t, o)));
    }

    pub(super) fn merge_copies_in_little_windows(&mut self, left: &mut LeftOrigins) {
        let windows = self.s.windows.values();
        let lists: IndexSet<(WindowId, ProfileId)> = windows
            .filter(|w| w.kind == WindowKind::LittleArdia && w.tab_ids.len() > 1)
            .flat_map(|w| w.tab_ids.iter().map(move |id| (w, id)))
            .filter_map(|(w, id)| Some((w.id.clone(), self.s.tabs.get(id)?.profile_id.clone())))
            .filter(|(_, profile)| !profile.is_incognito())
            .collect();
        for (window, profile) in &lists {
            self.merge_copies(window, profile, left);
        }
    }
}
