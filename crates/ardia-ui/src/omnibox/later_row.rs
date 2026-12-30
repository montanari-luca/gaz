use ardia_state::omnibox::suggest::SuggestionResult;

use super::{CommandPanel, SUGGESTION_LIMIT};

impl CommandPanel {
    pub(super) fn with_later_row(&self, result: SuggestionResult) -> SuggestionResult {
        let offer = self
            .open_later
            .as_ref()
            .filter(|offer| self.scope.is_none() && self.edited && offer.typed == self.typed);
        let Some(offer) = offer else {
            return result;
        };
        let rows = std::iter::once(offer.row.clone()).chain(result.items);
        SuggestionResult {
            items: rows.take(SUGGESTION_LIMIT).collect(),
            completion: String::new(),
            ..result
        }
    }
}
