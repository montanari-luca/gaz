use gpui::Hsla;
use std::cell::Cell;
use theme::WindowTreatment;

use super::{Look, Palette, glass_permitted, note_liquid_glass_available};

const QUIET_INK_DARK: f32 = 0.7;
const QUIET_INK_LIGHT: f32 = 0.64;
const SETTINGS_CARD_DARK: f32 = 0.6;
const FAINT_INK: f32 = 0.45;

thread_local! {
    static BLURS_BEHIND_WINDOWS: Cell<bool> = const { Cell::new(false) };
    static PAINTS_MATERIALS: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn panel_backdrop(
    treatment: &WindowTreatment,
) -> crate::sidebar::peek_backdrop::PeekBackdrop {
    let nominal = crate::primitives::theme_bridge::NOMINAL_BACKDROP_SIZE;
    crate::sidebar::peek_backdrop::peek_backdrop(
        treatment,
        true,
        nominal,
        crate::window::layout::Rect::new(0.0, 0.0, nominal[0], nominal[1]),
    )
}

pub fn note_blurs_behind_windows(blurs: bool) {
    BLURS_BEHIND_WINDOWS.set(blurs);
}

pub fn note_window_glass(window: &gpui::Window) {
    note_liquid_glass_available(window.liquid_glass_available());
    note_blurs_behind_windows(window.blurs_behind_window());
    PAINTS_MATERIALS.set(window.blurs_behind_window() && !window.composites_visual_effects());
    gpui::paint_visual_effect_layers_with(crate::primitives::effect_layers::paint);
}

pub fn paints_see_through_materials() -> bool {
    PAINTS_MATERIALS.get() && see_through_allowed()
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
    pub fn panel_treatment(&self) -> WindowTreatment {
        if self.ground.see_through {
            self.ground.floating()
        } else {
            self.treatment.clone()
        }
    }

    pub fn window_canvas(&self) -> Hsla {
        if !self.ground.see_through {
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

pub(super) fn share_floating_surfaces(sidebar: &mut Palette, window: &Palette) {
    sidebar.surface_dark = window.surface_dark;
    sidebar.tooltip_fill = window.tooltip_fill;
    sidebar.tooltip_text = window.tooltip_text;
    sidebar.tooltip_ring = window.tooltip_ring;
    sidebar.glass_panel_tint = window.glass_panel_tint;
    sidebar.theme_panel = window.theme_panel;
    sidebar.theme_backdrop = window.theme_backdrop;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::LookKey;
    use crate::primitives::glass::GlassRole;
    use crate::primitives::theme_bridge::theme_color;
    use gpui::WindowAppearance;
    use state::BrowserState;
    use std::sync::Arc;
    use theme::tokens::ProfileColor;
    use theme::{LookSource, ProfileTheme, RgbaColor, Theme, ThemeFamily};

    const DARK_GLASS_OVER_WHITE: u8 = 94;
    const LIGHT_GLASS_OVER_BLACK: u8 = 174;
    const DARK_BLUR: [u8; 2] = [33, 182];
    const DARK_BLUR_BEFORE: [u8; 2] = [24, 104];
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

    const STYLES: [&str; 2] = ["glass", "classic"];

    fn looks(theme: &Theme) -> [Look; 2] {
        STYLES.map(|style| look_with(theme.clone(), style, true))
    }

    fn look_with(theme: Theme, style: &str, blurs: bool) -> Look {
        note_liquid_glass_available(true);
        note_blurs_behind_windows(blurs);
        let mut state = BrowserState::default();
        Arc::make_mut(&mut state.settings).interface_style = match style {
            "glass" => state::settings::InterfaceStyle::Glass,
            _ => state::settings::InterfaceStyle::Classic,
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

    fn inks(look: &Look) -> [(&'static str, Hsla, f32); 6] {
        let p = &look.p;
        [
            ("text", p.text, 4.5),
            ("secondary text", p.text_secondary, 4.5),
            ("placeholder", p.placeholder, 4.5),
            ("address placeholder", p.command_placeholder, 4.5),
            ("supporting text", p.panel_text.supporting, 4.5),
            ("icon", p.icon, 3.0),
        ]
    }

    fn contrast(ink: Hsla, ground: RgbaColor) -> f32 {
        theme_color(ink).over(ground).contrast_ratio(ground)
    }

    fn assert_readable(look: &Look, ground: RgbaColor, on: &str) {
        for (name, ink, floor) in inks(look) {
            let shown = contrast(ink, ground);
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
        for look in themes().map(|theme| look_with(theme, "glass", true)) {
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

    fn hardest_grounds(treatment: &WindowTreatment) -> Vec<RgbaColor> {
        let blur = match (treatment.dark, treatment.see_through) {
            (true, true) => DARK_BLUR,
            (true, false) => DARK_BLUR_BEFORE,
            (false, _) => LIGHT_BLUR,
        };
        blur.map(grey)
            .into_iter()
            .flat_map(|behind| CORNERS.map(|(x, y)| treatment.composite(x, y, behind).opaque()))
            .collect()
    }

    #[test]
    fn a_classic_panel_is_see_through_wherever_the_window_is_and_stays_readable() {
        for theme in themes() {
            let own = theme.custom.is_some();
            let look = look_with(theme.clone(), "classic", true);
            let solid = look_with(theme, "classic", false);
            for look in [&look, &solid] {
                let panel = look.panel_treatment();
                assert_eq!(panel.see_through, look.ground.see_through);
                assert_eq!(
                    look.p.theme_backdrop,
                    super::panel_backdrop(&panel),
                    "panels and the tab switcher share one backdrop"
                );
            }
            assert_eq!(solid.panel_treatment(), solid.treatment);
            let shown = hardest_grounds(&look.panel_treatment());
            if !own {
                for ground in shown {
                    assert_readable(&look, ground, "a Classic panel");
                }
                continue;
            }
            let before = hardest_grounds(&solid.treatment);
            for ((name, ink, floor), (_, was, _)) in inks(&look).into_iter().zip(inks(&solid)) {
                let worst = |ink, grounds: &[RgbaColor]| {
                    grounds
                        .iter()
                        .map(|ground| contrast(ink, *ground))
                        .fold(f32::MAX, f32::min)
                };
                let (shown, was) = (worst(ink, &shown), worst(was, &before));
                assert!(
                    shown >= floor.min(was),
                    "{name} on {:?} with its own colors, dark {}: {was} solid, {shown} see-through",
                    look.theme.family,
                    look.dark
                );
            }
        }
    }

    #[test]
    fn text_in_settings_stays_readable_over_any_desktop() {
        for look in themes().flat_map(|theme| looks(&theme)) {
            assert!(look.ground.see_through);
            let card = theme_color(look.window_canvas());
            let group = theme_color(look.p.group_fill);
            for ground in hardest_grounds(&look.ground) {
                let pane = card.over(ground).opaque();
                assert_readable(&look, pane, "the pane");
                assert_readable(&look, group.over(pane).opaque(), "a group");
            }
        }
    }

    #[test]
    fn only_see_through_surfaces_strengthen_quiet_text_and_never_the_sidebar() {
        for theme in themes() {
            let plain = look_with(theme.clone(), "classic", false);
            assert!(!plain.ground.see_through);
            assert_eq!(plain.window_canvas(), plain.p.canvas());
            let quiet = quiet_ink(plain.dark);
            assert!(plain.p.text_secondary.a < quiet);
            let sidebar = |look: &Look| {
                let p = &look.ink().p;
                (p.text_secondary, p.text_tertiary, p.placeholder, p.text_tab)
            };
            for (style, shown) in STYLES.into_iter().zip(looks(&theme)) {
                assert!(shown.window_canvas().a < 1., "{style}");
                assert_eq!(shown.p.text_secondary.a, quiet, "{style}");
                assert_eq!(shown.p.text, plain.p.text, "{style}");
                assert_eq!(
                    sidebar(&shown),
                    sidebar(&plain),
                    "{style}: the sidebar keeps its look"
                );
            }
        }
    }
}
