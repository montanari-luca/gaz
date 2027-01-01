use super::{
    MIN_INK_CONTRAST, NEW_TAB_FILL_OPACITY, SIDEBAR_TEXT_CONTRAST, Theme, backdrop_over,
    ink_at_contrast, look_go_button, look_inks, selection, sidebar_ink_opacity, visible_line,
    visible_selection,
};
use crate::RgbaColor;
use crate::tokens::ColorRoles;

pub(super) fn lift_sidebar_text(roles: &mut ColorRoles, grounds: &[RgbaColor; 2]) {
    let readable = |ink, contrast| sidebar_ink_opacity(ink, grounds, contrast);
    let fill = roles.pinned_resting;
    let fill = fill.with_alpha(fill.a * NEW_TAB_FILL_OPACITY);
    let rows = grounds.map(|surface| fill.over(surface.opaque()));
    let row_text = |ink| {
        sidebar_ink_opacity(
            readable(ink, SIDEBAR_TEXT_CONTRAST),
            &rows,
            SIDEBAR_TEXT_CONTRAST,
        )
    };
    roles.text_tab = row_text(roles.text_tab);
    roles.text_secondary = row_text(roles.text_secondary);
    roles.text_tertiary = readable(roles.text_tertiary, MIN_INK_CONTRAST);
    roles.placeholder = readable(roles.placeholder, SIDEBAR_TEXT_CONTRAST);
    roles.icon = readable(roles.icon, MIN_INK_CONTRAST);
}

impl Theme {
    pub(super) fn base_roles_in(&self, dark: bool) -> ColorRoles {
        let mut roles = crate::theme_file::base_roles(dark);
        if self.custom.is_some()
            && let Some(accent) = self.power_up_color
        {
            look_go_button(&mut roles, &look_inks(accent, &self.power_up_palette));
        }
        roles
    }

    pub fn over_picture(&self, dark: bool, grounds: [RgbaColor; 2]) -> Theme {
        let mut roles = if dark == self.roles.dark {
            self.roles
        } else {
            self.base_roles_in(dark)
        };
        let ink = if dark {
            RgbaColor::WHITE
        } else {
            RgbaColor::BLACK
        };
        roles.tab_selected = selection::tab_selected(dark, true, &grounds);
        roles.pinned_selected_fill = visible_selection(
            crate::theme_file::base_roles(dark).pinned_selected_fill,
            ink,
            &grounds,
        );
        lift_sidebar_text(&mut roles, &grounds);
        let rows = grounds.map(|ground| backdrop_over(roles.tab_selected, ground));
        let shown = Theme {
            row_selected_text: ink_at_contrast(&rows, dark, SIDEBAR_TEXT_CONTRAST),
            pinned_divider: visible_line(roles.divider, ink, &grounds),
            adaptive_ink: true,
            high_contrast_text: false,
            window_tint: grounds,
            roles,
            ..self.clone()
        };
        if self.high_contrast_text {
            shown.high_contrast()
        } else {
            shown
        }
    }
}
