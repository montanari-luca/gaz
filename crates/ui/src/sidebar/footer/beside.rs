use theme::layout::sidebar;

use super::{
    dots_row_room, dots_shown, fitted_cells, footer_side_room, on_pixel_grid, switcher_icons,
};
use crate::window::chrome::Chrome;

pub fn room_for_dots(width: f32, side_room: f32, end_room: f32) -> f32 {
    let taken = if end_room <= 0.0 || side_room > sidebar::INSET {
        end_room
    } else {
        end_room - sidebar::INSET
    };
    dots_row_room(width, side_room) - taken.max(0.0)
}

fn cells_in(c: &Chrome, room: f32) -> Option<Vec<(bool, f32)>> {
    let saved: Vec<Option<String>> = c
        .state
        .profile_order
        .iter()
        .map(|id| {
            c.state
                .profile(id.as_str())
                .and_then(|profile| profile.switcher_icon().map(str::to_owned))
        })
        .collect();
    let pixel = 1.0 / crate::scale::current();
    let active = c
        .state
        .profile_order
        .iter()
        .position(|id| *id == c.window.profile_id);
    let icons = switcher_icons(saved, active, room, pixel);
    let cells = fitted_cells(&icons, room, pixel)?;
    Some(icons.iter().map(|icon| icon.is_some()).zip(cells).collect())
}

pub fn keeps_its_cells_beside(c: &Chrome, end_room: f32) -> bool {
    let (width, side_room) = (c.layout.sidebar_width, footer_side_room(c));
    if !dots_shown(c) {
        return side_room + end_room <= width;
    }
    let pixel = 1.0 / crate::scale::current();
    let alone = cells_in(c, room_for_dots(width, side_room, 0.0));
    let beside = cells_in(c, room_for_dots(width, side_room, end_room));
    alone.zip(beside).is_some_and(|(alone, beside)| {
        alone.iter().zip(&beside).all(|(alone, beside)| {
            let enough = on_pixel_grid(super::sizes::compact_cell(alone.0), pixel);
            alone.0 == beside.0 && beside.1 >= alone.1.min(enough)
        })
    })
}
