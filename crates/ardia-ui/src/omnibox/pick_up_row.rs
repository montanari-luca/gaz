use ardia_state::omnibox::suggest::SuggestionResult;
use ardia_state::settings::Settings;

use super::{CommandPanel, held_key};
use crate::ntp::suggested::Suggested;
use crate::pick_up::is_row;
use ardia_state::omnibox::suggest::Suggestion;

fn waits_to_be_picked(row: &Suggestion) -> bool {
    is_row(row) || Suggested::of(row).is_some()
}

impl CommandPanel {
    pub(super) fn with_pick_up_row(
        &self,
        mut result: SuggestionResult,
        settings: &Settings,
    ) -> SuggestionResult {
        if self.idle() && !self.compact_mode(settings) {
            result.items.extend(self.pick_up.clone());
        }
        result
    }

    pub(crate) fn suggesting(&self) -> bool {
        self.is_hero() && self.scope.is_none() && self.typed.trim().is_empty()
    }

    pub(super) fn with_suggested_rows(&self, mut result: SuggestionResult) -> SuggestionResult {
        if self.suggesting() {
            result.items.extend(self.suggested.iter().cloned());
        }
        result
    }

    pub(crate) fn suggest_rows(&mut self, rows: Vec<Suggestion>) {
        if self.result.items == rows {
            self.suggested = rows;
            return;
        }
        self.suggested = rows;
        let picked = self.chosen().map(Suggestion::key);
        self.result = self.with_suggested_rows(SuggestionResult::default());
        self.selected =
            picked.and_then(|key| self.result.items.iter().position(|row| row.key() == key));
    }

    pub(super) fn first_to_pick(result: &SuggestionResult) -> Option<usize> {
        let first = result.items.first();
        first
            .is_some_and(|row| !waits_to_be_picked(row))
            .then_some(0)
    }

    pub(super) fn rows_for_keys(&self) -> usize {
        let rows = &self.result.items;
        let others = rows.iter().filter(|row| !waits_to_be_picked(row)).count();
        if others == 0 { rows.len() } else { others }
    }

    pub fn row_for_enter(&self) -> Option<usize> {
        let is_chosen = self.selected.is_some() || Self::first_to_pick(&self.result).is_some();
        is_chosen.then(|| self.selected_index())
    }

    pub(super) fn held_row(&self) -> Option<String> {
        held_key(&self.result.items, self.row_for_enter()?, &self.typed)
    }
}

#[cfg(test)]
mod tests {
    use ardia_state::BrowserState;
    use ardia_state::ids::WindowId;
    use ardia_state::pick_up::PickUp;
    use ardia_state::sync_api::DeviceKind;
    use ardia_state::windows::NewTabTarget;

    use super::CommandPanel;
    use crate::pick_up::{is_row, row};

    #[gpui::test]
    fn a_refresh_picks_the_only_row_just_when_the_person_had(cx: &mut gpui::TestAppContext) {
        let state = BrowserState::default();
        let window = WindowId::new("w");
        let mut panel = cx.update(CommandPanel::new);
        panel.open = true;
        panel.new_tab = Some(NewTabTarget::List);
        panel.pick_up = Some(row(&PickUp {
            device_id: "studio".into(),
            device: "Studio".into(),
            kind: DeviceKind::Mac,
            os: None,
            url: "https://story.example/".into(),
            title: "A story".into(),
        }));
        cx.update(|cx| panel.rebuild(&state, &window, false, 1, cx));
        assert!(panel.result.items.len() == 1 && is_row(&panel.result.items[0]));
        for _ in 0..2 {
            cx.update(|cx| panel.rebuild_for_remote(&state, &window, 1, cx));
            assert_eq!(panel.row_for_enter(), None);
        }
        panel.step(1);
        cx.update(|cx| panel.rebuild_for_remote(&state, &window, 1, cx));
        assert_eq!(panel.row_for_enter(), Some(0));
    }
}
