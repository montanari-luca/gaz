use ardia_theme::WindowTreatment;
use gpui::Hsla;
use std::cell::Cell;

use super::{Look, Palette, glass_permitted};

const QUIET_INK_DARK: f32 = 0.7;
const QUIET_INK_LIGHT: f32 = 0.64;
const SETTINGS_CARD_DARK: f32 = 0.6;
const FAINT_INK: f32 = 0.45;

thread_local! {
    static BLURS_BEHIND_WINDOWS: Cell<bool> = const { Cell::new(false) };
}

pub fn note_blurs_behind_windows(blurs: bool) {
    BLURS_BEHIND_WINDOWS.set(blurs);
}

pub(super) fn blurs_behind_windows() -> bool {
    BLURS_BEHIND_WINDOWS.get()
}

pub fn see_through_allowed() -> bool {
    blurs_behind_windows() && glass_permitted()
}

pub fn window_ground(treatment: &WindowTreatment) -> WindowTreatment {
    if !blurs_behind_windows() {
        treatment.clone()
    } else if glass_permitted() {
        treatment.see_through()
    } else {
        treatment.solid()
    }
}

impl Look {
    pub fn shows_glass_window(&self) -> bool {
        self.glass && self.ground.see_through
    }

    pub fn window_canvas(&self) -> Hsla {
        if !self.shows_glass_window() {
            return self.p.canvas();
        }
        let card = self.p.card;
        Hsla {
            a: if self.dark {
                card.a.max(SETTINGS_CARD_DARK)
            } else {
                card.a
            },
            ..card
        }
    }
}

const fn quiet_ink(dark: bool) -> f32 {
    if dark {
        QUIET_INK_DARK
    } else {
        QUIET_INK_LIGHT
    }
}

pub(super) fn strengthen_quiet_inks(p: &mut Palette) {
    let quiet = quiet_ink(p.dark);
    for ink in [
        &mut p.text_secondary,
        &mut p.placeholder,
        &mut p.command_placeholder,
        &mut p.panel_text.supporting,
    ] {
        ink.a = ink.a.max(quiet);
    }
    p.text_tertiary.a = p.text_tertiary.a.max(FAINT_INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{LookKey, note_liquid_glass_available};
    use crate::primitives::glass::GlassRole;
    use crate::primitives::theme_bridge::theme_color;
    use ardia_state::BrowserState;
    use ardia_theme::tokens::ProfileColor;
    use ardia_theme::{LookSource, ProfileTheme, RgbaColor, Theme, ThemeFamily};
    use gpui::WindowAppearance;
    use std::sync::Arc;

    const DARK_GLASS_OVER_WHITE: u8 = 94;
    const LIGHT_GLASS_OVER_BLACK: u8 = 174;
    const DARK_BLUR: [u8; 2] = [33, 182];
    const LIGHT_BLUR: [u8; 2] = [137, 243];
    const CORNERS: [(f32, f32); 5] = [(0., 0.), (0.5, 0.5), (1., 1.), (0., 1.), (1., 0.)];

    fn themes() -> impl Iterator<Item = Theme> {
        ProfileColor::ALL.into_iter().flat_map(|color| {
            let own = Arc::new(ProfileTheme::starting(color.spec().swatch));
            [true, false].into_iter().flat_map(move |dark| {
                [
                    Theme::preset(ThemeFamily::Preset(color), dark),
                    Theme::custom(&own, color, dark, LookSource::Own, true),
                ]
            })
        })
    }

    fn look_with(theme: Theme, style: &str) -> Look {
        note_liquid_glass_available(true);
        note_blurs_behind_windows(true);
        let mut state = BrowserState::default();
        Arc::make_mut(&mut state.settings).interface_style = match style {
            "glass" => ardia_state::settings::InterfaceStyle::Glass,
            _ => ardia_state::settings::InterfaceStyle::Classic,
        };
        let appearance = if theme.dark() {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        };
        let key = LookKey::of(&state, "", appearance);
        Look::with_theme(&state, key, theme, false)
    }

    fn grey(level: u8) -> RgbaColor {
        RgbaColor::rgb8(level, level, level)
    }

    fn assert_readable(look: &Look, ground: RgbaColor, on: &str) {
        let p = &look.p;
        let floors: [(&str, Hsla, f32); 6] = [
            ("text", p.text, 4.5),
            ("secondary text", p.text_secondary, 4.5),
            ("placeholder", p.placeholder, 4.5),
            ("address placeholder", p.command_placeholder, 4.5),
            ("supporting text", p.panel_text.supporting, 4.5),
            ("icon", p.icon, 3.0),
        ];
        for (name, ink, floor) in floors {
            let shown = theme_color(ink).over(ground).contrast_ratio(ground);
            assert!(
                shown >= floor,
                "{name} on {on} ({ground:?}), {:?} dark {}: {shown}",
                look.theme.family,
                look.dark
            );
        }
    }

    #[test]
    fn text_on_every_floating_panel_stays_readable_over_the_hardest_page() {
        for look in themes().map(|theme| look_with(theme, "glass")) {
            let native = if look.dark {
                grey(DARK_GLASS_OVER_WHITE)
            } else {
                grey(LIGHT_GLASS_OVER_BLACK)
            };
            for role in [
                GlassRole::Popover,
                GlassRole::Command,
                GlassRole::CommandBar,
            ] {
                let tint = theme_color(role.tint(look.p.glass_panel_tint, look.dark));
                assert_readable(&look, tint.over(native).opaque(), &format!("{role:?}"));
            }
        }
    }

    #[test]
    fn text_in_settings_stays_readable_over_any_desktop() {
        for look in themes().map(|theme| look_with(theme, "glass")) {
            assert!(look.shows_glass_window());
            let card = theme_color(look.window_canvas());
            let group = theme_color(look.p.group_fill);
            let blur = if look.dark { DARK_BLUR } else { LIGHT_BLUR };
            for behind in blur.map(grey) {
                for (x, y) in CORNERS {
                    let pane = card.over(look.ground.composite(x, y, behind)).opaque();
                    assert_readable(&look, pane, "the pane");
                    assert_readable(&look, group.over(pane).opaque(), "a group");
                }
            }
        }
    }

    #[test]
    fn only_see_through_surfaces_strengthen_quiet_text_and_never_the_sidebar() {
        for theme in themes() {
            let plain = look_with(theme.clone(), "classic");
            let glass = look_with(theme, "glass");
            assert!(!plain.shows_glass_window());
            assert_eq!(plain.window_canvas(), plain.p.canvas());
            let quiet = quiet_ink(plain.dark);
            assert!(plain.p.text_secondary.a < quiet);
            assert_eq!(glass.p.text_secondary.a, quiet);
            assert_eq!(glass.p.text, plain.p.text);
            let sidebar = |look: &Look| {
                let p = &look.ink().p;
                (p.text_secondary, p.text_tertiary, p.placeholder, p.text_tab)
            };
            assert_eq!(
                sidebar(&glass),
                sidebar(&plain),
                "the sidebar keeps its look"
            );
        }
    }
}
