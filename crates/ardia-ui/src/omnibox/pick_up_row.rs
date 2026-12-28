use ardia_state::omnibox::suggest::SuggestionResult;
use ardia_state::settings::Settings;

use super::CommandPanel;
use crate::pick_up::is_row;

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

    pub(super) fn first_to_pick(result: &SuggestionResult) -> Option<usize> {
        let first = result.items.first();
        first.is_some_and(|row| !is_row(row)).then_some(0)
    }

    pub fn row_for_enter(&self) -> Option<usize> {
        let is_chosen = self.selected.is_some() || Self::first_to_pick(&self.result).is_some();
        is_chosen.then(|| self.selected_index())
    }
}
