use super::{ChromeLayout, LayoutInput};
use state::model::EffectiveLayout;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddressChrome {
    #[default]
    Field,
    FieldHidden,
    Bare,
}

impl AddressChrome {
    pub fn of(minimalism: bool, field_hidden: bool) -> Self {
        if minimalism {
            AddressChrome::Bare
        } else if field_hidden {
            AddressChrome::FieldHidden
        } else {
            AddressChrome::Field
        }
    }

    pub fn field_hidden(self) -> bool {
        self != AddressChrome::Field
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarPlace {
    AbovePage,
    AbovePanes,
    InSidebar,
    Nowhere,
}

impl ToolbarPlace {
    pub(super) fn of(input: &LayoutInput) -> Self {
        match Self::of_a_single_page(input) {
            ToolbarPlace::InSidebar | ToolbarPlace::Nowhere if input.panes > 1 => {
                ToolbarPlace::AbovePanes
            }
            place => place,
        }
    }

    fn of_a_single_page(input: &LayoutInput) -> Self {
        if !input.has_sidebar {
            ToolbarPlace::AbovePage
        } else if input.address == AddressChrome::Bare {
            ToolbarPlace::Nowhere
        } else if input.layout != EffectiveLayout::FieldSidebar {
            ToolbarPlace::AbovePage
        } else if input.address.field_hidden() {
            ToolbarPlace::Nowhere
        } else {
            ToolbarPlace::InSidebar
        }
    }

    fn draws_a_row(self) -> bool {
        matches!(self, ToolbarPlace::AbovePage | ToolbarPlace::AbovePanes)
    }

    pub(super) fn row_height(self, row: f32) -> f32 {
        if self.draws_a_row() { row } else { 0.0 }
    }
}

impl ChromeLayout {
    pub fn sidebar_shows_address(&self) -> bool {
        self.layout == EffectiveLayout::FieldSidebar
    }

    #[cfg(test)]
    pub fn toolbarless(&self) -> bool {
        !self.toolbar_place.draws_a_row()
    }

    pub fn address_elsewhere(&self) -> bool {
        self.toolbar_place == ToolbarPlace::AbovePanes
    }
}
