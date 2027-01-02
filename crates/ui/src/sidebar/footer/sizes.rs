use state::platform::Platform;
use theme::layout::sidebar;

use super::{SQUEEZED_DOT_GAP, SWITCHER_ICON, SWITCHER_ICON_CELL, SWITCHER_ICON_CELL_MIN};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitcherSizes {
    pub icon_cell: f32,
    pub icon_cell_min: f32,
    pub icon: f32,
    pub dot_cell: f32,
    pub dot_cell_min: f32,
    pub dot: f32,
}

const COMPACT: SwitcherSizes = SwitcherSizes {
    icon_cell: SWITCHER_ICON_CELL,
    icon_cell_min: SWITCHER_ICON_CELL_MIN,
    icon: SWITCHER_ICON,
    dot_cell: sidebar::SWITCHER_ITEM,
    dot_cell_min: sidebar::SWITCHER_ITEM,
    dot: sidebar::SWITCHER_DOT,
};

const WINDOWS: SwitcherSizes = SwitcherSizes {
    icon_cell: 36.0,
    icon_cell_min: SWITCHER_ICON_CELL_MIN,
    icon: 17.0,
    dot_cell: 20.0,
    dot_cell_min: sidebar::SWITCHER_ITEM,
    dot: 11.0,
};

pub fn switcher_sizes() -> SwitcherSizes {
    sizes_on(crate::window::caption_buttons::platform())
}

fn sizes_on(platform: Platform) -> SwitcherSizes {
    if platform == Platform::Windows {
        WINDOWS
    } else {
        COMPACT
    }
}

pub fn switcher_cell(icon: bool) -> f32 {
    let sizes = switcher_sizes();
    if icon {
        sizes.icon_cell
    } else {
        sizes.dot_cell
    }
}

pub fn compact_cell(icon: bool) -> f32 {
    if icon {
        COMPACT.icon_cell
    } else {
        COMPACT.dot_cell
    }
}

pub fn dot_size(cell: f32) -> f32 {
    switcher_sizes()
        .dot
        .min(cell - SQUEEZED_DOT_GAP)
        .max(cell / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_draws_the_larger_profile_buttons() {
        assert_eq!(sizes_on(Platform::Mac), COMPACT);
        assert_eq!(sizes_on(Platform::Linux), COMPACT);
        let windows = sizes_on(Platform::Windows);
        assert!(windows.icon >= 1.5 * COMPACT.icon);
        assert!(windows.dot >= 1.5 * COMPACT.dot);
        assert!(windows.icon_cell_min >= windows.icon + 4.0 && windows.dot_cell >= 20.0);
        assert!(windows.icon + 4.0 <= sidebar::SWITCHER_BAND_HEIGHT);
    }

    #[test]
    fn three_larger_icons_fit_beside_downloads_in_the_default_sidebar() {
        let side = super::super::side_room_beside_downloads();
        let room = super::super::dots_row_room(theme::layout::DEFAULT_SIDEBAR_WIDTH, side) - side;
        assert!(3.0 * WINDOWS.icon_cell_min <= room, "{room}");
    }
}
