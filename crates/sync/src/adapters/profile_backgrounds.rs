use serde_json::{Value, json};
use state::actions::{Action, ProfilePatch};
use state::sync_engine::canonical;
use state::sync_engine::scope::{Adapter, ApplyRecords, ExtractContext, Extraction};
use state::sync_engine::{IndexMap, IndexSet};

use super::app::{defer_skipped_profiles, enabled_links, profile_extraction};
use super::{CycleContext, PROFILE_BACKGROUND};
use crate::links::background_record;

pub struct ProfileBackgroundsAdapter {
    cx: CycleContext,
}

impl ProfileBackgroundsAdapter {
    pub fn new(cx: &CycleContext) -> Self {
        ProfileBackgroundsAdapter { cx: cx.clone() }
    }
}

impl Adapter for ProfileBackgroundsAdapter {
    fn prefix(&self) -> &str {
        PROFILE_BACKGROUND
    }

    fn adopt_remote_on_join(&self) -> bool {
        true
    }

    fn extract(&mut self, cx: &ExtractContext) -> Option<Extraction> {
        let state = self.cx.view.state();
        let mut values = IndexMap::new();
        for (id, link) in enabled_links(&self.cx) {
            let Some(profile) = state.profiles.get(&id) else {
                continue;
            };
            let key = format!("{PROFILE_BACKGROUND}{}", link.sync_id);
            let unapplied = cx.remote(&key).is_some_and(|v| {
                !v.is_null()
                    && canonical(v)
                        != cx
                            .base_json(&key)
                            .map_or_else(|| "null".to_owned(), str::to_owned)
            });
            if (profile.new_tab_background.is_some() || cx.known(&key)) && !unapplied {
                values.insert(key, json!({ "b": profile.new_tab_background }));
            }
        }
        Some(profile_extraction(values, &self.cx, cx))
    }

    fn apply(
        &mut self,
        visible: &IndexMap<String, Value>,
        changed: &IndexSet<String>,
        records: &ApplyRecords,
    ) -> bool {
        let mut ok = true;
        let applied = enabled_links(&self.cx);
        defer_skipped_profiles(
            &self.cx,
            &applied,
            |sync_id| vec![format!("{PROFILE_BACKGROUND}{sync_id}")],
            changed,
            records,
        );
        for (id, link) in applied {
            let key = format!("{PROFILE_BACKGROUND}{}", link.sync_id);
            if !changed.contains(&key) {
                continue;
            }
            let Some(background) = background_record(visible.get(&key)) else {
                continue;
            };
            let patch = ProfilePatch {
                new_tab_background: Some(background),
                ..ProfilePatch::default()
            };
            ok &= self
                .cx
                .host
                .dispatch(Action::UpdateProfile { profile: id, patch })
                .is_ok();
        }
        ok
    }
}
