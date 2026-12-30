use crate::color::RgbaColor;
use crate::profile_theme::{CustomBackdrop, WindowTreatment, backdrop_under_grey};

const DARK_GLASS_TINT: f32 = 0.6;
const LIGHT_GLASS_TINT: f32 = 0.5;
const DARK_FLOATING_TINT: f32 = 0.7;
const CUSTOM_GLASS_CLEARING: f32 = 1.2;
const DARK_CUSTOM_GLASS_TINT: f32 = 3.0;
const LIGHT_CUSTOM_GLASS_TINT: f32 = 0.8;

impl WindowTreatment {
    pub fn page_background(&self) -> RgbaColor {
        let base = if self.dark {
            RgbaColor::rgb8(36, 36, 36)
        } else {
            RgbaColor::WHITE
        };
        self.content_fill
            .over(self.composite(0.5, 0.5, base))
            .opaque()
    }

    pub fn see_through(&self) -> Self {
        let (tint, custom_tint) = if self.dark {
            (DARK_GLASS_TINT, DARK_CUSTOM_GLASS_TINT)
        } else {
            (LIGHT_GLASS_TINT, LIGHT_CUSTOM_GLASS_TINT)
        };
        let alpha = match &self.custom {
            Some(_) => (self.base_tint.a * custom_tint).min(1.0),
            None => tint,
        };
        WindowTreatment {
            base_tint: self.base_tint.with_alpha(alpha),
            custom: self.custom.clone().map(|custom| CustomBackdrop {
                opacity: (1.0 - (1.0 - custom.opacity) * CUSTOM_GLASS_CLEARING).max(0.0),
                ..custom
            }),
            see_through: true,
            ..self.clone()
        }
    }

    pub fn floating(&self) -> Self {
        let mut floating = self.clone();
        if self.see_through && self.dark {
            floating.base_tint.a = floating.base_tint.a.max(DARK_FLOATING_TINT);
        }
        floating
    }

    pub fn neutral_glass_tint(&self) -> Option<RgbaColor> {
        let opaque = self
            .custom
            .as_ref()
            .is_some_and(|custom| custom.opacity >= 1.0);
        (self.see_through && !opaque).then(|| {
            if self.dark {
                RgbaColor::BLACK.with_alpha(DARK_FLOATING_TINT)
            } else {
                RgbaColor::WHITE.with_alpha(LIGHT_GLASS_TINT)
            }
        })
    }

    pub fn solid(&self) -> Self {
        let grey = RgbaColor::gray(backdrop_under_grey(0.0, self.dark) as f32);
        WindowTreatment {
            base_tint: self.base_tint.over(grey).opaque(),
            see_through: false,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_theme::{LookSource, ProfileTheme, Theme, ThemeFamily};
    use crate::tokens::ProfileColor;
    use std::sync::Arc;

    const HUD_DARK: [u8; 2] = [33, 182];
    const HUD_LIGHT: [u8; 2] = [137, 243];
    const PRIVATE_DARK: [u8; 2] = [24, 104];
    const CORNERS: [(f32, f32); 5] = [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0)];

    fn blur(treatment: &WindowTreatment) -> [RgbaColor; 2] {
        match (treatment.dark, treatment.see_through) {
            (true, true) => HUD_DARK,
            (true, false) => PRIVATE_DARK,
            (false, _) => HUD_LIGHT,
        }
        .map(|level| RgbaColor::rgb8(level, level, level))
    }

    fn worst_contrast(treatment: &WindowTreatment, ink: RgbaColor) -> f32 {
        blur(treatment)
            .into_iter()
            .flat_map(|behind| CORNERS.map(|(x, y)| treatment.composite(x, y, behind).opaque()))
            .map(|ground| ink.over(ground).contrast_ratio(ground))
            .fold(f32::MAX, f32::min)
    }

    fn hint_of_what_is_behind(treatment: &WindowTreatment) -> f32 {
        let [dark, bright] =
            blur(treatment).map(|behind| treatment.composite(0.5, 0.5, behind).opaque());
        bright.g - dark.g
    }

    fn presets() -> impl Iterator<Item = Theme> {
        ProfileColor::ALL
            .into_iter()
            .flat_map(|color| {
                [true, false].map(|dark| Theme::preset(ThemeFamily::Preset(color), dark))
            })
            .chain([Theme::incognito()])
    }

    fn own_themes() -> impl Iterator<Item = Theme> {
        ProfileColor::ALL.into_iter().flat_map(|color| {
            let own = Arc::new(ProfileTheme::starting(color.spec().swatch));
            [true, false].map(|dark| Theme::custom(&own, color, dark, LookSource::Own, true))
        })
    }

    #[test]
    fn a_see_through_window_shows_more_of_what_is_behind_it() {
        for theme in presets().chain(own_themes()) {
            let before = theme.treatment();
            let after = before.see_through();
            assert!(after.see_through);
            let neutral = after.neutral_glass_tint().unwrap();
            assert!(
                (LIGHT_GLASS_TINT..=DARK_FLOATING_TINT).contains(&neutral.a),
                "{neutral:?}"
            );
            assert!(
                hint_of_what_is_behind(&after) > hint_of_what_is_behind(&before) * 1.15,
                "{:?} dark {}: {} then {}",
                theme.family,
                before.dark,
                hint_of_what_is_behind(&before),
                hint_of_what_is_behind(&after)
            );
        }
    }

    #[test]
    fn a_see_through_window_keeps_its_text_readable_over_any_desktop() {
        for theme in presets() {
            let ground = theme.treatment().see_through();
            for (ink, floor) in [(theme.roles.text_tab, 4.5), (theme.roles.icon, 3.0)] {
                let shown = worst_contrast(&ground, ink);
                assert!(
                    shown >= floor,
                    "{:?} dark {}: {shown} under {floor}",
                    theme.family,
                    ground.dark
                );
            }
        }
        for theme in own_themes() {
            let before = theme.treatment();
            let ink = theme.roles.text_tab;
            let (was, shown) = (
                worst_contrast(&before, ink),
                worst_contrast(&before.see_through(), ink),
            );
            assert!(
                shown >= was * 0.96,
                "{:?} dark {}: {was} then {shown}",
                theme.family,
                before.dark
            );
        }
    }

    #[test]
    fn a_theme_the_user_made_opaque_stays_opaque() {
        for dark in [true, false] {
            let mut own = ProfileTheme::starting(ProfileColor::Blue.spec().swatch);
            own.look.translucency = 0.0;
            let theme = Theme::custom(
                &Arc::new(own),
                ProfileColor::Blue,
                dark,
                LookSource::Own,
                true,
            );
            let ground = theme.treatment().see_through();
            assert_eq!(hint_of_what_is_behind(&ground), 0.0, "dark {dark}");
            assert_eq!(ground.neutral_glass_tint(), None, "dark {dark}");
        }
    }

    #[test]
    fn a_solid_window_hides_what_is_behind_it_and_keeps_its_text_readable() {
        for theme in presets().chain(own_themes()) {
            let ground = theme.treatment().solid();
            assert!(!ground.see_through);
            assert_eq!(ground.neutral_glass_tint(), None);
            assert_eq!(ground.base_tint.a, 1.0);
            assert_eq!(hint_of_what_is_behind(&ground), 0.0);
        }
        for theme in presets() {
            assert!(worst_contrast(&theme.treatment().solid(), theme.roles.text_tab) >= 4.5);
        }
    }
}
