use super::background::Background;
use crate::RgbaColor;
use crate::profile_theme::{ProfileTheme, ThemeColor, ThemeStop, pad_position};
use crate::tokens::ProfileColor;

pub const CLASH: f32 = 0.085;

fn hue_gap(a: RgbaColor, b: RgbaColor) -> f32 {
    let (a, b) = (a.to_oklab(), b.to_oklab());
    (a.a - b.a).hypot(a.b - b.b)
}

impl Background {
    pub fn clashes_with(&self, colors: &[RgbaColor]) -> bool {
        let fits =
            |color: &&RgbaColor| self.theme.iter().any(|own| hue_gap(*own, **color) <= CLASH);
        colors.iter().filter(fits).count() * 2 < colors.len()
    }

    pub fn nearest_preset(&self) -> ProfileColor {
        let gap = |color: &ProfileColor| hue_gap(self.theme[0], color.spec().swatch);
        ProfileColor::ALL
            .into_iter()
            .filter(|color| *color != ProfileColor::Neutral)
            .min_by(|a, b| gap(a).total_cmp(&gap(b)))
            .unwrap_or(ProfileColor::Blue)
    }

    pub fn theme_stops(&self) -> Vec<ThemeStop> {
        self.theme
            .iter()
            .map(|color| {
                let color = ThemeColor::from_rgba(*color);
                let (x, y) = pad_position(color);
                ThemeStop { color, x, y }
            })
            .collect()
    }

    pub fn matching_theme(&self, base: &ProfileTheme) -> ProfileTheme {
        let mut theme = base.clone();
        theme.look.stops = self.theme_stops();
        if let Some(dark) = &mut theme.dark {
            dark.stops = self.theme_stops();
        }
        theme
    }

    pub fn suggested_theme(&self, current: &ProfileTheme) -> Option<ProfileTheme> {
        std::iter::once(&current.look)
            .chain(&current.dark)
            .any(|look| self.clashes_with(&look.palette()))
            .then(|| self.matching_theme(current))
    }
}
